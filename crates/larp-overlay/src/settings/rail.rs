//! F10 in a [`Look`]: the pages at the left, the options in the middle, and what is to be said of the chosen one at the right. What lies where is
//! told here for drawing and for the pointer alike.

use super::layout::{DOT_RADIUS, PAD_GAP, PAD_ICON, pad_text};
use super::{Control, Rail, Row, Setting, SettingsView, Target};
use crate::look::Look;
use crate::text::{Face, TextStyle, baseline, fit, measure, wrap};
use crate::widgets::{self, StepperParts};
use crate::{Canvas, Picture, Point, Rect, Rgb, Size, Theme, Vram, icon::Icon};

pub(super) const SIZE: Size = Size::new(1140.0, 700.0);

const SIDE: f32 = 222.0;
const HEAD: f32 = 64.0;
const FOOT: Rect = Rect::new(SIDE, SIZE.height - 54.0, SIZE.width - SIDE, 54.0);
const ASIDE: Rect = Rect::new(SIZE.width - 262.0 + 10.0, HEAD + 8.0, 232.0, FOOT.y - HEAD - 16.0);
const LIST: Rect = Rect::new(SIDE + 14.0, HEAD, SIZE.width - 262.0 - SIDE - 28.0, FOOT.y - HEAD);
const LABEL_X: f32 = LIST.x + 14.0;
/// Where a row's control ends.
const RIGHT: f32 = LIST.right() - 14.0;
const TRACK: Rect = Rect::new(LIST.right() - 2.0, LIST.y, 12.0, LIST.height);
const CLOSE: Rect = Rect::new(SIZE.width - 112.0, 16.0, 96.0, 34.0);
const ROW: f32 = 46.0;
const CONTROL: f32 = 250.0;
const VALUE_WIDTH: f32 = 74.0;
const NOTE_LINE: f32 = 19.0;

const LABEL: TextStyle = TextStyle::new(Face::SemiBold, 15.0);
const VALUE: TextStyle = TextStyle::new(Face::SemiBold, 15.0);
const BODY: TextStyle = TextStyle::new(Face::Regular, 14.5);
const NOTE: TextStyle = TextStyle::new(Face::Regular, 13.5);
const TAG: TextStyle = TextStyle::new(Face::Bold, 11.5);
const RESET: &str = "Back to default";

struct Line {
    top: f32,
    height: f32,
    notes: Vec<String>,
}

pub(super) struct List {
    lines: Vec<Line>,
    pub most: f32,
    scroll: f32,
    /// For each row the one that is to be seen with it: its heading, if it is the first below one.
    with: Vec<usize>,
}

impl List {
    pub fn new(view: &SettingsView) -> Self {
        let (mut top, mut lines, mut with) = (0.0, Vec::with_capacity(view.rows.len()), Vec::with_capacity(view.rows.len()));
        for (i, row) in view.rows.iter().enumerate() {
            let heading_before = i > 0 && matches!(view.rows[i - 1], Row::Heading { .. });
            with.push(if heading_before { with[i - 1] } else { i });
            let (height, notes) = match row {
                Row::Setting(_) => (ROW, Vec::new()),
                Row::Heading { note, major, .. } => {
                    let notes = note.as_deref().map_or(Vec::new(), |n| wrap(n, NOTE, LIST.width - 40.0, 6));
                    let gap = if i == 0 { 0.0 } else if *major { 26.0 } else { 18.0 };
                    top += gap;
                    (30.0 + if notes.is_empty() { 0.0 } else { notes.len() as f32 * NOTE_LINE + 6.0 }, notes)
                }
            };
            lines.push(Line { top, height, notes });
            top += height;
        }
        let most = (top + 14.0 - LIST.height).max(0.0);
        List { lines, most, scroll: view.scroll.clamp(0.0, most), with }
    }

    fn seen(&self) -> impl Iterator<Item = (usize, Rect, &Line)> {
        let place = |l: &Line| Rect::new(LIST.x, LIST.y + l.top - self.scroll, LIST.width - 4.0, l.height);
        self.lines.iter().enumerate().map(move |(i, l)| (i, place(l), l)).filter(|(_, r, _)| r.bottom() > LIST.y && r.y < LIST.bottom())
    }

