//! How a pad's sticks answer, as the player wants it (`left_stick_sensitivity` and its like). The older program's `gameinput/sticks.rs` is where the curve comes
//! from. It acts on the stick's distance from rest and leaves its direction alone. Only pads: what keys and the mouse do to a stick comes later, and
//! menus, the map and wheels get the whole way of the stick, or part of them could not be reached.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use larp_game::settings::Stick;

use crate::menumouse::UiMode;
use crate::mouselook::ui_mode;
use crate::pad::PadState;

struct Answer {
    percent: AtomicU32,
    quadratic: AtomicBool,
}

impl Answer {
    const fn plain() -> Answer {
        Answer { percent: AtomicU32::new(100), quadratic: AtomicBool::new(false) }
    }

    fn of(&self, x: f32, y: f32) -> (f32, f32) {
        let (percent, quadratic) = (self.percent.load(Relaxed), self.quadratic.load(Relaxed));
        let far = x.hypot(y);
        if (percent, quadratic) == (100, false) || far == 0.0 || !far.is_finite() {
            return (x, y);
        }
        // (Most pads go beyond 1 on the diagonals. That is the whole way, too.)
        let pushed = far.min(1.0);
        let eased = if quadratic { pushed * pushed } else { pushed };
        let scale = (eased * percent as f32 / 100.0).min(1.0) / pushed;
        (x * scale, y * scale)
    }
}

static LEFT: Answer = Answer::plain();
static RIGHT: Answer = Answer::plain();

fn answer(stick: Stick) -> &'static Answer {
    match stick {
        Stick::Left => &LEFT,
        Stick::Right => &RIGHT,
    }
}

/// How much of its way a stick has; 1 leaves it as it is.
pub fn set_sensitivity(stick: Stick, part: f64) {
    answer(stick).percent.store((part.clamp(0.0, 4.0) * 100.0).round() as u32, Relaxed);
}

/// Whether it moves less near its rest.
pub fn set_quadratic(stick: Stick, on: bool) {
    answer(stick).quadratic.store(on, Relaxed);
}

/// The pad as the game is to have it.
pub(crate) fn shaped(pad: PadState) -> PadState {
    if ui_mode() == UiMode::None { with(pad, &LEFT, &RIGHT) } else { pad }
}

fn with(mut pad: PadState, left: &Answer, right: &Answer) -> PadState {
    (pad.left_x, pad.left_y) = left.of(pad.left_x, pad.left_y);
    (pad.right_x, pad.right_y) = right.of(pad.right_x, pad.right_y);
    pad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_keeps_its_direction_and_answers_as_asked() {
        let (plain, weak, soft) = (Answer::plain(), Answer::plain(), Answer::plain());
        weak.percent.store(50, Relaxed);
        soft.quadratic.store(true, Relaxed);
        let near = |a: (f32, f32), b: (f32, f32)| assert!((a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5, "{a:?} {b:?}");
        assert_eq!(plain.of(0.3, -0.7), (0.3, -0.7));
        near(weak.of(0.6, -0.8), (0.3, -0.4));
        near(soft.of(0.5, 0.0), (0.25, 0.0));
        near(soft.of(-1.0, 0.0), (-1.0, 0.0));
        near(soft.of(0.9, 0.9), (0.9, 0.9));
        assert_eq!(soft.of(0.0, 0.0), (0.0, 0.0));
        let pad = with(PadState { left_x: 1.0, right_y: 0.5, ..PadState::REST }, &weak, &soft);
        assert_eq!((pad.left_x, pad.right_y), (0.5, 0.25));
    }
}
