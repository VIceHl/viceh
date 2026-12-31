//! Updates. The launcher has the version of the VIceH release it came in. It is taken out of the same archive
//! as the game build, and one download brings both, unless the player chose a build to stay with.
use std::{
    cmp::Ordering,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::{config::{Config, Renderer, Tell}, project, renderers::{self, AfterUpdate, Channel, Home, Source, Sums, Version}};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_MEMBER: u64 = 128 * 1024 * 1024;

static SOURCE: Source = Source {
    api: project::RELEASES_API,
    page: project::RELEASES,
    files: project::RELEASE_STORAGE,
    tracker: project::ISSUES,
    archives: &[(|version| format!("viceh-{version}-windows-x64.zip"), None)],
    sums: Sums::Beside,
    programs: &["viceh-launcher.exe"],
    version: renderers::viceh,
    nothing_yet: project::NOTHING_YET,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    /// There is a newer launcher.
    pub update_available: bool,
    /// And the game build of the same release is taken along.
    pub takes_build: bool,
    /// The launcher is up to date, the game build that is chosen is older.
    pub build_available: bool,
    pub release_name: String,
    pub release_url: String,
    pub notes: String,
    pub asset_size: Option<u64>,
    /// Who names the checksum, shown before the download.
    pub source: &'static str,
}

impl UpdateInfo {
    fn of(version: &Version) -> Self {
        Self {
            current_version: CURRENT_VERSION.to_owned(),
            latest_version: version.version.clone(),
            update_available: is_newer(CURRENT_VERSION, &version.version),
            takes_build: false,
            build_available: false,
            release_name: format!("VIceH {}", version.version),
            release_url: format!("{}/tag/{}", project::RELEASES, version.release),
            notes: version.notes.clone(),
            asset_size: Some(version.size),
            source: "git.gtahub.st",
        }
    }
}

/// Read the release stamp without executing the configured runtime.
pub(crate) fn installed_build_id(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_MEMBER {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_MEMBER + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    let stamp = build_stamp(&bytes).ok()?;
    Some(std::str::from_utf8(stamp).ok()?.trim_end_matches(';').to_owned())
}

fn build_stamp(exe: &[u8]) -> Result<&[u8]> {
    ensure!(exe.starts_with(b"MZ"), "Not a VIceH executable");
    let mut stamp = None;
    for (offset, _) in exe.iter().enumerate().filter(|(_, b)| **b == b'V') {
        let Some(id) = exe[offset..]
            .strip_prefix(b"VODKA-BUILD-ID:")
            .and_then(|tail| tail.get(..28))
        else {
            continue;
        };
        if id[..12].iter().all(u8::is_ascii_hexdigit)
            && id[12] == b'-'
            && id[13..27].iter().all(u8::is_ascii_digit)
            && id[27] == b';'
        {
            ensure!(
                stamp.is_none_or(|prev| prev == id),
                "Conflicting VIceH build IDs"
            );
            stamp = Some(id);
        }
    }
    stamp.context("Missing VIceH build ID")
}

// A suffix alone does not prove this is a self-update artifact. The runner
// also carries a build ID, so require the launcher's config filename as well.
fn launcher_program(bytes: &[u8]) -> bool {
    const CONFIG: &[u8] = b"launcher-config.json";
    build_stamp(bytes).is_ok() && bytes.windows(CONFIG.len()).any(|word| word == CONFIG)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub stage: String,
    pub message: String,
    pub bytes: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: String,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => match (own_number(&self.pre), own_number(&other.pre)) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    _ => compare_prerelease(&self.pre, &other.pre),
                },
            })
    }
}

/// `vh.1-rc2`, `vh.1`: our number, then the candidate's, which comes before the finished one. (SemVer has them the other way round.)
fn own_number(pre: &str) -> Option<(u64, u64)> {
    let (number, candidate) = pre.strip_prefix("vh.")?.split_once("-rc").map_or((&pre[3..], None), |(number, rc)| (number, Some(rc)));
    Some((number.parse().ok()?, candidate.map_or(Some(u64::MAX), |rc| rc.parse().ok())?))
}

