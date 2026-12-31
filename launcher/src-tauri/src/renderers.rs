//! The renderers a player can choose from. Each is one entry of [`RENDERERS`]:
//! its name, where its builds come from and how their versions are counted. An
//! entry has a folder of its own for its versions, its data and its caches, and
//! choosing it exchanges the paths in the settings, so that nothing else has to
//! know which one runs. How it is prepared and started follows from [`Renderer`].
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

use crate::{config::{Config, OwnPaths, PreviousBuild, Renderer, Updates}, process::pack, project, updater};

const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;
const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
/// So many versions stay on the disk, the one in use among them.
const KEPT_VERSIONS: usize = 3;
const FOLDER: &str = "renderers";
/// Stands for the build that lies beside the launcher, where a downloaded one has its tag.
const BUNDLED: &str = "bundled";
/// What an update leaves for the launcher it brought.
const PENDING: &str = "after-update";

/// Where the checksum of an archive is.
pub(crate) enum Sums {
    /// One file for all of a release.
    Together(&'static str),
    /// The archive's own name and `.sha256`.
    Beside,
}

/// The name of an archive, made from the version.
type Named = fn(&str) -> String;

/// Where the builds of a renderer, or the launcher itself, come from.
pub(crate) struct Source {
    /// The releases as the forge's API lists them.
    pub(crate) api: &'static str,
    /// The page the files' addresses begin with, followed by `/download/<tag>/<file>`.
    pub(crate) page: &'static str,
    /// What the forge may send a file's address on to, followed by `<tag>/<number>/<file>`.
    pub(crate) files: &'static str,
    pub(crate) tracker: &'static str,
    /// What a release can hold. The second one is offered as a build of its own, under the tag with that ending.
    pub(crate) archives: &'static [(Named, Option<&'static str>)],
    pub(crate) sums: Sums,
    /// Its program, by the names it has had.
    pub(crate) programs: &'static [&'static str],
    /// A tag as the project itself writes the version, and what kind of build it is. None: not one of these.
    pub(crate) version: fn(&str) -> Option<(&str, Channel)>,
    /// Said while there is nothing to choose from.
    pub(crate) nothing_yet: &'static str,
}

pub(crate) struct Entry {
    pub(crate) renderer: Renderer,
    /// Also the name of its folder.
    id: &'static str,
    /// The project's name, shown beside each of its versions.
    pub(crate) project: &'static str,
    /// Another project's has its own data, caches and tracker.
    pub(crate) ours: bool,
    pub(crate) source: Source,
}

pub(crate) const RENDERERS: &[Entry] = &[
    Entry {
        renderer: Renderer::Pc,
        id: "viceh",
        project: "VIceH",
        ours: true,
        source: Source {
            api: project::RELEASES_API,
            page: project::RELEASES,
            files: project::RELEASE_STORAGE,
            tracker: project::ISSUES,
            archives: &[
                (|version| format!("viceh-{version}-windows-x64.zip"), None),
                (|version| format!("viceh-{version}-windows-x64-diag.zip"), Some(DIAGNOSTIC)),
            ],
            sums: Sums::Beside,
            programs: &["hustler.exe"],
            version: viceh,
            nothing_yet: project::NOTHING_YET,
        },
    },
    Entry {
        renderer: Renderer::Classic,
        id: "vodka-continued",
        project: "Vodka Continued",
        ours: false,
        source: Source {
            api: "https://git.gtahub.st/api/v1/repos/ClemEsBot1/vodka-continued/releases?limit=50",
            page: "https://git.gtahub.st/ClemEsBot1/vodka-continued/releases",
            files: "https://lucia.st/git/ClemEsBot1/vodka-continued/",
            tracker: "https://git.gtahub.st/ClemEsBot1/vodka-continued/issues",
            archives: &[(|_| "vodka-continued-win64.zip".into(), None)],
            sums: Sums::Together("SHA256SUMS.txt"),
            programs: &["vodka-continued.exe", "vodka.exe", "larp.exe"],
            version: vodka_continued,
            nothing_yet: "No versions available.",
        },
    },
];

