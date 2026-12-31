//! Panels of ours over the picture (`docs/PC_RENDER.md`, "Panels"): how the game runs (F9) and the player's settings (F10). They look as the older program's do:
//! `larp-overlay` draws them, and it knows nothing of Direct3D, of windows or of the game.
//!
//! A thread of its own has them. It hears the keys and the mouse from the window, reads the pads while the menu is open, does what the player wants,
//! and paints a panel anew when something on it has changed. The renderer asks with every picture what lies over it: a look at one number as long as
//! nothing does.
mod buttons;
mod catalog;
mod colours;
mod controls;
mod figures;
mod gauge;
mod load;
mod menu;
mod page;
mod paint;
mod pointer;
mod power;
mod style;
pub(crate) mod waiting;

pub use waiting::Collection;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use hustler_input::{mnk, pad};
use larp_overlay::perf::{Shape, Strip};
use larp_overlay::{Glass, Picture, Point, Size};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP};

use crate::{render, settings};
use colours::Colours;
use figures::{Figures, Which};
use load::Load;
use menu::{Bind, Do, Hands, Head, Menu, Mouse};
use style::Style;

/// A panel as it lies over a picture.
pub(crate) struct Pane {
    /// Its upper left corner in the picture.
    pub(crate) at: [u32; 2],
    pub(crate) size: [u32; 2],
    /// Row by row: blue in the lowest byte, green, red, and how much it covers. The colours are multiplied by that.
    pub(crate) texels: Vec<u32>,
    /// The picture behind it is to be seen as through glass.
    pub(crate) glass: Option<Glass>,
}

/// The menu is open.
static OPEN: AtomicBool = AtomicBool::new(false);
/// A control of the menu waits for a key.
static LISTENS: AtomicBool = AtomicBool::new(false);
/// How much there is of the figures: none, how fast the game runs, all.
static FIGURES: AtomicU8 = AtomicU8::new(0);
/// The size of the pictures the panels lie over: width, height.
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// Something lies over them.
static ANY: AtomicBool = AtomicBool::new(false);
static PANES: Mutex<Vec<Arc<Pane>>> = Mutex::new(Vec::new());
static THREAD: OnceLock<Sender<Event>> = OnceLock::new();

/// The keys: of the menu, of the figures, and of the view through the eyes of the person played. Nought: there is none.
static MENU_KEY: AtomicU8 = AtomicU8::new(0x79);
static FIGURES_KEY: AtomicU8 = AtomicU8::new(0x78);
static FIRST_PERSON_KEY: AtomicU8 = AtomicU8::new(0x76);
/// The figures' corner (0 upper left, 1 upper right, 2 lower left, 3 lower right), their size and the menu's, in percent.
static CORNER: AtomicU32 = AtomicU32::new(1);
static FIGURES_SIZE: AtomicU32 = AtomicU32::new(100);
static MENU_SIZE: AtomicU32 = AtomicU32::new(100);
/// Which figures the full panel shows ([`Which`]), and which of them this PC was asked for in vain.
static SHOWN: AtomicU32 = AtomicU32::new(0);
static ABSENT: AtomicU32 = AtomicU32::new(0);

/// What the thread hears of.
enum Event {
    /// The menu was opened or closed, there are more or fewer figures, the picture has another size, or an option of the panels another value.
    Changed,
    /// A key went down while the menu is open; again and again as long as it is held.
    Key { vk: u8, again: bool },
    /// The mouse did something while the menu is open. Where: which part of the picture's width and height.
    Mouse(Mouse, [f32; 2]),
    /// The key for the figures.
    Figures,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(event: Event) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(event);
    }
}

/// An option of the panels has this value.
pub(crate) fn hears(key: &str, value: Option<f64>) {
    let Some(value) = value else { return };
    let percent = (value * 100.0).round().clamp(0.0, 1000.0) as u32;
    match key {
        "menu_key" => MENU_KEY.store(value as u8, Relaxed),
        "panel_key" => FIGURES_KEY.store(value as u8, Relaxed),
        "first_person_key" => FIRST_PERSON_KEY.store(value as u8, Relaxed),
        "perf_overlay" => FIGURES.store((value as u8).min(2), Relaxed),
        "panel_position" => CORNER.store(value as u32, Relaxed),
        "panel_scale" => FIGURES_SIZE.store(percent.clamp(50, 250), Relaxed),
        "menu_scale" => MENU_SIZE.store(percent.clamp(75, 115), Relaxed),
        _ if style::hears(key, value) => {}
        _ => match Which::of(key) {
            Some(Which(bit)) if value != 0.0 => _ = SHOWN.fetch_or(bit, Relaxed),
            Some(Which(bit)) => _ = SHOWN.fetch_and(!bit, Relaxed),
            None => return,
        },
    }
    tell(Event::Changed);
}

