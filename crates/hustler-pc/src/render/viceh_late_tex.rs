//! viceh-late: textures that are on view with fewer levels than were asked for.
//!
//! `VICEH_LATE=<file>` writes a line for each that lacked [`LACKS`] levels or more for [`DUE`] or longer, and every ten seconds one into the log. The time is
//! cut at what happened, so the parts are always the whole: until a reader took the first of the reads for it, until the
//! last read was through, until the card's list was begun, until the card was done. `reading` and `unpacking` are what the readers' threads took
//! for it. Several read at once, so they can be more than the time that went by.
//!
//! It begins when the engine asks for the levels, or later, when a view first shows it. A texture nothing is there of lacks all its levels.
//!
//! What it cannot tell: a texture the engine itself never asks more of is no late one here. And how far away the thing is that shows it.
//! A line with `still` is of one that is not there after [`STUCK`]; it has a second line when it ends.
use std::collections::HashMap;
use std::io::Write as _;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

pub(super) const LACKS: u32 = 2;
const DUE: Duration = Duration::from_millis(300);
const STUCK: Duration = Duration::from_secs(5);
const REPORTS: Duration = Duration::from_secs(10);
/// First read begun, last read through, list begun, done.
const PARTS: usize = 4;
const HEAD: &str = "began_s,handle,width,height,depth,bytes,format,wanted,there,end,ms,for_a_reader,being_read,for_the_card,on_the_card,reads,reading,unpacking";

/// What a texture is, and its first level: the one asked for, and the one there is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wish {
    pub size: (u32, u32, u32),
    pub bytes: u64,
    pub format: u32,
    pub wanted: u32,
    pub there: u32,
}

impl Wish {
    fn lacks(&self) -> bool {
        self.there >= self.wanted + LACKS
    }
}

struct Wait {
    wish: Wish,
    began: Instant,
    /// All of [`PARTS`] but the last.
    marks: [Option<Instant>; PARTS - 1],
    reads: u32,
    reading: Duration,
    unpacking: Duration,
    told: bool,
}

impl Wait {
    fn new(wish: Wish, now: Instant) -> Wait {
        Wait { wish, began: now, marks: [None; PARTS - 1], reads: 0, reading: Duration::ZERO, unpacking: Duration::ZERO, told: false }
    }

    /// The time until `end`, cut at the marks. What never came leaves its time to the next that did, and the last part has what is open.
    fn parts(&self, end: Instant) -> [Duration; PARTS] {
        let (mut parts, mut at) = ([Duration::ZERO; PARTS], self.began);
        let open = self.marks.iter().rposition(Option::is_some).map_or(0, |n| n + 1);
        for (n, mark) in self.marks.iter().enumerate() {
            if let Some(mark) = mark {
                let mark = (*mark).clamp(at, end.max(at));
                parts[n] = mark - at;
                at = mark;
            }
        }
        parts[open] = end.saturating_duration_since(at);
        parts
    }
}

struct Line {
    text: String,
    took: Duration,
    parts: [Duration; PARTS],
    /// One of the figures: not the second line of the same.
    counts: bool,
}

struct Late {
    since: Instant,
    waits: HashMap<u64, Wait>,
    lines: Vec<Line>,
}

impl Late {
    fn new(since: Instant) -> Late {
        Late { since, waits: HashMap::new(), lines: Vec::new() }
    }

    /// Asks for a handle's levels, or sees it on view.
    fn wish(&mut self, handle: u64, wish: Wish, now: Instant) {
        if !wish.lacks() {
            // (What came may be on view a moment before [`Late::on_the_card`]. Else it asks for less than before.)
            let came = self.waits.get(&handle).is_some_and(|w| Wish { there: w.wish.there, ..wish }.lacks());
            return self.ends(handle, if came { "there" } else { "given up" }, now);
        }
        self.waits.entry(handle).or_insert_with(|| Wait::new(wish, now)).wish.wanted = wish.wanted;
    }

    fn on_the_card(&mut self, handle: u64, there: u32, now: Instant) {
        if self.waits.get(&handle).is_some_and(|w| !Wish { there, ..w.wish }.lacks()) {
            self.ends(handle, "there", now);
        }
    }