/// Orders two non-empty pre-release strings by SemVer 2.0.0 rule 11.4:
/// dot-separated identifiers are compared left to right, numeric identifiers
/// compare by value (so `beta.2 < beta.10`), numeric identifiers sort below
/// alphanumeric ones, alphanumeric identifiers compare in ASCII order, and
/// when one list is a prefix of the other the shorter list sorts first
/// (`alpha < alpha.1`).
fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = compare_identifier(x, y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn compare_identifier(a: &str, b: &str) -> Ordering {
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    match (numeric(a), numeric(b)) {
        (true, true) => {
            // Compare by value without parsing, so arbitrarily long numbers
            // cannot overflow. Leading zeros are not valid SemVer, but if a
            // tag has them they are ignored for the value and only break ties,
            // which keeps `Ord` consistent with the derived `Eq`.
            let x = a.trim_start_matches('0');
            let y = b.trim_start_matches('0');
            x.len()
                .cmp(&y.len())
                .then_with(|| x.cmp(y))
                .then_with(|| a.cmp(b))
        }
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    // Build metadata (`+...`) carries no precedence in SemVer, so drop it.
    let stripped = stripped.split_once('+').map_or(stripped, |(v, _)| v);
    let (core, pre) = match stripped.split_once('-') {
        Some((c, p)) => (c, p.to_owned()),
        None => (stripped, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    compare_versions(current, latest) == Some(Ordering::Less)
}

pub(crate) fn compare_versions(current: &str, latest: &str) -> Option<Ordering> {
    Some(parse_semver(current)?.cmp(&parse_semver(latest)?))
}

pub(crate) fn parse_checksum(contents: &str, filename: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next().unwrap_or("").trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name.eq_ignore_ascii_case(filename)
                || Path::new(name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(filename)))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// The old launcher can still be running when the new one starts. Retry
/// cleanup on the next launch, without treating arbitrary .old files as ours.
pub fn cleanup_old_launcher() {
    if let Ok(exe) = std::env::current_exe() {
        cleanup_backup(&append_suffix(&exe, ".old"));
    }
}

fn cleanup_backup(path: &Path) {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.is_file()
        && meta.len() <= MAX_MEMBER
        && let Ok(bytes) = fs::read(path)
        && launcher_program(&bytes)
    {
        let _ = fs::remove_file(path);
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn emit_progress(app: &AppHandle, stage: &str, message: impl Into<String>, bytes: u64, total: Option<u64>) {
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: stage.to_owned(),
            message: message.into(),
            bytes,
            total,
        },
    );
}

/// Whether `version` is for whoever has the launcher `current`: a finished one is for everybody, a candidate for those
/// who run one, unless the settings say something else.
fn offered(version: &Version, current: &str, tell: Option<Tell>) -> bool {
    version.channel == Channel::Stable || version.channel == Channel::Candidate && match tell {
        Some(Tell::All) => true,
        Some(Tell::Finished) => false,
        Some(Tell::Never) | None => renderers::viceh(current).is_some_and(|(_, channel)| channel == Channel::Candidate),
    }
}

/// The newest version offered, whatever the order they came in.
fn newest<'a>(versions: &'a [Version], current: &str, tell: Option<Tell>) -> Option<&'a Version> {
    versions.iter().filter(|v| offered(v, current, tell))
        .max_by(|a, b| compare_versions(&a.version, &b.version).unwrap_or(Ordering::Equal))
}

fn saved(base: &Path) -> Result<Config> {
    Ok(Config::read_saved(base)?.unwrap_or_else(|| Config::initial(base)))
}

pub fn check(base: &Path) -> Result<UpdateInfo> {
    look(&SOURCE, &saved(base)?, base, &Home::own())
}

fn look(source: &'static Source, config: &Config, base: &Path, home: &Home) -> Result<UpdateInfo> {
    let versions = source.list()?;
    let latest = newest(&versions, home.version, config.updates.tell).context(project::NOTHING_YET)?;
    let update = is_newer(home.version, &latest.version);
    Ok(UpdateInfo {
        update_available: update,
        takes_build: update && renderers::follows(config, base, home),
        build_available: !update && renderers::behind(config, base, home, &latest.version),
        ..UpdateInfo::of(latest)
    })
}

pub fn previous_releases(base: &Path) -> Result<Vec<UpdateInfo>> {
    let tell = saved(base)?.updates.tell;
    let mut older: Vec<_> = SOURCE.list()?.into_iter()
        .filter(|v| offered(v, CURRENT_VERSION, tell) && is_newer(&v.version, CURRENT_VERSION))
        .collect();
    older.sort_by(|a, b| compare_versions(&b.version, &a.version).unwrap_or(Ordering::Equal));
    Ok(older.iter().map(UpdateInfo::of).collect())
}

/// Puts the new program where the running one lies, which Windows lets one
/// rename but not write over. When `restart` fails the old one is back.
fn replace(current: &Path, fresh: &Path, restart: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let old = append_suffix(current, ".old");
    if old.exists() {
        fs::remove_file(&old).with_context(|| format!("Removing {}", old.display()))?;
    }
    fs::rename(current, &old).with_context(|| format!("Moving {}", current.display()))?;
    let placed = fs::rename(fresh, current).with_context(|| format!("Placing {}", current.display())).and_then(|()| restart(current));
    if let Err(error) = placed {
        let _ = fs::remove_file(current);
        fs::rename(&old, current).with_context(|| format!("{error:#}. The launcher before is now {}", old.display()))?;
        return Err(error);
    }
    Ok(())
}

/// `version`: an older launcher the player chose, which is replaced alone. Without it, the newest release, and with
/// `build` the game build in it as well.
pub fn install_and_restart(app: &AppHandle, base: &Path, version: Option<&str>, build: bool) -> Result<UpdateInfo> {
    let config = saved(base)?;
    let versions = SOURCE.list()?;
    let chosen = match version {
        Some(wanted) => versions.iter().find(|v| v.version == wanted.trim_start_matches('v')).context("This version is no longer offered. Choose another")?,
        None => newest(&versions, CURRENT_VERSION, config.updates.tell).filter(|v| is_newer(CURRENT_VERSION, &v.version)).with_context(|| format!("Launcher {CURRENT_VERSION} is already up to date"))?,
    };
    let current = std::env::current_exe().context("Locating current launcher executable")?;
    // Another project's renderer is not exchanged for this one.
    let newest = version.is_none() && config.launch.renderer == Renderer::Pc;
    let after = AfterUpdate {
        version: chosen.version.clone(),
        play: (newest && build).then(|| chosen.tag.clone()),
        skip: newest && !build,
        previous: renderers::present(&config, base, &Home::own()),
        beside: renderers::beside(&config, base, &Home::own()),
    };
    let step = |stage: &str, message: String, bytes, total| emit_progress(app, stage, message, bytes, total);
    Update { source: &SOURCE, base, current: &current, chosen, after }.install(&step, begin_file_transaction, |exe| crate::instance::restart(app, exe))?;
    app.exit(0);
    Ok(UpdateInfo::of(chosen))
}

struct Update<'a> {
    source: &'static Source,
    base: &'a Path,
    /// The launcher that runs.
    current: &'a Path,
    chosen: &'a Version,
    /// What is left for the new launcher to do. The game build comes along when it is to be played.
    after: AfterUpdate,
}

impl Update<'_> {
    /// The build is laid down first, then the launcher is replaced, and the new launcher chooses the build when it
    /// starts. Wherever this breaks off, the launcher and the build that are there belong together.
    fn install<G>(&self, step: &dyn Fn(&str, String, u64, Option<u64>), hold: impl FnOnce() -> Result<G>, restart: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let Self { source, base, current, chosen, .. } = *self;
        let build = self.after.play.is_some();
        let version = &chosen.version;
        let dir = current.parent().context("Locating current launcher executable")?;
        // Beside the program, so that placing it is a rename on one drive.
        let staging = tempfile::Builder::new().prefix(".launcher-update-").tempdir_in(dir).context("The launcher's folder cannot be written to")?;
        let full = |error, dir| crate::save_import::full_drive(error, dir);
        let archive = renderers::fetch(source, chosen, staging.path(), &|stage, bytes, total| {
            let total = Some(total);
            match stage {
                "checking" => step("checking", format!("Fetching checksums for v{version}…"), bytes, total),
                "unpacking" => step("verifying", "Verifying SHA-256 checksum…".into(), bytes, total),
                _ if build => step("downloading", format!("Downloading VIceH {version}…"), bytes, total),
                _ => step("downloading", format!("Downloading launcher v{version}…"), bytes, total),
            }
        }).map_err(|error| full(error, dir))?;
        let unpacked = staging.path().join("new");
        renderers::unpack(archive.try_clone()?, &unpacked).map_err(|error| full(error, dir))?;
        let found = source.programs.iter().map(|name| unpacked.join(name)).find(|path| path.is_file()).context("The archive holds no launcher")?;
        ensure!(launcher_program(&fs::read(&found)?), "The archive holds no launcher");
        let fresh = staging.path().join("launcher.exe");
        fs::rename(&found, &fresh)?;
        // The build is unpacked where builds lie, which can be another drive. It needs the room.
        let _ = fs::remove_dir_all(&unpacked);
        if build {
            step("verifying", "Unpacking…".into(), 0, None);
            renderers::place_update(base, &chosen.tag, archive).map_err(|error| full(error, base))?;
        }

        let _transaction = hold()?;
        step("installing", format!("Installing launcher v{version}…"), 0, None);
        crate::save_import::before_update(base, version).context("Backing up saves before installing the update")?;
        let _installation = crate::instance::lock_install(dir)?;
        renderers::leave_word(base, &self.after)?;
        let replaced = replace(current, &fresh, |exe| {
            step("restarting", format!("Installed v{version} - restarting VIceH..."), 0, None);
            restart(exe)
        });
        if replaced.is_err() { renderers::forget_word(base) }
        replaced
    }
}

