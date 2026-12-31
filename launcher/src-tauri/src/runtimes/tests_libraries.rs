use super::{found::Place, own::Own, *};
use std::{
    net::TcpListener,
    sync::{Arc, Mutex},
};

/// A page of a maker's. `cut`: the first answers end after so many bytes.
struct Maker {
    url: String,
    /// Of each request: its path and where it wanted to begin.
    asked: Arc<Mutex<Vec<(String, Option<usize>)>>>,
}

impl Maker {
    fn new(files: Vec<(&'static str, Vec<u8>)>, mut cut: Vec<usize>, resumes: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap().to_ascii_lowercase();
                let Some(path) = request.split(' ').nth(1).map(str::to_owned) else { continue };
                let from = request.split("range: bytes=").nth(1).and_then(|rest| rest.split('-').next()?.parse().ok());
                log.lock().unwrap().push((path.clone(), from));
                let Some((_, data)) = files.iter().find(|(name, _)| path == format!("/{name}")) else {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                };
                let start = from.filter(|_| resumes).unwrap_or(0);
                let rest = &data[start.min(data.len())..];
                let head = if start > 0 { "206 Partial Content" } else { "200 OK" };
                let _ = write!(stream, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                let end = if cut.is_empty() { rest.len() } else { cut.remove(0).min(rest.len()) };
                let _ = stream.write_all(&rest[..end]);
            }
        });
        Self { url, asked }
    }

    fn asked(&self) -> Vec<(String, Option<usize>)> {
        self.asked.lock().unwrap().clone()
    }
}

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn sum(data: &[u8]) -> &'static str {
    leak(format!("{:x}", Sha256::digest(data)))
}

fn member(name: &'static str, data: &[u8]) -> Member {
    Member::new(name, "", sum(data)).of(data.len() as u64)
}

fn package(url: &str, members: Vec<Member>) -> &'static Package {
    leak(Package {
        id: "fixture",
        title: "Fixture",
        detail: "",
        folder: "lib",
        about: About::default(),
        source: Source::Files { base: leak(url.to_owned()) },
        members: leak(members),
    })
}

fn quiet(_: &Package, _: &str, _: u64, _: Option<u64>) {}

fn client() -> Client {
    Client::builder().no_proxy().build().unwrap()
}

fn now(root: &Path, package: &Package) -> Status {
    look(root, package, &mut Notes::of(root), &Own::default(), false)
}

fn fetch(root: &Path, package: &Package, places: &[Place], automatic: bool) -> Result<()> {
    patient(|| install_one(&quiet, &client(), root, package, &now(root, package), places, &InstallBatch::new(automatic)))
}

