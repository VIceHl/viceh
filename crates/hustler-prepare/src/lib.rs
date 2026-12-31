// SPDX-License-Identifier: GPL-3.0-or-later
//! Preparation inputs read from the player's installed game.
//! The install-only shader preparation flow follows Vodka Continued's native
//! shadermaker design by Ibn_razzi, adapted to this renderer's pack format:
//! https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/a6283edbb1a3fde3354647f7a74f2a1f6b9d03b1
mod discovery;
pub mod list;
pub mod pack;
pub mod sidecar;
pub mod source;

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_FILE: u64 = 2 << 30;
const CONTAINERS: &[u8; 8] = b"VICPSHD1";
const REPORT_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub files: u64,
    pub unique_containers: u64,
    pub bytes_read: u64,
}

/// Extracts distinct DXBC containers from raw files and SGD5 records below `game`.
/// Complete records are retained in `out` when canceled and checked again on resume.
pub fn extract_containers(
    game: &Path,
    out: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(ScanProgress) -> bool,
) -> Result<ScanProgress, String> {
    let mut file = open_records(out)?;
    let (known, end) = read_records(&mut file)?;
    file.set_len(end).map_err(|e| format!("{}: {e}", out.display()))?;
    file.seek(SeekFrom::End(0)).map_err(|e| format!("{}: {e}", out.display()))?;

    let mut state = ScanProgress { unique_containers: known.len() as u64, ..ScanProgress::default() };
    let mut hashes = known;
    let mut last_report = Instant::now();
    // Match the two files used by the install-only shader maker. Both can hold
    // raw DXBC containers or SGD5 records without unpacking the archive.
    for name in ["shaders.rpf", "game_scarlett_master.exe"] {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let path = game.join(name);
        let size = match std::fs::metadata(&path) {
            Ok(meta) if meta.len() <= MAX_FILE => meta.len(),
            Ok(_) => return Err(format!("{} is larger than the supported 2 GiB scan limit", path.display())),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let mut write_error = None;
        let read = discovery::visit(&path, |container| {
            if cancel.load(Ordering::Acquire) {
                return false;
            }
            let hash = blake3::hash(&container);
            if hashes.insert(hash) {
                let len = match u32::try_from(container.len()) {
                    Ok(len) => len,
                    Err(_) => {
                        write_error = Some("shader container is larger than the pack format allows".to_owned());
                        cancel.store(true, Ordering::Release);
                        return false;
                    }
                };
                if let Err(e) = file.write_all(&len.to_le_bytes()).and_then(|()| file.write_all(&container)) {
                    write_error = Some(format!("{}: {e}", out.display()));
                    cancel.store(true, Ordering::Release);
                    return false;
                }
                state.unique_containers += 1;
            }
            true
        });
        state.files += 1;
        state.bytes_read = state.bytes_read.saturating_add(size);
        if let Some(error) = write_error {
            return Err(error);
        }
        if let Err(e) = read {
            return Err(format!("{}: {e}", path.display()));
        }
        if last_report.elapsed() >= REPORT_INTERVAL {
            last_report = Instant::now();
            if !progress(state) {
                cancel.store(true, Ordering::Release);
                break;
            }
        }
    }
    file.flush().map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(state)
}

fn open_records(path: &Path) -> Result<File, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if file.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len() == 0 {
        file.write_all(CONTAINERS).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut tag = [0; 8];
    file.read_exact(&mut tag).map_err(|e| format!("{}: {e}", path.display()))?;
    if &tag != CONTAINERS {
        return Err(format!("{} is not a container list", path.display()));
    }
    Ok(file)
}

fn read_records(file: &mut File) -> Result<(HashSet<blake3::Hash>, u64), String> {
    let mut hashes = HashSet::new();
    file.seek(SeekFrom::Start(8)).map_err(|e| e.to_string())?;
    let mut end = 8u64;
    loop {
        let mut len = [0; 4];
        match file.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        }
        let len = u32::from_le_bytes(len) as usize;
        if len > 64 << 20 {
            break;
        }
        let mut bytes = vec![0; len];
        if file.read_exact(&mut bytes).is_err() {
            break;
        }
        hashes.insert(blake3::hash(&bytes));
        end = end.saturating_add(4 + len as u64);
    }
    Ok((hashes, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumes_complete_records_and_discards_a_truncated_tail() {
        let root = std::env::temp_dir().join(format!("hustler-prepare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("containers.bin");
        std::fs::write(&path, [CONTAINERS.as_slice(), &4u32.to_le_bytes(), b"DXBC".as_slice(), &8u32.to_le_bytes(), b"cut".as_slice()].concat()).unwrap();
        let mut file = open_records(&path).unwrap();
        let (known, end) = read_records(&mut file).unwrap();
        assert_eq!(known, HashSet::from([blake3::hash(b"DXBC")]));
        file.set_len(end).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 16);
        std::fs::remove_dir_all(root).unwrap();
    }
}