    pub fn scroll_to(&self, row: usize) -> f32 {
        let Some(line) = self.lines.get(row) else { return self.scroll };
        let top = self.lines[self.with[row]].top - 16.0;
        self.scroll.min(top).max(line.top + line.height + 16.0 - LIST.height).clamp(0.0, self.most)
    }

    fn thumb(&self) -> Option<Rect> {
        let height = (LIST.height * LIST.height / (LIST.height + self.most)).max(24.0);
        (self.most > 0.0).then(|| Rect::new(TRACK.center().x - 2.0, LIST.y + self.scroll / self.most * (LIST.height - height), 4.0, height))
    }

    pub fn scroll_at(&self, at: Point) -> f32 {
        let Some(thumb) = self.thumb() else { return 0.0 };
        ((at.y - LIST.y - thumb.height / 2.0) / (LIST.height - thumb.height)).clamp(0.0, 1.0) * self.most
    }
}

fn page(i: usize) -> Rect {
    Rect::new(12.0, 58.0 + i as f32 * 43.0, SIDE - 24.0, 40.0)
}

pub(super) fn control_rect(control: &Control, middle: f32) -> Rect {
    let place = |right: f32, width: f32, height: f32| Rect::new(right - width, middle - height / 2.0, width, height);
    match control {
        Control::Switch(_) => place(RIGHT, 52.0, 28.0),
        Control::Slider { .. } => place(RIGHT - VALUE_WIDTH, CONTROL - VALUE_WIDTH, 26.0),
        Control::Stepper { .. } | Control::Fixed(_) => place(RIGHT, CONTROL, 38.0),
        Control::Key { text, .. } | Control::Button(text) => place(RIGHT, (measure(text, VALUE) + 30.0).clamp(64.0, CONTROL), 34.0),
        Control::Pad { buttons, look, listening } => {
            let inside = if *listening || buttons.is_empty() {
                measure(pad_text(buttons, *listening), VALUE)
            } else {
                crate::pad::row_width(buttons, *look, PAD_ICON, PAD_GAP)
            };
            place(RIGHT, (inside + 24.0).clamp(64.0, CONTROL), 36.0)
        }
    }
}

struct Aside {
    title: Vec<String>,
    notice: Vec<String>,
    about: Vec<String>,
    /// Where the facts begin, and the button below them.
    facts: f32,
    reset: Option<Rect>,
}

const TITLE_LINE: f32 = 23.0;

impl Aside {
    fn new(view: &SettingsView) -> Self {
        let info = &view.info;
        let title = wrap(&info.title, TextStyle::new(Face::Heading, 18.0), ASIDE.width, 2);
        let notice = wrap(info.notice.as_deref().unwrap_or_default(), BODY, ASIDE.width, 6);
        let room = ASIDE.height - title.len() as f32 * TITLE_LINE - notice.len() as f32 * NOTE_LINE - info.facts.len() as f32 * NOTE_LINE - 170.0;
        let about = wrap(&info.about, BODY, ASIDE.width, (room / NOTE_LINE).max(1.0) as usize);
        let mut y = ASIDE.y + title.len() as f32 * TITLE_LINE + 8.0;
        if !notice.is_empty() {
            y += notice.len() as f32 * NOTE_LINE + 8.0;
        }
        let facts = y + about.len() as f32 * NOTE_LINE + 12.0;
        let below = facts + info.facts.len() as f32 * NOTE_LINE + 12.0;
        let reset = info.reset.then(|| Rect::new(ASIDE.x, below, measure(RESET, VALUE) + 28.0, 36.0));
        Aside { title, notice, about, facts, reset }
    }
}

fn parts(rect: Rect) -> StepperParts {
    widgets::stepper_parts(rect)
}