/// What the tag of a diagnostic build ends with here. The release has one tag for both.
const DIAGNOSTIC: &str = "-diag";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Channel {
    Stable,
    Candidate,
    /// Tests and experiments: only for developers.
    Trial,
}

/// `0.9.2-vh.1`, and `0.9.2-vh.1-rc1` before it is finished: the version it began from, then our own number.
pub(crate) fn viceh(tag: &str) -> Option<(&str, Channel)> {
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let (from, own) = version.split_once("-vh.")?;
    let (own, candidate) = own.split_once("-rc").map_or((own, None), |(own, rc)| (own, Some(rc)));
    (from.split('.').count() == 3 && from.split('.').all(number) && number(own) && candidate.is_none_or(number))
        .then_some((version, if candidate.is_some() { Channel::Candidate } else { Channel::Stable }))
}

/// Its tags are `vodka-continued-1.1.3`, `-1.1.4-beta.1` and, for experiments, anything else.
fn vodka_continued(tag: &str) -> Option<(&str, Channel)> {
    let numbers = |v: &str| v.split('.').count() == 3 && v.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    Some(match tag.strip_prefix("vodka-continued-") {
        Some(version) if numbers(version) => (version, Channel::Stable),
        Some(version) if version.split_once('-').is_some_and(|(v, pre)| numbers(v) && (pre.starts_with("beta.") || pre.starts_with("rc"))) => (version, Channel::Candidate),
        _ => (tag, Channel::Trial),
    })
}

pub(crate) fn entry(renderer: Renderer) -> &'static Entry {
    RENDERERS.iter().find(|e| e.renderer == renderer).expect("each renderer has its entry")
}

/// The folders that hold the versions of each renderer, and whether that is VIceH's own.
pub(crate) fn version_folders(base: &Path) -> impl Iterator<Item = (PathBuf, bool)> + '_ {
    RENDERERS.iter().map(|e| (e.dir(base).join("versions"), e.ours))
}

impl Entry {
    fn dir(&self, base: &Path) -> PathBuf {
        base.join(FOLDER).join(self.id)
    }

    /// The program of a version that lies on the disk.
    fn program(&self, base: &Path, tag: &str) -> Option<PathBuf> {
        let dir = self.dir(base).join("versions").join(tag);
        self.source.programs.iter().map(|name| dir.join(name)).find(|path| path.is_file())
    }

    /// The versions on the disk, the newest installed first.
    fn installed(&self, base: &Path) -> Vec<String> {
        let mut found: Vec<_> = fs::read_dir(self.dir(base).join("versions")).into_iter().flatten().flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.file_name().into_string().ok()?)))
            .filter(|(_, tag)| safe_tag(tag) && self.program(base, tag).is_some())
            .collect();
        found.sort_by(|a, b| b.cmp(a));
        found.into_iter().map(|(_, tag)| tag).collect()
    }
}

fn safe_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 80 && !tag.starts_with('.') && !tag.ends_with('.')
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    /// Names it here, also its folder.
    pub tag: String,
    #[serde(skip)]
    pub(crate) release: String,
    #[serde(skip)]
    file: String,
    /// As the project writes it. Never compared with another project's.
    pub version: String,
    pub channel: Channel,
    pub published: String,
    pub size: u64,
    pub notes: String,
}

