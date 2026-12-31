//! What the window shows, as files (PNG) for whoever asks: the test scenes ([`crate::scene`]).
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use zlib_rs::crc32::crc32;

use super::frames;

/// So many frames later than it was asked for a picture is taken: the ones before are on their way, without what the engine does now.
const LATER: u64 = 3;

struct Wish {
    path: PathBuf,
    /// The first frame it may be of.
    from: u64,
    taken: bool,
    /// A quarter as wide and high, and nobody asks how it went.
    small: bool,
    done: Option<Result<(), String>>,
}

static WISHES: Mutex<Vec<Wish>> = Mutex::new(Vec::new());

fn wishes() -> MutexGuard<'static, Vec<Wish>> {
    WISHES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wants the window's picture as it will be a few frames from now, as the file `path`. Which frame that is. (Asked for the same file again, the wish
/// before is forgotten.)
pub fn want(path: &Path) -> u64 {
    wish(path, false)
}

/// The same, a quarter as wide and high. The log says it if that fails.
pub(super) fn want_small(path: &Path) -> u64 {
    wish(path, true)
}

fn wish(path: &Path, small: bool) -> u64 {
    let from = frames::so_far() + LATER;
    let mut all = wishes();
    all.retain(|w| w.path != path);
    all.push(Wish { path: path.to_owned(), from, taken: false, small, done: None });
    from
}

/// How it went with the picture for `path`: said once, and nothing before the file is written.
pub fn there(path: &Path) -> Option<Result<(), String>> {
    let mut all = wishes();
    let i = all.iter().position(|w| w.path == path && w.done.is_some())?;
    all.remove(i).done
}

/// Whether somebody waits for frame `n`.
pub(super) fn wanted(n: u64) -> bool {
    wishes().iter().any(|w| !w.taken && w.from <= n)
}

/// Frame `n`: its size and its texels (red, green, blue), or why there is none of it. (Asked for by a thread of its own: millions of texels.)
pub(super) fn give(n: u64, picture: impl FnOnce() -> Result<([u32; 2], Vec<u8>), String> + Send + 'static) {
    let paths: Vec<_> = {
        let mut all = wishes();
        all.iter_mut().filter(|w| !w.taken && w.from <= n).map(|w| (w.taken = true, (w.path.clone(), w.small)).1).collect()
    };
    // (Packing it takes longer than a frame.)
    let write = move || {
        let picture = picture();
        let file = |small: bool| {
            picture.as_ref().map_err(Clone::clone).map(|(size, texels)| {
                let quarter = small.then(|| quarter(*size, texels));
                quarter.map_or_else(|| png(*size, texels), |(size, texels)| png(size, &texels))
            })
        };
        let mut files = [None, None];
        for (path, small) in paths {
            let done = files[usize::from(small)].get_or_insert_with(|| file(small)).as_ref().map_err(Clone::clone).and_then(|file| std::fs::write(&path, file).map_err(|e| e.to_string()));
            if small {
                if let Err(e) = done {
                    tracing::warn!("PC renderer: the picture {}: {e}", path.display());
                }
                wishes().retain(|w| w.path != path || !w.taken);
                continue;
            }
            if let Some(w) = wishes().iter_mut().find(|w| w.path == path && w.taken) {
                w.done = Some(done);
            }
        }
    };
    // (Without a thread nobody hears of it, and who waits gives up by itself.)
    if let Err(e) = std::thread::Builder::new().name("pc-picture".into()).spawn(write) {
        tracing::warn!("PC renderer: a picture of the window: {e}");
    }
}

/// Each square of four by four texels as one, their mean. (What is over at the right and below is left out.)
fn quarter([width, height]: [u32; 2], texels: &[u8]) -> ([u32; 2], Vec<u8>) {
    let (w, h, pitch) = (width as usize / 4, height as usize / 4, 3 * width as usize);
    let mean = |x: usize, y: usize, c: usize| {
        let sum: u32 = (0..16).map(|i| u32::from(texels[(4 * y + i / 4) * pitch + 3 * (4 * x + i % 4) + c])).sum();
        ((sum + 8) / 16) as u8
    };
    let small = (0..w * h).flat_map(|i| [0, 1, 2].map(|c| mean(i % w, i / w, c))).collect();
    ([w as u32, h as u32], small)
}