pub(super) fn target(view: &SettingsView, at: Point) -> Option<Target> {
    if CLOSE.contains(at) {
        return Some(Target::Close);
    }
    if at.x < SIDE {
        return (0..view.tabs.len()).find(|&i| page(i).contains(at)).map(Target::Tab);
    }
    if Aside::new(view).reset.is_some_and(|r| r.contains(at)) {
        return Some(Target::Reset);
    }
    let list = List::new(view);
    if TRACK.contains(at) && list.most > 0.0 {
        return Some(Target::Scrollbar(list.scroll_at(at)));
    }
    if !LIST.contains(at) {
        return None;
    }
    let (i, rect, _) = list.seen().find(|(_, r, _)| r.contains(at))?;
    let Row::Setting(setting) = &view.rows[i] else { return None };
    let control = control_rect(&setting.control, rect.center().y);
    if control.contains(at) {
        match setting.control {
            Control::Stepper { index, count, .. } => {
                let parts = parts(control);
                if index > 0 && parts.previous.contains(at) {
                    return Some(Target::Previous(i));
                }
                if index + 1 < count && parts.next.contains(at) {
                    return Some(Target::Next(i));
                }
            }
            Control::Switch(_) => return Some(Target::Switch(i)),
            Control::Slider { .. } => return Some(Target::Slider(i, widgets::slider_fraction(control, at.x))),
            Control::Key { .. } | Control::Pad { .. } | Control::Button(_) => return Some(Target::Press(i)),
            Control::Fixed(_) => {}
        }
    }
    Some(Target::Row(i))
}

fn text(c: &mut Canvas, x: f32, y: f32, s: &str, style: TextStyle, colour: Rgb) -> f32 {
    c.text(Point::new(x, baseline(y, style)), s, style, colour)
}

fn centred(c: &mut Canvas, rect: Rect, s: &str, style: TextStyle, colour: Rgb) {
    let s = fit(s, style, rect.width);
    text(c, rect.center().x - measure(&s, style) / 2.0, rect.center().y, &s, style, colour);
}

pub(super) fn panel(view: &SettingsView, rail: &Rail, theme: &Theme, scale: f32, percent: u32) -> Picture {
    let theme = &theme.inks(percent);
    let look = rail.look;
    let mut canvas = look.pane(SIZE, theme, scale, percent);
    let c = &mut canvas;
    c.veil(Rect::new(1.25, 1.25, SIDE - 1.25, SIZE.height - 2.5), look.corner() - 1.0, 0.0, None, |_, _| (theme.bg, 0.38));
    c.veil(Rect::new(SIDE, 1.25, 1.0, SIZE.height - 2.5), 0.0, 0.0, None, |_, _| (theme.line_strong, 0.45));
    pages(c, theme, view, rail);
    let title = look.title(24.0);
    text(c, LABEL_X, HEAD / 2.0 + 1.0, view.tabs.get(view.tab).map_or("", String::as_str), title, theme.fg);
    close(c, theme, look, view.hover == Some(Target::Close));
    list(c, theme, view, look);
    aside(c, theme, view, look);
    foot(c, theme, view);
    canvas.finish(look.corner())
}