#[cfg(test)]
impl Version {
    pub(crate) fn fixture(version: &str, channel: Channel) -> Self {
        Self { tag: version.into(), release: version.into(), file: String::new(), version: version.into(), channel, published: String::new(), size: 1, notes: String::new() }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    #[serde(default)]
    size: u64,
    browser_download_url: String,
}

/// What can be fetched, the newest first. A release without its archive or its
/// checksums at the expected address is left out.
fn versions(source: &Source, releases: Vec<Release>) -> Vec<Version> {
    let mut found: Vec<_> = releases.iter().filter(|r| !r.draft && safe_tag(&r.tag_name)).flat_map(|r| {
        let has = |name: &str| {
            let address = source.address(&r.tag_name, name);
            let mut of = r.assets.iter().filter(|a| a.name == name);
            of.next().filter(|a| of.next().is_none() && a.browser_download_url == address).map(|a| a.size)
        };
        source.archives.iter().filter_map(move |(name, ending)| {
            let (version, channel) = (source.version)(&r.tag_name)?;
            let file = name(version);
            has(&source.sums_of(&file))?;
            let size = has(&file).filter(|size| (1..=MAX_ARCHIVE).contains(size))?;
            // The project's own mark counts for more than the look of the name.
            let channel = if ending.is_some() { Channel::Trial } else if r.prerelease && channel == Channel::Stable { Channel::Candidate } else { channel };
            let ending = ending.unwrap_or_default();
            Some(Version {
                tag: format!("{}{ending}", r.tag_name), release: r.tag_name.clone(), file, version: format!("{version}{ending}"),
                channel, published: r.published_at.clone(), size, notes: r.body.clone().unwrap_or_default(),
            })
        }).collect::<Vec<_>>()
    }).collect();
    found.sort_by(|a, b| b.published.cmp(&a.published));
    found
}

/// `stable`, `latest` (stable or candidate, whichever is newer), `candidate`, or a tag.
fn choose<'a>(versions: &'a [Version], choice: &str) -> Option<&'a Version> {
    let newest = |wanted: &[Channel]| versions.iter().find(|v| wanted.contains(&v.channel));
    match choice {
        "stable" => newest(&[Channel::Stable]),
        "latest" => newest(&[Channel::Stable, Channel::Candidate]),
        "candidate" => newest(&[Channel::Candidate]),
        tag => versions.iter().find(|v| v.tag == tag),
    }
}

impl Source {
    fn address(&self, tag: &str, file: &str) -> String {
        format!("{}/download/{tag}/{file}", self.page)
    }

    fn sums_of(&self, file: &str) -> String {
        match self.sums {
            Sums::Together(name) => name.to_owned(),
            Sums::Beside => format!("{file}.sha256"),
        }
    }

    /// The version a folder's name stands for.
    fn written(&self, tag: &str) -> String {
        let (release, ending) = tag.strip_suffix(DIAGNOSTIC).map_or((tag, ""), |release| (release, DIAGNOSTIC));
        (self.version)(release).map_or_else(|| tag.to_owned(), |(version, _)| format!("{version}{ending}"))
    }

    /// The forge itself, or the one place it keeps this very file.
    fn may_follow(&self, from: &Url, to: &Url) -> bool {
        let Some((tag, file)) = from.as_str().strip_prefix(self.page).and_then(|rest| rest.strip_prefix("/download/")).and_then(|rest| rest.split_once('/')) else {
            return false;
        };
        to.as_str().strip_prefix(self.files).and_then(|rest| rest.strip_prefix(tag)).and_then(|rest| rest.strip_prefix('/')).and_then(|rest| rest.split_once('/'))
            .is_some_and(|(id, name)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && name == file)
    }

    fn client(&'static self, timeout: Duration) -> Result<Client> {
        Client::builder()
            // The tests bring a forge of their own on this machine.
            .https_only(!cfg!(any(test, feature = "test-forge")))
            .referer(false)
            .redirect(Policy::custom(|attempt| match attempt.previous() {
                [from] if self.may_follow(from, attempt.url()) => attempt.follow(),
                _ => attempt.error("The download was sent on to an unexpected address"),
            }))
            .connect_timeout(Duration::from_secs(15))
            .timeout(timeout)
            .user_agent("VIceH-Launcher")
            .build()
            .context("Preparing the download")
    }

    /// None: there is no such page.
    fn text(&'static self, address: &str, limit: u64) -> Result<Option<String>> {
        let host = Url::parse(address)?.host_str().unwrap_or_default().to_owned();
        let response = self.client(Duration::from_secs(30))?.get(address).send().with_context(|| format!("Could not reach {host}"))?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        ensure!(response.status().is_success(), "{host} answered with HTTP {}", response.status());
        let mut text = String::new();
        response.take(limit + 1).read_to_string(&mut text)?;
        ensure!(text.len() as u64 <= limit, "The answer of {host} is too long");
        Ok(Some(text))
    }