/// Only one change of the libraries runs at a time in the whole program, and the tests run side by side.
fn patient<T>(mut change: impl FnMut() -> Result<T>) -> Result<T> {
    loop {
        match change() {
            Err(error) if error.to_string().contains("Another update is in progress") => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

fn put(path: PathBuf, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// What lies in the folder besides the notes.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn a_broken_download_goes_on_where_it_stopped() {
    let data: Vec<u8> = (0..200_000u32).flat_map(u32::to_le_bytes).collect();
    for resumes in [true, false] {
        let maker = Maker::new(vec![("a.dll", data.clone())], vec![300_000, 100_000], resumes);
        let temp = tempfile::tempdir().unwrap();
        fetch(temp.path(), package(&maker.url, vec![member("a.dll", &data)]), &[], true).unwrap();
        assert!(fs::read(temp.path().join("lib/a.dll")).unwrap() == data);
        assert_eq!(names(&temp.path().join("lib")), ["a.dll"]);
        let asked = maker.asked();
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[0].1, None);
        assert!(asked[1].1.is_some_and(|from| from > 0));
    }
}

#[test]
fn what_came_before_the_connection_was_lost_for_good_is_used_by_the_next_try() {
    let data = vec![7u8; 500_000];
    let maker = Maker::new(vec![("a.dll", data.clone())], vec![100_000, 1, 1, 1], true);
    let temp = tempfile::tempdir().unwrap();
    let package = package(&maker.url, vec![member("a.dll", &data)]);
    let error = fetch(temp.path(), package, &[], false).unwrap_err().to_string();
    assert!(error.starts_with("Could not download Fixture. "), "{error}");
    assert!(names(&temp.path().join("lib")).iter().all(|name| name.ends_with(".part")));
    assert!(now(temp.path(), package).status == State::Missing);
    let before = maker.asked().len();
    fetch(temp.path(), package, &[], false).unwrap();
    assert!(maker.asked()[before].1.is_some_and(|from| from >= 100_000));
    assert_eq!(names(&temp.path().join("lib")), ["a.dll"]);
}

#[test]
fn a_file_with_another_content_is_refused_and_nothing_of_it_stays() {
    let maker = Maker::new(vec![("a.dll", b"changed!".to_vec())], vec![], true);
    let temp = tempfile::tempdir().unwrap();
    let error = fetch(temp.path(), package(&maker.url, vec![member("a.dll", b"original")]), &[], false).unwrap_err();
    assert!(error.to_string().contains("SHA-256 mismatch"));
    assert!(names(&temp.path().join("lib")).is_empty());
    let missing = package(&maker.url, vec![member("b.dll", b"b")]);
    assert!(fetch(temp.path(), missing, &[], false).unwrap_err().to_string().contains("HTTP error 404"));
    assert_eq!(maker.asked().len(), 2, "what the maker does not have is not asked for again");
}

#[test]
fn a_copy_on_this_computer_is_used_only_with_the_same_content_and_the_original_stays() {
    let maker = Maker::new(vec![("a.dll", b"AAAA".to_vec()), ("b.dll", b"BBBB".to_vec())], vec![], true);
    let members = || vec![member("a.dll", b"AAAA"), member("b.dll", b"BBBB"), member("LICENSE.txt", b"text")];
    let other = tempfile::tempdir().unwrap();
    let places = [Place { dir: other.path().into(), own: false }];
    put(other.path().join("bin/lib/a.dll"), b"AAAA");
    put(other.path().join("lib/b.dll"), b"BBBx");
    let package = package(&maker.url, members());
    // One of the two is another version: both come from the maker. (Which has no licence text here.)
    let temp = tempfile::tempdir().unwrap();
    assert!(fetch(temp.path(), package, &places, true).is_err());
    assert!(!maker.asked().is_empty());
    let asked = maker.asked().len();
    put(other.path().join("lib/b.dll"), b"BBBB");
    fetch(temp.path(), package, &places, true).unwrap();
    assert_eq!(maker.asked().len(), asked, "nothing is fetched");
    let status = now(temp.path(), package);
    assert!(status.status == State::Verified);
    assert_eq!((status.from.as_deref(), &status.missing[..]), (Some("computer"), &["LICENSE.txt"][..]));
    // It is a copy: what the other one does with its files changes nothing here.
    fs::write(other.path().join("lib/b.dll"), b"gone").unwrap();
    fs::remove_file(other.path().join("bin/lib/a.dll")).unwrap();
    assert!(status_of(temp.path(), package) == State::Verified);
}

fn status_of(root: &Path, package: &Package) -> State {
    status(root, package).status
}

#[test]
fn a_file_is_read_again_only_when_its_size_or_date_changed() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("lib/a.dll");
    put(file.clone(), b"AAAA");
    let package = package("", vec![member("a.dll", b"AAAA")]);
    let mut notes = Notes::of(temp.path());
    assert!(look(temp.path(), package, &mut notes, &Own::default(), false).status == State::Verified);
    notes.save();
    // Another content under the same size and date is seen only by the full check.
    let date = file.metadata().unwrap().modified().unwrap();
    fs::write(&file, b"BBBB").unwrap();
    File::options().write(true).open(&file).unwrap().set_modified(date).unwrap();
    assert!(now(temp.path(), package).status == State::Verified);
    assert!(status_of(temp.path(), package) == State::Installed);
    fs::write(&file, b"CCCCC").unwrap();
    assert!(now(temp.path(), package).status == State::Installed);
    // Notes nobody can read are none.
    fs::write(temp.path().join(".libraries.json"), "{").unwrap();
    assert!(now(temp.path(), package).status == State::Installed);
}

#[test]
fn an_update_takes_what_viceh_put_there_and_never_a_file_of_the_players() {
    let maker = Maker::new(vec![("a.dll", b"new".to_vec())], vec![], true);
    let old = package(&maker.url, vec![member("a.dll", b"old")]);
    let new = package(&maker.url, vec![member("a.dll", b"new")]);
    for players in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let hand = tempfile::tempdir().unwrap();
        put(hand.path().join("a.dll"), b"old");
        fetch(temp.path(), old, &[Place { dir: hand.path().into(), own: true }], false).unwrap();
        if players {
            fs::write(temp.path().join("lib/a.dll"), b"mine").unwrap();
        }
        let status = now(temp.path(), new);
        assert!(status.status == State::Installed);
        assert_eq!(status.outdated, !players);
        assert_eq!(status.files[0].actual.as_deref(), Some(sum(if players { b"mine" } else { b"old" })));
        let _ = fetch(temp.path(), new, &[], true);
        assert_eq!(fs::read(temp.path().join("lib/a.dll")).unwrap(), if players { b"mine".to_vec() } else { b"new".to_vec() });
    }
}

