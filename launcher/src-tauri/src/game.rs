//! The player's own copy of the game: where it lies, and whether it is the one
//! version that can be played. Everything here only reads.
use std::{
    collections::VecDeque,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

use crate::{Reply, config::GAME_EXE, first_run, pcsetup::{Check, Status}};

const TITLE: &str = "Game files";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Copy {
    Right,
    /// Another version, with its number if it says one.
    Other(Option<String>),
    /// The right version by its own account, but not byte for byte.
    Changed,
    Damaged,
}

/// The file as it was when it was read: with the same size and time it is not read again.
type Seen = (PathBuf, u64, Option<SystemTime>, Copy);
static LAST: Mutex<Option<Seen>> = Mutex::new(None);

pub(crate) fn copy_of(exe: &Path) -> std::io::Result<Copy> {
    let meta = fs::metadata(exe)?;
    let (size, time) = (meta.len(), meta.modified().ok());
    if let Some((path, s, t, copy)) = &*LAST.lock().unwrap()
        && path == exe && *s == size && *t == time
    {
        return Ok(copy.clone());
    }
    let mut sum = blake3::Hasher::new();
    std::io::copy(&mut File::open(exe)?, &mut sum)?;
    let copy = judge(exe, size, &sum.finalize().to_hex());
    *LAST.lock().unwrap() = Some((exe.to_owned(), size, time, copy.clone()));
    Ok(copy)
}

fn judge(exe: &Path, size: u64, hash: &str) -> Copy {
    if larp_game::identify(hash).is_some() {
        return Copy::Right;
    }
    match first_run::image_length(exe) {
        Some(needed) if needed <= size => {}
        _ => return Copy::Damaged,
    }
    if first_run::image_version(exe).is_some() {
        return Copy::Changed;
    }
    Copy::Other(exe.parent().and_then(first_run::manifest_version))
}

/// What is wrong with the copy and what to do about it. None: it is the right one.
pub(crate) fn check(copy: &Copy) -> Option<Check> {
    let detail = match copy {
        Copy::Right => return None,
        Copy::Other(Some(version)) => format!("This is version {version} of the game. Only version 1.0.2.1 can be played. Choose the folder of that version."),
        Copy::Other(None) => "This is another version of the game. Only version 1.0.2.1 can be played. Choose the folder of that version.".to_owned(),
        Copy::Changed => format!("{GAME_EXE} is version 1.0.2.1 but was changed or damaged. Copy the file again from your own copy of the game."),
        Copy::Damaged => format!("{GAME_EXE} is damaged or was not copied to the end. Copy it again from your own copy of the game."),
    };
    Some(Check::new("gamefiles", TITLE, Status::Bad, detail))
}

/// Folders that hold no game, and may be large or closed.
fn passed_over(name: &str) -> bool {
    name.starts_with(['.', '$'])
        || ["windows", "programdata", "system volume information", "recovery", "appdata", "node_modules", "perflogs"]
            .iter().any(|skip| name.eq_ignore_ascii_case(skip))
}

/// Looks through `roots`, near folders first, and stops at the time given. A
/// drive that sleeps or a folder without end must not hold up the start.
fn find(roots: Vec<PathBuf>, depth: usize, time: Duration) -> Vec<PathBuf> {
    let start = Instant::now();
    let mut found = Vec::new();
    let mut next: VecDeque<_> = roots.into_iter().map(|root| (root, 0)).collect();
    while let Some((dir, at)) = next.pop_front() {
        if start.elapsed() > time || found.len() == 8 {
            break;
        }
        if dir.join(GAME_EXE).is_file() {
            if !found.contains(&dir) {
                found.push(dir);
            }
            continue;
        }
        if at == depth {
            continue;
        }
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            // Links are not followed, so that no folder is walked twice or in a circle.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) && !entry.file_name().to_str().is_none_or(passed_over) {
                next.push_back((entry.path(), at + 1));
            }
        }
    }
    found
}

fn roots() -> Vec<PathBuf> {
    let mut roots: Vec<_> = std::env::home_dir().into_iter().collect();
    #[cfg(windows)]
    roots.extend(crate::platform::fixed_drives());
    roots
}

/// The folders on this PC that hold the game. For the first run, when none is chosen.
#[tauri::command]
pub(crate) async fn find_game() -> Reply<Vec<PathBuf>> {
    tauri::async_runtime::spawn_blocking(|| find(roots(), 3, Duration::from_secs(5))).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program with nothing in it but its header and one part of `length` bytes.
    fn image(timestamp: u32, size: u32, length: u32) -> Vec<u8> {
        let mut pe = vec![0u8; 0x400];
        pe[..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        pe[0x88..0x8C].copy_from_slice(&timestamp.to_le_bytes());
        pe[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        pe[0xD0..0xD4].copy_from_slice(&size.to_le_bytes());
        let section = 0x80 + 24 + 0xF0;
        pe[section + 16..section + 20].copy_from_slice(&length.to_le_bytes());
        pe[section + 20..section + 24].copy_from_slice(&0x400u32.to_le_bytes());
        pe.resize(0x400 + length as usize, 1);
        pe
    }

    #[test]
    fn wrong_changed_and_damaged_copies_are_told_apart() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join(GAME_EXE);
        let say = |bytes: &[u8]| {
            fs::write(&exe, bytes).unwrap();
            *LAST.lock().unwrap() = None;
            copy_of(&exe).unwrap()
        };
        let other = image(0x1234_5678, 0x1000, 0x200);
        assert_eq!(say(&other), Copy::Other(None));
        assert_eq!(say(&other[..other.len() - 1]), Copy::Damaged);
        assert_eq!(say(b"MZ"), Copy::Damaged);
        assert_eq!(say(b""), Copy::Damaged);
        assert_eq!(say(&image(0x6AF7_83D4, 0xB06_D000, 0x200)), Copy::Changed);
        fs::write(temp.path().join("MicrosoftGame.config"), r#"<Game><Identity Version="1.0.0.7"/></Game>"#).unwrap();
        let copy = say(&other);
        assert_eq!(copy, Copy::Other(Some("1.0.0.7".into())));
        let told = check(&copy).unwrap();
        assert!(told.status == Status::Bad && told.detail.contains("1.0.0.7") && told.detail.contains("1.0.2.1"));

        let right = larp_game::KNOWN_BUILDS[0].blake3;
        assert_eq!(judge(&exe, 1, right), Copy::Right);
        assert!(check(&Copy::Right).is_none());
    }

    #[test]
    fn the_game_is_found_near_the_top_and_nowhere_it_cannot_be() {
        let temp = tempfile::tempdir().unwrap();
        for dir in ["Games/The game", "Windows/x", "a/b/c/too deep", ".cache"] {
            fs::create_dir_all(temp.path().join(dir)).unwrap();
            fs::write(temp.path().join(dir).join(GAME_EXE), b"x").unwrap();
        }
        let look = |time| find(vec![temp.path().to_owned(), temp.path().join("Games")], 3, time);
        assert_eq!(look(Duration::from_secs(20)), [temp.path().join("Games").join("The game")]);
        assert!(look(Duration::ZERO).is_empty(), "stops at the time given");
    }
}
