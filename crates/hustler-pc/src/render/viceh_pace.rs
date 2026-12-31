//! viceh-pace: when the pictures of a pair are shown, if one was made between two of the game's.
//!
//! What a window shows comes from a queue of the card's, behind all that was given to the same queue before. On the game's own queue the second picture of
//! a pair stood behind whatever the game had sent of its next frame by then, and the first behind the work that made it: the processor's clock
//! said that they were half a frame apart, and the screen did not show them so.
//!
//! So a window with pairs has a queue of its own, which goes before the game's. A pair is copied and made on the game's queue; a thread waits until
//! the card is through with that, shows the first picture in step with the pairs before, and the second one half a frame after it
//! ([`Pairs`], [`Step`]). There are two sets of copies, so that the next pair can be made while one is shown. If the game is two pairs ahead, it
//! waits.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// So many sets of copies there are.
pub(super) const SETS: usize = 2;

/// Pictures that wait to be shown: the made one, if there is one, and the game's.
pub(super) struct Pair<L> {
    /// The set of copies they lie in, and what the game's queue comes to when they are there.
    pub(super) set: usize,
    pub(super) there: u64,
    pub(super) made: Option<L>,
    pub(super) own: L,
    /// The number of the game's frame.
    pub(super) frame: u64,
    /// When the next picture of it is shown, once that is known.
    pub(super) due: Option<Instant>,
}

/// The pairs under way, the oldest first.
pub(super) struct Pairs<L> {
    pub(super) all: VecDeque<Pair<L>>,
    /// The set the next one gets, and up to where the window's queue has to be before it may be written.
    pub(super) next: usize,
    pub(super) read: [u64; SETS],
}

impl<L> Default for Pairs<L> {
    fn default() -> Self {
        Pairs { all: VecDeque::new(), next: 0, read: [0; SETS] }
    }
}

impl<L> Pairs<L> {
    /// The next pair has no set yet: one that is still to be shown lies in it.
    pub(super) fn full(&self) -> bool {
        self.all.iter().any(|p| p.set == self.next)
    }

    pub(super) fn add(&mut self, pair: Pair<L>) {
        self.next = (pair.set + 1) % SETS;
        self.all.push_back(pair);
    }
}

/// The step the pictures are shown in.
#[derive(Default)]
pub(super) struct Step {
    last: Option<Instant>,
    /// How long a frame of the game's takes, about.
    pub(super) frame: Option<Duration>,
    /// When the game's own picture was shown last.
    own: Option<Instant>,
}

impl Step {
    /// A frame of the game's is there, after it was `held` here. How long after the last one; none: the last was none of the same row.
    /// (What it was held is none of its own time. Counted with it, the pictures would be shown as slowly as they made the game, for good.)
    pub(super) fn comes(&mut self, now: Instant, held: Duration) -> Option<Duration> {
        const APART: Duration = Duration::from_millis(100);
        let since = now.saturating_duration_since(self.last.replace(now)?);
        if since > APART {
            (self.frame, self.own) = (None, None);
            return None;
        }
        let one = since.saturating_sub(held).max(Duration::from_millis(4));
        // (A single long frame moves it little; a new rate is reached within some ten.)
        self.frame = Some(self.frame.map_or(one, |f| (f * 7 + one) / 8));
        Some(since)
    }

    /// The first picture of a pair can be shown from `now` on: when it is. Half a frame after the one before it, or at once if that is over. Where pairs
    /// pile up it is a little sooner each time, until there is one in hand and no more.
    pub(super) fn first(&mut self, now: Instant) -> Instant {
        let Some((half, before)) = self.frame.map(|f| f / 2).zip(self.own) else { return now };
        let next = before + half;
        if next <= now {
            return now;
        }
        let ahead = next - now;
        let sooner = if ahead > half / 2 { half / 16 } else { Duration::ZERO };
        now + ahead.min(half) - sooner
    }

    /// The first picture was shown `at`: when the second one is.
    pub(super) fn second(&self, at: Instant) -> Instant {
        at + self.frame.unwrap_or_default() / 2
    }

    /// The game's own picture was shown `at`, whether there was another before it or not.
    pub(super) fn shown(&mut self, at: Instant) {
        self.own = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn pictures_come_half_a_frame_apart_though_frames_do_not() {
        let (t, mut s) = (Instant::now(), Step::default());
        assert_eq!((s.comes(t, MS(0)), s.first(t)), (None, t), "nobody knows yet how long a frame takes");
        s.shown(t);
        // Frames of 20 ms that come up to 3 ms early or late, each made 2 ms later.
        let mut shown = Vec::new();
        for (n, off) in [0i64, 3, -2, 1, -3, 2, 0, -1, 3, -3, 0, 2].into_iter().cycle().take(120).enumerate() {
            let at = t + Duration::from_micros((20_000 * (n as i64 + 1) + off * 1000) as u64);
            s.comes(at, MS(0));
            let first = s.first(at + MS(2));
            assert!(first >= at + MS(2), "not before it is made");
            let second = s.second(first);
            s.shown(second);
            shown.extend([first, second]);
        }
        let apart: Vec<_> = shown.windows(2).skip(60).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect();
        assert!(apart.iter().all(|&ms| (6.0..14.0).contains(&ms)), "{apart:?}");
        let mean = apart.iter().sum::<f64>() / apart.len() as f64;
        let off = apart.iter().map(|ms| (ms - mean).abs()).sum::<f64>() / apart.len() as f64;
        assert!((9.5..10.5).contains(&mean) && off < 1.5, "{mean} {off}");
    }

    #[test]
    fn a_game_that_was_held_gets_its_own_rate_back() {
        // It makes a frame in 20 ms, and has to wait until one of two sets of copies is free. The step begins with 40.
        let (t, mut s) = (Instant::now(), Step { frame: Some(MS(40)), ..Step::default() });
        let (mut made, mut shown) = (t, Vec::<Instant>::new());
        for n in 0..200 {
            let wants = made + MS(20);
            let at = if n >= SETS { wants.max(shown[n - SETS]) } else { wants };
            s.comes(at, at - wants);
            let first = s.first(at + MS(2));
            let second = s.second(first);
            s.shown(second);
            shown.push(second);
            made = at;
        }
        let one = (shown[199] - shown[99]).as_secs_f64() * 10.0;
        assert!((19.5..20.5).contains(&one), "{one} ms a frame");
    }

    #[test]
    fn a_pause_begins_a_new_row() {
        let (t, mut s) = (Instant::now(), Step::default());
        s.comes(t, MS(0));
        s.comes(t + MS(16), MS(0));
        s.shown(t + MS(16));
        assert_eq!((s.comes(t + MS(500), MS(0)), s.frame, s.first(t + MS(500))), (None, None, t + MS(500)));
    }

    #[test]
    fn a_set_is_not_written_while_it_is_to_be_shown() {
        let mut pairs = Pairs::default();
        for set in 0..SETS {
            assert!(!pairs.full() && pairs.next == set);
            pairs.add(Pair { set, there: 1, made: None, own: (), frame: 1, due: None });
        }
        assert!(pairs.full());
        pairs.all.pop_front();
        assert!(!pairs.full());
    }
}