#[test]
fn a_folder_the_player_filled_gives_what_fits() {
    let (root, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let take = || import_folder(root.path(), folder.path(), |_| {});
    assert!(take().unwrap_err().to_string().contains("none of the missing libraries"));
    put(folder.path().join("fsr/amd_fidelityfx_loader_dx12.dll"), &vec![0; 39_184]);
    assert!(take().is_err());
    assert!(import_folder(root.path(), &folder.path().join("nowhere"), |_| {}).is_err());
    assert!(names(root.path()).is_empty(), "no empty folders stay behind");
    // What was there before stays, also when it is empty.
    fs::create_dir(root.path().join("dlss")).unwrap();
    assert!(take().is_err());
    assert_eq!(names(root.path()), ["dlss"]);
}

/// The smallest file that says it is a 64-bit library.
fn library(more: &[u8]) -> Vec<u8> {
    let mut data = vec![0u8; 0x48];
    data[..2].copy_from_slice(b"MZ");
    data[0x3C] = 0x40;
    data[0x40..0x46].copy_from_slice(b"PE\0\0\x64\x86");
    data.extend(more);
    data
}

#[test]
fn a_library_of_the_players_is_kept_named_and_taken_away_with_one_step() {
    let (base, root, next) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (name, id) = ("libxess.dll", "xess");
    let file = base.path().join("downloads/any name.dll");
    let choose = |file: &Path| own::choose(base.path(), root.path(), id, name, file);
    put(file.clone(), b"no library");
    assert!(choose(&file).unwrap_err().to_string().contains("not a 64-bit Windows library"));
    assert!(own::choose(base.path(), root.path(), id, "../other.dll", &file).is_err());
    let mine = library(b"mine");
    fs::write(&file, &mine).unwrap();
    choose(&file).unwrap();
    // The player may delete the file it came from.
    fs::remove_file(&file).unwrap();
    let state = |root: &Path| look(root, lookup(id).unwrap(), &mut Notes::of(root), &Own::of(base.path()), false);
    let status = state(root.path());
    let shown = status.files.iter().find(|file| file.name == name).unwrap();
    assert!(shown.own && shown.actual.as_deref() == Some(sum(&mine)));
    assert!(status.mismatched.is_empty() && !status.outdated);
    let said = status.verification();
    assert!(said.contains(&format!("own file: libxess.dll, SHA-256 {}", sum(&mine))) && !said.contains("downloads"), "{said}");
    // The next version of VIceH, in a folder of its own.
    own::bring(base.path(), next.path()).unwrap();
    assert_eq!(fs::read(next.path().join("xess/libxess.dll")).unwrap(), mine);
    assert!(state(next.path()).files.iter().any(|file| file.own));
    // It is none of the maker's, so it is no copy to be found either.
    assert!(!found::list(next.path(), &[Place { dir: root.path().into(), own: true }]).iter().any(|found| found.id == id));
    own::forget(base.path(), next.path(), id).unwrap();
    assert!(!next.path().join("xess/libxess.dll").exists() && !base.path().join("own-libraries/xess/libxess.dll").exists());
    assert!(!state(root.path()).files.iter().any(|file| file.own), "without the player's word it is a file nobody knows");
}

#[test]
fn the_script_and_the_launcher_name_the_same_files_and_the_program_gets_all_it_loads() {
    let script = include_str!("../../../../scripts/get-runtimes.ps1").to_ascii_lowercase();
    for package in PACKAGES.iter().filter(|package| !package.is_nr()) {
        let (Source::Archive { url: address, .. } | Source::Files { base: address }) = package.source;
        let shared = address.trim_end_matches("/lib/Windows_x86_64/rel");
        assert!(script.contains(&shared.to_ascii_lowercase()), "{}: {address}", package.id);
        if let Source::Archive { pin, .. } = package.source {
            assert!(script.contains(pin.unwrap()), "{}", package.id);
        }
        for member in package.members {
            assert!(script.contains(&member.sha256.to_ascii_lowercase()), "{}/{}", package.id, member.name);
        }
        let about = package.about;
        assert!([about.page, about.license].iter().all(|page| page.starts_with("https://")) && !about.maker.is_empty() && about.download > 0);
        assert!(package.title.ends_with(about.version), "{}", package.title);
    }
    let list = include_str!("../../../../apps/game/runtime-files.txt");
    let keys: Vec<_> = PACKAGES.iter().flat_map(|package| package.members.iter().map(move |member| notes::key(package, member))).collect();
    for line in list.lines().filter(|line| !line.starts_with('#') && line.contains('/')) {
        let path = line.split_once(' ').unwrap().1;
        assert!(keys.iter().any(|key| key == path), "{path}");
    }
    for id in ["fsr", "xess"] {
        assert!(lookup(id).unwrap().members.iter().all(|member| member.size > 0));
    }
}

#[test]
fn each_library_has_its_makers_page() {
    let loader = "amd_fidelityfx_loader_dx12.dll";
    assert!(page("fsr", Some(loader), false).unwrap().ends_with(&format!("/signedbin/{loader}")));
    assert_eq!(page("xess", Some("libxess.dll"), false).unwrap(), "https://github.com/intel/xess/releases/tag/v3.0.2");
    assert!(page("xess", None, true).unwrap().ends_with("LICENSE.txt"));
    assert!(page("other", None, false).is_err());
}

#[test]
#[ignore = "downloads about 200 MB from the pages of the makers"]
fn the_makers_still_serve_the_recorded_files() {
    let root = tempfile::tempdir().unwrap();
    for id in ["agility", "fsr", "xess"] {
        let package = lookup(id).unwrap();
        fetch(root.path(), package, &[], false).unwrap();
        assert!(matches!(status_of(root.path(), package), State::Verified), "{id}");
    }
}