fn pages(c: &mut Canvas, t: &Theme, view: &SettingsView, rail: &Rail) {
    let look = rail.look;
    widgets::logo(c, t, Point::new(20.0, 17.0), 27.0);
    text(c, 57.0, 31.0, crate::NAME, look.title(21.0), t.fg);
    let skew = if look.slanted { 0.14 } else { 0.0 };
    for (i, name) in view.tabs.iter().enumerate() {
        let (rect, radius) = (page(i), look.radius(12.0, 8.0));
        let mut ink = t.muted;
        let mut icon = t.muted;
        if i == view.tab {
            if look.calm {
                c.veil(rect, radius, skew, None, |_, _| (t.panel.mix(t.accent, 0.22), 0.95));
                c.veil(rect, radius, skew, Some(1.0), |_, _| (t.accent, 0.5));
                (ink, icon) = (t.fg, t.accent);
            } else {
                c.veil(rect, radius, skew, None, |_, _| (t.accent, 1.0));
                (ink, icon) = (t.on_accent, t.on_accent);
            }
        } else if view.hover == Some(Target::Tab(i)) {
            c.veil(rect, radius, skew, None, |_, _| (t.hover, 0.7));
            (ink, icon) = (t.fg, t.fg);
        }
        let y = rect.center().y;
        if let Some(which) = rail.icons.get(i) {
            which.draw(c, Point::new(rect.x + 13.0, y - 9.0), 18.0, icon);
        }
        text(c, rect.x + 43.0, y, name, if i == view.tab { TextStyle::new(Face::Bold, 15.0) } else { LABEL }, ink);
    }
    // The figures stand at the bottom, if the pages leave room for them.
    let mut y = SIZE.height - 24.0;
    if let Some(memory) = &view.vram {
        vram(c, t, look, memory, y);
        y -= 44.0;
    }
    if let Some(fps) = view.fps.filter(|v| v.is_finite() && *v >= 0.0) {
        let graph = Rect::new(24.0, y - 40.0, SIDE - 48.0, 34.0);
        if rail.frames_ms.len() > 1 {
            crate::perf::trace_in(c, t, look, graph, &rail.frames_ms, false);
            y -= 48.0;
        }
        let end = 24.0 + c.text(Point::new(24.0, y), &format!("{fps:.0}"), look.title(31.0), t.fg);
        c.text(Point::new(end + 6.0, y), "FPS", look.word(14.0), t.muted);
    }
}

fn vram(c: &mut Canvas, t: &Theme, look: Look, memory: &Vram, bottom: f32) {
    let limit = memory.target.filter(|&n| n > 0).unwrap_or(memory.budget);
    let gb = |n: u64| n as f64 / (1u64 << 30) as f64;
    let part = memory.used as f32 / limit.max(1) as f32;
    let (x, width) = (24.0, SIDE - 48.0);
    text(c, x, bottom - 22.0, "VRAM", NOTE, t.muted);
    let value = if limit > 0 { format!("{:.1} / {:.1} GB", gb(memory.used), gb(limit)) } else { format!("{:.1} GB", gb(memory.used)) };
    let style = TextStyle::new(Face::SemiBold, 13.5);
    text(c, x + width - measure(&value, style), bottom - 22.0, &value, style, t.fg);
    let heat = if part >= 0.97 { crate::look::Heat::Full } else { crate::look::Heat::Usual };
    look.bar(c, t, Rect::new(x, bottom - 8.0, width, 7.0), part, heat);
}

fn close(c: &mut Canvas, t: &Theme, look: Look, hover: bool) {
    if hover {
        c.veil(CLOSE, look.radius(12.0, 8.0), 0.0, None, |_, _| (t.hover, 0.8));
    }
    let y = CLOSE.center().y;
    let width = text(c, CLOSE.x + 10.0, y, "Close", LABEL, if hover { t.fg } else { t.muted });
    widgets::key_cap(c, t, Point::new(CLOSE.x + 10.0 + width + 8.0, y), "Esc");
}

fn list(c: &mut Canvas, t: &Theme, view: &SettingsView, look: Look) {
    let list = List::new(view);
    c.clipped(LIST, |c| {
        for (i, rect, line) in list.seen() {
            match &view.rows[i] {
                Row::Heading { title, .. } => {
                    text(c, LABEL_X - 4.0, rect.y + 14.0, title, TextStyle::new(Face::Heading, 16.0), t.fg);
                    for (n, note) in line.notes.iter().enumerate() {
                        text(c, LABEL_X - 4.0, rect.y + 34.0 + n as f32 * NOTE_LINE, note, NOTE, t.warn);
                    }
                }
                Row::Setting(setting) => row(c, t, view, look, i, rect, setting),
            }
        }
    });
    if let Some(thumb) = list.thumb() {
        let hover = matches!(view.hover, Some(Target::Scrollbar(_)));
        c.rounded(thumb, 2.0, if hover { t.muted } else { t.line_strong });
    }
}

