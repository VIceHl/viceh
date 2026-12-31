//! F9 in a [`Look`]: a card with little, a wide one with everything, and a tall one where a wide one has no room.

use super::draw::{left, right};
use super::layout::gb;
use super::{Cpu, FrameWarp, PerfView, graph};
use crate::look::{Heat, Look};
use crate::text::{Face, TextStyle, baseline, measure};
use crate::{Canvas, Limiter, Picture, Point, Rect, Size, Theme, count, widgets};

/// How much room there is for the panel with everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Wide,
    Tall,
}

/// F9 as one line across the picture, or across the whole window with the black bars beside the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub width: f32,
    /// How wide the black bar on each side is, of that. The strip then ends at the window's edge and has no frame of its own.
    pub beside: Option<f32>,
}

impl Strip {
    pub const HEIGHT: f32 = STRIP;

    pub fn corner(self, look: Look) -> f32 {
        if self.beside.is_some() { 0.0 } else { look.corner().min(18.0) }
    }
}

const STRIP: f32 = 58.0;
const SMALL: f32 = 330.0;
const TALL: f32 = 352.0;
const WIDE: f32 = 812.0;
const NAME: TextStyle = TextStyle::new(Face::Regular, 14.0);
const FIGURE: TextStyle = TextStyle::new(Face::Bold, 14.0);
const VALUE: TextStyle = TextStyle::new(Face::Bold, 15.0);
const LINE: f32 = 20.0;
const GAP: f32 = 16.0;

/// A figure and its name: "1% low" "44".
type Fact = (&'static str, String);

struct Row {
    name: &'static str,
    part: f32,
    heat: Heat,
    value: String,
    facts: Vec<Fact>,
}

/// Draws where a canvas is given, and says in either case how high what was drawn is: size and drawing cannot differ.
struct Pen<'a> {
    canvas: Option<&'a mut Canvas>,
    theme: &'a Theme,
    look: Look,
}

impl Pen<'_> {
    fn on(&mut self, draw: impl FnOnce(&mut Canvas, &Theme, Look)) {
        if let Some(canvas) = self.canvas.as_deref_mut() {
            draw(canvas, self.theme, self.look);
        }
    }

    /// Facts one after the other from `x`, `y` (the first line's top), in as many lines as they need; the bottom of the last one.
    fn facts(&mut self, x: f32, y: f32, width: f32, facts: &[Fact]) -> f32 {
        let (mut at, mut middle) = (x, y + LINE / 2.0);
        for (name, figure) in facts {
            let wide = measure(name, NAME) + 5.0 + measure(figure, FIGURE);
            if at > x && at + wide > x + width {
                (at, middle) = (x, middle + LINE);
            }
            self.on(|c, t, _| {
                let end = left(c, at, middle, name, NAME, t.muted);
                left(c, end + 5.0, middle, figure, FIGURE, t.fg);
            });
            at += wide + GAP;
        }
        if facts.is_empty() { y } else { middle + LINE / 2.0 }
    }

    /// The rate, its digits `size` high; the bottom.
    fn rate(&mut self, x: f32, y: f32, size: f32, fps: Option<f32>, width: f32) -> f32 {
        let height = size * 0.74;
        self.on(|c, t, look| {
            let digits = fps.map_or("-".to_owned(), |fps| format!("{:.0}", fps.clamp(0.0, 9999.0)));
            let unit = look.word(17.0);
            let mut style = look.title(size);
            style.size *= ((width - 8.0 - measure("FPS", unit)) / measure(&digits, style)).min(1.0);
            let base = y + height;
            let end = x + c.text(Point::new(x, base), &digits, style, t.fg);
            c.text(Point::new(end + 8.0, base), "FPS", unit, t.muted);
        });
        y + height
    }

    fn chip(&mut self, x: f32, middle: f32, limit: &Limiter) {
        self.on(|c, t, look| look.chip(c, t, Point::new(x, middle), &limit.headline, !limit.urgent));
    }

    fn rule(&mut self, x: f32, y: f32, width: f32) {
        self.on(|c, t, look| look.rule(c, t, x, y, width));
    }
}

