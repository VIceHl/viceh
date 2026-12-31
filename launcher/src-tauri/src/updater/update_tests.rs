//! An update from the list of releases to the start of the new launcher, with a forge of our own on this machine.
use std::{
    collections::HashMap,
    io::{Cursor, Write},
    net::TcpListener,
    sync::Arc,
};

use sha2::{Digest, Sha256};

use super::*;
use crate::config::PreviousBuild;

const OLD: &str = "0.9.2-vh.1-rc1";
const NEW: &str = "0.9.2-vh.1-rc2";
const OLD_ID: &str = "aaaaaaaaaaaa-20261229000000";
const NEW_ID: &str = "bbbbbbbbbbbb-20261230000000";

fn stamped(id: &str, rest: &str) -> Vec<u8> {
    format!("MZ {rest} VODKA-BUILD-ID:{id};").into_bytes()
}

fn archive() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("hustler.exe", stamped(NEW_ID, "")), ("hustler_game.dll", stamped(NEW_ID, "")),
        ("viceh-launcher.exe", stamped(NEW_ID, "launcher-config.json")),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[derive(Clone, Copy, PartialEq)]
enum Fault { None, Sum, Cut }

/// A list of releases and their files, answered on this machine only.
fn forge(tags: &[&str], fault: Fault) -> &'static Source {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let data = archive();
    let hash = if fault == Fault::Sum { "0".repeat(64) } else { format!("{:x}", Sha256::digest(&data)) };
    let mut pages = HashMap::new();
    let mut list = Vec::new();
    for tag in tags {
        let file = format!("viceh-{tag}-windows-x64.zip");
        let sum = format!("{hash}  {file}\n");
        let asset = |name: &str, size| serde_json::json!({ "name": name, "size": size, "browser_download_url": format!("{root}/releases/download/{tag}/{name}") });
        list.push(serde_json::json!({
            "tag_name": tag, "prerelease": tag.contains("-rc"), "published_at": tag, "body": format!("Shorter waits.\n\n{sum}"),
            "assets": [asset(&file, data.len()), asset(&format!("{file}.sha256"), sum.len())],
        }));
        pages.insert(format!("/releases/download/{tag}/{file}.sha256"), sum.into_bytes());
        pages.insert(format!("/releases/download/{tag}/{file}"), data.clone());
    }
    pages.insert("/api".to_owned(), serde_json::to_vec(&list).unwrap());
    let pages = Arc::new(pages);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, pages) = (stream.unwrap(), pages.clone());
            std::thread::spawn(move || {
                let mut asked = Vec::new();
                let mut byte = [0];
                while !asked.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) { asked.push(byte[0]) }
                let asked = String::from_utf8_lossy(&asked).into_owned();
                let path = asked.split(' ').nth(1).unwrap_or_default();
                let Some(body) = pages.get(path) else {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let end = if fault == Fault::Cut && path.ends_with(".zip") { body.len() / 2 } else { body.len() };
                let _ = stream.write_all(&body[..end]);
            });
        }
    });
    source(&root)
}

fn source(root: &str) -> &'static Source {
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    Box::leak(Box::new(Source {
        api: leak(format!("{root}/api")), page: leak(format!("{root}/releases")), files: leak(format!("{root}/files/")), tracker: "",
        archives: SOURCE.archives, sums: Sums::Beside, programs: SOURCE.programs, version: SOURCE.version, nothing_yet: project::NOTHING_YET,
    }))
}

/// A player's folder with the launcher and the build it came with, and the launcher's data beside it.
struct Player {
    dir: tempfile::TempDir,
    config: Config,
}