    fn ends(&mut self, handle: u64, how: &str, now: Instant) {
        if let Some(wait) = self.waits.remove(&handle) {
            self.line(handle, &wait, how, now);
        }
    }

    fn line(&mut self, handle: u64, w: &Wait, how: &str, now: Instant) {
        let took = now.saturating_duration_since(w.began);
        if took < DUE {
            return;
        }
        let (i, parts, ms) = (&w.wish, w.parts(now), |d: Duration| format!("{:.1}", d.as_secs_f64() * 1000.0));
        let text = format!(
            "{:.3},{handle:x},{},{},{},{},{},{},{},{how},{},{},{},{},{}",
            w.began.saturating_duration_since(self.since).as_secs_f64(),
            i.size.0,
            i.size.1,
            i.size.2,
            i.bytes,
            i.format,
            i.wanted,
            i.there,
            ms(took),
            parts.map(ms).join(","),
            w.reads,
            ms(w.reading),
            ms(w.unpacking),
        );
        self.lines.push(Line { text, took, parts, counts: !w.told });
    }

    /// The lines since the last time, with those that are stuck.
    fn take(&mut self, now: Instant) -> Vec<Line> {
        let stuck: Vec<u64> = self.waits.iter().filter(|(_, w)| !w.told && now.saturating_duration_since(w.began) >= STUCK).map(|(&h, _)| h).collect();
        for handle in stuck {
            if let Some(mut wait) = self.waits.remove(&handle) {
                self.line(handle, &wait, "still", now);
                wait.told = true;
                self.waits.insert(handle, wait);
            }
        }
        std::mem::take(&mut self.lines)
    }
}

static LATE: OnceLock<Option<Mutex<Late>>> = OnceLock::new();

/// Whether it is switched on.
pub(crate) fn on() -> bool {
    LATE.get_or_init(|| {
        let path = std::env::var_os("VICEH_LATE").filter(|p| !p.is_empty())?;
        let file = std::fs::File::create(&path).inspect_err(|e| tracing::warn!("viceh-late: {}: {e}", path.display())).ok()?;
        std::thread::Builder::new().name("viceh-late".into()).spawn(move || writes(file)).ok()?;
        Some(Mutex::new(Late::new(Instant::now())))
    })
    .is_some()
}

fn with(f: impl FnOnce(&mut Late, Instant)) {
    if on() && let Some(Some(late)) = LATE.get() {
        f(&mut late.lock().unwrap_or_else(PoisonError::into_inner), Instant::now());
    }
}

/// A handle on view, or one of which other levels are asked.
pub(super) fn wish(handle: u64, wish: Wish) {
    with(|l, now| l.wish(handle, wish, now));
}

fn wait(handle: u64, f: impl FnOnce(&mut Wait, Instant)) {
    with(|l, now| {
        if let Some(w) = l.waits.get_mut(&handle) {
            f(w, now);
        }
    });
}

/// A reader takes a read of it.
pub(crate) fn read_begins(handle: u64) {
    wait(handle, |w, now| {
        w.marks[0].get_or_insert(now);
        w.reads += 1;
    });
}

/// It was busy so long with the file, and with unpacking.
pub(crate) fn read_took(handle: u64, reading: Duration, unpacking: Duration) {
    wait(handle, |w, now| {
        w.reading += reading;
        w.unpacking += unpacking;
        w.marks[1] = Some(now);
    });
}

/// The list with it is begun.
pub(super) fn list_begins(handle: u64) {
    wait(handle, |w, now| w.marks[2] = Some(now));
}

/// The card has it from this level on.
pub(super) fn on_the_card(handle: u64, there: u32) {
    with(|l, now| l.on_the_card(handle, there, now));
}

/// Nobody has it any more.
pub(super) fn gone(handle: u64) {
    with(|l, now| l.ends(handle, "let go", now));
}

/// How many, how long they took and which part of the time went where.
fn figures(lines: &[Line]) -> String {
    let mut took: Vec<Duration> = lines.iter().filter(|l| l.counts).map(|l| l.took).collect();
    took.sort_unstable();
    let Some(&most) = took.last() else { return "no texture was late".into() };
    let of = |part: usize| took[(took.len() * part / 100).min(took.len() - 1)].as_millis();
    let all: f64 = took.iter().sum::<Duration>().as_secs_f64();
    let share = |n: usize| lines.iter().filter(|l| l.counts).map(|l| l.parts[n]).sum::<Duration>().as_secs_f64() * 100.0 / all;
    format!(
        "{} textures late, half of them over {} ms, 1 of 10 over {}, the longest {}; {:.0} % for a reader, {:.0} being read, {:.0} for the card, {:.0} on it",
        took.len(),
        of(50),
        of(90),
        most.as_millis(),
        share(0),
        share(1),
        share(2),
        share(3),
    )
}