impl PerfView {
    pub fn size_in(&self, look: Look, shape: Shape) -> Size {
        let theme = Theme::VICE;
        self.lay(&mut Pen { canvas: None, theme: &theme, look }, shape)
    }

    /// The panel in a look. `percent`: how solid its ground is; the ink follows it. 0: there is none.
    pub fn draw_in(&self, look: Look, shape: Shape, theme: &Theme, scale: f32, percent: u32) -> Picture {
        let theme = theme.inks(percent);
        let mut canvas = look.pane(self.size_in(look, shape), &theme, scale, percent);
        self.lay(&mut Pen { canvas: Some(&mut canvas), theme: &theme, look }, shape);
        canvas.finish(look.corner())
    }

    /// The strip: the rate at the left, what it comes from in the middle, and what holds it back at the right.
    pub fn draw_strip(&self, strip: Strip, look: Look, theme: &Theme, scale: f32, percent: u32) -> Picture {
        let theme = &theme.inks(percent);
        let size = Size::new(strip.width.max(400.0), STRIP);
        let beside = strip.beside.unwrap_or(0.0).clamp(0.0, size.width / 2.0);
        let mut canvas = if strip.beside.is_some() {
            let mut canvas = Canvas::clear(size, scale, theme.panel, percent);
            // Over the black there is nothing to be seen through it.
            for x in [0.0, size.width - beside] {
                canvas.veil(Rect::new(x, 0.0, beside, STRIP), 0.0, 0.0, None, |_, _| (theme.panel, 1.0));
            }
            canvas.veil(Rect::new(0.0, STRIP - 1.5, size.width, 1.5), 0.0, 0.0, None, |_, _| if look.calm { (theme.fg, 0.2) } else { (theme.accent.mix(theme.line_strong, 0.35), 1.0) });
            canvas
        } else {
            look.pane(size, theme, scale, percent)
        };
        let c = &mut canvas;
        let middle = STRIP / 2.0;
        let (number, unit) = (look.title(34.0), look.word(15.0));
        let digits = self.shown().map_or("-".to_owned(), |fps| format!("{:.0}", fps.clamp(0.0, 9999.0)));
        let mut near = Vec::new();
        near.extend(self.frame_facts().into_iter().filter(|f| f.0 == "real FPS"));
        let mut facts: Vec<Fact> = self.lows_facts().into_iter().take(1).chain(self.frame_facts().into_iter().filter(|f| f.0 == "frame")).collect();
        facts.extend(self.rows().into_iter().map(|row| (row.name, row.value)));
        let (name, figure) = (TextStyle::new(Face::Regular, 16.0), TextStyle::new(Face::Bold, 16.0));
        let wide = |f: &Fact| measure(f.0, name) + 6.0 + measure(&f.1, figure);
        let first = 20.0 + 26.0 + 14.0 + measure(&digits, number) + 7.0 + measure("FPS", unit) + near.iter().map(|f| 20.0 + wide(f)).sum::<f32>();
        let chip = self.limiter.as_ref().map(|l| (l, look.chip_width(&l.headline)));
        let write = |c: &mut Canvas, x: f32, f: &Fact| {
            let end = left(c, x, middle, f.0, name, theme.muted);
            left(c, end + 6.0, middle, &f.1, figure, theme.fg)
        };
        widgets::logo(c, theme, Point::new(20.0, middle - 13.0), 26.0);
        let mut x = left(c, 60.0, middle, &digits, number, theme.fg) + 7.0;
        x = left(c, x, middle + 5.0, "FPS", unit, theme.muted);
        for f in &near {
            x = write(c, x + 20.0, f);
        }
        let last = chip.map_or(0.0, |c| c.1 + 20.0);
        if let Some((limit, wide)) = chip {
            look.chip(c, theme, Point::new(size.width - 20.0 - wide, middle), &limit.headline, !limit.urgent);
        }
        // What does not fit is left out, the least important first: the last ones.
        let (from, to) = (first.max(beside) + 24.0, size.width - last.max(beside) - 24.0);
        while facts.iter().map(wide).sum::<f32>() + facts.len().saturating_sub(1) as f32 * 24.0 > to - from && facts.pop().is_some() {}
        let all: f32 = facts.iter().map(wide).sum();
        let gap = ((to - from - all) / (facts.len() + 1) as f32).clamp(24.0, 40.0);
        let whole = all + gap * facts.len().saturating_sub(1) as f32;
        let mut x = ((size.width - whole) / 2.0).clamp(from, (to - whole).max(from));
        for f in &facts {
            x = write(c, x, f) + gap;
        }
        canvas.finish(strip.corner(look))
    }