impl Player {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("hustler.exe"), stamped(OLD_ID, "")).unwrap();
        fs::write(app.join("hustler_game.dll"), stamped(OLD_ID, "")).unwrap();
        fs::write(app.join("viceh-launcher.exe"), stamped(OLD_ID, "launcher-config.json")).unwrap();
        let mut config = Config::default();
        config.paths.larp_exe = app.join("hustler.exe");
        config.paths.data_dir = dir.path().join("data");
        let player = Self { dir, config };
        fs::create_dir_all(player.base()).unwrap();
        let saves = player.config.paths.data_dir.join(crate::save_import::TITLE).join("saves/SARC1");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("0"), "mine").unwrap();
        player.config.save(&player.base()).unwrap();
        player
    }

    fn base(&self) -> PathBuf { self.dir.path().join("base") }
    fn launcher(&self) -> PathBuf { self.dir.path().join("app/viceh-launcher.exe") }

    fn home(&self, version: &'static str) -> Home {
        Home { dir: self.dir.path().join("app"), version, build: if version == OLD { OLD_ID } else { NEW_ID } }
    }

    fn look(&self, source: &'static Source, version: &'static str) -> Result<UpdateInfo> {
        look(source, &self.config, &self.base(), &self.home(version))
    }

    fn update(&self, source: &'static Source, build: bool, restart: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let versions = source.list()?;
        let chosen = versions.iter().find(|v| v.version == NEW).unwrap();
        let after = AfterUpdate {
            version: chosen.version.clone(), play: build.then(|| chosen.tag.clone()), skip: !build,
            previous: renderers::present(&self.config, &self.base(), &self.home(OLD)),
            beside: renderers::beside(&self.config, &self.base(), &self.home(OLD)),
        };
        Update { source, base: &self.base(), current: &self.launcher(), chosen, after }.install(&|_, _, _, _| {}, || Ok(()), restart)
    }

    /// The launcher `version` starts.
    fn start(&mut self, version: &'static str) {
        renderers::finish_update(&self.base(), version).unwrap();
        self.config = Config::read_saved(&self.base()).unwrap().unwrap();
    }

    fn listed(&self, version: &'static str) -> serde_json::Value {
        serde_json::to_value(&renderers::list(&self.config, &self.base(), &self.home(version))[0]).unwrap()
    }

    /// Nothing changed: the old launcher, its build, and no word for another one.
    fn untouched(&mut self) {
        assert_eq!(installed_build_id(&self.launcher()).as_deref(), Some(OLD_ID));
        let before = self.config.clone();
        self.start(OLD);
        assert_eq!(self.config, before);
        assert_eq!(self.listed(OLD)["played"], OLD);
    }
}

#[test]
fn one_update_brings_the_launcher_and_the_build_and_the_old_one_stays() {
    let mut player = Player::new();
    let forge = forge(&[OLD, NEW], Fault::None);
    let info = player.look(forge, OLD).unwrap();
    assert_eq!((info.latest_version.as_str(), info.update_available, info.takes_build, info.build_available), (NEW, true, true, false));
    assert_eq!(player.listed(OLD)["played"], OLD);

    player.update(forge, true, |exe| { assert_eq!(installed_build_id(exe).as_deref(), Some(NEW_ID)); Ok(()) }).unwrap();
    player.start(NEW);
    let listed = player.listed(NEW);
    assert_eq!((&listed["played"], &listed["inUse"]), (&NEW.into(), &NEW.into()));
    assert_eq!(listed["previous"], serde_json::json!([OLD, "bundled"]), "its version is still known");
    assert_eq!(player.config.paths.data_dir, player.dir.path().join("data"));
    let title = player.config.paths.data_dir.join(crate::save_import::TITLE);
    assert_eq!(fs::read_to_string(title.join("saves/SARC1/0")).unwrap(), "mine");
    assert!(fs::read_dir(&title).unwrap().count() > 1, "a backup before the update");
    let info = player.look(forge, NEW).unwrap();
    assert!(!info.update_available && !info.build_available);

    // Back to the build before: nothing to fetch, and its own number.
    player.config.paths.larp_exe = player.dir.path().join("app/hustler.exe");
    let listed = player.listed(NEW);
    assert_eq!((&listed["played"], &listed["inUse"], &listed["previous"]), (&OLD.into(), &"bundled".into(), &serde_json::Value::Null));
    let info = player.look(forge, NEW).unwrap();
    assert!(!info.update_available && info.build_available, "a newer build is there");
    // The word was for one start.
    player.config.save(&player.base()).unwrap();
    player.start(NEW);
    assert_eq!(player.listed(NEW)["inUse"], "bundled");
}