fn row(c: &mut Canvas, t: &Theme, view: &SettingsView, look: Look, i: usize, rect: Rect, setting: &Setting) {
    let y = rect.center().y;
    let place = Rect::new(rect.x, rect.y + 1.0, rect.width, rect.height - 2.0);
    if view.selected == i {
        c.veil(place, look.radius(14.0, 9.0), 0.0, None, |_, _| (t.hover, 0.62));
        if look.calm {
            c.veil(place, look.radius(14.0, 9.0), 0.0, Some(1.0), |_, _| (t.fg, 0.14));
        } else {
            let skew = if look.slanted { crate::canvas::SLANT } else { 0.0 };
            c.veil(Rect::new(rect.x + 3.0, rect.y + 9.0, 4.0, rect.height - 18.0), 2.0, skew, None, |_, _| (t.accent, 1.0));
        }
    } else if view.hover == Some(Target::Row(i)) {
        c.veil(place, look.radius(14.0, 9.0), 0.0, None, |_, _| (t.hover, 0.3));
    }
    let control = control_rect(&setting.control, y);
    let tag = setting.tag.as_ref().map(|tag| (tag, (measure(&tag.text, TAG) + 14.0).min(140.0)));
    let next_start = tag.is_some_and(|(tag, _)| tag.text == "Next start");
    let taken = if next_start { 26.0 } else { tag.map_or(0.0, |(_, w)| w + 10.0) } + if setting.changed { 14.0 } else { 0.0 };
    let mut x = LABEL_X;
    if setting.changed {
        c.circle(Point::new(x + DOT_RADIUS, y), DOT_RADIUS, t.accent);
        x += 14.0;
    }
    let label = fit(&setting.label, LABEL, control.x - LABEL_X - 12.0 - taken);
    x += text(c, x, y, &label, LABEL, t.fg);
    if next_start {
        Icon::Clock.draw(c, Point::new(x + 9.0, y - 7.5), 15.0, t.warn);
    } else if let Some((tag, width)) = tag {
        let place = Rect::new(x + 10.0, y - 10.0, width, 20.0);
        let (line, ink) = if tag.warn { (t.warn, t.warn) } else { (t.line_strong, t.muted) };
        c.veil(place, look.radius(7.0, 4.0), 0.0, Some(1.0), |_, _| (line, 0.9));
        centred(c, place.inset(4.0), &tag.text, TAG, ink);
    }

    let hover = view.hover;
    let radius = look.radius(12.0, 8.0);
    let ground = |c: &mut Canvas, rect: Rect, lit: bool| c.veil(rect, radius, 0.0, None, |_, _| if lit { (t.hover, 1.0) } else { (t.surface, 0.84) });
    let button = |c: &mut Canvas, label: &str, listening: bool, key: bool| {
        let ink = if listening {
            c.veil(control, radius, 0.0, None, |_, _| (t.accent, 1.0));
            t.on_accent
        } else {
            ground(c, control, hover == Some(Target::Press(i)));
            if key {
                c.veil(control, radius, 0.0, Some(1.0), |_, _| (t.line_strong, 0.9));
            }
            t.fg
        };
        centred(c, Rect::new(control.x + 8.0, control.y, control.width - 16.0, control.height), label, VALUE, ink);
    };
    match &setting.control {
        Control::Stepper { value, index, count } => {
            ground(c, control, false);
            let parts = parts(control);
            let ways = [(parts.previous, *index > 0, -1.0, Target::Previous(i)), (parts.next, index + 1 < *count, 1.0, Target::Next(i))];
            for (part, there, way, what) in ways {
                let lit = there && hover == Some(what);
                if lit {
                    c.veil(part, radius, 0.0, None, |_, _| (t.hover, 1.0));
                }
                let (p, ink) = (part.center(), if !there { t.surface.mix(t.muted, 0.35) } else if lit { t.fg } else { t.muted });
                c.line(&[Point::new(p.x - 1.9 * way, p.y - 4.2), Point::new(p.x + 1.9 * way, p.y), Point::new(p.x - 1.9 * way, p.y + 4.2)], 1.6, ink);
            }
            let pips = (2..=10).contains(count);
            let middle = Rect { height: control.height - if pips { 8.0 } else { 0.0 }, ..parts.value };
            centred(c, middle, value, VALUE, t.fg);
            if pips {
                let (wide, skew) = (14.0, if look.slanted { 0.36 } else { 0.0 });
                let start = control.center().x - (*count as f32 * (wide + 3.0) - 3.0) / 2.0;
                for n in 0..*count {
                    let pip = Rect::new(start + n as f32 * (wide + 3.0), control.bottom() - 9.0, wide, 3.0);
                    c.veil(pip, look.radius(1.5, 1.0), skew, None, |_, _| (if n <= *index { t.accent } else { t.line_strong }, 1.0));
                }
            }
        }
        Control::Switch(on) => {
            if hover == Some(Target::Switch(i)) {
                c.veil(Rect::new(control.x - 3.0, control.y - 3.0, control.width + 6.0, control.height + 6.0), 17.0, 0.0, None, |_, _| (t.hover, 1.0));
            }
            widgets::switch(c, t, control, *on);
        }
        Control::Slider { value, fraction } => {
            widgets::slider(c, t, control, *fraction);
            let value = fit(value, VALUE, VALUE_WIDTH - 12.0);
            text(c, RIGHT - measure(&value, VALUE), y, &value, VALUE, t.fg);
        }
        Control::Key { text, listening } => button(c, text, *listening, true),
        Control::Button(text) => button(c, text, false, false),
        Control::Pad { buttons, look: pad, listening } => {
            button(c, pad_text(buttons, *listening), *listening, true);
            if !*listening && !buttons.is_empty() {
                let wide = crate::pad::row_width(buttons, *pad, PAD_ICON, PAD_GAP);
                crate::pad::draw_row(c, control.center().x - wide / 2.0, y, PAD_ICON, PAD_GAP, buttons, *pad);
            }
        }
        Control::Fixed(value) => centred(c, control, value, VALUE, t.muted),
    }
}

