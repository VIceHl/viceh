//! The in-game overlays, drawn on the processor: the F9 performance panel
//! ([`perf`]), the F10 settings ([`settings`]) and the notices at the top of
//! the picture ([`notice`]).
//!
//! Each panel is a plain value (a *view*) that its owner fills in. A view
//! says how large it is, draws itself into a [`Picture`] at any scale, and
//! the settings also say what lies under the pointer. Nothing here knows
//! about D3D12, windows, files or the game: `larp-gpu` blends the pictures
//! into the frame and `larp-hle` fills the settings.
//!
//! Lengths are in design units: pixels of a 1280 x 720 picture.

/// The program's name on the panels: in full, and where there is little room. (`larp_core::release` has the same: this crate stands alone.)
pub const NAME: &str = "VIceH";
pub const SHORT: &str = "VIceH";

pub mod canvas;
pub mod geometry;
pub mod icon;
pub mod look;
pub mod notice;
pub mod pad;
pub mod perf;
pub mod settings;
pub mod text;
pub mod theme;
pub mod widgets;

pub use canvas::{Canvas, Picture};
pub use geometry::{Point, Rect, Size};
pub use look::Look;
pub use notice::Notice;
pub use perf::PerfView;
pub use settings::SettingsView;
pub use theme::{Rgb, Theme};

/// The game shows through a panel, blurred, with stronger colours and never too bright or too dark for the text on it. Whoever lays the panel over the
/// picture does that ([`Picture`] has the panel's own colours, and how much they cover). Lengths are in pixels of the panel as it is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// How far the blur goes: its sigma.
    pub blur: f32,
    /// How wide the edge is that bends what lies behind it. Nought: none.
    pub bend: f32,
    /// It lies under dark text, and is light itself.
    pub light: bool,
    /// How round the panel's corners are.
    pub corner: f32,
}

/// A number with its thousands separated: "3,798".
pub fn count(value: u64) -> String {
    let mut digits = value.to_string();
    let mut end = digits.len();
    while end > 3 {
        end -= 3;
        digits.insert(end, ',');
    }
    digits
}

/// What holds the frame rate back, in words, and what helps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limiter {
    /// "GPU is the limit".
    pub headline: String,
    /// The figure behind it: "97% busy".
    pub figure: Option<String>,
    /// What to do: "Turn on frame generation or lower the upscaling mode".
    pub tip: Option<String>,
    /// A problem (memory), not only the current limit.
    pub urgent: bool,
}

/// A key and what it does: "F11", "Dismiss".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyHint {
    pub keys: Vec<String>,
    pub action: String,
}

/// The card's memory in use, against the target the layer aims to stay
/// under (or the budget where there is none).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vram {
    pub used: u64,
    pub target: Option<u64>,
    pub budget: u64,
    /// What holds it, largest first. Drawn as segments of the bar.
    pub pools: Vec<Pool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub name: String,
    pub bytes: u64,
}

#[cfg(test)]
mod name_tests {
    #[test]
    fn the_panels_call_it_by_its_own_name() {
        assert_eq!([super::NAME, super::SHORT], ["VIceH", "VIceH"]);
    }
}