// Claim either shutdown or the file transaction under one lock. A separate
// "busy" flag checked only by CloseRequested would race a finishing download.
// The UI thread never waits while the installer is modifying/restoring files.
#[derive(Default)]
struct CloseGate(std::sync::Mutex<bool>);

impl CloseGate {
    fn busy(&self) -> bool {
        matches!(self.0.try_lock(), Err(std::sync::TryLockError::WouldBlock))
    }

    fn begin_close(&self) -> bool {
        match self.0.try_lock() {
            Ok(mut closing) => {
                *closing = true;
                true
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
            Err(std::sync::TryLockError::Poisoned(_)) => true,
        }
    }

    fn begin_install(&self) -> Result<std::sync::MutexGuard<'_, bool>> {
        let closing = self.0.try_lock().map_err(|_| anyhow!("Another update is in progress"))?;
        ensure!(!*closing, "VIceH is closing");
        Ok(closing)
    }
}

static CLOSE_GATE: CloseGate = CloseGate(std::sync::Mutex::new(false));

pub(crate) fn begin_file_transaction() -> Result<std::sync::MutexGuard<'static, bool>> {
    CLOSE_GATE.begin_install()
}

pub fn busy() -> bool {
    CLOSE_GATE.busy()
}

pub fn begin_close() -> bool {
    CLOSE_GATE.begin_close()
}

