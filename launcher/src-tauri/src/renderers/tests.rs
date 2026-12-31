use super::*;
use std::io::Cursor;

const ARCHIVE: &str = "vodka-continued-win64.zip";

fn classic() -> &'static Entry {
    entry(Renderer::Classic)
}

fn release(tag: &str, published: &str, prerelease: bool) -> Release {
    let source = &classic().source;
    let asset = |name: &str, size| Asset { name: name.into(), size, browser_download_url: source.address(tag, name) };
    Release {
        tag_name: tag.into(), draft: false, prerelease, published_at: published.into(), body: None,
        assets: vec![asset("SHA256SUMS.txt", 196), asset(ARCHIVE, 34_000_000)],
    }
}

fn archive(files: &[(&str, &str)]) -> File {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&zip.finish().unwrap().into_inner()).unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    file
}

fn put(base: &Path, tag: &str, files: &[(&str, &str)]) -> Result<()> {
    fs::create_dir_all(classic().dir(base).join("versions")).unwrap();
    place(classic(), base, tag, archive(files))
}

#[test]
fn versions_stand_as_their_project_writes_them() {
    for (tag, expected) in [
        ("vodka-continued-1.1.3", ("1.1.3", Channel::Stable)),
        ("vodka-continued-1.1.4-beta.2", ("1.1.4-beta.2", Channel::Candidate)),
        ("vodka-continued-1.1.4-rc1", ("1.1.4-rc1", Channel::Candidate)),
        ("vodka-continued-1.1.4-debug", ("vodka-continued-1.1.4-debug", Channel::Trial)),
        ("native-renderer-test-3", ("native-renderer-test-3", Channel::Trial)),
    ] {
        assert_eq!(vodka_continued(tag), Some(expected));
    }
}

#[test]
fn a_choice_takes_the_newest_of_its_kind() {
    let source = &classic().source;
    let mut other = release("vodka-continued-9.0.0", "2026-12-30", false);
    other.assets[1].browser_download_url = "https://example.org/vodka-continued-win64.zip".into();
    let mut bare = release("vodka-continued-8.0.0", "2026-12-29", false);
    bare.assets.remove(0);
    let found = versions(source, vec![
        release("vodka-continued-1.1.3", "2026-12-20", false),
        release("native-renderer-test-3", "2026-12-28", true),
        release("vodka-continued-1.1.4-beta.2", "2026-12-26", true),
        release("vodka-continued-1.1.2", "2026-12-10", false),
        // The name looks finished, the project says it is not.
        release("vodka-continued-1.1.5", "2026-12-27", true),
        other, bare,
    ]);
    let tag = |choice| choose(&found, choice).map(|v| v.tag.as_str());
    assert_eq!(tag("stable"), Some("vodka-continued-1.1.3"));
    assert_eq!(tag("latest"), Some("vodka-continued-1.1.5"));
    assert_eq!(tag("candidate"), Some("vodka-continued-1.1.5"));
    assert_eq!(tag("vodka-continued-1.1.2"), Some("vodka-continued-1.1.2"));
    assert_eq!(tag("vodka-continued-9.0.0"), None, "a file from elsewhere");
    assert_eq!(tag("vodka-continued-8.0.0"), None, "no checksum");
}

#[test]
fn only_the_very_file_may_be_sent_on() {
    let source = &classic().source;
    let from = Url::parse(&source.address("vodka-continued-1.1.3", ARCHIVE)).unwrap();
    let to = |rest: &str| source.may_follow(&from, &Url::parse(&format!("https://lucia.st/{rest}")).unwrap());
    assert!(to("git/ClemEsBot1/vodka-continued/vodka-continued-1.1.3/42/vodka-continued-win64.zip"));
    for wrong in [
        "git/ClemEsBot1/vodka-continued/vodka-continued-1.1.2/42/vodka-continued-win64.zip",
        "git/ClemEsBot1/vodka-continued/vodka-continued-1.1.3/42/other.zip",
        "git/ClemEsBot1/vodka-continued/vodka-continued-1.1.3/x/vodka-continued-win64.zip",
        "git/someone/else/vodka-continued-1.1.3/42/vodka-continued-win64.zip",
    ] {
        assert!(!to(wrong), "{wrong}");
    }
    assert!(!source.may_follow(&from, &Url::parse("http://lucia.st/git/ClemEsBot1/vodka-continued/vodka-continued-1.1.3/42/vodka-continued-win64.zip").unwrap()));
}

