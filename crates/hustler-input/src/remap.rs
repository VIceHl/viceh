//! What each button of a pad presses instead, on foot and in each kind of seat. The rules are the older program's, taken from its source by `build.rs`: only while
//! the player plays, menus and the map get the buttons as they are, and a button keeps what it pressed until it is let go.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use larp_game::settings::ControllerOption;

use crate::menumouse::UiMode;
use crate::pad::{PADS, PadState};

mod edge {
    use crate::pad::*;

    /// The buttons in the menu's order: their bits, then the two triggers.
    pub(super) const BUTTONS: [(u32, bool, bool); 16] = {
        const fn b(bit: u32) -> (u32, bool, bool) {
            (bit, false, false)
        }
        [
            b(A), b(B), b(X), b(Y), b(LEFT_SHOULDER), b(RIGHT_SHOULDER), (0, true, false), (0, false, true), b(LEFT_STICK), b(RIGHT_STICK), b(UP),
            b(DOWN), b(LEFT), b(RIGHT), b(MENU), b(VIEW),
        ]
    };
}

mod options {
    use super::*;

    /// Nobody chose (no number has these bits).
    const NONE: u32 = u32::MAX;
    static CHOSEN: [AtomicU32; ControllerOption::COUNT] = [const { AtomicU32::new(NONE) }; ControllerOption::COUNT];

    pub(super) fn chosen(option: ControllerOption) -> Option<f32> {
        let bits = CHOSEN[option as usize].load(Relaxed);
        (bits != NONE).then(|| f32::from_bits(bits))
    }

    pub(super) fn set(option: ControllerOption, value: Option<f32>) {
        CHOSEN[option as usize].store(value.filter(|v| v.is_finite()).map_or(NONE, f32::to_bits), Relaxed);
    }
}

mod seats {
    /// Where the player sits, in the older program's words. (This program does not tell a drone from an aircraft.)
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    pub(super) enum Seat {
        None,
        Driver,
        BoatDriver,
        AircraftPilot,
        Passenger,
        DronePilot,
    }

    impl From<crate::vehicle::Seat> for Seat {
        fn from(seat: crate::vehicle::Seat) -> Seat {
            use crate::vehicle::Seat as Here;
            match seat {
                Here::None => Seat::None,
                Here::Driver => Seat::Driver,
                Here::BoatDriver => Seat::BoatDriver,
                Here::AircraftPilot => Seat::AircraftPilot,
                Here::Passenger => Seat::Passenger,
            }
        }
    }
}

#[allow(dead_code, clippy::all)]
mod shared {
    include!(concat!(env!("OUT_DIR"), "/shared_remap.rs"));
}

/// How many buttons there are.
pub const COUNT: usize = edge::BUTTONS.len();
/// Sets of choices: on foot, driving, in a boat, flying, with a drone.
pub const SETS: usize = shared::Set::ALL.len();

/// The option that says what button `button` presses in `set`.
pub fn option(set: usize, button: usize) -> ControllerOption {
    shared::Set::ALL[set].options()[button]
}

/// What a button is called.
pub fn name(button: usize) -> &'static str {
    shared::name(button)
}

/// The player's choice for one of [`option`]: a button by its number from one on, or none.
pub fn set(option: ControllerOption, value: Option<f32>) {
    options::set(option, value);
}

/// The buttons that are down, a bit each in their order.
pub fn held(pad: &PadState) -> u16 {
    shared::held(pad)
}

static NOW: Mutex<Option<shared::Remap>> = Mutex::new(None);

/// The pad as the game is to have it. `real`: what is down; `given`: what a panel of ours left of it, none while one is open.
pub(crate) fn applied(real: &PadState, given: Option<PadState>) -> PadState {
    let wanted = shared::wanted(|| shared::Set::of_seat(crate::vehicle::seat().into()));
    let plays = || crate::mouselook::ui_mode() == UiMode::None;
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    now.get_or_insert_with(Default::default).apply(real, given, given.is_none(), plays, &wanted).unwrap_or(PadState::REST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::{A, B, X};

    #[test]
    fn a_button_presses_another_until_it_is_let_go() {
        let pad = |buttons| PadState { buttons, ..PadState::REST };
        let mut remap = shared::Remap::default();
        let mut wanted: [usize; COUNT] = std::array::from_fn(|i| i);
        let mut play = |wanted: &[usize; COUNT], buttons, plays: bool| remap.apply(&pad(buttons), Some(pad(buttons)), false, || plays, wanted).unwrap().buttons;
        assert_eq!(play(&wanted, A, true), A);
        play(&wanted, 0, true);
        // Cross presses square, and square cross.
        (wanted[0], wanted[2]) = (2, 0);
        assert_eq!((play(&wanted, A, true), play(&wanted, A | X, true)), (X, A | X));
        assert_eq!((play(&wanted, 0, true), play(&wanted, X, true)), (0, A));
        play(&wanted, 0, true);
        assert_eq!(play(&wanted, A | B, false), A | B, "in the game's menus everything is itself");
    }

    #[test]
    fn every_set_has_an_option_for_every_button() {
        let mut all: Vec<_> = (0..SETS).flat_map(|s| (0..COUNT).map(move |b| option(s, b) as usize)).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), SETS * COUNT);
        assert_eq!((name(0), option(0, 0) as usize), ("Cross / A", ControllerOption::RemapCross as usize));
    }
}