#[cfg(test)]
mod update_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_leaves_unrelated_backups_and_runners_untouched() {
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("vodka-launcher.exe.old");
        let runner = b"MZ...VODKA-BUILD-ID:123456789abc-20261212000000;";
        for data in [b"manual backup".as_slice(), runner.as_slice()] {
            fs::write(&old, data).unwrap();
            cleanup_backup(&old);
            assert_eq!(fs::read(&old).unwrap(), data);
        }
        fs::write(&old, [runner.as_slice(), b"launcher-config.json"].concat()).unwrap();
        cleanup_backup(&old);
        assert!(!old.exists());
    }

    #[test]
    fn closing_during_a_download_prevents_late_installation() {
        let gate = CloseGate::default();
        assert!(gate.begin_close());
        assert!(gate.begin_install().is_err());
    }

    #[test]
    fn non_latching_busy_check_leaves_updates_available_after_cancelled_close() {
        let gate = CloseGate::default();
        assert!(!gate.busy());
        // Simulates CloseRequested checking busy() before JS vetoes and flush fails:
        // subsequent file transactions (update/save import) must still succeed.
        let guard = gate.begin_install().unwrap();
        assert!(gate.busy());
        drop(guard);
        assert!(!gate.busy());
        assert!(gate.begin_close());
    }

    #[test]
    fn close_is_blocked_through_install_and_restore_but_released_on_error() {
        let gate = CloseGate::default();
        let failed = (|| -> Result<()> {
            let _guard = gate.begin_install()?;
            assert!(!gate.begin_close());
            assert!(gate.begin_install().is_err());
            assert!(!gate.begin_close());
            bail!("install failure")
        })();
        assert!(failed.is_err());
        assert!(gate.begin_close());
    }

    #[test]
    fn semver_ordering_handles_v_prefix_and_prereleases() {
        assert!(is_newer("0.1.1", "0.2.0"));
        assert!(is_newer("0.1.1", "v0.2.0"));
        assert!(is_newer("0.2.9", "0.2.10"));
        assert!(is_newer("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer("0.2.0", "not-a-version"));
    }

    #[test]
    fn prerelease_ordering_follows_semver_spec_example() {
        // The precedence chain from SemVer 2.0.0, section 11.4.
        let chain = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for (i, older) in chain.iter().enumerate() {
            for newer in &chain[i + 1..] {
                assert!(
                    is_newer(older, newer),
                    "{newer} should be newer than {older}"
                );
                assert!(
                    !is_newer(newer, older),
                    "{older} should not be newer than {newer}"
                );
            }
        }
    }

    #[test]
    fn the_launcher_has_the_version_of_the_release_it_comes_in() {
        let release = include_str!("../../../crates/larp-core/src/release.rs");
        assert!(release.contains(&format!("pub const VERSION: &str = \"{CURRENT_VERSION}\";")), "{CURRENT_VERSION}");
        for (name, text) in [("tauri.conf.json", include_str!("../tauri.conf.json")), ("package.json", include_str!("../../package.json"))] {
            assert_eq!(serde_json::from_str::<serde_json::Value>(text).unwrap()["version"], CURRENT_VERSION, "{name}");
        }
        // So a release that has a launcher in it is one this one can compare itself with.
        assert!((SOURCE.version)(CURRENT_VERSION).is_some_and(|(version, _)| version == CURRENT_VERSION));
        assert_eq!((SOURCE.archives[0].0)(CURRENT_VERSION), format!("viceh-{CURRENT_VERSION}-windows-x64.zip"));
        assert!((SOURCE.version)("launcher-0.1.0").is_none());
    }

    #[test]
    fn our_own_versions_come_in_the_order_they_are_made() {
        let chain = ["0.9.1", "0.9.2-vh.1-rc1", "0.9.2-vh.1-rc2", "0.9.2-vh.1-rc10", "0.9.2-vh.1", "0.9.2-vh.2-rc1", "0.9.2-vh.2", "0.9.2-vh.10", "0.9.2", "0.9.3-vh.1-rc1"];
        for (i, older) in chain.iter().enumerate() {
            assert!(!is_newer(older, older));
            for newer in &chain[i + 1..] {
                assert!(is_newer(older, newer) && !is_newer(newer, older), "{older} comes before {newer}");
            }
        }
    }

    #[test]
    fn a_candidate_is_offered_only_to_a_candidate() {
        let version = |version: &str, channel| Version::fixture(version, channel);
        let found = [
            version("0.9.2-vh.1-rc2", Channel::Candidate), version("0.9.2-vh.1", Channel::Stable),
            version("0.9.2-vh.2-rc1", Channel::Candidate), version("0.9.2-vh.3-test", Channel::Trial),
        ];
        let newest = |found: &[Version], current: &str| newest(found, current, None).map(|v| v.version.clone());
        assert_eq!(newest(&found, "0.9.2-vh.1").as_deref(), Some("0.9.2-vh.1"));
        assert_eq!(newest(&found, "0.9.2-vh.1-rc1").as_deref(), Some("0.9.2-vh.2-rc1"));
        assert_eq!(newest(&found[..2], "0.9.2-vh.1-rc1").as_deref(), Some("0.9.2-vh.1"));
        assert_eq!(newest(&found[..1], "0.9.2-vh.1"), None);
    }

    #[test]
    fn the_launcher_before_returns_when_the_new_one_does_not_start() {
        let dir = tempfile::tempdir().unwrap();
        let (current, fresh, old) = (dir.path().join("my launcher.exe"), dir.path().join("new.exe"), dir.path().join("my launcher.exe.old"));
        fs::write(&current, "one").unwrap();
        fs::write(&fresh, "two").unwrap();
        assert!(replace(&current, &fresh, |_| bail!("no start")).is_err());
        assert_eq!(fs::read(&current).unwrap(), b"one");
        assert!(!old.exists());
        assert!(replace(&current, &fresh, |_| Ok(())).is_err(), "nothing to place");
        assert_eq!(fs::read(&current).unwrap(), b"one");
        fs::write(&fresh, "two").unwrap();
        fs::write(&old, "zero").unwrap();
        replace(&current, &fresh, |exe| { assert_eq!(fs::read(exe).unwrap(), b"two"); Ok(()) }).unwrap();
        assert_eq!(fs::read(&old).unwrap(), b"one");
    }
}