#[test]
fn viceh_release_follows_only_its_own_attachment() {
    let source = &entry(Renderer::Pc).source;
    let tag = "0.9.2-vh.1-rc1";
    let file = "viceh-0.9.2-vh.1-rc1-windows-x64.zip";
    let from = Url::parse(&source.address(tag, file)).unwrap();
    let official = Url::parse(&format!("https://lucia.st/git/VIceH/viceh/{tag}/42/{file}")).unwrap();
    assert!(source.may_follow(&from, &official));
    for redirect in [
        format!("https://example.org/git/VIceH/viceh/{tag}/42/{file}"),
        format!("https://lucia.st/git/other/viceh/{tag}/42/{file}"),
        format!("https://lucia.st/git/VIceH/viceh/{tag}/42/other.zip"),
        format!("http://lucia.st/git/VIceH/viceh/{tag}/42/{file}"),
    ] {
        assert!(!source.may_follow(&from, &Url::parse(&redirect).unwrap()));
    }
    assert!(!source.may_follow(&official, &official));
}

#[test]
fn viceh_checksum_must_match_the_release_description() {
    let source = &entry(Renderer::Pc).source;
    let mut version = Version::fixture("0.9.2-vh.1-rc1", Channel::Candidate);
    version.file = "viceh-0.9.2-vh.1-rc1-windows-x64.zip".into();
    let hash = "a".repeat(64);
    let sidecar = format!("{hash}  {}", version.file);
    assert!(release_checksum(source, &version, &sidecar).is_err());
    version.notes = format!("Release notes\n\n```text\n{sidecar}\n```");
    assert_eq!(release_checksum(source, &version, &sidecar).unwrap(), hash);
    let mismatch = format!("{}  {}", "b".repeat(64), version.file);
    assert!(release_checksum(source, &version, &mismatch).is_err());
}

#[test]
fn an_archive_stays_in_its_folder_and_a_bad_one_leaves_nothing() {
    let base = tempfile::tempdir().unwrap();
    for bad in ["../out.exe", "/out.exe", "C:/out.exe", "a/../../out.exe"] {
        assert!(put(base.path(), "v1", &[("larp.exe", "MZ"), (bad, "x")]).is_err(), "{bad}");
        assert!(classic().installed(base.path()).is_empty());
    }
    assert!(put(base.path(), "v1", &[("readme.txt", "no program")]).is_err());
    let versions = classic().dir(base.path()).join("versions");
    assert_eq!(fs::read_dir(&versions).unwrap().count(), 0);
    // In a folder of its own, and over what a broken attempt left.
    fs::create_dir(versions.join("v1")).unwrap();
    put(base.path(), "v1", &[("package/vodka-continued.exe", "MZ"), ("package/licenses/a.txt", "a")]).unwrap();
    assert!(versions.join("v1/licenses/a.txt").is_file());
    assert_eq!(classic().installed(base.path()), ["v1"]);
}

#[test]
fn each_renderer_keeps_its_own_folder_and_saves_go_over_as_a_copy() {
    let base = tempfile::tempdir().unwrap();
    let ours = base.path().join("data");
    let save = Path::new(crate::save_import::TITLE).join("saves/SARC1/0");
    fs::create_dir_all(ours.join(&save).parent().unwrap()).unwrap();
    fs::write(ours.join(&save), "mine").unwrap();
    let mut config = Config::default();
    config.paths.data_dir = ours.clone();
    config.paths.cache_dir = base.path().join("cache");
    let before = config.clone();

    assert!(switch(&mut config.clone(), base.path(), Renderer::Classic, None).is_err(), "nothing installed");
    put(base.path(), "vodka-continued-1.1.3", &[("vodka-continued.exe", "MZ")]).unwrap();
    switch(&mut config, base.path(), Renderer::Classic, None).unwrap();
    assert!(is_foreign(&config.paths.larp_exe) && !is_foreign(&ours.join("vodka.exe")));
    assert_eq!(version_of(&config.paths.larp_exe, classic(), base.path()).unwrap(), "vodka-continued-1.1.3");
    let theirs = config.paths.data_dir.clone();
    assert!(theirs.starts_with(classic().dir(base.path())) && config.paths.cache_dir.starts_with(classic().dir(base.path())));
    assert_eq!(fs::read_to_string(theirs.join(&save)).unwrap(), "mine");
    fs::write(theirs.join(&save), "played on").unwrap();
    assert_eq!(fs::read_to_string(ours.join(&save)).unwrap(), "mine");

    // Back, and there again: the paths return, and played saves are not written over.
    switch(&mut config, base.path(), Renderer::Pc, None).unwrap();
    assert_eq!((&config.paths, config.launch.renderer), (&before.paths, Renderer::Pc));
    let saved: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
    assert_eq!(saved, config);
    switch(&mut config, base.path(), Renderer::Classic, None).unwrap();
    assert_eq!(fs::read_to_string(theirs.join(&save)).unwrap(), "played on");
}