/// A picture of eight bits a colour as a PNG file.
fn png([width, height]: [u32; 2], texels: &[u8]) -> Vec<u8> {
    let mut rows = Vec::with_capacity(texels.len() + height as usize);
    for row in texels.chunks_exact(3 * width.max(1) as usize) {
        // (No row is told by the one above it.)
        rows.push(0);
        rows.extend_from_slice(row);
    }
    let mut packed = vec![0; zlib_rs::compress_bound(rows.len())];
    let (packed, _) = zlib_rs::compress_slice(&mut packed, &rows, zlib_rs::DeflateConfig::new(3));
    let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [(b"IHDR", &head[..]), (b"IDAT", packed), (b"IEND", &[])] {
        file.extend((data.len() as u32).to_be_bytes());
        let from = file.len();
        file.extend(name);
        file.extend(data);
        let sum = crc32(0, &file[from..]);
        file.extend(sum.to_be_bytes());
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_is_the_mean_of_its_squares() {
        // Nine by five: the ninth column and the fifth row are left out.
        let texels: Vec<u8> = (0..5u8).flat_map(|y| (0..9u8).flat_map(move |x| [if x < 4 { 10 } else { 30 }, x % 4 * 2, y])).collect();
        assert_eq!(quarter([9, 5], &texels), ([2, 1], vec![10, 3, 2, 30, 3, 2]));
        assert_eq!(quarter([3, 3], &[0; 27]), ([0, 0], vec![]));
    }

    #[test]
    fn a_picture_is_written_for_who_asked_and_told_once() {
        let folder = std::env::temp_dir().join(format!("hustler-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (one, two, nowhere) = (folder.join("one.png"), folder.join("two.png"), folder.join("no such folder").join("three.png"));
        let from = want(&one);
        assert_eq!((want(&two), want(&nowhere)), (from, from));
        assert!(!wanted(from - 1) && wanted(from) && wanted(from + 9));
        let texels: Vec<u8> = (0..3 * 5 * 4).map(|i| i * 4).collect();
        give(from - 1, || Err("nobody waits for this one".into()));
        give(from + 1, { let texels = texels.clone(); move || Ok(([5, 4], texels)) });
        assert!(!wanted(from + 9), "it is taken once");
        let wait = |path: &Path| (0..2000).find_map(|_| there(path).or_else(|| (std::thread::sleep(std::time::Duration::from_millis(5)), None).1)).unwrap();
        assert_eq!((wait(&one), wait(&two)), (Ok(()), Ok(())));
        assert!(wait(&nowhere).is_err());
        assert!(there(&one).is_none());
        let file = std::fs::read(&one).unwrap();
        assert_eq!(file, std::fs::read(&two).unwrap());
        // Its parts, each with its sum; the rows are what was given.
        let word = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
        let (mut at, mut parts) = (8, Vec::new());
        while at < file.len() {
            let len = word(at) as usize;
            assert_eq!(word(at + 8 + len), crc32(0, &file[at + 4..at + 8 + len]));
            parts.push((String::from_utf8_lossy(&file[at + 4..at + 8]).into_owned(), at + 8, len));
            at += 12 + len;
        }
        assert_eq!(parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["IHDR", "IDAT", "IEND"]);
        assert_eq!((word(parts[0].1), word(parts[0].1 + 4)), (5, 4));
        let mut rows = vec![0; 1000];
        let (rows, _) = zlib_rs::decompress_slice(&mut rows, &file[parts[1].1..][..parts[1].2], zlib_rs::InflateConfig::default());
        let want: Vec<u8> = texels.chunks(15).flat_map(|row| [&[0], row].concat()).collect();
        assert_eq!(rows, want);
        // A frame there is no picture of.
        let from = want_again(&one);
        give(from, move || Err("no such format".into()));
        assert_eq!(wait(&one), Err("no such format".into()));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn want_again(path: &Path) -> u64 {
        want(path);
        want(path)
    }
}