/// An option that every design has a value for; none: nobody chose.
pub(crate) fn look_hears(key: &str, value: Option<f64>) {
    style::chosen(key, value);
    tell(Event::Changed);
}

/// The design the panels have, by the number of its option.
pub(crate) fn design() -> u32 {
    style::design()
}

/// Whether this PC does not give the figure of this option. Known once it was asked for: what is off is not looked for.
pub(crate) fn absent(key: &str) -> bool {
    Which::of(key).is_some_and(|Which(bit)| ABSENT.load(Relaxed) & bit != 0)
}

/// The key that changes to the view through the eyes of the person played; none: the player has none.
pub(crate) fn first_person_key() -> Option<usize> {
    Some(FIRST_PERSON_KEY.load(Relaxed)).filter(|&vk| vk != 0).map(usize::from)
}

/// Begins the thread that has the panels. Without it there are none, and the game runs as well.
pub fn install(data: &Path) {
    let (say, heard) = channel();
    // (The launcher says there which colours it has.)
    let colours = Colours::new(data, &std::env::var("LARP_OVERLAY_THEME").unwrap_or_default());
    match std::thread::Builder::new().name("pc-panels".into()).spawn(move || Panels::new(colours).run(&heard)) {
        Ok(_) => _ = THREAD.set(say),
        Err(e) => tracing::warn!("panels: there are none: {e}"),
    }
    if FIGURES.load(Relaxed) > 0 {
        tell(Event::Changed);
    }
}

/// The menu is open: pads, keys and the mouse are its own.
pub fn open() -> bool {
    OPEN.load(Relaxed)
}

/// What lies over a window whose buffer has this size.
pub(crate) fn over(size: [u32; 2]) -> Vec<Arc<Pane>> {
    let picture = u64::from(size[0]) << 32 | u64::from(size[1]);
    if PICTURE.load(Relaxed) != picture {
        PICTURE.store(picture, Relaxed);
        tell(Event::Changed);
    }
    if ANY.load(Acquire) { lock(&PANES).clone() } else { Vec::new() }
}

/// A message for the game's window. True: it was for a panel, and Windows has nothing more to do with it.
pub(crate) fn message(window: isize, message: u32, wparam: usize, lparam: isize) -> bool {
    const STILL_DOWN: isize = 1 << 30;
    if THREAD.get().is_none() {
        return false;
    }
    let is = |key: &AtomicU8| wparam != 0 && wparam == usize::from(key.load(Relaxed));
    let (down, up) = (matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN), matches!(message, WM_KEYUP | WM_SYSKEYUP));
    let again = lparam & STILL_DOWN != 0;
    if (down || up) && is(&MENU_KEY) {
        if down && !again {
            OPEN.fetch_xor(true, Relaxed);
            tell(Event::Changed);
        }
        return true;
    }
    if (down || up) && is(&FIGURES_KEY) && !LISTENS.load(Relaxed) {
        if down && !again {
            tell(Event::Figures);
        }
        return true;
    }
    if !open() {
        return false;
    }
    if down {
        tell(Event::Key { vk: which(wparam, lparam), again });
    }
    // (While a control waits for a key, the buttons of the mouse are such keys, and the input side catches them.)
    if !LISTENS.load(Relaxed)
        && let Some((what, at)) = pointer::message(window, message, wparam, lparam)
    {
        if let Some(what) = what {
            tell(Event::Mouse(what, at));
        }
        return true;
    }
    down || up || matches!(message, WM_CHAR | WM_SYSCHAR)
}

/// The key that went down: of those there are two of, which one.
fn which(wparam: usize, lparam: isize) -> u8 {
    const EXTENDED: isize = 1 << 24;
    const SHIFT: usize = 0x10;
    const CONTROL: usize = 0x11;
    const ALT: usize = 0x12;
    let right = lparam & EXTENDED != 0;
    match wparam {
        // SAFETY: a plain question.
        SHIFT => match unsafe { MapVirtualKeyW((lparam >> 16 & 0xff) as u32, MAPVK_VSC_TO_VK_EX) } {
            0xa1 => 0xa1,
            _ => 0xa0,
        },
        CONTROL => 0xa2 + u8::from(right),
        ALT => 0xa4 + u8::from(right),
        other => other as u8,
    }
}