    /// Never empty: without anything to choose from it says so.
    pub(crate) fn list(&'static self) -> Result<Vec<Version>> {
        let releases = serde_json::from_str(&self.text(self.api, 8 * 1024 * 1024)?.context(self.nothing_yet)?).context("Reading the list of versions")?;
        let found = versions(self, releases);
        ensure!(!found.is_empty(), "{}", self.nothing_yet);
        Ok(found)
    }
}

/// Unpacks into an empty folder. Everything in it stays below it, and nothing is run.
pub(crate) fn unpack(archive: File, to: &Path) -> Result<()> {
    let mut archive = ZipArchive::new(archive).context("Opening the archive")?;
    ensure!(archive.len() <= MAX_FILES, "The archive has too many files");
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut member = archive.by_index(i)?;
        let name = member.name().replace('\\', "/");
        let path = Path::new(&name);
        ensure!(
            path.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir)) && !name.contains(':') && !member.is_symlink(),
            "The archive holds an unsafe path: {name}"
        );
        let target = to.join(path);
        if member.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create_new(&target).with_context(|| format!("Writing {}", target.display()))?;
        // By what comes out, not by what the archive says of itself.
        let left = MAX_UNPACKED - total;
        let written = std::io::copy(&mut (&mut member).take(left + 1), &mut file).with_context(|| format!("Unpacking {name}"))?;
        ensure!(written <= left, "The archive unpacks to more than is allowed");
        total += written;
    }
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    stage: &'a str,
    bytes: u64,
    total: u64,
}

/// VIceH puts the archive hash in GTaHub's release description as well as the
/// sidecar attachment. The attachment store alone cannot authorize an archive.
fn release_checksum(source: &Source, version: &Version, attached: &str) -> Result<String> {
    let missing = || format!("There is no checksum for {}", version.file);
    let attached = crate::updater::parse_checksum(attached, &version.file).with_context(missing)?;
    if matches!(source.sums, Sums::Beside) {
        let published = crate::updater::parse_checksum(&version.notes, &version.file).with_context(missing)?;
        ensure!(attached == published, "The download does not match its checksum, so it was thrown away. Try again");
    }
    Ok(attached)
}

/// Fetches the archive of a version into a nameless file and checks it against the project's checksum.
pub(crate) fn fetch(source: &'static Source, version: &Version, room: &Path, report: &dyn Fn(&str, u64, u64)) -> Result<File> {
    report("checking", 0, version.size);
    let missing = || format!("There is no checksum for {}", version.file);
    let sums = source.text(&source.address(&version.release, &source.sums_of(&version.file)), 64 * 1024)?.with_context(missing)?;
    let expected = release_checksum(source, version, &sums)?;
    let mut response = source.client(Duration::from_secs(1800))?.get(source.address(&version.release, &version.file)).send().context("The download did not start")?;
    ensure!(response.status().is_success(), "The download was answered with HTTP {}", response.status());
    let mut file = tempfile::tempfile_in(room).context("Creating the file for the download")?;
    let (mut hash, mut done, mut buffer, mut told) = (Sha256::new(), 0u64, vec![0; 64 * 1024], Instant::now());
    loop {
        let n = response.read(&mut buffer).context("The download broke off. Try again")?;
        if n == 0 { break }
        done += n as u64;
        ensure!(done <= version.size, "The download is longer than announced");
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).context("Writing the download")?;
        if told.elapsed() >= Duration::from_millis(100) {
            report("downloading", done, version.size);
            told = Instant::now();
        }
    }
    ensure!(done == version.size, "The download broke off. Try again");
    ensure!(format!("{:x}", hash.finalize()) == expected, "The download does not match its checksum, so it was thrown away. Try again");
    report("unpacking", done, version.size);
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

/// Lays a version beside those that are there. Until the last step nothing of the old is touched.
fn install(entry: &'static Entry, base: &Path, version: &Version, report: &dyn Fn(&str, u64, u64)) -> Result<()> {
    if entry.program(base, &version.tag).is_some() {
        return Ok(());
    }
    let versions = entry.dir(base).join("versions");
    fs::create_dir_all(&versions).with_context(|| format!("Creating {}", versions.display()))?;
    let archive = fetch(&entry.source, version, &versions, report)?;
    place(entry, base, &version.tag, archive)
}

