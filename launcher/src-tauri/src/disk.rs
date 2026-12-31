//! Whether the drive with the game is fast enough, measured by reading a little of
//! it. Only reads. Done at the first run, for another game folder and after an
//! update of the launcher; in between the last result is shown.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

use serde::{Deserialize, Serialize};

use crate::pcsetup::{Check, Status, free_gb};

/// So many places are read, spread over the largest files, so much of each.
const SPOTS: usize = 12;
const SPOT: usize = 8 * 1024 * 1024;
/// Past the memory Windows keeps read files in, which would answer instead of the drive.
const NO_BUFFERING: u32 = 0x2000_0000;
const SECTOR: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Measured {
    launcher: String,
    game: PathBuf,
    ssd: Option<bool>,
    /// MB a second at each place.
    speeds: Vec<f64>,
}

fn record(base: &Path) -> PathBuf {
    base.join("disk-check.json")
}

/// The largest files below `dir`, largest first.
fn largest(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut found: Vec<_> = [dir.to_owned()].into_iter()
        .chain(fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()))
        .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten())
        .filter_map(|e| { let meta = e.metadata().ok()?; (meta.is_file() && meta.len() >= SPOT as u64).then(|| (meta.len(), e.path())) })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.truncate(SPOTS);
    found
}

fn unbuffered(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, NO_BUFFERING);
    options.open(path)
}

fn speeds(dir: &Path) -> Vec<f64> {
    let files = largest(dir);
    // The drive writes straight into it, so it begins at a whole sector.
    let mut room = vec![0u8; SPOT + SECTOR];
    let from = room.as_ptr().align_offset(SECTOR);
    let room = &mut room[from..from + SPOT];
    (0..SPOTS).filter_map(|i| {
        let (length, path) = files.get(i % files.len().max(1))?;
        // Another place each time a file comes round again.
        let at = (length - SPOT as u64) * (i as u64 + 1) / (SPOTS as u64 + 1) / SECTOR as u64 * SECTOR as u64;
        let mut file = unbuffered(path).ok()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        let start = Instant::now();
        file.read_exact(room).ok()?;
        Some(SPOT as f64 / 1e6 / start.elapsed().as_secs_f64().max(1e-6))
    }).collect()
}

fn judge(measured: &Measured, free: Option<f64>) -> Check {
    let mut sorted = measured.speeds.clone();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.get(sorted.len() / 2).copied();
    let slowest = sorted.first().copied();
    let mut notes = Vec::new();
    let mut status = Status::Ok;
    match (measured.ssd, middle) {
        (Some(false), _) => {
            status = Status::Warn;
            notes.push("The game is on a hard disk. The world can load late while you drive fast. A solid-state drive helps most.".to_owned());
        }
        (_, None) => return Check::new("disk", "Game drive", Status::Info, "The drive could not be measured."),
        (_, Some(speed)) if speed < 150.0 => {
            status = Status::Warn;
            notes.push(format!("The game drive reads only {speed:.0} MB/s. The world can load late while you drive fast. Use a faster drive if you have one."));
        }
        // Said only when it shows here: parts written long ago can become slow on some drives.
        (Some(true), Some(speed)) if sorted.len() >= 6 && slowest.is_some_and(|s| s < 100.0 && s * 8.0 < speed) => {
            status = Status::Warn;
            notes.push(format!("Parts of the game read at {:.0} MB/s, the rest at {speed:.0} MB/s. Copying the game folder anew usually makes old files fast again.", slowest.unwrap_or_default()));
        }
        (_, Some(speed)) => notes.push(format!("The game drive reads about {speed:.0} MB/s.")),
    }
    if let Some(free) = free.filter(|free| *free < 20.0) {
        status = Status::Warn;
        notes.push(format!("Only {free:.0} GB are free for prepared files. Free at least 20 GB."));
    }
    Check::new("disk", "Game drive", status, notes.join(" "))
}

/// None while no game folder is chosen.
pub(crate) fn check(base: &Path, game: &Path, cache: &Path) -> Option<Check> {
    if !game.join(crate::config::GAME_EXE).is_file() {
        return None;
    }
    let launcher = crate::updater::CURRENT_VERSION;
    let last = fs::read(record(base)).ok().and_then(|text| serde_json::from_slice::<Measured>(&text).ok())
        .filter(|m| m.launcher == launcher && m.game == game && !m.speeds.is_empty());
    let measured = last.unwrap_or_else(|| {
        let measured = Measured { launcher: launcher.to_owned(), game: game.to_owned(), ssd: crate::platform::is_ssd(game), speeds: speeds(game) };
        if let Ok(text) = serde_json::to_vec(&measured) {
            let _ = fs::write(record(base), text);
        }
        measured
    });
    Some(judge(&measured, free_gb(cache)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(ssd: Option<bool>, speeds: &[f64], free: f64) -> (Status, String) {
        let check = judge(&Measured { ssd, speeds: speeds.to_vec(), ..Default::default() }, Some(free));
        (check.status, check.detail)
    }

    #[test]
    fn a_warning_only_for_what_this_drive_shows() {
        assert_eq!(told(Some(true), &[2000.0; 12], 300.0), (Status::Ok, "The game drive reads about 2000 MB/s.".into()));
        assert!(told(Some(false), &[180.0; 12], 300.0).1.contains("hard disk"));
        assert!(told(None, &[90.0; 12], 300.0).1.contains("only 90 MB/s"));
        let mut uneven = [1800.0; 12];
        uneven[3] = 40.0;
        assert!(told(Some(true), &uneven, 300.0).1.contains("anew"));
        // Uneven, but quick everywhere: nothing to do.
        uneven[3] = 400.0;
        assert_eq!(told(Some(true), &uneven, 300.0).0, Status::Ok);
        let (status, text) = told(Some(true), &[2000.0; 12], 7.4);
        assert!(status == Status::Warn && text.contains("Only 7 GB"));
        assert_eq!(told(Some(true), &[], 300.0).0, Status::Info);
    }

    #[test]
    fn the_drive_is_measured_once_for_a_folder() {
        let temp = tempfile::tempdir().unwrap();
        let (base, game) = (temp.path().join("base"), temp.path().join("game"));
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&game).unwrap();
        assert!(check(&base, &game, &base).is_none());
        fs::write(game.join(crate::config::GAME_EXE), b"x").unwrap();
        fs::write(game.join("a.rpf"), vec![1u8; SPOT * 2]).unwrap();
        assert_eq!(speeds(&game).len(), SPOTS);
        assert!(check(&base, &game, &base).is_some());
        let first = fs::read(record(&base)).unwrap();
        check(&base, &game, &base);
        assert_eq!(fs::read(record(&base)).unwrap(), first);
    }
}
