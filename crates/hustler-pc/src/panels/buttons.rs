//! The Controller tab: which button of a pad does what. The player picks an action and presses the button it is to be on; the options say it the other
//! way round, for each button what it presses, in a set for each kind of seat. (The rules are those of the older program's `settings/menu/change.rs`.)
use std::time::{Duration, Instant};

use hustler_input::remap::{self, COUNT, SETS};

use super::catalog::{ACTIONS, PadAction, Set};
use crate::settings::Shown;

/// So long a row waits for a button.
const WAITS: Duration = Duration::from_secs(5);

/// What is chosen for each button of each set: the button it presses.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layout([[Option<u8>; COUNT]; SETS]);

fn key(options: &[Shown], set: usize, button: usize) -> Option<&Shown> {
    use larp_game::settings::Target;
    let wanted = Target::Controller(remap::option(set, button));
    options.iter().find(|o| o.def.target == wanted)
}

impl Layout {
    pub(super) fn of(options: &[Shown]) -> Layout {
        Layout(std::array::from_fn(|set| {
            std::array::from_fn(|from| {
                let o = key(options, set, from)?;
                let to = o.def.choices[o.pick?].value;
                (1.0..=COUNT as f64).contains(&to).then(|| to.round() as u8 - 1)
            })
        }))
    }

    /// A set in which nothing is chosen does what is chosen on foot.
    fn own(&self, set: usize) -> bool {
        set == 0 || self.0[set].iter().any(Option::is_some)
    }

    fn presses(&self, set: usize) -> [usize; COUNT] {
        let set = if self.own(set) { set } else { 0 };
        std::array::from_fn(|from| self.0[set][from].map_or(from, usize::from))
    }

    fn press(&mut self, set: usize, from: usize, to: usize) {
        self.0[set][from] = (set != 0 || from != to).then_some(to as u8);
    }

    /// From the first change on every seat keeps its own.
    fn keep_apart(&mut self) {
        let foot = self.presses(0);
        for set in 1..SETS {
            if !self.own(set) {
                foot.iter().enumerate().for_each(|(from, &to)| self.press(set, from, to));
            }
        }
    }

    /// `action` is done by button `at` alone. What that did before goes to the buttons that did `action`; and if it did `action` already, those
    /// go back to their own.
    fn moves(&mut self, set: usize, action: usize, at: usize) {
        let presses = self.presses(set);
        let before = presses[at];
        for from in (0..COUNT).filter(|&from| from != at && presses[from] == action) {
            self.press(set, from, if before == action { from } else { before });
        }
        if before != action {
            self.press(set, at, action);
        }
    }

    fn sets(a: &PadAction) -> std::ops::Range<usize> {
        a.set.map_or(0..SETS, |set| set as usize..set as usize + 1)
    }

    /// The buttons an action is on.
    pub(super) fn on(&self, a: &PadAction) -> Vec<u8> {
        let presses = self.presses(Self::sets(a).start);
        (0..COUNT).filter(|&from| presses[from] == a.button).map(|from| from as u8).collect()
    }

    /// It is on another button than its own, or on more.
    pub(super) fn moved(&self, a: &PadAction) -> bool {
        Self::sets(a).any(|set| {
            let presses = self.presses(set);
            (0..COUNT).any(|from| (presses[from] == a.button) != (from == a.button))
        })
    }

    pub(super) fn with(mut self, a: &PadAction, at: usize) -> Layout {
        self.keep_apart();
        Self::sets(a).for_each(|set| self.moves(set, a.button, at));
        self
    }

    /// An action is on its own button again.
    pub(super) fn without(self, a: &PadAction) -> Layout {
        self.with(a, a.button)
    }

    pub(super) fn plain() -> Layout {
        Layout([[None; COUNT]; SETS])
    }

    /// What the options have to be for it to be so from `self` on: each that changes, and its choice.
    pub(super) fn changes(&self, to: &Layout, options: &[Shown]) -> Vec<(&'static str, Option<usize>)> {
        let mut all = Vec::new();
        for (set, from) in (0..SETS).flat_map(|s| (0..COUNT).map(move |b| (s, b))) {
            let next = to.0[set][from];
            if let Some(o) = key(options, set, from).filter(|o| next != self.0[set][from] && o.fixed.is_none()) {
                let value = |n: u8| o.def.choices.iter().position(|c| (c.value - f64::from(n) - 1.0).abs() < 1e-4);
                all.push((o.def.key, next.and_then(value)));
            }
        }
        all
    }
}

pub(super) fn action(at: u8) -> Option<&'static PadAction> {
    // (Drones have no rows here: `catalog::sheets`.)
    ACTIONS.get(usize::from(at)).filter(|a| a.set != Some(Set::Drone))
}

/// A row waits for a button. What was down as it began does not count until it was let go.
pub(super) struct Listening {
    pub(super) row: u8,
    before: u16,
    until: Instant,
}

pub(super) enum Heard {
    Nothing,
    Button(usize),
    TooLate,
}

impl Listening {
    pub(super) fn new(row: u8, now: Instant) -> Listening {
        Listening { row, before: u16::MAX, until: now + WAITS }
    }

    /// `held`: the buttons that are down ([`remap::held`]).
    pub(super) fn hears(&mut self, held: u16, now: Instant) -> Heard {
        self.before &= held;
        match held & !self.before {
            0 if now >= self.until => Heard::TooLate,
            0 => Heard::Nothing,
            new => Heard::Button(new.trailing_zeros() as usize),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(label: &str, set: Set) -> &'static PadAction {
        ACTIONS.iter().find(|a| a.words.label == label && a.set == Some(set)).unwrap()
    }

    #[test]
    fn an_action_moves_and_takes_its_old_button_from_the_new_ones() {
        let jump = named("Jump / Climb", Set::Foot);
        let l = Layout::plain().with(jump, 0);
        assert_eq!((l.on(jump), l.on(named("Sprint / Confirm", Set::Foot))), (vec![0], vec![2]));
        // Driving stays as it was, now by choices of its own.
        let brake = named("Handbrake", Set::Drive);
        assert_eq!((l.on(brake), l.moved(brake), l.moved(jump)), (vec![0], false, true));
        let back = l.without(jump);
        assert!(ACTIONS.iter().all(|a| !back.moved(a)));
    }

    #[test]
    fn a_button_held_from_before_is_none_until_it_is_let_go() {
        let t = Instant::now();
        let mut l = Listening::new(3, t);
        assert!(matches!(l.hears(1, t), Heard::Nothing), "the one that chose the row");
        assert!(matches!(l.hears(1 | 1 << 4, t), Heard::Button(4)));
        let mut l = Listening::new(3, t);
        l.hears(1, t);
        l.hears(0, t);
        assert!(matches!(l.hears(1, t), Heard::Button(0)));
        assert!(matches!(l.hears(0, t + WAITS), Heard::TooLate));
    }
}