fn place(entry: &Entry, base: &Path, tag: &str, archive: File) -> Result<()> {
    let versions = entry.dir(base).join("versions");
    let staging = tempfile::Builder::new().prefix(".new-").tempdir_in(&versions)?;
    unpack(archive, staging.path())?;
    // Some archives hold one folder with all in it.
    let mut from = staging.path().to_owned();
    let inside: Vec<_> = fs::read_dir(&from)?.collect::<std::io::Result<_>>()?;
    if let [only] = &inside[..] && only.file_type()?.is_dir() {
        from = only.path();
    }
    ensure!(entry.source.programs.iter().any(|name| from.join(name).is_file()), "The archive holds no program of {}", entry.project);
    let target = versions.join(tag);
    // What lies there has no program, so it is what a broken attempt left.
    if target.exists() {
        fs::remove_dir_all(&target).with_context(|| format!("Clearing {}", target.display()))?;
    }
    fs::rename(&from, &target).with_context(|| format!("Placing {}", target.display()))
}

/// Removes the oldest beyond [`KEPT_VERSIONS`]. Never the one in use, nor the one to go back to.
fn tidy(entry: &Entry, base: &Path, in_use: &str, before: Option<&str>) {
    let keep = [Some(in_use), before.filter(|tag| *tag != in_use && *tag != BUNDLED)];
    let others = KEPT_VERSIONS - keep.iter().flatten().count();
    for tag in entry.installed(base).iter().filter(|tag| !keep.contains(&Some(tag.as_str()))).skip(others) {
        let _ = fs::remove_dir_all(entry.dir(base).join("versions").join(tag));
    }
}

/// The saves of the folder in use, as a copy, for a renderer that has none of its own yet.
fn copy_saves(from: &Path, to: &Path) -> Result<bool> {
    let saves = Path::new(crate::save_import::TITLE).join("saves");
    let (from, target) = (from.join(&saves), to.join(&saves));
    if !from.is_dir() || target.exists() {
        return Ok(false);
    }
    let folder = to.join(crate::save_import::TITLE);
    fs::create_dir_all(&folder)?;
    // Under another name until it is whole.
    let staging = tempfile::Builder::new().prefix(".saves-").tempdir_in(&folder)?;
    let copy = staging.path().join("saves");
    crate::save_import::copy_tree(&from, &copy)?;
    fs::rename(&copy, &target).context("Placing the copy of your saves")?;
    Ok(true)
}

/// Makes `renderer` the one that is played: puts the paths of the one before
/// away and takes out its own.
fn switch(config: &mut Config, base: &Path, renderer: Renderer, tag: Option<&str>) -> Result<()> {
    let before = entry(config.launch.renderer);
    let to = entry(renderer);
    if before.renderer != renderer {
        let own = OwnPaths::of(&config.paths);
        let next = config.renderer_paths.get(to.id).cloned();
        let next = match next {
            Some(next) => next,
            None if to.ours => own.clone(),
            None => {
                let dir = to.dir(base);
                OwnPaths { data_dir: dir.join("data"), cache_dir: dir.join("cache"), ..Default::default() }
            }
        };
        if !to.ours {
            copy_saves(&own.data_dir, &next.data_dir)?;
        }
        config.renderer_paths.insert(before.id.to_owned(), own);
        next.put(&mut config.paths);
        config.launch.renderer = renderer;
    }
    let program = match tag {
        Some(tag) => to.program(base, tag),
        // The version it had, or the last one installed.
        None if config.paths.larp_exe.is_file() || to.ours && to.installed(base).is_empty() => return Ok(()),
        None => to.installed(base).first().and_then(|tag| to.program(base, tag)),
    };
    config.paths.larp_exe = program.with_context(|| format!("{} is not installed yet", to.project))?;
    Ok(())
}

/// The version a program in one of our folders belongs to.
fn version_of(program: &Path, entry: &Entry, base: &Path) -> Option<String> {
    let rest = program.strip_prefix(entry.dir(base).join("versions")).ok()?;
    rest.components().next()?.as_os_str().to_str().map(str::to_owned)
}

