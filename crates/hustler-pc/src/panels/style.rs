//! How the panels look, as the options have it: a design, and what the player changed of it. All of it counts at once.
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

use larp_overlay::{Glass, Look, Theme};

use super::colours::Colours;
use crate::settings::ours::{OF_A_DESIGN, usual_in};

pub(super) const CLASSIC: u32 = 2;
/// Nobody chose: it is the design's.
const DESIGNS: i32 = -1;

static DESIGN: AtomicU32 = AtomicU32::new(0);
/// What the player chose of [`OF_A_DESIGN`]; the opacity in percent.
static CHOSEN: [AtomicI32; OF_A_DESIGN.len()] = [const { AtomicI32::new(DESIGNS) }; OF_A_DESIGN.len()];
static THEME: AtomicU32 = AtomicU32::new(0);
static READABLE: AtomicU32 = AtomicU32::new(1);
static F9_OPACITY: AtomicU32 = AtomicU32::new(40);
static F9_PLACE: AtomicU32 = AtomicU32::new(0);
static F9_SIMPLE: AtomicU32 = AtomicU32::new(0);
static F9_BAR_INSIDE: AtomicU32 = AtomicU32::new(0);

pub(super) fn design() -> u32 {
    DESIGN.load(Relaxed)
}

/// An option that every design has a value for. None: nobody chose.
pub(super) fn chosen(key: &str, value: Option<f64>) {
    let Some(at) = OF_A_DESIGN.iter().position(|k| *k == key) else { return };
    let number = value.map_or(DESIGNS, |v| if key == "overlay_opacity" { (v * 100.0).round() as i32 } else { v as i32 });
    CHOSEN[at].store(number, Relaxed);
}

/// Another option of how they look; false: it is none.
pub(super) fn hears(key: &str, value: f64) -> bool {
    let (to, number) = match key {
        "panel_design" => (&DESIGN, value),
        "panel_theme" => (&THEME, value),
        "panel_readable" => (&READABLE, value),
        "f9_opacity" => (&F9_OPACITY, value * 100.0),
        "f9_place" => (&F9_PLACE, value),
        "f9_simple" => (&F9_SIMPLE, value),
        "f9_bar_inside" => (&F9_BAR_INSIDE, value),
        _ => return false,
    };
    to.store(number.round().clamp(0.0, 1000.0) as u32, Relaxed);
    true
}

/// All of it at one moment.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Style {
    /// None: the panels are drawn as they were before there were looks.
    pub(super) look: Option<Look>,
    blur: u32,
    bend: bool,
    /// How solid the menu and the notices are, and the figures, in percent.
    pub(super) covers: u32,
    pub(super) f9_covers: u32,
    readable: bool,
    /// The figures stay over the picture; few of them are one line; that line ends where the picture does.
    pub(super) f9_over: bool,
    pub(super) f9_bar: bool,
    pub(super) f9_bar_inside: bool,
    theme: u32,
}

impl Style {
    pub(super) fn now() -> Style {
        let design = design();
        let of = |key: &str| -> i32 {
            let at = OF_A_DESIGN.iter().position(|k| *k == key).unwrap_or_default();
            match CHOSEN[at].load(Relaxed) {
                DESIGNS => match usual_in(design, key).unwrap_or_default() {
                    "on" | "medium" => 1,
                    "high" => 2,
                    text => text.trim_end_matches('%').parse().unwrap_or(0),
                },
                chosen => chosen,
            }
        };
        let on = |key| of(key) != 0;
        let flag = |of: &AtomicU32| of.load(Relaxed) != 0;
        let look = Look { glass: on("panel_glass"), rim: on("panel_rim"), round: on("panel_round"), slanted: on("panel_slant"), calm: on("panel_calm") };
        Style {
            look: (design != CLASSIC).then_some(look),
            blur: of("panel_blur").clamp(0, 2) as u32,
            bend: on("panel_bend"),
            covers: of("overlay_opacity").clamp(40, 100) as u32,
            f9_covers: F9_OPACITY.load(Relaxed).min(100),
            readable: flag(&READABLE),
            f9_over: flag(&F9_PLACE),
            f9_bar: flag(&F9_SIMPLE),
            f9_bar_inside: flag(&F9_BAR_INSIDE),
            theme: THEME.load(Relaxed),
        }
    }

    /// The opacity a panel gets that is to have `percent`.
    pub(super) fn solid(&self, look: Look, theme: &Theme, percent: u32) -> u32 {
        if self.readable { look.readable(theme, percent) } else { percent }
    }

    /// What the renderer makes of the picture behind a panel drawn `scale` times as large as designed, `height` being the window's.
    pub(super) fn glass(&self, look: Look, theme: &Theme, corner: f32, scale: f32, height: u32) -> Option<Glass> {
        let unit = height as f32 / 1440.0;
        look.glass.then(|| Glass {
            blur: [8.0, 16.0, 28.0][self.blur as usize] * unit,
            bend: if self.bend { 36.0 * unit } else { 0.0 },
            light: theme.is_light(),
            corner: corner * scale,
        })
    }

    /// The colours, for whoever draws them on a panel that covers so much (in percent): the launcher's, or those chosen for the panels alone.
    pub(super) fn theme(&self, launchers: &Colours, covers: u32) -> Theme {
        self.own_theme().map_or_else(|| launchers.theme(covers), |theme| theme.for_opacity(covers))
    }

    fn own_theme(&self) -> Option<Theme> {
        let name = *["vice", "ember-vodka", "obsidian", "paper", "ocean", "leonida", "sunrise"].get((self.theme as usize).checked_sub(1)?)?;
        Some(Theme::parse(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_design_gives_what_the_player_did_not_choose() {
        // (One test alone touches them.)
        hears("panel_design", 0.0);
        assert_eq!(Style::now().look, Some(Look::VICEH));
        hears("panel_design", 1.0);
        let marina = Style::now();
        assert_eq!((marina.look, marina.covers), (Some(Look::MARINA), 60));
        let glass = marina.glass(Look::MARINA, &Theme::VICE, 22.0, 1.5, 1440).unwrap();
        assert_eq!((glass.blur, glass.bend, glass.light, glass.corner), (16.0, 36.0, false, 33.0));
        chosen("panel_glass", Some(0.0));
        chosen("overlay_opacity", Some(0.8));
        let own = Style::now();
        assert_eq!((own.look, own.covers), (Some(Look { glass: false, ..Look::MARINA }), 80));
        assert!(own.glass(own.look.unwrap(), &Theme::VICE, 22.0, 1.0, 1440).is_none());
        chosen("panel_glass", None);
        chosen("overlay_opacity", None);
        hears("panel_design", 2.0);
        assert_eq!((Style::now().look, Style::now().covers), (None, 100));
        hears("panel_theme", 7.0);
        assert_eq!(Style::now().own_theme(), Some(Theme::SUNRISE));
        hears("panel_theme", 0.0);
        hears("panel_design", 0.0);
        assert!(Style::now().own_theme().is_none() && !hears("menu_scale", 1.0));
    }
}
