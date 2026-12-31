//! The report as a .zip to send. The player sees every file as it will be written before
//! anything is written, so what was shown is kept here and written as it is.
//! Logs go through the same redaction as the report, line by line.
use super::{Redactor, build_text};
use crate::{Config, Launcher, Reply, reply};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Seek, SeekFrom, Write as _},
    path::Path,
    sync::Mutex,
};
use tauri::{State, async_runtime};

/// The end of a log says why something went wrong; more would only be harder to send.
const LOG_BYTES: u64 = 512 * 1024;
const LINES: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Entry {
    name: &'static str,
    text: String,
}

/// What was shown last, and is what gets written.
static SHOWN: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn log_end(path: &Path, scrub: &Redactor) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(LOG_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(LOG_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // The first line was cut in the middle, and half a path is not recognised as one.
    let text = if start == 0 { &*text } else { text.split_once('\n')?.1 };
    let mut clean = String::with_capacity(text.len());
    for line in text.lines() {
        clean.push_str(&scrub.line(line));
        clean.push('\n');
    }
    (!clean.is_empty()).then_some(clean)
}

#[cfg(windows)]
use crate::pcsetup::free_gb;
#[cfg(not(windows))]
fn free_gb(_: &Path) -> Option<f64> {
    None
}

fn disks(config: &Config) -> String {
    let mut text = String::from("Disks:\n");
    for (name, path) in [
        ("Game", &config.paths.game_dir),
        ("Cache", &config.paths.cache_dir),
        ("Data", &config.paths.data_dir),
    ] {
        let free = free_gb(path).map_or("unknown".to_owned(), |gb| format!("{gb:.0} GB free"));
        let _ = writeln!(text, "{name}: {free}");
    }
    text
}

fn entries(config: &Config, base: &Path, report: String) -> Vec<Entry> {
    let scrub = Redactor::new(&config.paths, base);
    let mut entries = vec![Entry { name: "report.txt", text: format!("{report}\n{}", disks(config)) }];
    let logs = base.join("logs");
    for (name, path) in [
        ("launcher-log.txt", logs.join("launcher.log")),
        ("game-crashes.txt", config.paths.data_dir.join("7952987A").join("crashes.log")),
    ] {
        entries.extend(log_end(&path, &scrub).map(|text| Entry { name, text }));
    }
    entries
}

fn write(path: &Path, entries: &[Entry]) -> Result<()> {
    ensure!(!entries.is_empty(), "Look at the report before saving it");
    ensure!(
        path.is_absolute() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")),
        "Choose a .zip file"
    );
    let dir = path.parent().context("Choose a .zip file")?;
    // Only a whole file ever stands under the chosen name.
    let mut zip = zip::ZipWriter::new(tempfile::NamedTempFile::new_in(dir).context("Writing the report")?);
    for entry in entries {
        zip.start_file(entry.name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(entry.text.replace('\n', "\r\n").as_bytes())?;
    }
    let file = zip.finish()?;
    file.as_file().sync_all()?;
    file.persist(path).context("Writing the report")?;
    Ok(())
}

/// Gathers the report and gives back every file as it would be written. Nothing is written yet.
#[tauri::command]
pub(crate) async fn prepare_report(state: State<'_, Launcher>, config: Config) -> Reply<Vec<Entry>> {
    let base = state.base.clone();
    let history = state.runner.history.lock().unwrap().clone();
    async_runtime::spawn_blocking(move || {
        let report = build_text(&config, &base, &history, LINES);
        let found = entries(&config, &base, report);
        *SHOWN.lock().unwrap() = found.clone();
        found
    })
    .await
    .map_err(|_| "Could not build diagnostics.".to_owned())
}

#[tauri::command]
pub(crate) async fn save_report(path: std::path::PathBuf) -> Reply<()> {
    async_runtime::spawn_blocking(move || reply(write(&path, &SHOWN.lock().unwrap())))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_personal_is_left_in_any_file_and_the_zip_holds_what_was_shown() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("Maria Souza").join("VIceH");
        let mut config = Config::default();
        config.paths.data_dir = base.join("data");
        config.paths.game_dir = base.join("My Games").join("the game");
        let crashes = config.paths.data_dir.join("7952987A");
        std::fs::create_dir_all(&crashes).unwrap();
        std::fs::create_dir_all(base.join("logs")).unwrap();
        let personal = format!(
            "opened {}\nread C:\\Users\\jane.lindqvist\\Documents\\x.sav\nmail jane@example.com from 203.0.113.20\n\
             username: jane\ndrive serial number: WX21A9\nadapter 3c:7c:3f:1a:2b:4d up\n\
             id 6f9619ff-8b86-d011-b42d-00c04fc964ff\nprofile 76561198012345678\nframe 812 took 41 ms\n",
            config.paths.game_dir.join("a.rpf").display()
        );
        std::fs::write(base.join("logs").join("launcher.log"), &personal).unwrap();
        std::fs::write(crashes.join("crashes.log"), &personal).unwrap();

        let found = entries(&config, &base, "VIceH diagnostics".into());
        assert_eq!(found.iter().map(|e| e.name).collect::<Vec<_>>(), ["report.txt", "launcher-log.txt", "game-crashes.txt"]);
        for entry in &found {
            let text = entry.text.to_lowercase();
            for word in ["jane", "lindqvist", "203.0.113", "wx21a9", "3c:7c", "6f9619ff", "7656119"] {
                assert!(!text.contains(word), "{word} is still in {}:\n{}", entry.name, entry.text);
            }
        }
        assert!(found[1].text.contains("frame 812 took 41 ms"), "{}", found[1].text);

        let path = temp.path().join("report.zip");
        write(&path, &found).unwrap();
        let mut zip = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert_eq!(zip.len(), found.len());
        for entry in &found {
            let mut text = String::new();
            zip.by_name(entry.name).unwrap().read_to_string(&mut text).unwrap();
            assert_eq!(text.replace("\r\n", "\n"), entry.text);
        }
        assert!(write(&path, &[]).is_err(), "nothing is written that was not shown");
        assert!(write(&temp.path().join("report.exe"), &found).is_err());
    }

    #[test]
    fn a_long_log_is_cut_at_a_line() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("long.log");
        let line = "C:\\Users\\jane\\file\n";
        std::fs::write(&path, line.repeat(LOG_BYTES as usize / line.len() + 50)).unwrap();
        let text = log_end(&path, &Redactor::new(&Config::default().paths, temp.path())).unwrap();
        assert!(!text.contains("jane") && text.lines().all(|l| l == text.lines().next().unwrap()));
    }
}