    fn lay(&self, pen: &mut Pen, shape: Shape) -> Size {
        match (&self.full, shape) {
            (None, _) => self.small(pen),
            (Some(_), Shape::Wide) => self.wide(pen),
            (Some(_), Shape::Tall) => self.tall(pen),
        }
    }

    fn shown(&self) -> Option<f32> {
        self.frame_generation.as_ref().map(|f| f.fps).or(self.fps)
    }

    fn frame_facts(&self) -> Vec<Fact> {
        let real = self.frame_generation.as_ref().and(self.fps).map(|fps| ("real FPS", format!("{fps:.0}")));
        real.into_iter().chain(self.frame_ms.map(|ms| ("frame", format!("{ms:.1} ms")))).collect()
    }

    fn lows_facts(&self) -> Vec<Fact> {
        let Some(lows) = self.lows else { return Vec::new() };
        let rate = |ms: f32| if ms > 0.0 { format!("{:.0}", (1000.0 / ms).min(9999.0)) } else { "-".into() };
        let mut all = vec![("1% low", rate(lows.one_percent_ms)), ("0.1% low", rate(lows.tenth_percent_ms)), ("longest", format!("{:.0} ms", lows.longest_ms))];
        all.extend(self.stutters.map(|n| ("stutters", n.to_string())));
        all
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let Some(full) = self.full.as_deref().or(self.brief.as_deref()) else { return rows };
        let brief = self.full.is_none();
        let limit = self.limiter.as_ref().filter(|l| l.urgent).map_or("", |l| l.headline.as_str());
        let heat = |name: &str| if limit.ends_with(name) { Heat::Hot } else { Heat::Usual };
        let percent = |n: f32| format!("{:.0}%", n.clamp(0.0, 100.0));
        let clock = |n: f32| format!("{n:.0} MHz");
        let size = |bytes: u64| format!("{:.1} GB", gb(bytes));
        let mut push = |name, part: Option<f32>, heat, value: String, facts: Vec<Option<Fact>>| {
            let facts: Vec<_> = facts.into_iter().flatten().collect();
            if part.is_some() || !facts.is_empty() {
                rows.push(Row { name, part: part.unwrap_or(0.0), heat, value, facts });
            }
        };
        let cpu = full.cpu.map(|Cpu { own, pc }| (own, pc));
        push("CPU", cpu.map(|c| c.1 / 100.0), heat("CPU"), cpu.map_or(String::new(), |c| percent(c.1)), vec![
            cpu.map(|c| ("game", percent(c.0))),
            full.busiest_thread.map(|n| ("busiest thread", percent(n))),
            full.cpu_mhz.map(|n| ("clock", clock(n))),
            full.cpu_watts.map(|n| ("power", format!("{n:.0} W"))),
        ]);
        if !brief {
            let part = full.ram.filter(|_| full.ram_total > 0).map(|n| n as f32 / full.ram_total as f32);
            let large = |[used, all]: [u64; 2]| if all > 0 { format!("{:.1} of {:.1} GB", gb(used), gb(all)) } else { "none".into() };
            push("RAM", part.or(full.ram.map(|_| 0.0)), Heat::Usual, full.ram.map_or(String::new(), size), vec![
                full.ram_reserved.map(|n| ("reserved", size(n))),
                full.large_pages.map(|n| ("large pages", large(n))),
            ]);
        }
        let gpu = full.gpu_percent;
        push("GPU", gpu.map(|n| n / 100.0), heat("GPU"), gpu.map_or(String::new(), percent), vec![
            full.gpu_degrees.map(|n| ("temp", format!("{n:.0} °C"))),
            full.gpu_mhz.map(|n| ("clock", clock(n))),
            full.gpu_power.map(|n| ("power", format!("{n:.0}% of limit"))),
        ]);
        if let Some(vram) = &full.vram {
            let limit = vram.target.filter(|&n| n > 0).unwrap_or(vram.budget);
            let part = vram.used as f32 / limit.max(1) as f32;
            let value = if brief || limit == 0 { size(vram.used) } else { format!("{:.1} / {:.1} GB", gb(vram.used), gb(limit)) };
            let heat = if part >= 0.97 { Heat::Full } else { Heat::Usual };
            push("VRAM", Some(part), heat, value, vec![(limit > vram.used).then(|| ("free", size(limit - vram.used)))]);
        }
        rows
    }