/// What a key wants of the menu. (Held down, only the ones that go somewhere do it again.)
fn wanted(vk: u8, again: bool) -> Option<Do> {
    let what = match vk {
        0x26 => Do::Up,
        0x28 => Do::Down,
        0x25 => Do::Left,
        0x27 => Do::Right,
        0x0d | 0x20 => Do::Enter,
        0x1b => Do::Back,
        0x21 => Do::TabBefore,
        0x22 | 0x09 => Do::TabAfter,
        0x08 | 0x2e => Do::Reset,
        _ => return None,
    };
    (!again || matches!(what, Do::Up | Do::Down | Do::Left | Do::Right)).then_some(what)
}

/// The pads as the menu uses them: what goes down counts, and a direction that is held counts again and again.
#[derive(Default)]
struct Pads {
    held: Option<u32>,
    again: Option<(u32, Instant)>,
}

impl Pads {
    const DIRECTIONS: u32 = pad::UP | pad::DOWN | pad::LEFT | pad::RIGHT;
    const FIRST: Duration = Duration::from_millis(350);
    const EVERY: Duration = Duration::from_millis(90);

    /// The buttons that are pressed; the left stick is the four of the cross as well.
    fn buttons(now: &pad::PadState) -> u32 {
        let far = |v: f32, less: u32, more: u32| match v {
            ..=-0.6 => less,
            0.6.. => more,
            _ => 0,
        };
        now.buttons | far(now.left_y, pad::DOWN, pad::UP) | far(now.left_x, pad::LEFT, pad::RIGHT)
    }

    fn read(&mut self, buttons: u32, now: Instant) -> Option<Do> {
        // (What is held while the menu opens was meant for the game.)
        let before = self.held.replace(buttons).unwrap_or(buttons);
        let new = buttons & !before;
        let mut what = new;
        if new & Self::DIRECTIONS != 0 {
            self.again = Some((new & Self::DIRECTIONS, now + Self::FIRST));
        } else if let Some((which, at)) = self.again {
            if buttons & which == 0 {
                self.again = None;
            } else if now >= at {
                self.again = Some((which, now + Self::EVERY));
                what |= which;
            }
        }
        let all = [
            (pad::UP, Do::Up),
            (pad::DOWN, Do::Down),
            (pad::LEFT, Do::Left),
            (pad::RIGHT, Do::Right),
            (pad::A, Do::Enter),
            (pad::B, Do::Back),
            (pad::X, Do::Reset),
            (pad::LEFT_SHOULDER, Do::TabBefore),
            (pad::RIGHT_SHOULDER, Do::TabAfter),
        ];
        all.iter().find(|(button, _)| what & button != 0).map(|&(_, what)| what)
    }
}

fn hands() -> Hands {
    Hands {
        options: settings::shown,
        choose: settings::choose,
        choose_all: settings::choose_all,
        control: controls::set,
        bind: |key, to| match to {
            Bind::Key(vk) => controls::bind(key, Some(vk)),
            Bind::Nothing => controls::bind(key, None),
            Bind::Usual => controls::unbind(key),
        },
        listen: |on| {
            LISTENS.store(on, Relaxed);
            mnk::set_capturing_rebind(on);
        },
    }
}

/// Where a panel lies, and how much larger than it was designed it is drawn.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Fit {
    at: [u32; 2],
    scale: f32,
}

impl Fit {
    /// How large the figures are on a window 720 texels high.
    const USUAL: f32 = 0.64;
    /// (Their text is at least eleven texels high, where that fits.)
    const LEAST: f32 = 11.0 / 13.5;

    /// The menu, in the middle: whole, whatever the picture's size. (As the older program's `overlay/fit.rs` has it, the corner's as well.)
    fn menu([width, height]: [u32; 2], size: Size, percent: u32) -> Fit {
        let base = (width as f32 / 1600.0).min(height as f32 / 900.0);
        let margin = 2.0 * (12.0 * base).round();
        let scale = (base * percent as f32 / 100.0).min((width as f32 - margin) / size.width).min((height as f32 - margin) / size.height);
        let free = |all: u32, own: f32| all.saturating_sub((own * scale).round().max(1.0) as u32) / 2;
        Fit { at: [free(width, size.width), free(height, size.height)], scale }
    }