fn aside(c: &mut Canvas, t: &Theme, view: &SettingsView, look: Look) {
    if view.info == Default::default() {
        return;
    }
    let lay = Aside::new(view);
    let mut y = ASIDE.y + TITLE_LINE / 2.0;
    for line in &lay.title {
        text(c, ASIDE.x, y, line, TextStyle::new(Face::Heading, 18.0), t.fg);
        y += TITLE_LINE;
    }
    y += 8.0 - TITLE_LINE / 2.0 + NOTE_LINE / 2.0;
    for line in &lay.notice {
        text(c, ASIDE.x, y, line, BODY, t.warn);
        y += NOTE_LINE;
    }
    if !lay.notice.is_empty() {
        y += 8.0;
    }
    for line in &lay.about {
        text(c, ASIDE.x, y, line, BODY, t.muted);
        y += NOTE_LINE;
    }
    y = lay.facts + NOTE_LINE / 2.0;
    for (name, value) in &view.info.facts {
        let end = ASIDE.x + text(c, ASIDE.x, y, &format!("{name}: "), NOTE, t.muted);
        let bold = TextStyle::new(Face::Bold, NOTE.size);
        text(c, end, y, &fit(value, bold, ASIDE.right() - end), bold, t.fg);
        y += NOTE_LINE;
    }
    if let Some(rect) = lay.reset {
        let lit = view.hover == Some(Target::Reset);
        c.veil(rect, look.radius(12.0, 8.0), 0.0, None, |_, _| if lit { (t.hover, 1.0) } else { (t.surface, 0.84) });
        centred(c, rect, RESET, VALUE, t.fg);
    }
}