/// Whether a program is one of another project's, with version numbers of its own.
pub(crate) fn is_foreign(program: &Path) -> bool {
    in_versions(program, false)
}

/// Whether a program is a version of VIceH this launcher downloaded, chosen on the Play page among the others.
pub(crate) fn is_downloaded(program: &Path) -> bool {
    in_versions(program, true)
}

/// The launcher that asks: the folder it lies in with the build it was packed with, its version and its build ID.
pub(crate) struct Home {
    pub(crate) dir: PathBuf,
    pub(crate) version: &'static str,
    pub(crate) build: &'static str,
}

impl Home {
    pub(crate) fn own() -> Self {
        let exe = std::env::current_exe().ok();
        Self {
            dir: exe.as_deref().and_then(Path::parent).map(Path::to_owned).unwrap_or_default(),
            version: updater::CURRENT_VERSION, build: env!("VODKA_BUILD_ID"),
        }
    }

    fn holds(&self, program: &Path) -> bool {
        let real = |dir: &Path| dir.canonicalize().ok();
        program.parent().and_then(real).is_some_and(|dir| real(&self.dir) == Some(dir))
    }
}

/// What is known of a program.
enum Build {
    /// The version of its release.
    Release(String),
    /// No release says its version. Its build ID does not tell either.
    Stamped(String),
    Unknown,
}

fn build_of(program: &Path, entry: &Entry, base: &Path, home: &Home, updates: &Updates) -> Build {
    if let Some(tag) = version_of(program, entry, base) {
        return Build::Release(entry.source.written(&tag));
    }
    match entry.ours.then(|| crate::pcsetup::pc_build_id(program)).flatten() {
        // Built together with this launcher, so it is of the same release.
        Some(id) if id == home.build => Build::Release(home.version.to_owned()),
        Some(id) => match updates.version_of(&id) {
            // The launcher packed with it wrote its version down before it was replaced.
            Some(known) => Build::Release(known.to_owned()),
            None => Build::Stamped(id),
        },
        None => Build::Unknown,
    }
}

/// The program of VIceH's own renderer, whichever is played now.
fn own_program<'a>(config: &'a Config, ours: &Entry) -> &'a Path {
    if config.launch.renderer == ours.renderer { return &config.paths.larp_exe }
    config.renderer_paths.get(ours.id).map_or(Path::new(""), |own| &own.larp_exe)
}

/// Whether an update takes the played build along: it is of this release or the newest there is. Whoever chose
/// an older one, a test build or another project keeps it.
pub(crate) fn follows(config: &Config, base: &Path, home: &Home) -> bool {
    let ours = entry(Renderer::Pc);
    if config.launch.renderer != ours.renderer { return false }
    let Build::Release(played) = build_of(&config.paths.larp_exe, ours, base, home, &config.updates) else { return false };
    viceh(&played).is_some() && !updater::is_newer(&played, home.version)
        && ours.installed(base).iter().filter_map(|tag| viceh(tag)).all(|(there, _)| !updater::is_newer(&played, there))
}

/// Whether the build of VIceH that is chosen is older than the release `latest`.
pub(crate) fn behind(config: &Config, base: &Path, home: &Home, latest: &str) -> bool {
    let ours = entry(Renderer::Pc);
    let program = own_program(config, ours);
    // `<commit>-<time>`
    let time = |id: &str| id.split_once('-').and_then(|(_, time)| time.parse::<u64>().ok());
    match build_of(program, ours, base, home, &config.updates) {
        Build::Release(played) => viceh(&played).is_some() && updater::is_newer(&played, latest),
        // Lies beside this launcher and was not built with it: its version is not known, but that it is the older one.
        Build::Stamped(id) => home.holds(program) && !updater::is_newer(latest, home.version)
            && time(&id).zip(time(home.build)).is_some_and(|(its, own)| its < own),
        Build::Unknown => false,
    }
}