#[test]
fn the_launcher_alone_leaves_the_build_and_asks_no_more() {
    let mut player = Player::new();
    let forge = forge(&[NEW], Fault::None);
    player.update(forge, false, |_| Ok(())).unwrap();
    assert_eq!(installed_build_id(&player.launcher()).as_deref(), Some(NEW_ID));
    player.start(NEW);
    assert_eq!(player.config.updates.skipped, NEW);
    assert!(player.config.paths.larp_exe.ends_with("app/hustler.exe"));
    let listed = player.listed(NEW);
    assert_eq!((&listed["installed"], &listed["played"]), (&serde_json::json!([[OLD, "bundled"]]), &OLD.into()));
    let info = player.look(forge, NEW).unwrap();
    assert!(info.build_available && !info.takes_build, "a check by hand still names it");

    // The build that came with the first launcher keeps its version when the next update takes the build along.
    let known = player.config.updates.beside.clone();
    assert_eq!(renderers::beside(&player.config, &player.base(), &player.home(NEW)), known);
    let word = AfterUpdate {
        version: NEW.into(), play: None, skip: false, beside: known,
        previous: renderers::present(&player.config, &player.base(), &player.home(NEW)),
    };
    assert_eq!(word.previous.as_ref().map(|before| before.version.as_str()), Some(OLD));

    // One nobody wrote down stays without a version.
    player.config.updates = Default::default();
    assert_eq!(player.listed(NEW)["installed"], serde_json::json!([[OLD_ID, "bundled"]]), "no version is made up");
    assert_eq!(renderers::beside(&player.config, &player.base(), &player.home(NEW)), None);
}

#[test]
fn a_launcher_replaced_beside_another_project_keeps_the_version_too() {
    let mut player = Player::new();
    let bundled = player.dir.path().join("app/hustler.exe");
    player.config.launch.renderer = Renderer::Classic;
    player.config.paths.larp_exe = player.base().join("renderers/vodka-continued/versions/x/larp.exe");
    let own: crate::config::OwnPaths = serde_json::from_value(serde_json::json!({ "larpExe": bundled })).unwrap();
    player.config.renderer_paths.insert("viceh".into(), own);
    player.config.save(&player.base()).unwrap();
    let word = AfterUpdate {
        version: NEW.into(), play: None, skip: false, previous: None,
        beside: renderers::beside(&player.config, &player.base(), &player.home(OLD)),
    };
    renderers::leave_word(&player.base(), &word).unwrap();
    player.start(NEW);
    assert_eq!((player.listed(NEW)["installed"].clone(), player.config.updates.skipped.as_str()), (serde_json::json!([[OLD, "bundled"]]), ""));
}

#[test]
fn a_bad_or_broken_download_changes_nothing() {
    for (fault, said) in [(Fault::Sum, "does not match its checksum"), (Fault::Cut, "broke off")] {
        let mut player = Player::new();
        let error = player.update(forge(&[NEW], fault), true, |_| panic!("restarted")).unwrap_err();
        assert!(format!("{error:#}").contains(said), "{error:#}");
        player.untouched();
        assert!(!player.base().join("renderers/viceh/versions").exists());
        assert_eq!(fs::read_dir(player.dir.path().join("app")).unwrap().count(), 3, "nothing is left over");
    }
}

#[test]
fn a_build_that_cannot_be_placed_leaves_the_launcher() {
    let mut player = Player::new();
    // As a full drive does: the folder of the builds cannot be written.
    fs::create_dir_all(player.base().join("renderers/viceh")).unwrap();
    fs::write(player.base().join("renderers/viceh/versions"), "in the way").unwrap();
    assert!(player.update(forge(&[NEW], Fault::None), true, |_| panic!("restarted")).is_err());
    player.untouched();

    let full = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::StorageFull)).context("Unpacking hustler.exe");
    assert!(crate::save_import::full_drive(full, &player.base()).to_string().ends_with("is full. Free up space there and try the update again."));
}

#[test]
fn an_update_that_ends_between_the_build_and_the_launcher_can_be_made_again() {
    let mut player = Player::new();
    let forge = forge(&[NEW], Fault::None);
    // The new launcher does not start: the old one is back and plays what it played.
    assert!(player.update(forge, true, |_| bail!("no start")).is_err());
    player.untouched();
    // Switched off after the build was laid down and the word left, before the launcher was replaced.
    renderers::leave_word(&player.base(), &AfterUpdate { version: NEW.into(), play: Some(NEW.into()), skip: false, previous: None, beside: None }).unwrap();
    player.untouched();
    let info = player.look(forge, OLD).unwrap();
    assert!(info.update_available);
    player.update(forge, true, |_| Ok(())).unwrap();
    player.start(NEW);
    assert_eq!(player.listed(NEW)["inUse"], NEW);
}