fn foot(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    c.veil(Rect::new(FOOT.x + 1.0, FOOT.y, FOOT.width - 2.0, 1.0), 0.0, 0.0, None, |_, _| (t.line_strong, 0.4));
    let y = FOOT.center().y;
    let version = fit(&view.version, NOTE, 180.0);
    let mut end = FOOT.right() - 22.0 - measure(&version, NOTE);
    text(c, end, y, &version, NOTE, t.muted);
    end -= 16.0;
    // What just happened stands where the hints do: it is the more important of the two.
    if let Some(status) = &view.status {
        let s = fit(&status.text, LABEL, end - FOOT.x - 20.0);
        text(c, FOOT.x + 20.0, y, &s, LABEL, if status.problem { t.danger } else { t.fg });
        return;
    }
    let mut x = FOOT.x + 20.0;
    for hint in &view.hints {
        let width = widgets::key_hint_width(hint);
        if x + width > end {
            break;
        }
        widgets::key_hint(c, t, Point::new(x, y), hint);
        x += width + 16.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Info, PadLook, Tag};

    fn page_of(rows: Vec<Row>) -> SettingsView {
        SettingsView {
            rail: Some(Rail { look: Look::MARINA, icons: vec![Icon::Quick, Icon::Panels], frames_ms: vec![16.0; 100] }),
            version: "0.9.2".into(), tabs: vec!["Quick".into(), "Panels".into()], tab: 1, limiter: None, fps: Some(60.0),
            vram: Some(Vram { used: 5, budget: 10, ..Vram::default() }), rows, selected: 1, scroll: 0.0,
            info: Info { title: "Glass".into(), about: "Blurs the game. ".repeat(80), facts: vec![("Applies".into(), "Now".into())], reset: true, ..Info::default() },
            status: None, hints: vec![], hover: None,
        }
    }

    #[test]
    fn the_pointer_finds_what_is_drawn() {
        let setting = |control| Row::Setting(Setting { label: "One with a rather long name for it".into(), control, changed: true, tag: Some(Tag::from("Environment")) });
        let mut rows = vec![Row::Heading { title: "Look".into(), note: Some("Of all of it".into()), major: true }];
        rows.push(setting(Control::Stepper { value: "Two".into(), index: 1, count: 3 }));
        rows.push(setting(Control::Switch(true)));
        rows.push(setting(Control::Slider { value: "40%".into(), fraction: 0.4 }));
        rows.push(setting(Control::Pad { buttons: vec![0], look: PadLook::Xbox, listening: false }));
        rows.push(setting(Control::Button("Reset".into())));
        rows.extend((0..30).map(|_| setting(Control::Fixed("Game".into()))));
        let mut view = page_of(rows);
        let list = List::new(&view);
        let middles: Vec<_> = list.seen().map(|(i, r, _)| (i, r.center())).collect();
        let at = |i: usize, x: f32| view.target(Point::new(x, middles[i].1.y));
        assert_eq!((at(1, RIGHT - CONTROL + 5.0), at(1, RIGHT - 5.0)), (Some(Target::Previous(1)), Some(Target::Next(1))));
        assert_eq!((at(1, LABEL_X), at(2, RIGHT - 20.0), at(4, RIGHT - 20.0), at(5, RIGHT - 20.0)), (Some(Target::Row(1)), Some(Target::Switch(2)), Some(Target::Press(4)), Some(Target::Press(5))));
        assert!(matches!(at(3, RIGHT - VALUE_WIDTH - 60.0), Some(Target::Slider(3, f)) if (0.3..0.9).contains(&f)));
        assert_eq!(view.target(page(0).center()), Some(Target::Tab(0)));
        assert_eq!(view.target(CLOSE.center()), Some(Target::Close));
        let reset = Aside::new(&view).reset.unwrap();
        assert!(reset.bottom() < FOOT.y, "however much there is to say: {reset:?}");
        assert_eq!(view.target(reset.center()), Some(Target::Reset));
        // The last row can be brought into sight, and the first with its heading.
        view.scroll = view.scroll_to(35);
        assert!(view.scroll > 0.0 && view.scroll <= view.scroll_most());
        assert!(List::new(&view).seen().any(|(i, r, _)| i == 35 && r.bottom() <= LIST.bottom()));
        assert_eq!(view.scroll_to(1), 0.0);
        let picture = view.draw_with_opacity(&Theme::VICE, 1.0, 40);
        assert_eq!((picture.width, picture.height), (SIZE.width as u32, SIZE.height as u32));
    }

    #[test]
    fn eight_pages_and_the_figures_have_room_beside_each_other() {
        assert!(page(7).bottom() < SIZE.height - 24.0 - 44.0 - 48.0 - 31.0);
    }
}
