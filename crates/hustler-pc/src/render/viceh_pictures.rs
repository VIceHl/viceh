//! viceh-pictures: the window's picture at the same seconds of two flights, to lay them side by side.
//!
//! `VICEH_PICTURES=<folder>` writes small ones ([`pictures::want_small`]) of the seconds in `VICEH_PICTURES_AT=<numbers, with commas>`, or every
//! [`EVERY`]th (`VICEH_PICTURES_EVERY=<seconds>` says otherwise). The seconds are those since the world was drawn first; each file has its own as its
//! name, and the log when it was asked for, for whoever goes by another clock. The frame a picture is taken of is copied for it, so a flight with
//! pictures is not one to measure.
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::pictures;

const EVERY: f64 = 10.0;

struct Pictures {
    folder: PathBuf,
    since: Instant,
    next: Next,
}

/// The seconds still to come: each once, or one after the other without an end.
#[derive(Debug, PartialEq)]
enum Next {
    /// The last one first.
    At(Vec<f64>),
    Every(f64, u32),
}

impl Next {
    fn new(at: Option<&str>, every: Option<&str>) -> Next {
        let numbers = |s: &str| s.split(',').filter_map(|n| n.trim().parse::<f64>().ok()).filter(|n| n.is_finite() && *n >= 0.0).collect::<Vec<_>>();
        let mut at = at.map(numbers).unwrap_or_default();
        if !at.is_empty() {
            at.sort_by(|a, b| b.total_cmp(a));
            return Next::At(at);
        }
        Next::Every(every.map(numbers).unwrap_or_default().first().copied().filter(|&n| n >= 0.5).unwrap_or(EVERY), 1)
    }

    /// The second a picture is due for, `gone` after the beginning. (Of several that went by, the last: one picture is of one moment.)
    fn due(&mut self, gone: Duration) -> Option<f64> {
        let gone = gone.as_secs_f64();
        match self {
            Next::At(at) => {
                let mut due = None;
                while at.last().is_some_and(|&n| n <= gone) {
                    due = at.pop();
                }
                due
            }
            Next::Every(every, n) => {
                let now = (gone / *every) as u32;
                (now >= *n).then(|| {
                    *n = now + 1;
                    f64::from(now) * *every
                })
            }
        }
    }
}

/// A frame of the world's was shown.
pub(super) fn frame() {
    static ALL: OnceLock<Option<Mutex<Pictures>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let folder = PathBuf::from(std::env::var_os("VICEH_PICTURES").filter(|f| !f.is_empty())?);
        if let Err(e) = std::fs::create_dir_all(&folder) {
            tracing::warn!("viceh-pictures: {}: {e}", folder.display());
            return None;
        }
        let var = |name| std::env::var(name).ok();
        let next = Next::new(var("VICEH_PICTURES_AT").as_deref(), var("VICEH_PICTURES_EVERY").as_deref());
        Some(Mutex::new(Pictures { folder, since: Instant::now(), next }))
    });
    let Some(all) = all else { return };
    let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
    let gone = all.since.elapsed();
    if let Some(second) = all.next.due(gone) {
        let path = all.folder.join(format!("{second:06.1}.png"));
        pictures::want_small(&path);
        tracing::info!("viceh-pictures: {} asked for, {:.3} s after the world was there", path.display(), gone.as_secs_f64());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_second_has_one_picture() {
        let s = Duration::from_secs_f64;
        let mut at = Next::new(Some("130, 110,x,-3, 150"), Some("5"));
        assert_eq!([109.9, 110.0, 110.1, 149.9, 150.2, 900.0].map(|t| at.due(s(t))), [None, Some(110.0), None, Some(130.0), Some(150.0), None]);
        let mut every = Next::new(None, Some("2.5"));
        assert_eq!([0.0, 2.4, 2.6, 4.9, 10.1, 12.4, 12.5].map(|t| every.due(s(t))), [None, None, Some(2.5), None, Some(10.0), None, Some(12.5)]);
        assert_eq!((Next::new(Some("x"), None), Next::new(None, Some("0"))), (Next::Every(EVERY, 1), Next::Every(EVERY, 1)));
    }
}