/// Lays the build of an update beside the others. Nothing is chosen yet, and one that is there stays.
pub(crate) fn place_update(base: &Path, tag: &str, archive: File) -> Result<()> {
    let ours = entry(Renderer::Pc);
    ensure!(safe_tag(tag), "Unsafe version name");
    if ours.program(base, tag).is_some() { return Ok(()) }
    let versions = ours.dir(base).join("versions");
    fs::create_dir_all(&versions).with_context(|| format!("Creating {}", versions.display()))?;
    place(ours, base, tag, archive)
}

fn pending(base: &Path) -> PathBuf {
    entry(Renderer::Pc).dir(base).join(PENDING)
}

/// What the new launcher does when it starts.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct AfterUpdate {
    /// The launcher this is for.
    pub(crate) version: String,
    /// The build to play. None: the launcher was replaced alone.
    pub(crate) play: Option<String>,
    /// The player left the build of this version out, and does not want to be asked again.
    #[serde(default)]
    pub(crate) skip: bool,
    pub(crate) previous: Option<PreviousBuild>,
    /// What the replaced launcher knew of the build beside it. The new one cannot tell its version.
    pub(crate) beside: Option<PreviousBuild>,
}

pub(crate) fn leave_word(base: &Path, word: &AfterUpdate) -> Result<()> {
    let path = pending(base);
    fs::create_dir_all(path.parent().context("No folder for the update")?)?;
    crate::settings::atomic_write(&path, &serde_json::to_vec(word)?)
}

pub(crate) fn forget_word(base: &Path) {
    let _ = fs::remove_file(pending(base));
}

/// The build in use, to go back to.
pub(crate) fn present(config: &Config, base: &Path, home: &Home) -> Option<PreviousBuild> {
    let ours = entry(Renderer::Pc);
    let program = own_program(config, ours);
    let tag = version_of(program, ours, base).or_else(|| (pack::core_in(&home.dir).is_some() && home.holds(program)).then(|| BUNDLED.to_owned()))?;
    let version = match build_of(program, ours, base, home, &config.updates) {
        Build::Release(version) => version,
        _ => String::new(),
    };
    Some(PreviousBuild { tag, version, build: crate::pcsetup::pc_build_id(program).unwrap_or_default() })
}

/// The build beside the launcher with its version, whichever is played.
pub(crate) fn beside(config: &Config, base: &Path, home: &Home) -> Option<PreviousBuild> {
    let program = pack::core_in(&home.dir)?;
    let Build::Release(version) = build_of(&program, entry(Renderer::Pc), base, home, &config.updates) else { return None };
    Some(PreviousBuild { tag: BUNDLED.to_owned(), version, build: crate::pcsetup::pc_build_id(&program)? })
}

/// At the start: does what an update left to do, if this is the launcher it brought.
pub(crate) fn finish_update(base: &Path, version: &str) -> Result<()> {
    let Ok(word) = fs::read(pending(base)) else { return Ok(()) };
    forget_word(base);
    let word: AfterUpdate = serde_json::from_slice(&word)?;
    if word.version != version { return Ok(()) }
    let Some(mut config) = Config::read_saved(base)? else { return Ok(()) };
    if word.beside.is_some() { config.updates.beside = word.beside }
    if word.skip { config.updates.skipped = word.version }
    let ours = entry(Renderer::Pc);
    let mut played = Ok(());
    if let Some(tag) = word.play.filter(|tag| safe_tag(tag) && config.launch.renderer == ours.renderer) {
        played = switch(&mut config, base, ours.renderer, Some(&tag));
        if played.is_ok() {
            tidy(ours, base, &tag, word.previous.as_ref().map(|before| before.tag.as_str()));
            config.updates.previous = word.previous;
        }
    }
    config.save(base)?;
    played
}