    /// What is said below everything else: how the picture is made, and pipelines.
    fn picture_facts(&self) -> Vec<Fact> {
        let mut all = Vec::new();
        if let Some(([w, h], [ow, oh])) = self.render {
            all.push(("draws", format!("{w}×{h}")));
            all.extend(self.upscaler.clone().map(|by| ("with", by)));
            all.push(("output", format!("{ow}×{oh}")));
        }
        if let Some(fg) = &self.frame_generation {
            let by = if fg.backend.is_empty() { "yes" } else { &fg.backend };
            all.push(("generated", format!("{by} {:.0}x", fg.ratio)));
        }
        let Some(full) = self.full.as_deref() else { return all };
        let left = full.pipelines.making.saturating_add(full.pipelines.queued);
        if left > 0 {
            all.push(("shaders left", count(left)));
        } else if full.pipelines.ready > 0 {
            all.push(("shaders ready", count(full.pipelines.ready)));
        }
        if let Some(FrameWarp::Active { input_age_ms, .. }) = &full.frame_warp {
            all.push(("input age", format!("{input_age_ms:.1} ms")));
        }
        all
    }

    fn graph(&self, pen: &mut Pen, rect: Rect, marks: bool) {
        pen.on(|c, t, look| graph::trace_in(c, t, look, rect, &self.frames_ms, marks));
    }

    fn small(&self, pen: &mut Pen) -> Size {
        let (x, width) = (20.0, SMALL - 40.0);
        let chip = self.limiter.as_ref().map(|l| (l, pen.look.chip_width(&l.headline)));
        // Beside the rate if the figure leaves room for it, else below.
        let beside = chip.filter(|c| c.1 <= width - 140.0 && self.shown().is_none_or(|fps| fps < 999.5));
        let room = beside.map_or(width, |c| width - c.1 - 8.0);
        let mut y = pen.rate(x, 20.0, 62.0, self.shown(), room);
        if let Some((limit, wide)) = beside {
            pen.chip(x + width - wide, y - 12.5, limit);
        } else if let Some((limit, _)) = chip {
            pen.chip(x, y + 24.0, limit);
            y += 38.0;
        }
        let real: Vec<_> = self.frame_facts();
        let (real, frame): (Vec<_>, Vec<_>) = real.into_iter().partition(|f| f.0 == "real FPS");
        if !real.is_empty() {
            y = pen.facts(x, y + 9.0, width, &real);
        }
        if self.frames_ms.len() > 1 {
            self.graph(pen, Rect::new(x, y + 12.0, width, 48.0), false);
            y += 60.0;
        }
        let lows = self.lows_facts().into_iter().take(1).chain(frame).collect::<Vec<_>>();
        y = pen.facts(x, y + 5.0, width, &lows);
        let rows = self.rows();
        if !rows.is_empty() {
            y += 9.0;
        }
        for row in &rows {
            let middle = y + 11.0;
            pen.on(|c, t, look| {
                left(c, x, middle, row.name, look.word(15.0), t.fg);
                look.bar(c, t, Rect::new(x + 54.0, middle - 4.5, width - 54.0 - 74.0, 9.0), row.part, row.heat);
                right(c, x + width, middle, &row.value, VALUE, t.fg);
            });
            y += 26.0;
        }
        Size::new(SMALL, y + if rows.is_empty() { 16.0 } else { 11.0 })
    }

