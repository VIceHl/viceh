//! The panels' second drawing: what makes up a look, and the pieces drawn with it. A look is some switches of its own; a design is a set of them to
//! begin with. The first drawing ([`crate::perf`], [`crate::settings`]) goes on beside it, untouched.

use crate::canvas::{Canvas, SLANT};
use crate::geometry::{Point, Rect, Size};
use crate::text::{self, Face, TextStyle};
use crate::theme::{Rgb, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The picture behind a panel is blurred and dimmed by whoever lays the panel over it, so the panel may be clearer.
    pub glass: bool,
    /// A line of light around a panel, instead of one in the theme's colours.
    pub rim: bool,
    pub round: bool,
    /// Bars, chips and titles lean.
    pub slanted: bool,
    /// The accent is a tint and a line, not a whole area.
    pub calm: bool,
}

const WHITE: Rgb = Rgb::hex(0xffffff);
const BLACK: Rgb = Rgb::hex(0);

impl Look {
    pub const VICEH: Look = Look { glass: false, rim: false, round: false, slanted: true, calm: false };
    pub const MARINA: Look = Look { glass: true, rim: true, round: true, slanted: false, calm: true };

    pub fn corner(self) -> f32 {
        if self.round { 22.0 } else { 8.0 }
    }

    /// The larger or the smaller radius of a piece.
    pub(crate) fn radius(self, round: f32, plain: f32) -> f32 {
        if self.round { round } else { plain }
    }

    /// A title's letters.
    pub(crate) fn title(self, size: f32) -> TextStyle {
        if self.slanted { TextStyle::new(Face::ItalicBlack, size) } else { TextStyle::new(Face::Heading, size) }
    }

    /// A short word's in bold letters.
    pub(crate) fn word(self, size: f32) -> TextStyle {
        if self.slanted { TextStyle::new(Face::ItalicBold, size) } else { TextStyle::new(Face::Bold, size) }
    }

    fn skew(self) -> f32 {
        if self.slanted { SLANT } else { 0.0 }
    }

    /// The least opacity from `percent` on at which the figures and their names can be read whatever the picture is (4.5 to 1).
    pub fn readable(self, theme: &Theme, percent: u32) -> u32 {
        let light = theme.is_light();
        // What may lie behind: anything, or what the glass leaves of it.
        let behind = match (self.glass, light) {
            (false, _) => [BLACK, WHITE],
            (true, false) => [BLACK, Rgb::hex(0x808080)],
            (true, true) => [Rgb::hex(0x6b6b6b), Rgb::hex(0xfafafa)],
        };
        let reads = |percent: u32| {
            let ink = theme.inks(percent);
            behind.into_iter().all(|behind| {
                let ground = behind.mix(theme.panel, percent as f32 / 100.0);
                ink.fg.contrast(ground) >= 4.5 && ink.muted.contrast(ground) >= 4.5
            })
        };
        (percent.min(100)..100).find(|&n| reads(n)).unwrap_or(100)
    }

    /// A panel with nothing on it yet.
    pub(crate) fn pane(self, size: Size, theme: &Theme, scale: f32, percent: u32) -> Canvas {
        let mut canvas = Canvas::clear(size, scale, theme.panel, percent);
        if percent == 0 {
            return canvas;
        }
        let whole = Rect::new(0.0, 0.0, size.width, size.height);
        if self.glass {
            // Light falls on it from above.
            let sheen = Rect::new(0.0, 0.0, size.width, size.height * 0.46);
            canvas.veil(sheen, 0.0, 0.0, None, |_, y| (theme.fg, 0.07 * (1.0 - y)));
            let shade = Rect::new(0.0, size.height - 16.0, size.width, 16.0);
            canvas.veil(shade, 0.0, 0.0, None, |_, y| (BLACK, 0.2 * y));
        }
        let accent = theme.accent;
        let (line, strong) = (theme.fg, theme.line_strong);
        let between = |a: (Rgb, f32), b: (Rgb, f32), t: f32| (a.0.mix(b.0, t), a.1 + (b.1 - a.1) * t);
        if self.rim {
            canvas.veil(whole, self.corner(), 0.0, Some(1.25), |x, y| {
                let t = 0.25 * x + 0.75 * y;
                match t {
                    ..0.22 => between((WHITE, 0.75), (WHITE, 0.24), t / 0.22),
                    ..0.5 => between((WHITE, 0.24), (WHITE, 0.08), (t - 0.22) / 0.28),
                    ..0.78 => between((WHITE, 0.08), (WHITE, 0.22), (t - 0.5) / 0.28),
                    _ => between((WHITE, 0.22), (accent.mix(WHITE, 0.3), 0.7), (t - 0.78) / 0.22),
                }
            });
        } else {
            canvas.veil(whole, self.corner(), 0.0, Some(1.25), |x, y| {
                let t = 0.6 * x + 0.4 * y;
                match t {
                    ..0.28 => between((accent, 1.0), (strong, 0.85), t / 0.28),
                    ..0.65 => between((strong, 0.85), (line, 0.14), (t - 0.28) / 0.37),
                    _ => between((line, 0.14), (accent, 0.6), (t - 0.65) / 0.35),
                }
            });
        }
        canvas
    }

