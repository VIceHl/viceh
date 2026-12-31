//! What the window before play says and where (`waiting.rs`; the panels in the game are `larp-overlay`'s): words, boxes and columns, measured in the height of its text. Nothing of texels or of Windows.

/// Red, green, blue.
pub(super) type Colour = [u8; 3];

const VICE: larp_overlay::Theme = larp_overlay::Theme::VICE;
pub(super) const GROUND: Colour = VICE.bg.0;
pub(super) const CHOSEN: Colour = VICE.surface.0;
pub(super) const LINE: Colour = VICE.line.0;
pub(super) const EDGE: Colour = VICE.line_strong.0;
pub(super) const TEXT: Colour = VICE.fg.0;
pub(super) const QUIET: Colour = VICE.muted.0;
pub(super) const ACCENT: Colour = VICE.accent.0;
pub(super) const ON_ACCENT: Colour = VICE.on_accent.0;

/// Where words stand in the room they have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Left,
    Middle,
    Right,
}

/// How words look.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct How {
    pub(super) colour: Colour,
    /// How much larger than the panel's text.
    pub(super) em: f32,
    pub(super) bold: bool,
    pub(super) side: Side,
    /// They go on in the next line. (Otherwise they are one line in the middle of their room, cut off where it ends.)
    pub(super) wrap: bool,
}

impl How {
    pub(super) const fn of(colour: Colour) -> How {
        How { colour, em: 1.0, bold: false, side: Side::Left, wrap: false }
    }

    pub(super) const fn em(self, em: f32) -> How {
        How { em, ..self }
    }

    pub(super) const fn bold(self) -> How {
        How { bold: true, ..self }
    }

    pub(super) const fn at(self, side: Side) -> How {
        How { side, ..self }
    }

    pub(super) const fn wrap(self) -> How {
        How { wrap: true, ..self }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Mark {
    Box { at: [f32; 2], size: [f32; 2], colour: Colour },
    Words { at: [f32; 2], size: [f32; 2], text: String, how: How },
    /// The mark, the name and the version in this colour, drawn as the panels in the game have them.
    Head { at: [f32; 2], size: [f32; 2], version: Colour },
}

/// How much a panel covers of the picture under it.
const COVERS: f32 = 0.94;

/// A panel. (Boxes and columns lie in the order they were put there; words lie over all of them.)
#[derive(Clone, Debug, Default)]
pub(super) struct Page {
    pub(super) size: [f32; 2],
    pub(super) covers: f32,
    pub(super) marks: Vec<Mark>,
}

impl Page {
    pub(super) fn wide(width: f32) -> Page {
        Page { size: [width, 0.0], covers: COVERS, marks: Vec::new() }
    }

    /// Room as high as this below what there is: where it begins.
    pub(super) fn more(&mut self, height: f32) -> f32 {
        let y = self.size[1];
        self.size[1] += height;
        y
    }

    pub(super) fn fill(&mut self, at: [f32; 2], size: [f32; 2], colour: Colour) {
        self.marks.push(Mark::Box { at, size, colour });
    }

    pub(super) fn words(&mut self, at: [f32; 2], size: [f32; 2], text: impl Into<String>, how: How) {
        self.marks.push(Mark::Words { at, size, text: text.into(), how });
    }

    pub(super) fn head(&mut self, at: [f32; 2], size: [f32; 2], version: Colour) {
        self.marks.push(Mark::Head { at, size, version });
    }

    /// All words on it, for tests.
    #[cfg(test)]
    pub(super) fn text(&self) -> Vec<&str> {
        let words = |m| match m {
            &Mark::Words { ref text, .. } => vec![text.as_str()],
            Mark::Head { .. } => vec![larp_core::release::NAME, larp_core::release::VERSION],
            Mark::Box { .. } => vec![],
        };
        self.marks.iter().flat_map(words).collect()
    }
}