    /// The figures of a look: on the black bar at their side of the picture, if there is one that is wide enough, else in the picture's corner. Which it
    /// is, the shape they are to have says, for which `size` has the size. `picture`: where in the window it is (left, top, right, bottom).
    fn beside(window: [u32; 2], picture: [u32; 4], over: bool, percent: u32, corner: u32, size: impl Fn(Shape) -> Size) -> Option<(Fit, Shape)> {
        /// So much smaller than usual they may get to have room there.
        const NARROW: f32 = 0.8;
        let [left, top, right, bottom] = picture;
        let unit = window[1] as f32 / 720.0;
        let usual = Self::USUAL * unit;
        let (from, bar) = if corner % 2 == 0 { (0, left) } else { (right, window[0].saturating_sub(right)) };
        let (tall, gap) = (size(Shape::Tall), 4.0 * unit);
        let room = ((bar as f32 - 2.0 * gap) / tall.width).min((window[1] as f32 - 2.0 * gap) / tall.height);
        if !over && room >= NARROW * usual {
            let scale = (usual * percent as f32 / 100.0).min(room);
            let [wide, high] = [tall.width, tall.height].map(|n| (n * scale).round() as u32);
            let inset = ((11.0 * unit) as u32).min(window[1].saturating_sub(high) / 2);
            let y = if corner < 2 { inset } else { window[1].saturating_sub(high + inset) };
            return Some((Fit { at: [from + bar.saturating_sub(wide) / 2, y], scale }, Shape::Tall));
        }
        let fit = Self::corner([right.saturating_sub(left), bottom.saturating_sub(top)], size(Shape::Wide), percent, corner)?;
        Some((Fit { at: [fit.at[0] + left, fit.at[1] + top], ..fit }, Shape::Wide))
    }

    /// The figures as one line along the picture's upper or lower edge, or along the window's.
    fn along(window: [u32; 2], picture: [u32; 4], inside: bool, percent: u32, corner: u32) -> (Fit, Strip) {
        let [left, top, right, bottom] = picture;
        let unit = window[1] as f32 / 720.0;
        let scale = (Self::USUAL * unit * percent as f32 / 100.0).max(Self::LEAST);
        let high = (Strip::HEIGHT * scale).round() as u32;
        if inside {
            let inset = (11.0 * unit).round() as u32;
            let width = right.saturating_sub(left + 2 * inset) as f32 / scale;
            let y = if corner < 2 { top + inset } else { bottom.saturating_sub(inset + high) };
            return (Fit { at: [left + inset, y], scale }, Strip { width, beside: None });
        }
        let bar = left.max(window[0].saturating_sub(right));
        let y = if corner < 2 { 0 } else { window[1].saturating_sub(high) };
        (Fit { at: [0, y], scale }, Strip { width: window[0] as f32 / scale, beside: Some(bar as f32 / scale) })
    }

    /// The figures, in a corner. None: there is no room.
    fn corner([width, height]: [u32; 2], size: Size, percent: u32, corner: u32) -> Option<Fit> {
        let unit = height as f32 / 720.0;
        let inset = (11.0 * unit).round() as u32;
        let room = |all: u32, own: f32| all.saturating_sub(2 * inset) as f32 / own;
        let scale = (Self::USUAL * unit * percent as f32 / 100.0).max(Self::LEAST).min(room(width, size.width)).min(room(height, size.height));
        let far = |all: u32, own: f32| all.saturating_sub(inset + (own * scale).round() as u32);
        let x = if corner % 2 == 0 { inset } else { far(width, size.width) };
        let y = if corner < 2 { inset } else { far(height, size.height) };
        (scale >= 0.5).then_some(Fit { at: [x, y], scale })
    }

    /// A place of the picture on the panel, in the measure of its drawing.
    fn point(self, picture: [u32; 2], [x, y]: [f32; 2]) -> Point {
        let on = |part: f32, all: u32, from: u32| (part * all as f32 - from as f32) / self.scale;
        Point::new(on(x, picture[0], self.at[0]), on(y, picture[1], self.at[1]))
    }
}

/// A drawn panel as the renderer lays it over the picture.
fn pane(at: [u32; 2], drawn: &Picture, glass: Option<Glass>) -> Arc<Pane> {
    let size = [drawn.width, drawn.height];
    let width = drawn.width as usize;
    let mut texels = vec![0; width * drawn.height as usize];
    for (y, row) in texels.chunks_exact_mut(width.max(1)).enumerate() {
        // (Its corners are round: beside them nothing covers the picture.)
        for x in drawn.span(y as u32) {
            let i = y * width + x as usize;
            let [r, g, b] = drawn.pixels[i].map(u32::from);
            row[x as usize] = u32::from(drawn.alpha[i]) << 24 | r << 16 | g << 8 | b;
        }
    }
    Arc::new(Pane { at, size, texels, glass })
}