#[test]
fn the_version_in_use_is_never_cleared_away() {
    let base = tempfile::tempdir().unwrap();
    let tags = ["a", "b", "c", "d", "e"];
    for tag in tags {
        put(base.path(), tag, &[("larp.exe", "MZ")]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    tidy(classic(), base.path(), "a", None);
    let mut left = classic().installed(base.path());
    left.sort();
    assert_eq!(left, ["a", "d", "e"]);
    tidy(classic(), base.path(), "e", Some("a"));
    tidy(classic(), base.path(), "e", Some(BUNDLED));
    assert_eq!(classic().installed(base.path()).len(), 3, "the one to go back to stays, though it is the oldest");
}

#[test]
#[ignore = "asks the forge and fetches a release, about 35 MB"]
fn the_newest_release_can_be_fetched() {
    let base = tempfile::tempdir().unwrap();
    let found = available(Renderer::Classic).unwrap();
    let version = choose(&found, "stable").unwrap();
    install(classic(), base.path(), version, &|_, _, _| {}).unwrap();
    println!("{} of {} versions: {:?}", version.version, found.len(), classic().program(base.path(), &version.tag).unwrap());
}

#[test]
fn our_own_builds_have_the_version_in_their_names_and_the_checksum_beside() {
    for (tag, expected) in [
        ("0.9.2-vh.1", Some(("0.9.2-vh.1", Channel::Stable))),
        ("v0.9.2-vh.12-rc3", Some(("0.9.2-vh.12-rc3", Channel::Candidate))),
        ("launcher-0.1.0", None), ("0.9.2", None), ("0.9.2-vh.", None), ("0.9.2-vh.1-rc", None), ("0.9.2-vh.1-test", None),
    ] {
        assert_eq!(viceh(tag), expected, "{tag}");
    }
    let source = &entry(Renderer::Pc).source;
    let tag = "0.9.2-vh.1-rc1";
    let asset = |name: &str| Asset { name: name.into(), size: 90, browser_download_url: source.address(tag, name) };
    let release = |assets| Release { tag_name: tag.into(), draft: false, prerelease: true, published_at: "2027".into(), body: None, assets };
    let (plain, diagnostic) = ("viceh-0.9.2-vh.1-rc1-windows-x64.zip", "viceh-0.9.2-vh.1-rc1-windows-x64-diag.zip");
    let sum = |name: &str| asset(&format!("{name}.sha256"));
    let found = versions(source, vec![release(vec![asset(plain), sum(plain), asset(diagnostic), sum(diagnostic)])]);
    let seen: Vec<_> = found.iter().map(|v| (v.tag.as_str(), v.version.as_str(), v.channel, v.file.as_str(), v.release.as_str())).collect();
    assert_eq!(seen, [
        (tag, tag, Channel::Candidate, plain, tag),
        ("0.9.2-vh.1-rc1-diag", "0.9.2-vh.1-rc1-diag", Channel::Trial, diagnostic, tag),
    ]);
    assert_eq!(source.written("v0.9.2-vh.1-diag"), "0.9.2-vh.1-diag");
    assert!(versions(source, vec![release(vec![asset(plain)])]).is_empty(), "no checksum");
}

#[test]
fn a_build_of_ours_is_chosen_in_place_and_its_data_stay() {
    let base = tempfile::tempdir().unwrap();
    let ours = entry(Renderer::Pc);
    fs::create_dir_all(ours.dir(base.path()).join("versions")).unwrap();
    place(ours, base.path(), "0.9.2-vh.1", archive(&[("hustler.exe", "MZ"), ("hustler_game.dll", "MZ")])).unwrap();
    let mut config = Config::default();
    config.paths.data_dir = base.path().join("data");
    switch(&mut config, base.path(), Renderer::Pc, Some("0.9.2-vh.1")).unwrap();
    assert!(config.paths.larp_exe.ends_with("0.9.2-vh.1/hustler.exe") && !is_foreign(&config.paths.larp_exe));
    assert!(is_downloaded(&config.paths.larp_exe) && !is_downloaded(&base.path().join("hustler.exe")));
    assert_eq!(config.paths.data_dir, base.path().join("data"));
    assert_eq!(crate::process::pack::builder(&config), Some(config.paths.larp_exe.clone()));
}