#[test]
fn a_chosen_build_or_another_project_is_not_taken_along() {
    let mut player = Player::new();
    let forge = forge(&[NEW], Fault::None);
    let put = |tag: &str| {
        let folder = player.base().join("renderers/viceh/versions").join(tag);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("hustler.exe"), "MZ").unwrap();
        folder.join("hustler.exe")
    };
    let (older, test) = (put("0.9.1-vh.4"), put("0.9.2-vh.1-rc1-diag"));
    for (program, name, behind) in [(older, "0.9.1-vh.4", true), (test, "0.9.2-vh.1-rc1-diag", false)] {
        player.config.paths.larp_exe = program;
        assert_eq!(player.listed(OLD)["played"], name);
        let info = player.look(forge, OLD).unwrap();
        assert!(info.update_available && !info.takes_build, "{name}");
        assert_eq!(player.look(forge, NEW).unwrap().build_available, behind, "{name}");
    }
    let bundled = player.dir.path().join("app/hustler.exe");
    player.config.launch.renderer = Renderer::Classic;
    player.config.paths.larp_exe = player.base().join("renderers/vodka-continued/versions/x/larp.exe");
    let own: crate::config::OwnPaths = serde_json::from_value(serde_json::json!({ "larpExe": bundled })).unwrap();
    player.config.renderer_paths.insert("viceh".into(), own);
    assert!(!player.look(forge, OLD).unwrap().takes_build);
    assert!(player.look(forge, NEW).unwrap().build_available, "the build beside the launcher is older than the launcher");
    // A word that is left does not take the other project away.
    player.config.save(&player.base()).unwrap();
    renderers::leave_word(&player.base(), &AfterUpdate { version: NEW.into(), play: Some(NEW.into()), skip: false, previous: None, beside: None }).unwrap();
    player.start(NEW);
    assert_eq!(player.config.launch.renderer, Renderer::Classic);
}

#[test]
fn a_program_without_a_release_shows_its_build_id() {
    let mut player = Player::new();
    let own = player.dir.path().join("mine");
    fs::create_dir_all(&own).unwrap();
    for name in ["hustler.exe", "hustler_game.dll"] { fs::write(own.join(name), stamped("cccccccccccc-20261229120000", "")).unwrap() }
    player.config.paths.larp_exe = own.join("hustler.exe");
    let listed = player.listed(OLD);
    assert_eq!((&listed["played"], &listed["inUse"]), (&"cccccccccccc-20261229120000".into(), &serde_json::Value::Null));
    let forge = forge(&[NEW], Fault::None);
    assert!(!player.look(forge, OLD).unwrap().takes_build && !player.look(forge, NEW).unwrap().build_available);
    fs::write(own.join("hustler.exe"), "MZ").unwrap();
    assert_eq!(player.listed(OLD)["played"], serde_json::Value::Null);
}

#[test]
fn the_settings_say_which_versions_are_told() {
    let mut player = Player::new();
    let forge = forge(&["0.9.2-vh.1", "0.9.2-vh.2-rc1"], Fault::None);
    let mut told = |tell, version| { player.config.updates.tell = tell; player.look(forge, version).unwrap().latest_version };
    assert_eq!(told(None, OLD), "0.9.2-vh.2-rc1", "a candidate hears of all");
    assert_eq!(told(None, "0.9.2-vh.1"), "0.9.2-vh.1");
    assert_eq!(told(Some(Tell::Finished), OLD), "0.9.2-vh.1");
    assert_eq!(told(Some(Tell::All), "0.9.2-vh.1"), "0.9.2-vh.2-rc1");
    assert_eq!(told(Some(Tell::Never), OLD), "0.9.2-vh.2-rc1", "a check by hand works");
}

#[test]
fn offline_is_said_and_changes_nothing() {
    let mut player = Player::new();
    // A port that was free a moment ago.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let nobody = source(&format!("http://127.0.0.1:{port}"));
    assert_eq!(player.look(nobody, OLD).unwrap_err().to_string(), "Could not reach 127.0.0.1");
    assert!(player.update(nobody, true, |_| panic!("restarted")).is_err());
    player.untouched();
}

#[test]
fn what_the_player_wants_to_hear_survives_a_change_of_the_profile() {
    let mut config = Config::default();
    config.updates.tell = Some(Tell::Never);
    config.updates.skipped = NEW.into();
    config.updates.previous = Some(PreviousBuild { tag: "bundled".into(), version: OLD.into(), build: OLD_ID.into() });
    config.active_profile = "Another".into();
    config.launch = Default::default();
    let text = serde_json::to_string(&config).unwrap();
    assert!(!serde_json::to_string(&config.profiles).unwrap().contains(NEW));
    assert_eq!(serde_json::from_str::<Config>(&text).unwrap().updates, config.updates);
    // One saved before there was such a thing.
    let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
    old.as_object_mut().unwrap().remove("updates");
    assert_eq!(serde_json::from_value::<Config>(old).unwrap().updates, Default::default());
}