/// What the thread has.
struct Panels {
    colours: Colours,
    menu: Option<Menu>,
    /// Where the menu was painted: there the mouse finds it.
    fit: Fit,
    pads: Pads,
    /// The figures: how much of them is painted, and when they are painted anew.
    figures: u8,
    load: Option<Load>,
    next: Option<Instant>,
    /// What stands in the menu's head, and when it is looked at again.
    head: (Head, Option<Instant>),
    /// The panels as they were painted last: the menu, the figures, what is said at the top.
    painted: [Option<Arc<Pane>>; 3],
    notice: Option<larp_overlay::Notice>,
    /// What they were painted for: the window's size and where the picture is in it, the corner, both sizes, which figures, and how they look.
    layout: ([u32; 2], [i32; 4], [u32; 4], Style),
}

impl Panels {
    /// How often the pads are read while the menu is open.
    const PADS: Duration = Duration::from_millis(12);
    /// How often there are new figures. (To paint them takes several milliseconds of a processor that the game keeps busy.)
    const FIGURES: Duration = Duration::from_millis(500);
    /// ... and in the menu's head.
    const HEAD: Duration = Duration::from_millis(500);

    fn new(colours: Colours) -> Self {
        Self {
            colours,
            menu: None,
            fit: Fit::default(),
            pads: Pads::default(),
            figures: 0,
            load: None,
            next: None,
            head: Default::default(),
            painted: Default::default(),
            notice: None,
            layout: Default::default(),
        }
    }