fn writes(mut file: std::fs::File) {
    let _ = writeln!(file, "{HEAD}");
    let (mut lines, mut told) = (Vec::new(), Instant::now());
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let mut new = Vec::new();
        with(|l, now| new = l.take(now));
        let text: String = new.iter().flat_map(|l| [l.text.as_str(), "\n"]).collect();
        let _ = file.write_all(text.as_bytes());
        lines.append(&mut new);
        if told.elapsed() >= REPORTS {
            tracing::info!("viceh-late: {}", figures(&lines));
            lines.clear();
            told = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WISH: Wish = Wish { size: (1024, 512, 1), bytes: 700_000, format: 71, wanted: 0, there: 3 };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_parts_are_the_whole_time_whatever_happened() {
        let t = Instant::now();
        let mut w = Wait::new(WISH, t);
        assert_eq!(w.parts(t + ms(400)), [400, 0, 0, 0].map(ms), "no reader yet");
        w.marks = [100, 300, 310].map(|n| Some(t + ms(n)));
        assert_eq!(w.parts(t + ms(400)), [100, 200, 10, 90].map(ms));
        // Bytes that were there already: no read.
        w.marks = [None, None, Some(t + ms(300))];
        assert_eq!(w.parts(t + ms(400)), [0, 0, 300, 100].map(ms));
        // One of an earlier wish ends after a later mark.
        w.marks = [Some(t + ms(200)), Some(t + ms(390)), Some(t + ms(300))];
        assert_eq!(w.parts(t + ms(400)).iter().sum::<Duration>(), ms(400));
        w.marks = [Some(t + ms(100)), None, None];
        assert_eq!(w.parts(t + ms(400)), [100, 300, 0, 0].map(ms), "it is being read");
    }

    #[test]
    fn only_what_lacks_levels_for_long_is_a_line() {
        let t = Instant::now();
        let mut l = Late::new(t);
        l.wish(1, Wish { there: 1, ..WISH }, t);
        assert!(l.waits.is_empty(), "one level");
        // There in time, one step on the way that is not enough, and one asked for less.
        (1..=4).for_each(|h| l.wish(h, WISH, t));
        l.on_the_card(1, 1, t + ms(299));
        l.on_the_card(2, 2, t + ms(200));
        l.on_the_card(2, 0, t + ms(500));
        l.wish(3, Wish { wanted: 2, ..WISH }, t + ms(400));
        l.wish(4, Wish { there: 0, ..WISH }, t + ms(450));
        let lines = l.take(t + ms(600));
        let ends: Vec<_> = lines.iter().map(|l| l.text.split(',').skip(7).take(4).collect::<Vec<_>>().join(" ")).collect();
        assert_eq!(ends, ["0 3 there 500.0", "0 3 given up 400.0", "0 3 there 450.0"]);
        assert!(lines.iter().all(|l| l.text.split(',').count() == HEAD.split(',').count()));
    }

    #[test]
    fn one_that_never_comes_is_told_once_and_counted_once() {
        let t = Instant::now();
        let mut l = Late::new(t);
        l.wish(1, WISH, t);
        assert!(l.take(t + ms(4_900)).is_empty());
        let mut lines = l.take(t + ms(5_000));
        assert!(lines.len() == 1 && lines[0].text.contains(",still,"));
        assert!(l.take(t + ms(9_000)).is_empty());
        l.ends(1, "let go", t + ms(9_500));
        lines.append(&mut l.take(t + ms(9_600)));
        assert_eq!(lines.len(), 2);
        assert!(figures(&lines).starts_with("1 textures late, half of them over 5000 ms"), "{}", figures(&lines));
        assert!(figures(&lines).ends_with("100 % for a reader, 0 being read, 0 for the card, 0 on it"));
        assert_eq!(figures(&[]), "no texture was late");
    }
}