    fn tall(&self, pen: &mut Pen) -> Size {
        let (x, width) = (20.0, TALL - 40.0);
        let chip = self.limiter.as_ref().map(|l| (l, pen.look.chip_width(&l.headline)));
        pen.on(|c, t, look| {
            widgets::logo(c, t, Point::new(x, 16.0), 24.0);
            left(c, x + 32.0, 28.0, crate::NAME, look.title(16.0), t.fg);
        });
        let beside = chip.filter(|c| c.1 <= width - 100.0);
        if let Some((limit, wide)) = beside {
            pen.chip(x + width - wide, 28.0, limit);
        }
        let mut y = pen.rate(x, 54.0, 70.0, self.shown(), width);
        if let Some((limit, _)) = chip.filter(|_| beside.is_none()) {
            pen.chip(x, y + 24.0, limit);
            y += 38.0;
        }
        y = pen.facts(x, y + 11.0, width, &self.frame_facts());
        if self.frames_ms.len() > 1 {
            self.graph(pen, Rect::new(x, y + 8.0, width, 58.0), true);
            y += 70.0;
        }
        y = pen.facts(x, y + 2.0, width, &self.lows_facts());
        for row in self.rows() {
            let middle = y + 22.0;
            pen.on(|c, t, look| {
                left(c, x, middle, row.name, look.word(15.0), t.fg);
                right(c, x + width, middle, &row.value, VALUE, t.fg);
                look.bar(c, t, Rect::new(x, middle + 14.0, width, 9.0), row.part, row.heat);
            });
            y = pen.facts(x, middle + 27.0, width, &row.facts);
        }
        let last = self.picture_facts();
        if !last.is_empty() {
            pen.rule(x, y + 13.0, width);
            y = pen.facts(x, y + 21.0, width, &last);
        }
        Size::new(TALL, self.about(pen, x, y, width) + 15.0)
    }

    fn wide(&self, pen: &mut Pen) -> Size {
        const SIDE: f32 = 232.0;
        let (x, width) = (26.0, WIDE - 52.0);
        let mut near = pen.rate(x, 26.0, 88.0, self.shown(), SIDE);
        near = pen.facts(x, near + 13.0, SIDE, &self.frame_facts());
        if let Some(limit) = &self.limiter {
            pen.chip(x, near + 24.0, limit);
            near += 37.0;
        }
        let (gx, gw) = (x + SIDE + 26.0, width - SIDE - 26.0);
        let mut far = 26.0;
        if self.frames_ms.len() > 1 {
            self.graph(pen, Rect::new(gx, far, gw, 94.0), true);
            far += 100.0;
        }
        far = pen.facts(gx, far + 2.0, gw, &self.lows_facts());
        let mut y = near.max(far);
        let rows = self.rows();
        if !rows.is_empty() {
            pen.rule(x, y + 15.0, width);
            y += 25.0;
        }
        for row in &rows {
            let middle = y + LINE / 2.0;
            pen.on(|c, t, look| {
                left(c, x, middle, row.name, look.word(16.0), t.fg);
                look.bar(c, t, Rect::new(x + 66.0, middle - 4.5, 170.0, 9.0), row.part, row.heat);
                right(c, x + 366.0, middle, &row.value, VALUE, t.fg);
            });
            y = pen.facts(x + 392.0, y, width - 392.0, &row.facts).max(y + LINE) + 9.0;
        }
        let last = self.picture_facts();
        if !last.is_empty() {
            pen.rule(x, y + 7.0, width);
            y = pen.facts(x, y + 17.0, width, &last);
        }
        Size::new(WIDE, self.about(pen, x, y, width) + 18.0)
    }

    /// Which build runs, and on what.
    fn about(&self, pen: &mut Pen, x: f32, y: f32, width: f32) -> f32 {
        if self.about.is_empty() {
            return y;
        }
        let middle = y + 21.0;
        let style = TextStyle::new(Face::Regular, 13.0);
        pen.on(|c, t, _| {
            widgets::logo(c, t, Point::new(x, middle - 8.0), 16.0);
            let text = crate::text::fit(&self.about, style, width - 24.0);
            c.text(Point::new(x + 24.0, baseline(middle, style)), &text, style, t.muted);
        });
        middle + 9.0
    }
}