    fn run(mut self, heard: &Receiver<Event>) {
        loop {
            let first = if self.menu.is_some() {
                heard.recv_timeout(Self::PADS)
            } else if let Some(next) = self.next {
                heard.recv_timeout(next.saturating_duration_since(Instant::now()))
            } else {
                heard.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            // (All there is by now, before anything is painted: a mouse says a lot while it moves.)
            let events: Vec<_> = match first {
                Ok(event) => std::iter::once(event).chain(heard.try_iter()).collect(),
                Err(RecvTimeoutError::Timeout) => Vec::new(),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.turn(events, Instant::now());
        }
    }

    fn turn(&mut self, events: Vec<Event>, now: Instant) {
        let packed = PICTURE.load(Relaxed);
        let picture = [(packed >> 32) as u32, packed as u32];
        for event in events {
            match event {
                Event::Figures => cycle(),
                Event::Key { vk, again } => self.key(vk, again, now),
                Event::Mouse(what, at) => {
                    if let Some(menu) = &mut self.menu {
                        menu.mouse(what, self.fit.point(picture, at), now);
                    }
                }
                Event::Changed => {}
            }
        }
        self.opens_and_closes(now);
        let layout = (picture, render::picture_in_window(picture), [&CORNER, &FIGURES_SIZE, &MENU_SIZE, &SHOWN].map(|n| n.load(Relaxed)), Style::now());
        let another = (std::mem::replace(&mut self.layout, layout) != layout) | self.colours.changed(now);
        if picture[0] == 0 {
            return;
        }
        let painted = self.paint_menu(another, now) | self.paint_figures(another, now) | self.paint_notice(another);
        if painted {
            let panes: Vec<_> = self.painted.iter().rev().flatten().cloned().collect();
            let any = !panes.is_empty();
            *lock(&PANES) = panes;
            ANY.store(any, Release);
        }
    }

    fn key(&mut self, vk: u8, again: bool, now: Instant) {
        let Some(menu) = &mut self.menu else { return };
        if menu.waits_for_button() {
            // (Escape, or any other key: it was not to be a button, then.)
            menu.no_button();
        } else if menu.listens() {
            if !again {
                menu.heard(vk);
            }
        } else if let Some(what) = wanted(vk, again) {
            menu.act(what, now);
        }
    }

    fn opens_and_closes(&mut self, now: Instant) {
        if open() && self.menu.is_none() {
            let trouble = settings::trouble().or_else(|| mnk::trouble().into_iter().next());
            self.menu = Some(Menu::new(hands(), trouble));
            (self.pads, self.head.1) = (Pads::default(), None);
            pointer::opened();
        }
        let Some(menu) = &mut self.menu else { return };
        if menu.listens()
            && let Some(vk) = mnk::take_rebind_mouse_vk()
        {
            menu.heard(vk);
        }
        if menu.waits_for_button() {
            menu.buttons(hustler_input::remap::held(&hustler_input::pads_now()), now);
            // (Whatever is down now was for that.)
            self.pads.read(Pads::buttons(&hustler_input::pads_now()), now);
        } else if let Some(what) = self.pads.read(Pads::buttons(&hustler_input::pads_now()), now) {
            // (No button of a pad can be a key.)
            if menu.listens() { menu.gives_up() } else { menu.act(what, now) }
        }
        menu.due(now);
        if !open() && !menu.closes() {
            // (The key that closes it ends what was begun.)
            menu.close();
        }
        if menu.closes() {
            OPEN.store(false, Relaxed);
            self.menu = None;
        }
    }

    /// Whether another picture of it is there.
    fn paint_menu(&mut self, another: bool, now: Instant) -> bool {
        let (window, _, [_, _, percent, _], style) = self.layout;
        let Some(menu) = &mut self.menu else { return self.painted[0].take().is_some() };
        if another || self.head.1.is_none_or(|next| now >= next) {
            let numbers = Figures::of_frames(&render::frames::last_minute());
            // (No more digits than are shown, or it would be painted for nothing.)
            let vram = figures::vram(render::card_memory_used().map(|m| m.map(|bytes| bytes >> 26 << 26)));
            self.head = (Head { fps: numbers.fps().map(f32::round), vram, look: style.look.map(|look| (look, numbers.last)) }, Some(now + Self::HEAD));
        }
        let key = mnk::vk_name(MENU_KEY.load(Relaxed));
        let seen = menu.look(crate::start::version(), &key, &self.head.0);
        if seen.is_none() && !another && self.painted[0].is_some() {
            return false;
        }
        let view = menu.view();
        let fit = Fit::menu(window, view.size(), percent);
        let (theme, covers, glass) = match style.look {
            None => (style.theme(&self.colours, style.covers), style.covers, None),
            Some(look) => {
                let theme = style.theme(&self.colours, 100);
                let covers = style.solid(look, &theme, style.covers);
                let glass = style.glass(look, &theme, look.corner(), fit.scale, window[1]);
                (theme, covers, glass.filter(|_| covers < 100))
            }
        };
        self.painted[0] = Some(pane(fit.at, &view.draw_with_opacity(&theme, fit.scale, covers), glass));
        self.fit = fit;
        true
    }

    /// What is said at the top, in the middle.
    fn paint_notice(&mut self, another: bool) -> bool {
        let notice = render::viceh_hold::notice();
        if notice == self.notice && !another {
            return false;
        }
        self.notice = notice;
        let ([width, height], style) = (self.layout.0, self.layout.3);
        let unit = height as f32 / 720.0;
        let Some(notice) = &self.notice else { return self.painted[2].take().is_some() };
        let most = width as f32 * 0.8;
        let size = notice.size(most);
        let scale = unit.max(0.8).min(most / size.width.max(1.0)).max(0.5);
        let x = (width as f32 - size.width * scale).max(0.0) / 2.0;
        let (drawn, glass) = match style.look {
            None => (notice.draw(&style.theme(&self.colours, style.covers), scale, size.width), None),
            Some(look) => {
                let theme = style.theme(&self.colours, 100);
                let covers = style.solid(look, &theme, style.covers);
                let glass = style.glass(look, &theme, larp_overlay::Notice::corner(look, size), scale, height);
                (notice.draw_in(look, &theme, scale, size.width, covers), glass.filter(|_| covers < 100))
            }
        };
        self.painted[2] = Some(pane([x as u32, (26.0 * unit) as u32], &drawn, glass));
        true
    }

    fn paint_figures(&mut self, another: bool, now: Instant) -> bool {
        let figures = FIGURES.load(Relaxed);
        let changed = std::mem::replace(&mut self.figures, figures) != figures;
        if figures == 0 {
            (self.next, self.load) = (None, None);
            return self.painted[1].take().is_some();
        }
        if !another && !changed && self.next.is_some_and(|next| now < next) {
            return false;
        }
        self.next = Some(now + Self::FIGURES);
        let (window, _, [corner, size, _, which], style) = self.layout;
        let which = Which(which);
        let mut numbers = Figures::of_frames(&render::frames::last_minute());
        let few = figures != 2;
        let asked = if style.look.is_none() { (!few).then_some(which) } else { Some(which.asks(few)) };
        if let Some(asked) = asked {
            let load = self.load.get_or_insert_with(Load::default);
            load.fill(&mut numbers, asked, now);
            ABSENT.store(load.absent, Relaxed);
        } else {
            self.load = None;
        }
        let sizes = {
            let shown = render::picture_size();
            (crate::scale::drawn(shown), shown)
        };
        let mut view = if style.look.is_none() {
            numbers.view((!few).then_some(which), crate::start::version(), sizes)
        } else {
            numbers.view_in(few, which, sizes)
        };
        // (The rate is the game's own frames. So many pictures are shown for each.)
        let pictures = render::pictures_a_frame();
        if let Some(fps) = view.fps.filter(|_| pictures > 1) {
            let ratio = pictures as f32;
            view.frame_generation = Some(larp_overlay::perf::FrameGeneration { backend: render::frames_between_by().into(), ratio, fps: fps * ratio });
        }
        let Some(look) = style.look else {
            let fit = Fit::corner(window, view.size(), size, corner);
            self.painted[1] = fit.map(|fit| pane(fit.at, &view.draw_with_opacity(&style.theme(&self.colours, style.covers), fit.scale, style.covers), None));
            return true;
        };
        if view.render.is_some() {
            view.upscaler = Some(hustler_upscale::choice::now().name().into());
        }
        if !few {
            view.about = format!("{} {}", larp_overlay::NAME, crate::start::version());
        }
        let picture = self.layout.1.map(|n| n.max(0) as u32);
        let theme = style.theme(&self.colours, 100);
        let covers = style.solid(look, &theme, style.f9_covers);
        let seen_through = 1..100;
        self.painted[1] = if few && style.f9_bar {
            let (fit, strip) = Fit::along(window, picture, style.f9_bar_inside, size, corner);
            let glass = style.glass(look, &theme, strip.corner(look), fit.scale, window[1]).filter(|_| seen_through.contains(&covers));
            Some(pane(fit.at, &view.draw_strip(strip, look, &theme, fit.scale, covers), glass))
        } else {
            Fit::beside(window, picture, style.f9_over, size, corner, |shape| view.size_in(look, shape)).map(|(fit, shape)| {
                // (On a black bar there is nothing to be seen through it.)
                let covers = if shape == Shape::Tall { 100 } else { covers };
                let glass = style.glass(look, &theme, look.corner(), fit.scale, window[1]).filter(|_| seen_through.contains(&covers));
                pane(fit.at, &view.draw_in(look, shape, &theme, fit.scale, covers), glass)
            })
        };
        true
    }
}

/// The game's start has something else to say ([`render::viceh_hold::notice`]).
pub(crate) fn notices() {
    tell(Event::Changed);
}

/// What the figures' key brings next: all, then few, then none.
fn after(figures: u8) -> u8 {
    figures.checked_sub(1).unwrap_or(2)
}

/// The figures' key: none, all, few. The file keeps it, unless a variable says how it begins.
fn cycle() {
    let next = after(FIGURES.load(Relaxed));
    if settings::choose("perf_overlay", (next != 0).then_some(usize::from(next))).is_err() {
        FIGURES.store(next, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figures_open_with_all_of_them() {
        assert_eq!([0, 2, 1].map(after), [2, 1, 0]);
    }

    #[test]
    fn keys_go_to_the_menu_only_while_it_is_open() {
        assert_eq!((wanted(0x26, true), wanted(0x0d, false), wanted(0x0d, true), wanted(b'W', false)), (Some(Do::Up), Some(Do::Enter), None, None));
        const RIGHT: isize = 1 << 24;
        assert_eq!([which(0x11, 0), which(0x11, RIGHT), which(0x12, RIGHT), which(b'Q'.into(), RIGHT)], [0xa2, 0xa3, 0xa5, b'Q']);
        // (The left and the right one have places of their own on every keyboard.)
        assert_eq!([which(0x10, 0x2a << 16), which(0x10, 0x36 << 16)], [0xa0, 0xa1]);
        // Without the thread nobody would close it again.
        assert!(!message(0, WM_KEYDOWN, 0x79, 0) && !open());
    }

    #[test]
    fn a_pad_goes_through_the_menu() {
        let (mut pads, t) = (Pads::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(pads.read(pad::A | pad::DOWN, at(0)), None, "held since before the menu");
        assert_eq!(pads.read(pad::A, at(10)), None);
        assert_eq!(pads.read(pad::DOWN, at(20)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(300)), None);
        assert_eq!(pads.read(pad::DOWN, at(371)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(400)), None);
        assert_eq!(pads.read(pad::DOWN, at(465)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN | pad::B, at(470)), Some(Do::Back));
        assert_eq!(pads.read(0, at(480)), None);
        assert_eq!(pads.read(0, at(900)), None);
        let stick = |left_x, left_y| Pads::buttons(&pad::PadState { left_x, left_y, buttons: pad::Y, ..Default::default() });
        assert_eq!([stick(0.0, 0.9), stick(-0.7, 0.3), stick(0.5, -0.5)], [pad::Y | pad::UP, pad::Y | pad::LEFT, pad::Y]);
    }

    #[test]
    fn a_panel_lies_whole_in_the_picture_and_the_mouse_finds_its_corner() {
        let size = Size::new(1140.0, 700.0);
        for picture in [[1280, 720], [2560, 1440], [3440, 1440], [3840, 2160], [1080, 1920]] {
            for percent in [75, 100, 115] {
                let fit = Fit::menu(picture, size, percent);
                let end = [fit.at[0] + (size.width * fit.scale) as u32, fit.at[1] + (size.height * fit.scale) as u32];
                assert!(fit.scale > 0.0 && end[0] <= picture[0] && end[1] <= picture[1], "{picture:?} {percent} {fit:?}");
                let at = [0, 1].map(|i| fit.at[i] as f32 / picture[i] as f32);
                let point = fit.point(picture, at);
                assert!(point.x.abs() < 0.01 && point.y.abs() < 0.01);
            }
            for corner in 0..4 {
                let fit = Fit::corner(picture, Size::new(316.0, 400.0), 250, corner).unwrap();
                assert!(fit.at[0] + (316.0 * fit.scale) as u32 <= picture[0] && fit.at[1] + (400.0 * fit.scale) as u32 <= picture[1], "{fit:?}");
            }
        }
    }

    #[test]
    fn the_figures_fit_in_the_bar_beside_a_picture_on_a_wide_window() {
        // 2560x1440 in the middle of 3440x1440: the right bar begins at 3000.
        let fit = Fit::corner([3440, 1440], Size::new(316.0, 400.0), 100, 1).unwrap();
        assert!(fit.at[0] >= 3000, "{fit:?}");
    }

    #[test]
    fn the_figures_of_a_look_stand_on_the_bar_or_in_the_picture() {
        let size = |shape| if shape == Shape::Tall { Size::new(352.0, 620.0) } else { Size::new(812.0, 330.0) };
        let (window, picture) = ([3440, 1440], [440, 0, 3000, 1440]);
        for corner in 0..4 {
            let (fit, shape) = Fit::beside(window, picture, false, 100, corner, size).unwrap();
            let end = fit.at[0] + (352.0 * fit.scale) as u32;
            assert_eq!(shape, Shape::Tall);
            assert!(if corner % 2 == 0 { end <= 440 } else { fit.at[0] >= 3000 && end <= 3440 }, "{fit:?}");
            assert!(fit.at[1] + (620.0 * fit.scale) as u32 <= 1440);
            // Over the picture if the player wants that, or if there is no bar, or one that is too narrow.
            for (window, picture, over) in [(window, picture, true), ([2560, 1440], [0, 0, 2560, 1440], false), ([2660, 1440], [50, 0, 2610, 1440], false)] {
                let (fit, shape) = Fit::beside(window, picture, over, 100, corner, size).unwrap();
                assert_eq!(shape, Shape::Wide);
                assert!(fit.at[0] >= picture[0] && fit.at[0] + (812.0 * fit.scale) as u32 <= picture[2], "{fit:?}");
            }
            for inside in [true, false] {
                let (fit, strip) = Fit::along(window, picture, inside, 100, corner);
                let ends = [fit.at[0], fit.at[0] + (strip.width * fit.scale).round() as u32];
                assert!(if inside { ends[0] > 440 && ends[1] < 3000 && strip.beside.is_none() } else { ends == [0, 3440] && strip.beside.is_some() }, "{ends:?}");
                assert!(fit.at[1] + (Strip::HEIGHT * fit.scale).round() as u32 <= 1440);
            }
        }
    }

    #[test]
    fn a_drawn_panel_keeps_its_colours_and_its_round_corners() {
        let drawn = Picture { width: 4, height: 4, pixels: vec![[1, 2, 3]; 16], alpha: vec![200; 16], corner: 2 };
        let p = pane([7, 9], &drawn, None);
        assert_eq!((p.at, p.size, p.texels[5]), ([7, 9], [4, 4], 200 << 24 | 1 << 16 | 2 << 8 | 3));
        assert_eq!((p.texels[0], p.texels[15]), (0, 0));
    }
}