    pub(crate) fn rule(self, canvas: &mut Canvas, theme: &Theme, x: f32, y: f32, width: f32) {
        let rect = Rect::new(x, y, width, 1.0);
        if self.calm {
            canvas.veil(rect, 0.0, 0.0, None, |_, _| (theme.fg, 0.13));
        } else {
            canvas.veil(rect, 0.0, 0.0, None, |x, _| match x {
                ..0.3 => (theme.accent.mix(theme.line_strong, x / 0.3), 0.55),
                _ => (theme.line_strong, 0.55 * (1.0 - (x - 0.3) / 0.7)),
            });
        }
    }

    pub(crate) fn chip_width(self, label: &str) -> f32 {
        text::measure(label, self.word(12.5)) + 24.0
    }

    /// A short remark in a coloured box, its left and middle at `at`. A quiet one is no cause for alarm.
    pub(crate) fn chip(self, canvas: &mut Canvas, theme: &Theme, at: Point, label: &str, quiet: bool) {
        let rect = Rect::new(at.x, at.y - 12.5, self.chip_width(label), 25.0);
        let (radius, skew) = (self.radius(9.0, 5.0), self.skew());
        let ink = if quiet {
            canvas.veil(rect, radius, skew, None, |_, _| (theme.surface, 0.7));
            canvas.veil(rect, radius, skew, Some(1.0), |_, _| (theme.line_strong, 0.7));
            theme.muted
        } else if self.calm {
            canvas.veil(rect, radius, skew, None, |_, _| (theme.panel.mix(theme.accent, 0.24), 1.0));
            canvas.veil(rect, radius, skew, Some(1.0), |_, _| (theme.accent, 0.65));
            theme.fg
        } else {
            canvas.veil(rect, radius, skew, None, |_, _| (theme.accent, 1.0));
            theme.on_accent
        };
        let style = self.word(12.5);
        canvas.text(Point::new(at.x + 12.0, text::baseline(at.y, style)), label, style, ink);
    }

    /// A bar filled to `part`. `hot`: it is what holds the game back; `full`: there is no more.
    pub(crate) fn bar(self, canvas: &mut Canvas, theme: &Theme, rect: Rect, part: f32, how: Heat) {
        let rect = if self.calm { Rect::new(rect.x, rect.y + 1.0, rect.width, rect.height - 2.0) } else { rect };
        let (radius, skew) = (self.radius(rect.height / 2.0, 2.0), self.skew());
        canvas.veil(rect, radius, skew, None, |_, _| (theme.fg, 0.17));
        let colour = match how {
            Heat::Full => theme.warn,
            Heat::Hot => theme.accent,
            Heat::Usual if self.calm => theme.line_strong.mix(theme.fg, 0.55),
            Heat::Usual => theme.line_strong.mix(theme.accent, 0.62),
        };
        let part = if part.is_finite() { part.clamp(0.0, 1.0) } else { 0.0 };
        canvas.veil(Rect { width: rect.width * part, ..rect }, radius, skew, None, |_, _| (colour, 1.0));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heat {
    Usual,
    Hot,
    Full,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_can_be_read_over_any_picture() {
        for name in ["ember-vodka", "obsidian", "paper", "vice", "ocean", "leonida", "sunrise"] {
            let theme = Theme::parse(name);
            let (clear, glass) = (Look::VICEH.readable(&theme, 40), Look::MARINA.readable(&theme, 40));
            assert!((40..=90).contains(&clear), "{name}: {clear}");
            assert!(glass < clear, "{name}: glass lets it be clearer, {glass} and {clear}");
            assert_eq!(Look::VICEH.readable(&theme, 100), 100);
        }
    }

    #[test]
    fn a_pane_is_drawn_at_any_opacity() {
        for look in [Look::VICEH, Look::MARINA] {
            for percent in [0, 1, 40, 100] {
                let mut pane = look.pane(Size::new(120.0, 80.0), &Theme::VICE, 1.3, percent);
                look.chip(&mut pane, &Theme::VICE, Point::new(10.0, 20.0), "Limited by GPU", false);
                look.bar(&mut pane, &Theme::VICE, Rect::new(10.0, 40.0, 80.0, 9.0), f32::NAN, Heat::Hot);
                let picture = pane.finish(look.corner());
                // (Premultiplied: no colour is brighter than it is solid.)
                assert!(picture.pixels.iter().zip(&picture.alpha).all(|(p, &a)| p.iter().all(|&v| v <= a.saturating_add(1))));
            }
        }
    }
}