fn in_versions(program: &Path, ours: bool) -> bool {
    let names: Vec<_> = program.components().rev().skip(1).take(4).map(Component::as_os_str).collect();
    matches!(&names[..], [_, versions, id, folder] if *versions == "versions" && *folder == FOLDER && RENDERERS.iter().any(|e| e.ours == ours && *id == e.id))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Listed {
    renderer: Renderer,
    project: &'static str,
    ours: bool,
    tracker: &'static str,
    /// Newest installed first, as the project names them.
    installed: Vec<(String, String)>,
    in_use: Option<String>,
    /// The version of the build in use, or its build ID when no release says one.
    played: Option<String>,
    /// The build before the last update, while it is there and another one is in use: its name and its tag.
    previous: Option<(String, String)>,
}

pub(crate) fn list(config: &Config, base: &Path, home: &Home) -> Vec<Listed> {
    RENDERERS.iter().map(|e| {
        let program = if e.renderer == config.launch.renderer { Some(&config.paths.larp_exe) } else { config.renderer_paths.get(e.id).map(|own| &own.larp_exe) };
        let bundled = e.ours.then(|| pack::core_in(&home.dir)).flatten();
        let name = |program: &Path| match build_of(program, e, base, home, &config.updates) {
            Build::Release(name) | Build::Stamped(name) => Some(name),
            Build::Unknown => None,
        };
        let mut installed: Vec<_> = e.installed(base).into_iter().map(|tag| (e.source.written(&tag), tag)).collect();
        installed.extend(bundled.as_deref().and_then(name).map(|name| (name, BUNDLED.to_owned())));
        let in_use = program.and_then(|p| version_of(p, e, base).or_else(|| (bundled.is_some() && home.holds(p)).then(|| BUNDLED.to_owned())));
        let previous = config.updates.previous.as_ref().filter(|before| e.ours && Some(&before.tag) != in_use.as_ref());
        let previous = previous.and_then(|before| installed.iter().find(|(_, tag)| *tag == before.tag)).cloned();
        Listed {
            renderer: e.renderer,
            project: e.project,
            ours: e.ours,
            tracker: e.source.tracker,
            installed,
            in_use,
            played: program.and_then(|p| name(p)),
            previous,
        }
    }).collect()
}

/// The build a click on Play starts, as its project names it.
pub(crate) fn played(config: &Config, base: &Path) -> String {
    let entry = entry(config.launch.renderer);
    let program = &config.paths.larp_exe;
    match build_of(program, entry, base, &Home::own(), &config.updates) {
        Build::Release(version) => format!("{} {version}", entry.project),
        _ => format!("{} (not from a release)", entry.project),
    }
}

pub(crate) fn available(renderer: Renderer) -> Result<Vec<Version>> {
    entry(renderer).source.list()
}

fn choose_bundled(config: &mut Config, base: &Path, renderer: Renderer, home: &Home) -> Result<()> {
    let entry = entry(renderer);
    let core = entry.ours.then(|| pack::core_in(&home.dir)).flatten().with_context(|| format!("{} is not installed yet", entry.project))?;
    switch(config, base, renderer, None)?;
    config.paths.larp_exe = core;
    Ok(())
}

/// Chooses a renderer, fetching `choice` first if there is one. The settings are
/// returned for the caller to save; when anything fails, those before still hold.
pub(crate) fn select(app: &AppHandle, base: &Path, mut config: Config, renderer: Renderer, choice: Option<&str>) -> Result<Config> {
    let entry = entry(renderer);
    if choice == Some(BUNDLED) {
        choose_bundled(&mut config, base, renderer, &Home::own())?;
        config.save(base)?;
        return Ok(config);
    }
    let tag = match choice {
        None => None,
        // One that is there needs no network.
        Some(tag) if entry.program(base, tag).is_some() => Some(tag.to_owned()),
        Some(choice) => {
            let versions = entry.source.list()?;
            let Some(version) = choose(&versions, choice) else { bail!("{} has no such version now. Choose another", entry.project) };
            install(entry, base, version, &|stage, bytes, total| {
                let _ = app.emit("renderer-progress", Progress { stage, bytes, total });
            })?;
            Some(version.tag.clone())
        }
    };
    switch(&mut config, base, renderer, tag.as_deref())?;
    config.save(base)?;
    if let Some(tag) = version_of(&config.paths.larp_exe, entry, base) {
        tidy(entry, base, &tag, config.updates.previous.as_ref().map(|before| before.tag.as_str()));
    }
    Ok(config)
}

#[cfg(test)]
mod tests;
