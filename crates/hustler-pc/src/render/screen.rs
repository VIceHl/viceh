//! The screen: what the engine shows goes into the buffer its window shows next (`docs/PC_RENDER.md`, "Present").
//!
//! The engine presents its picture and, in most modes, a second one over it: the interface, in a size of its own, its colours multiplied by how
//! much they cover. The console's display lays one over the other. Here a draw does, straight into the swap chain's buffer, when the engine's
//! thread that feeds the queues comes to the present: what drew the pictures is on its way by then, on the same queue, and it is certain which
//! buffer is next.
//!
//! Over both lie the panels of ours that are open ([`crate::panels`]): the draw reads their texels from ordinary memory, as they were painted.
//!
//! The window is the engine's own ([`crate::system`] makes it); [`frames`] counts what it shows, and [`pictures`] of it are for whoever asks.
use std::collections::BTreeMap;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{BOOL, Interface};

use super::between::{self, Copies};
use super::viceh_pace::{Pair, Pairs, SETS, Step};
use super::slow::{self, On};
use super::submit::lock;
use super::textures::{Tex, Textures};
use super::viceh_glass::{self, Behind, Steps, Through};
use super::{frames, pictures, viceh_seen};
use crate::d3d::err;
use crate::panels::Pane;
use crate::system::{self, window};
use crate::title::get;

/// Buffers of the window: one is on the screen, one waits for it, one is drawn into.
const BUFFERS: u32 = 3;
/// Presents the card may not be through with. The next one waits.
const IN_THE_AIR: usize = 16;
const CORNER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_corner.dxil"));
const TEXEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_texel.dxil"));
const PANE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_pane.dxil"));
const GLASSY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_glassy.dxil"));
const SHRINK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_shrink.dxil"));
const SOFTEN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_soften.dxil"));
/// Panels of glass in one present: the menu, the figures and a notice. Any more are laid over the picture without it.
const GLASSES: u32 = 3;

/// One of the pictures of a present, as the engine describes it. (Each covers the whole screen: it asks for nothing else.)
#[repr(C)]
pub(crate) struct Plane {
    token: u64,
    count: u32,
    resources: *const usize,
    part: [usize; 2],
    colours: u32,
    rest: [u32; 7],
}
const _: () = assert!(size_of::<Plane>() == 72);
/// The colours of a picture for a screen in HDR (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`).
const BRIGHT: u32 = 12;

/// How much of the yellow cast is taken out (the bits of a number from nought to one).
static CORRECTED: AtomicU32 = AtomicU32::new(0);
/// How much of the picture's fine detail is brought out (the bits of a number from nought to one).
static SHARPENED: AtomicU32 = AtomicU32::new(NOBODY);
/// Nobody said (no number has these bits).
const NOBODY: u32 = u32::MAX;
/// The size of the game's picture, and nought while it fills the window (each as width and height in one word).
static PICTURE: AtomicU64 = AtomicU64::new(0);
static BARS: AtomicBool = AtomicBool::new(false);

pub(super) fn correct(part: f32) {
    CORRECTED.store(part.clamp(0.0, 1.0).to_bits(), Relaxed);
}

/// (FSR does that itself, with what it knows of the picture before.)
pub(super) fn sharpen(part: Option<f32>) {
    SHARPENED.store(part.map_or(NOBODY, |p| p.clamp(0.0, 1.0).to_bits()), Relaxed);
}

/// What the last step is to bring out, as bits.
fn sharpened() -> u32 {
    use hustler_upscale::choice::{Upscaler, now};
    match (now(), SHARPENED.load(Relaxed)) {
        (Upscaler::Fsr, _) | (Upscaler::Own, NOBODY) => 0,
        (Upscaler::Xess, NOBODY) => super::USUAL_SHARPNESS.to_bits(),
        (_, said) => said,
    }
}

/// Where a picture lies in a window of another shape, and how large it is shown: as large as it can be without another shape, in the middle. Bars of a
/// hundredth of a side or less are left out, and it fills the window. (VODKA's `fit_aspect`, `larp-gpu/src/host.rs`.)
pub(super) fn area(picture: [u32; 2], window: [u32; 2]) -> ([u32; 2], [u32; 2]) {
    let ([pw, ph], [ww, wh]) = (picture.map(u64::from), window.map(u64::from));
    if pw == 0 || ph == 0 || ww == 0 || wh == 0 {
        return ([0; 2], window);
    }
    let (wide, high) = (ww * ph, wh * pw);
    if wide < high {
        let h = (wide + pw / 2) / pw;
        if (wh - h) * 100 > wh {
            return ([0, ((wh - h) / 2) as u32], [window[0], h as u32]);
        }
    } else if wide > high {
        let w = (high + ph / 2) / ph;
        if (ww - w) * 100 > ww {
            return ([((ww - w) / 2) as u32, 0], [w as u32, window[1]]);
        }
    }
    ([0; 2], window)
}

/// A picture is shown in an output of this size: with bars, if that is another.
fn lies(picture: [u32; 2], output: [u32; 2]) {
    PICTURE.store(u64::from(picture[0]) << 32 | u64::from(picture[1]), Relaxed);
    BARS.store(output != picture, Relaxed);
}

/// The picture's place in the window's own area, `client` large: left, top, right, bottom. All of it if there are no bars.
pub(super) fn bounds(client: [u32; 2]) -> [i32; 4] {
    let packed = PICTURE.load(Relaxed);
    let picture = if BARS.load(Relaxed) { [(packed >> 32) as u32, packed as u32] } else { client };
    let ([x, y], [w, h]) = area(picture, client);
    [x, y, x + w, y + h].map(|n| n as i32)
}

/// The size of the game's picture, as it was shown last.
pub(super) fn picture() -> [u32; 2] {
    let packed = PICTURE.load(Relaxed);
    [(packed >> 32) as u32, packed as u32]
}

/// Black bars keep the picture's shape, unless the player wants it stretched over the monitor.
fn keeps_shape() -> bool {
    static KEEPS: OnceLock<bool> = OnceLock::new();
    *KEEPS.get_or_init(|| !on("LARP_BORDERLESS_STRETCH") && !std::env::var("LARP_PC_PILLARBOX").is_ok_and(|v| v.trim() == "0"))
}

/// See [`super::place_in_window`].
pub(super) fn place(at: [i32; 2], client: [i32; 2]) -> [f32; 2] {
    [0, 1].map(|i| (at[i] as f32 / client[i].max(1) as f32).clamp(0.0, 1.0))
}

/// Somebody who wants to have what the window shows.
pub(crate) trait Shots: Send {
    fn wants(&self, frame: u64) -> bool;
    fn take(&self, frame: u64, shot: Shot);
}

/// What the window showed.
pub(crate) struct Shot {
    pub(crate) size: [u32; 2],
    pub(crate) format: DXGI_FORMAT,
    /// From one row to the next.
    pub(crate) pitch: usize,
    pub(crate) rows: Vec<u8>,
    /// As [`Laid::white`].
    pub(crate) white: f32,
}

/// The window's side, and who waits for the time of a picture.
pub(crate) struct Screen(Mutex<State>, Condvar);

/// A picture as it is shown: textures that lie at home or are ours, and where they go.
#[derive(Clone)]
struct Look {
    under: (ID3D12Resource, DXGI_FORMAT, bool),
    over: Option<(ID3D12Resource, DXGI_FORMAT, bool)>,
    /// Of the window's buffer, and where in it the picture lies and how large.
    output: [u32; 2],
    area: ([u32; 2], [u32; 2]),
    format: DXGI_FORMAT,
}

struct State {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    textures: Arc<Textures>,
    shots: Box<dyn Shots>,
    /// The window for pictures of a size, once there is one.
    window: fn([u32; 2]) -> Option<usize>,
    /// What of ours lies over a picture of a size.
    over: fn([u32; 2]) -> Vec<Arc<Pane>>,
    sheets: Vec<Sheet>,
    pass: Pass,
    air: Air,
    chain: Option<Chain>,
    /// The window is gone, and the run ends.
    lost: bool,
    shown: u64,
    covered: u64,
    microseconds: u64,
    whys: BTreeMap<String, u64>,
    /// Pictures between two: the copies, who makes them, the pairs that wait for their time, and the step they are shown in.
    copies: [Copies; SETS],
    by: hustler_upscale::between::Between,
    pairs: Pairs<Look>,
    step: Step,
    /// How long the game was held before the picture that is shown now.
    held: Duration,
    /// The window's own queue, while it shows pairs ([`super::viceh_pace`]).
    own: Option<(ID3D12CommandQueue, Air)>,
}

impl Screen {
    /// `queue`: the one the engine's graphics lists run on.
    pub(crate) fn new(
        device: &ID3D12Device,
        queue: ID3D12CommandQueue,
        textures: Arc<Textures>,
        shots: Box<dyn Shots>,
        window: fn([u32; 2]) -> Option<usize>,
        over: fn([u32; 2]) -> Vec<Arc<Pane>>,
    ) -> Result<Screen, String> {
        Ok(Screen(Mutex::new(State {
            device: device.clone(),
            queue,
            textures,
            shots,
            window,
            over,
            sheets: Vec::new(),
            pass: Pass::new(device)?,
            air: Air::new(device)?,
            chain: None,
            lost: false,
            shown: 0,
            covered: 0,
            microseconds: 0,
            whys: BTreeMap::new(),
            copies: Default::default(),
            by: Default::default(),
            pairs: Pairs::default(),
            step: Step::default(),
            held: Duration::ZERO,
            own: None,
        }), Condvar::new()))
    }

    /// The engine shows a frame of `count` pictures.
    ///
    /// # Safety
    /// So many of them are at `first`, as the engine describes them. What draws them was given to the queue.
    pub(crate) unsafe fn show(&self, count: u32, first: *const Plane) {
        let mut s = lock(&self.0);
        if s.lost || count == 0 || first.is_null() {
            return;
        }
        let _goes = crate::engine::viceh_ring::goes(crate::engine::viceh_ring::What::Screen, 0);
        let began = Instant::now();
        // (Two pairs ahead of the screen the game waits. Should nobody show them, it does not.)
        const PATIENCE: Duration = Duration::from_millis(100);
        while s.pairs.full() && began.elapsed() < PATIENCE {
            s = self.1.wait_timeout(s, PATIENCE).unwrap_or_else(|e| e.into_inner()).0;
        }
        s.held = began.elapsed();
        // SAFETY: the caller's.
        let done = s.show(unsafe { std::slice::from_raw_parts(first, count as usize) });
        self.1.notify_all();
        s.microseconds += began.elapsed().as_micros() as u64;
        slow::spent(On::Screen, began.elapsed());
        if let Err(why) = done {
            // (A device that is gone does not come back.)
            // SAFETY: a plain query.
            if unsafe { s.device.GetDeviceRemovedReason() }.is_err() {
                system::lost(&format!("a present: {why}{}", super::crash::told(&s.device)));
            }
            note(&mut s.whys, why);
        }
    }

    /// Shows the pictures that wait, each at its time, for as long as the program runs.
    pub(super) fn pace(&self) {
        // (Windows wakes a thread up to a millisecond late. The last bit is waited for awake, with nothing held.)
        const AWAKE: Duration = Duration::from_micros(1200);
        let mut s = lock(&self.0);
        loop {
            let Some((there, due)) = s.pairs.all.front().map(|p| (p.there, p.due)) else {
                s = self.1.wait(s).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            let Some(due) = due else {
                // Its copies come first.
                let fence = s.air.fence.clone();
                drop(s);
                // SAFETY: a fence of ours, which comes to every number it was given. (Without an event the call itself waits.)
                let waited = unsafe { if fence.GetCompletedValue() < there { fence.SetEventOnCompletion(there, Default::default()) } else { Ok(()) } };
                s = lock(&self.0);
                s.made(there, waited.is_ok());
                continue;
            };
            let left = due.saturating_duration_since(Instant::now());
            if left > AWAKE {
                s = self.1.wait_timeout(s, left - AWAKE).unwrap_or_else(|e| e.into_inner()).0;
            } else if !left.is_zero() {
                drop(s);
                while Instant::now() < due {
                    std::hint::spin_loop();
                }
                s = lock(&self.0);
            } else {
                s.shows_next();
                self.1.notify_all();
            }
        }
    }

    pub(crate) fn line(&self) -> String {
        let s = lock(&self.0);
        let chain = s.chain.as_ref().map_or("no window yet".into(), |c| {
            let white = if c.white > 0.0 { format!(", in HDR with white at {} nits", c.white) } else { String::new() };
            format!("{}x{} of format {}{}{white}", c.size[0], c.size[1], c.format.0, if c.tears { ", not held by the screen's refresh" } else { "" })
        });
        format!(
            "screen: {} frames shown, {} with something laid over the picture ({chain}); {:.1} ms in that; {} lists; not shown: {:?}",
            s.shown,
            s.covered,
            s.microseconds as f64 / 1000.0,
            s.air.all.len(),
            s.whys
        )
    }
}

/// Something was not shown. The log has it once.
fn note(whys: &mut BTreeMap<String, u64>, why: String) {
    if !whys.contains_key(&why) {
        tracing::warn!("PC renderer: not shown: {why}");
    }
    *whys.entry(why).or_default() += 1;
}

/// The formats a window shows, without what they say of how colours are kept: what the display is given is what lies in the texture.
fn shown_as(format: u32) -> Option<DXGI_FORMAT> {
    Some(match format {
        27..=29 => DXGI_FORMAT_R8G8B8A8_UNORM,
        87 | 90 | 91 => DXGI_FORMAT_B8G8R8A8_UNORM,
        23 | 24 => DXGI_FORMAT_R10G10B10A2_UNORM,
        9 | 10 => DXGI_FORMAT_R16G16B16A16_FLOAT,
        _ => return None,
    })
}

impl State {
    fn show(&mut self, planes: &[Plane]) -> Result<(), String> {
        let frame = frames::so_far() + 1;
        viceh_seen::taken(frame);
        // The picture is the one for a bright screen, if there is one (it comes second then); else the first.
        let under = planes.iter().position(|p| p.colours == BRIGHT).unwrap_or(0);
        let texture = |p: &Plane| -> Result<(Arc<Tex>, DXGI_FORMAT), String> {
            if p.count == 0 || p.resources.is_null() {
                return Err("a present without a picture".into());
            }
            // SAFETY: the engine's array of as many resources.
            let object = unsafe { get::<usize>(p.resources as usize) };
            let tex = self.textures.get(object).ok_or("nothing was drawn into its picture")?;
            let format = shown_as(tex.format).ok_or_else(|| format!("no window shows format {}", tex.format))?;
            Ok((tex, format))
        };
        let (picture, format) = texture(&planes[under])?;
        // (More than one over the picture never comes.)
        let over = planes.iter().enumerate().find(|&(i, _)| i != under).map(|(_, p)| texture(p).map(|(t, f)| (t, f, p.colours == BRIGHT))).transpose()?;
        let size = [picture.title.width as u32, picture.title.height];
        let output_for = |size| output_size(size, window::full_size().filter(|_| keeps_shape()));
        let window = match &self.chain {
            Some(chain) => chain.window,
            None => {
                let window = (self.window)(size).ok_or("there is no window")?;
                let queue = self.own.as_ref().map_or(&self.queue, |(queue, _)| queue);
                self.chain = Some(Chain::new(&self.device, queue, window, output_for(size), format)?);
                window
            }
        };
        if between::amds() != self.own.is_some() {
            self.another_queue()?;
            let queue = self.own.as_ref().map_or(&self.queue, |(queue, _)| queue);
            self.chain = Some(Chain::new(&self.device, queue, window, output_for(size), format)?);
        }
        if !window::lives(window) {
            self.lost = true;
            system::end("its window is gone");
            return Ok(());
        }
        let chain = self.chain.as_mut().ok_or("there is no window")?;
        let output = output_for(size);
        lies(size, output);
        if (chain.size, chain.format) != (output, format) {
            // (Those that wait are of the size before.)
            self.pairs.all.clear();
            self.by.cut();
            self.air.settle(&self.queue)?;
            if let Some((queue, air)) = &mut self.own {
                air.settle(queue)?;
            }
            chain.change(&self.device, output, format)?;
        }
        window::shows(size);
        let look = Look {
            under: (picture.resource.clone(), format, planes[under].colours == BRIGHT),
            over: over.as_ref().map(|(t, f, bright)| (t.resource.clone(), *f, *bright)),
            output,
            area: area(size, output),
            format,
        };
        let since = self.step.comes(Instant::now(), self.held);
        let mut kept: Vec<Arc<Tex>> = vec![picture.clone()];
        kept.extend(over.iter().map(|(t, ..)| t.clone()));
        self.covered += u64::from(over.is_some());
        if self.own.is_some() {
            // (Nobody came to show them.)
            while self.pairs.full() {
                self.shows_next();
            }
            let pair = self.between(&look, &kept, since, frame)?;
            between::shows(if pair.made.is_some() { 2 } else { 1 });
            self.pairs.add(pair);
        } else {
            self.by.cut();
            self.present(&look, Some(frame), kept)?;
            between::shows(hustler_upscale::xess_chain::pictures());
        }
        self.shown += 1;
        frames::shown();
        Ok(())
    }

    /// The window goes over to its own queue for pairs, or back to the game's: its buffers belong to one queue for good, so there will be new ones.
    fn another_queue(&mut self) -> Result<(), String> {
        while !self.pairs.all.is_empty() {
            self.shows_next();
        }
        self.air.settle(&self.queue)?;
        let was = self.own.take();
        if let Some((queue, mut air)) = was {
            air.settle(&queue)?;
        } else {
            let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0, ..Default::default() };
            // SAFETY: a plain creation.
            let queue = unsafe { self.device.CreateCommandQueue(&desc) }.map_err(err("the window's own queue"))?;
            self.own = Some((queue, Air::new(&self.device)?));
        }
        // (Whatever a list needed goes with it; the card is through with all of them.)
        self.air.all.iter_mut().for_each(|f| (f.pictures.clear(), f.others.clear()).0);
        self.sheets.iter_mut().for_each(|s| s.until = 0);
        self.pairs = Pairs::default();
        self.step = Step::default();
        self.by.cut();
        self.chain = None;
        tracing::info!("viceh-pace: the window is shown from {}", if self.own.is_some() { "a queue of its own, for pictures between two" } else { "the game's queue" });
        Ok(())
    }

    /// The pair whose copies are there when the game's queue comes to `there` can be shown from now on.
    fn made(&mut self, there: u64, is: bool) {
        let now = Instant::now();
        if let Some(pair) = self.pairs.all.front_mut().filter(|p| p.there == there && p.due.is_none()) {
            pair.due = Some(if is { self.step.first(now) } else { now });
        }
    }

    /// Shows the next picture of the oldest pair.
    fn shows_next(&mut self) {
        let Some(pair) = self.pairs.all.front_mut() else { return };
        let (look, frame) = match pair.made.take() {
            Some(made) => {
                pair.due = Some(self.step.second(Instant::now()));
                (made, None)
            }
            None => {
                let pair = self.pairs.all.pop_front().expect("there is one");
                self.step.shown(Instant::now());
                (pair.own, Some((pair.frame, pair.set)))
            }
        };
        if let Err(why) = self.present(&look, frame.map(|f| f.0), Vec::new()) {
            note(&mut self.whys, why);
        }
        if let (Some((_, set)), Some((_, air))) = (frame, &self.own) {
            self.pairs.read[set] = air.n;
        }
    }

    /// Copies what the game shows and, `since` the frame before it, makes the picture between the two.
    fn between(&mut self, look: &Look, kept: &[Arc<Tex>], since: Option<Duration>, frame: u64) -> Result<Pair<Look>, String> {
        let set = self.pairs.next;
        if let Some((_, air)) = &self.own {
            air.wait(self.pairs.read[set])?;
        }
        let n = self.air.open(&self.device)?;
        let list: ID3D12GraphicsCommandList = self.air.all[n].list.cast().map_err(err("a list for a picture between two"))?;
        let mut old = Vec::new();
        let sized = |t: &Arc<Tex>, format: DXGI_FORMAT| ([t.title.width as u32, t.title.height], format);
        let (size, format) = sized(&kept[0], look.under.1);
        let over = look.over.as_ref().zip(kept.get(1)).map(|((texture, format, _), tex)| {
            let (size, format) = sized(tex, *format);
            (texture, size, format)
        });
        let copies = &mut self.copies[set];
        // SAFETY: an open list; the game's pictures lie at home, and are kept with it.
        let copied = unsafe { copies.take(&self.device, &list, (&look.under.0, size, format), over, &mut old) };
        let mut made = false;
        if let (Ok(()), Some(since), Some(chain)) = (&copied, since, &self.chain) {
            // SAFETY: as above, behind the copies.
            match unsafe { copies.make(&mut self.by, &list, &chain.swap, since) } {
                Ok(Some((shows, hold))) => {
                    self.air.all[n].others.push(hold);
                    made = shows;
                }
                Ok(None) => {}
                Err(why) => note(&mut self.whys, format!("a picture between two: {why}")),
            }
        } else {
            self.by.cut();
        }
        let flight = &mut self.air.all[n];
        flight.pictures.extend(kept.iter().cloned());
        flight.others.extend(old.into_iter().map(|t| Box::new(t) as Box<dyn std::any::Any + Send>));
        // (What was recorded so far has to run, whatever became of it: textures of ours are in other states behind it.)
        self.air.fly(n, &self.queue)?;
        copied?;
        let copies = &self.copies[set];
        let ours = |at: &Option<between::Copy>| at.as_ref().map(|c| c.texture.clone()).ok_or("a copy is missing");
        let over = look.over.as_ref().map(|(_, format, bright)| Ok::<_, &str>((ours(&copies.over)?, *format, *bright))).transpose()?;
        let with = |texture| Look { under: (texture, look.under.1, look.under.2), over: over.clone(), ..look.clone() };
        let made = if made { Some(with(ours(&copies.made)?)) } else { None };
        Ok(Pair { set, there: self.air.n, made, own: with(ours(&copies.picture)?), frame, due: None })
    }

    /// Draws it into the window's next buffer and shows that. `frame`: the game's, whose picture somebody may want to have. `kept`: what the card needs.
    fn present(&mut self, look: &Look, frame: Option<u64>, kept: Vec<Arc<Tex>>) -> Result<(), String> {
        let (air, queue) = match &mut self.own {
            Some((queue, air)) => (air, queue.clone()),
            None => (&mut self.air, self.queue.clone()),
        };
        let n = air.open(&self.device)?;
        let chain = self.chain.as_ref().ok_or("there is no window")?;
        let flight = &mut air.all[n];
        let list = flight.list.clone();
        // SAFETY: a plain query.
        let turn = unsafe { chain.swap.GetCurrentBackBufferIndex() } as usize;
        let (buffer, view) = &chain.targets[turn];
        // (They lie over the window, its bars included.)
        let panes = (self.over)(look.output);
        let by_xess = hustler_upscale::xess_chain::has_the_window();
        // SAFETY: an open list of ours; the buffer, the pictures (kept with the list) and the panels' sheets live until it has run.
        let read = unsafe {
            if by_xess {
                let plain: ID3D12GraphicsCommandList = list.cast().map_err(err("a list for Intel's library"))?;
                let (at, size) = look.area;
                let held = hustler_upscale::xess_chain::tag(&plain, &look.under.0, D3D12_RESOURCE_STATE_COMMON, at, size, size == look.output);
                flight.others.extend(held.map(|h| Box::new(h) as Box<dyn std::any::Any + Send>));
            }
            barrier(&list, buffer, Use::Shown, Use::Target);
            let part = |(texture, format, bright): &'_ (ID3D12Resource, DXGI_FORMAT, bool)| (texture.clone(), *format, *bright);
            let (under, over) = (part(&look.under), look.over.as_ref().map(part));
            let laid = Laid {
                under: Part { texture: &under.0, format: under.1, bright: under.2 },
                over: over.as_ref().map(|(t, f, bright)| Part { texture: t, format: *f, bright: *bright }),
                white: chain.white,
            };
            self.pass.draw(&self.device, &list, n as u32, *view, look.output, look.area, look.format, &laid)?;
            let mut glasses = 0;
            for pane in &panes {
                let sheet = Sheet::of(&mut self.sheets, &self.device, pane, air.fence.GetCompletedValue());
                let glass = pane.glass.filter(|_| glasses < GLASSES && viceh_glass::over(pane.at, pane.size, look.area));
                let through = match glass {
                    Some(glass) => {
                        glasses += 1;
                        barrier(&list, buffer, Use::Target, Use::CopiedFrom);
                        let seen = self.pass.behind(&self.device, &list, (n as u32, glasses - 1), (buffer, look.format, look.output), (pane, &glass), &mut flight.others);
                        barrier(&list, buffer, Use::CopiedFrom, Use::Target);
                        self.pass.onto(&list, *view, look.output);
                        // (Without what lies behind it the panel is shown as it is.)
                        seen.unwrap_or_else(|why| {
                            note(&mut self.whys, format!("a panel of glass: {why}"));
                            None
                        })
                    }
                    None => None,
                };
                let through = through.as_ref().zip(glass.as_ref());
                let laid = sheet.and_then(|at| self.pass.lay(&self.device, &list, look.format, pane, at, chain.white, through));
                // (The picture is shown without it, then.)
                if let Err(why) = laid {
                    note(&mut self.whys, format!("a panel: {why}"));
                }
            }
            let mut now = Use::Target;
            let read = if frame.is_some_and(|f| self.shots.wants(f)) {
                barrier(&list, buffer, now, Use::CopiedFrom);
                now = Use::CopiedFrom;
                Some(read_back(&self.device, &list, buffer)?)
            } else {
                None
            };
            barrier(&list, buffer, now, Use::Shown);
            read
        };
        flight.pictures.extend(kept);
        flight.others.push(Box::new((look.under.0.clone(), look.over.as_ref().map(|o| o.0.clone()))));
        air.fly(n, &queue)?;
        self.sheets.iter_mut().filter(|s| s.until == u64::MAX).for_each(|s| s.until = air.n);
        if let (Some((bytes, footprint)), Some(frame)) = (read, frame) {
            air.settle(&queue)?;
            let shot = Shot { size: look.output, format: look.format, pitch: footprint.RowPitch as usize, rows: mapped(&bytes)?, white: chain.white };
            self.shots.take(frame, shot);
        }
        if by_xess {
            hustler_upscale::xess_chain::before_present();
        }
        let done = viceh_seen::handed(&chain.swap, frame, || chain.present());
        between::shown_at(Instant::now());
        if by_xess {
            hustler_upscale::xess_chain::after_present();
        }
        done
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // (Nothing goes while the card has it. Of a device that is gone nobody has anything.)
        let _ = self.air.settle(&self.queue);
        if let Some((queue, air)) = &mut self.own {
            let _ = air.settle(queue);
        }
    }
}

/// What a buffer of the window's is used for.
#[derive(Clone, Copy)]
enum Use {
    Shown,
    Target,
    CopiedFrom,
}

impl Use {
    fn api(self) -> (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS, D3D12_BARRIER_LAYOUT) {
        match self {
            Use::Shown => (D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_ACCESS_NO_ACCESS, D3D12_BARRIER_LAYOUT_PRESENT),
            Use::Target => (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET),
            Use::CopiedFrom => (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_SOURCE, D3D12_BARRIER_LAYOUT_COPY_SOURCE),
        }
    }
}

/// # Safety
/// An open list; `buffer` lives until it has run.
unsafe fn barrier(list: &ID3D12GraphicsCommandList7, buffer: &ID3D12Resource, from: Use, to: Use) {
    let ((sync, access, layout), (next, wants, then)) = (from.api(), to.api());
    let one = [D3D12_TEXTURE_BARRIER {
        SyncBefore: sync,
        SyncAfter: next,
        AccessBefore: access,
        AccessAfter: wants,
        LayoutBefore: layout,
        LayoutAfter: then,
        // SAFETY: a borrowed pointer the barrier never releases.
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    }];
    let group = [D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: one.as_ptr() },
    }];
    // SAFETY: the caller's.
    unsafe { list.Barrier(&group) };
}

/// Records a copy of `buffer`, which is to be copied from, into memory of the processor's.
///
/// # Safety
/// As [`barrier`].
unsafe fn read_back(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList7,
    buffer: &ID3D12Resource,
) -> Result<(ID3D12Resource, D3D12_SUBRESOURCE_FOOTPRINT), String> {
    let (mut at, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0);
    let mut to: Option<ID3D12Resource> = None;
    // SAFETY: questions about a live texture, a plain creation, and a copy of all of it into a buffer made for that.
    unsafe {
        device.GetCopyableFootprints(&buffer.GetDesc(), 0, 1, 0, Some(&mut at), None, None, Some(&mut bytes));
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut to)
            .map_err(err("memory for a picture of the window"))?;
        let to = to.as_ref().ok_or("no memory for a picture of the window")?;
        let place = |r: &ID3D12Resource, kind, what| D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(r),
            Type: kind,
            Anonymous: what,
        };
        let from = place(buffer, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
        let into = place(to, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: at });
        list.CopyTextureRegion(&into, 0, 0, 0, &from, None);
    }
    Ok((to.ok_or("no memory for a picture of the window")?, at.Footprint))
}

/// What is in memory of the processor's that the card wrote.
fn mapped(from: &ID3D12Resource) -> Result<Vec<u8>, String> {
    let mut p = std::ptr::null_mut();
    // SAFETY: the card is through with it (the caller waited); read within its size.
    unsafe {
        from.Map(0, None, Some(&mut p)).map_err(err("a picture of the window"))?;
        let bytes = std::slice::from_raw_parts(p.cast::<u8>(), from.GetDesc().Width as usize).to_vec();
        from.Unmap(0, None);
        Ok(bytes)
    }
}

// ---------------------------------------------------------------------------
// The panels
// ---------------------------------------------------------------------------

/// Memory of the processor's that the card reads a panel from.
struct Sheet {
    buffer: ID3D12Resource,
    /// Where it lies for the processor, and how many texels fit.
    at: *mut u32,
    texels: usize,
    has: Arc<Pane>,
    /// The present that read it last ([`Air`]); [`u64::MAX`]: the one that is made now.
    until: u64,
}

// SAFETY: `at` is the buffer's own memory, which anybody may write who has the sheet.
unsafe impl Send for Sheet {}

impl Sheet {
    /// Where the card finds `pane`; the card is through with every present up to `done`. A sheet has a panel for as long as that is shown; then
    /// another gets it.
    fn of(all: &mut Vec<Sheet>, device: &ID3D12Device, pane: &Arc<Pane>, done: u64) -> Result<u64, String> {
        // (The card reads as many as the size says, whether they are there or not.)
        if pane.texels.len() != pane.size.iter().map(|&n| n as usize).product::<usize>() {
            return Err(format!("{} texels for {:?}", pane.texels.len(), pane.size));
        }
        let i = match all.iter().position(|s| Arc::ptr_eq(&s.has, pane)) {
            Some(i) => i,
            None => {
                let texels = pane.texels.len();
                let free = all.iter().position(|s| s.until <= done && s.texels >= texels);
                let i = match free {
                    Some(i) => i,
                    None => {
                        // (One that is too small is of no use any more.)
                        all.retain(|s| s.until > done);
                        all.push(Sheet::new(device, texels, pane.clone())?);
                        all.len() - 1
                    }
                };
                // SAFETY: there is room for as many; nobody reads it now.
                unsafe { std::ptr::copy_nonoverlapping(pane.texels.as_ptr(), all[i].at, texels) };
                all[i].has = pane.clone();
                i
            }
        };
        all[i].until = u64::MAX;
        // SAFETY: a plain question.
        Ok(unsafe { all[i].buffer.GetGPUVirtualAddress() })
    }

    fn new(device: &ID3D12Device, texels: usize, has: Arc<Pane>) -> Result<Sheet, String> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 4 * texels.max(1) as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let (mut buffer, mut at): (Option<ID3D12Resource>, _) = (None, std::ptr::null_mut());
        // SAFETY: a plain creation; it stays mapped as long as it lives.
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer)
                .map_err(err("memory for a panel"))?;
            let buffer = buffer.ok_or("no memory for a panel")?;
            buffer.Map(0, Some(&D3D12_RANGE::default()), Some(&mut at)).map_err(err("memory for a panel"))?;
            Ok(Sheet { buffer, at: at.cast(), texels, has, until: 0 })
        }
    }
}

// ---------------------------------------------------------------------------
// The lists
// ---------------------------------------------------------------------------

/// One list, and what it needs until it has run.
struct Flight {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
    until: u64,
    pictures: Vec<Arc<Tex>>,
    /// Whatever else the card needs for it.
    others: Vec<Box<dyn std::any::Any + Send>>,
}

/// The present's lists.
struct Air {
    fence: ID3D12Fence,
    n: u64,
    all: Vec<Flight>,
}

impl Air {
    fn new(device: &ID3D12Device) -> Result<Air, String> {
        // SAFETY: a plain creation.
        let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map_err(err("a fence for the present"))?;
        Ok(Air { fence, n: 0, all: Vec::new() })
    }

    /// Until the card has come to `n`.
    fn wait(&self, n: u64) -> Result<(), String> {
        // SAFETY: a fence of ours. (Without an event the call itself waits.)
        unsafe {
            if self.fence.GetCompletedValue() < n {
                self.fence.SetEventOnCompletion(n, Default::default()).map_err(err("a present"))?;
            }
        }
        Ok(())
    }

    /// Until the card is through with all, the last present as well: it comes after its list, and has the window's buffer until it is done.
    fn settle(&mut self, queue: &ID3D12CommandQueue) -> Result<(), String> {
        self.n += 1;
        // SAFETY: a fence of ours.
        unsafe { queue.Signal(&self.fence, self.n) }.map_err(err("a present"))?;
        self.wait(self.n)
    }

    /// An open list: its place.
    fn open(&mut self, device: &ID3D12Device) -> Result<usize, String> {
        // SAFETY: a plain query.
        let done = unsafe { self.fence.GetCompletedValue() };
        let oldest = (0..self.all.len()).min_by_key(|&i| self.all[i].until);
        let i = match oldest {
            Some(i) if self.all[i].until <= done || self.all.len() >= IN_THE_AIR => i,
            _ => {
                // SAFETY: plain creations. (A new list is open; it is closed so that both kinds begin alike.)
                let (allocator, list) = unsafe {
                    let allocator: ID3D12CommandAllocator =
                        device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(err("memory for the present's list"))?;
                    let list: ID3D12GraphicsCommandList =
                        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).map_err(err("the present's list"))?;
                    list.Close().map_err(err("the present's list"))?;
                    (allocator, list.cast::<ID3D12GraphicsCommandList7>().map_err(err("a list that knows barriers"))?)
                };
                self.all.push(Flight { allocator, list, until: 0, pictures: Vec::new(), others: Vec::new() });
                self.all.len() - 1
            }
        };
        self.wait(self.all[i].until)?;
        let f = &mut self.all[i];
        f.pictures.clear();
        f.others.clear();
        // SAFETY: the card is through with both.
        unsafe {
            f.allocator.Reset().map_err(err("the present's list again"))?;
            f.list.Reset(&f.allocator, None).map_err(err("the present's list again"))?;
        }
        Ok(i)
    }

    /// The list at `i` goes to the card.
    fn fly(&mut self, i: usize, queue: &ID3D12CommandQueue) -> Result<(), String> {
        let f = &mut self.all[i];
        self.n += 1;
        f.until = self.n;
        // SAFETY: a list of ours, closed here; what it uses is kept with it.
        unsafe {
            f.list.Close().map_err(err("the present's list closes"))?;
            queue.ExecuteCommandLists(&[Some(f.list.cast().map_err(err("the present's list"))?)]);
            queue.Signal(&self.fence, self.n).map_err(err("a present"))
        }
    }
}

// ---------------------------------------------------------------------------
// The window's buffers
// ---------------------------------------------------------------------------

struct Chain {
    swap: IDXGISwapChain3,
    window: usize,
    size: [u32; 2],
    format: DXGI_FORMAT,
    /// A present need not wait for the screen's refresh (one of variable refresh follows it).
    tears: bool,
    views: ID3D12DescriptorHeap,
    targets: Vec<(ID3D12Resource, D3D12_CPU_DESCRIPTOR_HANDLE)>,
    /// As [`Laid::white`].
    white: f32,
}

impl Chain {
    fn new(device: &ID3D12Device, queue: &ID3D12CommandQueue, window: usize, size: [u32; 2], format: DXGI_FORMAT) -> Result<Chain, String> {
        let hwnd = HWND(window as *mut _);
        // SAFETY: plain creations for a window of this process.
        let mut chain = unsafe {
            let factory: IDXGIFactory5 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(err("a window's buffers"))?;
            let mut can = BOOL(0);
            let asked = factory.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, (&raw mut can).cast(), size_of::<BOOL>() as u32);
            let tears = asked.is_ok() && can.as_bool() && !on("LARP_NO_TEARING");
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size[0],
                Height: size[1],
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: BUFFERS,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: flags(tears).0 as u32,
                ..Default::default()
            };
            let by_xess = factory.cast::<IDXGIFactory2>().ok().and_then(|f| hustler_upscale::xess_chain::buffers(&f, device, queue, hwnd, &desc));
            let swap: IDXGISwapChain1 = match by_xess {
                Some(chain) => chain.cast().map_err(err("a window's buffers"))?,
                None => factory.CreateSwapChainForHwnd(queue, hwnd, &desc, None, None).map_err(err("a window's buffers"))?,
            };
            between::window_is_there();
            // (Alt+Enter is the window's own affair: what DXGI makes of it shows nothing of a chain like this.)
            if let Err(e) = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER) {
                tracing::warn!("PC renderer: DXGI still handles Alt+Enter: {e}");
            }
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: BUFFERS, ..Default::default() };
            let views = device.CreateDescriptorHeap(&desc).map_err(err("views of a window's buffers"))?;
            let swap = swap.cast::<IDXGISwapChain3>().map_err(err("a window's buffers"))?;
            Chain { swap, window, size, format, tears, views, targets: Vec::new(), white: 0.0 }
        };
        chain.take(device)?;
        tracing::info!(
            "PC renderer: the window shows {}x{} of format {}{}",
            size[0],
            size[1],
            format.0,
            if chain.past_refresh() { ", not held by the screen's refresh" } else { "" }
        );
        Ok(chain)
    }

    /// The buffers as they are now.
    fn take(&mut self, device: &ID3D12Device) -> Result<(), String> {
        // SAFETY: views of live buffers in a heap that has room for them.
        unsafe {
            let first = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            for i in 0..BUFFERS {
                let buffer: ID3D12Resource = self.swap.GetBuffer(i).map_err(err("a window's buffer"))?;
                let view = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * i as usize };
                let desc = D3D12_RENDER_TARGET_VIEW_DESC { Format: self.format, ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D, ..Default::default() };
                device.CreateRenderTargetView(&buffer, Some(&desc), view);
                self.targets.push((buffer, view));
            }
        }
        Ok(())
    }

    /// The engine's picture has another size or format. (The card is through with every present.)
    fn change(&mut self, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<(), String> {
        self.targets.clear();
        // SAFETY: nobody has a buffer any more.
        unsafe { self.swap.ResizeBuffers(BUFFERS, size[0], size[1], format, flags(self.tears)) }.map_err(err("a window's buffers in another size"))?;
        (self.size, self.format) = (size, format);
        self.take(device)?;
        tracing::info!("PC renderer: the window shows {}x{} of format {} now", size[0], size[1], format.0);
        Ok(())
    }

    /// Whether a present goes past the screen's refresh. Pictures larger than the screen the window is on now are left to the desktop, which makes them
    /// smaller.
    fn past_refresh(&self) -> bool {
        self.tears && !window::larger_than_screen(self.size)
    }

    fn present(&self) -> Result<(), String> {
        let (interval, how) = match (wants_refresh(), self.past_refresh()) {
            (true, _) => (1, DXGI_PRESENT(0)),
            (false, true) => (0, DXGI_PRESENT_ALLOW_TEARING),
            (false, false) => (0, DXGI_PRESENT(0)),
        };
        // SAFETY: the window's own buffers, which nothing draws into now but what was sent.
        unsafe { self.swap.Present(interval, how) }.ok().map_err(err("a present"))
    }
}

/// The size of the window's buffer: the monitor's, if the picture has another shape and the window covers it.
fn output_size(picture: [u32; 2], monitor: Option<[u32; 2]>) -> [u32; 2] {
    monitor.filter(|&m| area(picture, m).1 != m).unwrap_or(picture)
}

#[test]
fn a_picture_keeps_its_shape_in_the_middle_of_the_window() {
    for (picture, window, wants) in [
        ([2560, 1440], [3440, 1440], ([440, 0], [2560, 1440])),
        ([1280, 720], [3440, 1440], ([440, 0], [2560, 1440])),
        ([1920, 1200], [2560, 1440], ([128, 0], [2304, 1440])),
        ([2560, 1440], [2560, 1600], ([0, 80], [2560, 1440])),
        // Bars so small that nobody sees the difference.
        ([2560, 1440], [2560, 1450], ([0, 0], [2560, 1450])),
        ([1280, 720], [2560, 1440], ([0, 0], [2560, 1440])),
    ] {
        assert_eq!(area(picture, window), wants);
    }
    assert_eq!(output_size([2560, 1440], Some([3440, 1440])), [3440, 1440]);
    assert_eq!(output_size([2560, 1440], Some([5120, 2880])), [2560, 1440], "Windows makes it larger");
    assert_eq!(output_size([2560, 1440], None), [2560, 1440]);
}

#[test]
fn the_mouse_finds_the_picture_between_the_bars() {
    lies([2560, 1440], [3440, 1440]);
    assert_eq!(bounds([3440, 1440]), [440, 0, 3000, 1440]);
    assert_eq!(bounds([1720, 720]), [220, 0, 1500, 720]);
    lies([2560, 1440], [2560, 1440]);
    assert_eq!(bounds([3440, 1440]), [0, 0, 3440, 1440], "it is stretched over the window");
    // Panels lie over the window, and so do their places.
    assert_eq!(place([1720, 720], [3440, 1440]), [0.5, 0.5]);
    assert_eq!(place([-5, 9999], [3440, 1440]), [0.0, 1.0]);
}

fn on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

/// Every present waits for the screen's refresh (`LARP_VSYNC=1`).
fn wants_refresh() -> bool {
    static WANTS: OnceLock<bool> = OnceLock::new();
    *WANTS.get_or_init(|| on("LARP_VSYNC"))
}

fn flags(tears: bool) -> DXGI_SWAP_CHAIN_FLAG {
    if tears { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING } else { DXGI_SWAP_CHAIN_FLAG(0) }
}

// ---------------------------------------------------------------------------
// The draw
// ---------------------------------------------------------------------------

/// A picture of the engine's.
struct Part<'a> {
    texture: &'a ID3D12Resource,
    format: DXGI_FORMAT,
    /// It is made for a screen in HDR.
    bright: bool,
}

/// What the window is to show.
struct Laid<'a> {
    under: Part<'a>,
    over: Option<Part<'a>>,
    /// On a screen in HDR: how bright white is that nobody made for it (nits). 0: the screen is none.
    white: f32,
}

/// What a pipeline draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Draws {
    Pictures,
    Panel,
    /// ... through which the game is seen.
    Glass,
    /// The two steps before that.
    Smaller,
    Softer,
}

struct Pass {
    signature: ID3D12RootSignature,
    /// Two views for each list, and behind all of those each list's own for its panels of glass.
    views: ID3D12DescriptorHeap,
    /// The pipelines for each format of a window.
    made: Vec<((DXGI_FORMAT, Draws), ID3D12PipelineState)>,
    /// What panels of glass are looked through with. There is none before the first such panel.
    behind: Behind,
}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let parameters = [
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: 16, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            // A panel's texels.
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Descriptor: D3D12_ROOT_DESCRIPTOR1::default() },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let stretch = [D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: D3D12_FLOAT32_MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        }];
        let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
            Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
            Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
                Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                    NumParameters: parameters.len() as u32,
                    pParameters: parameters.as_ptr(),
                    NumStaticSamplers: 1,
                    pStaticSamplers: stretch.as_ptr(),
                    Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
                },
            },
        };
        // SAFETY: descriptions that live for the calls.
        unsafe {
            let mut blob = None;
            D3D12SerializeVersionedRootSignature(&desc, &mut blob, None).map_err(err("the present's root signature"))?;
            let blob = blob.ok_or("no root signature for the present")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let heap = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (2 + GLASSES * viceh_glass::VIEWS) * IN_THE_AIR as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            };
            Ok(Pass {
                signature: device.CreateRootSignature(0, bytes).map_err(err("the present's root signature"))?,
                views: device.CreateDescriptorHeap(&heap).map_err(err("views for the present"))?,
                made: Vec::new(),
                behind: Behind::default(),
            })
        }
    }

    fn pipeline(&mut self, device: &ID3D12Device, format: DXGI_FORMAT, draws: Draws) -> Result<ID3D12PipelineState, String> {
        if let Some((_, p)) = self.made.iter().find(|(of, _)| *of == (format, draws)) {
            return Ok(p.clone());
        }
        let code = |c: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: c.as_ptr().cast(), BytecodeLength: c.len() };
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(self.signature.clone())),
            VS: code(CORNER),
            PS: code(match draws {
                Draws::Pictures => TEXEL,
                Draws::Panel => PANE,
                Draws::Glass => GLASSY,
                Draws::Smaller => SHRINK,
                Draws::Softer => SOFTEN,
            }),
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        desc.RTVFormats[0] = format;
        let blend = &mut desc.BlendState.RenderTarget[0];
        blend.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        if matches!(draws, Draws::Panel | Draws::Glass) {
            // (Its colours are multiplied by how much it covers.)
            blend.BlendEnable = true.into();
            (blend.SrcBlend, blend.DestBlend, blend.BlendOp) = (D3D12_BLEND_ONE, D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_OP_ADD);
            (blend.SrcBlendAlpha, blend.DestBlendAlpha, blend.BlendOpAlpha) = (D3D12_BLEND_ZERO, D3D12_BLEND_ONE, D3D12_BLEND_OP_ADD);
        }
        // SAFETY: a description that lives for the call, with programs of ours.
        let made = unsafe { device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc) };
        // SAFETY: the reference it took above, once.
        unsafe { ManuallyDrop::drop(&mut desc.pRootSignature) };
        let made = made.map_err(err("the present's pipeline"))?;
        self.made.push(((format, draws), made.clone()));
        Ok(made)
    }

    /// Records what is needed to look through a panel: `n` is the list's place, `which` of its panels of glass this is. The window's buffer is to be
    /// copied from meanwhile. The list needs [`Self::onto`] behind this, however it went.
    ///
    /// # Safety
    /// As [`Self::lay`]; `old` lives until the list has run.
    unsafe fn behind(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        (n, which): (u32, u32),
        buffer: (&ID3D12Resource, DXGI_FORMAT, [u32; 2]),
        (pane, glass): (&Pane, &larp_overlay::Glass),
        old: &mut Vec<Box<dyn std::any::Any + Send>>,
    ) -> Result<Option<Through>, String> {
        let steps = Steps {
            shrink: self.pipeline(device, viceh_glass::DRAWS_INTO, Draws::Smaller)?,
            soften: self.pipeline(device, viceh_glass::DRAWS_INTO, Draws::Softer)?,
        };
        let turn = IN_THE_AIR as u32;
        let first = 2 * turn + (n % turn * GLASSES + which) * viceh_glass::VIEWS;
        // SAFETY: the caller's; the views are this list's and this panel's alone.
        unsafe { self.behind.take(device, list, &steps, buffer, (pane.at, pane.size, glass), (&self.views, first), old) }
    }

    /// What is drawn next goes into the window's buffer again.
    ///
    /// # Safety
    /// An open list.
    unsafe fn onto(&self, list: &ID3D12GraphicsCommandList7, target: D3D12_CPU_DESCRIPTOR_HANDLE, size: [u32; 2]) {
        // SAFETY: the caller's.
        unsafe {
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: size[0] as f32, Height: size[1] as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.OMSetRenderTargets(1, Some(&target), false, None);
        }
    }

    /// Lays a panel over what [`Self::draw`] has drawn; its texels are at `sheet` for the card. `white`: as [`Laid::white`]. `through`: what the game
    /// shows of itself behind it.
    ///
    /// # Safety
    /// The list [`Self::draw`] was called with last, still open; the sheet lives until it has run.
    #[allow(clippy::too_many_arguments)]
    unsafe fn lay(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        format: DXGI_FORMAT,
        pane: &Pane,
        sheet: u64,
        white: f32,
        through: Option<(&Through, &larp_overlay::Glass)>,
    ) -> Result<(), String> {
        let pipeline = self.pipeline(device, format, if through.is_some() { Draws::Glass } else { Draws::Panel })?;
        let ([x, y], [width, height]) = (pane.at, pane.size);
        let mut constants = vec![x, y, width, height, white.to_bits()];
        if let Some((through, glass)) = through {
            let [fx, fy] = through.from.map(|n| n as f32);
            let ([pw, ph], [mw, mh]) = (through.pixel, through.most);
            constants.push(through.view);
            constants.extend([fx, fy, pw, ph, mw, mh, glass.corner, glass.bend].map(f32::to_bits));
            constants.push(glass.light.into());
        }
        let room = RECT { left: x as i32, top: y as i32, right: (x + width) as i32, bottom: (y + height) as i32 };
        // SAFETY: the caller's.
        unsafe {
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.SetGraphicsRootShaderResourceView(1, sheet);
            list.RSSetScissorRects(&[room]);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }

    /// Draws it into `target`, a buffer of `size` and `format`: the picture from `begins` on, `shown` large, and black beside it. `n`: the list's place.
    ///
    /// # Safety
    /// An open list; the pictures lie as the renderer leaves them (`layouts.rs`), and live until it has run.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        n: u32,
        target: D3D12_CPU_DESCRIPTOR_HANDLE,
        size: [u32; 2],
        (begins, shown): ([u32; 2], [u32; 2]),
        format: DXGI_FORMAT,
        laid: &Laid,
    ) -> Result<(), String> {
        const COVERED: u32 = 1;
        const UNDER_IS_PLAIN: u32 = 2;
        const OVER_IS_PLAIN: u32 = 4;
        let pipeline = self.pipeline(device, format, Draws::Pictures)?;
        let slot = 2 * (n % IN_THE_AIR as u32);
        // SAFETY: the caller's; the slots are this list's alone.
        unsafe {
            let first = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            for (i, part) in [Some(&laid.under), laid.over.as_ref()].into_iter().enumerate() {
                let Some(part) = part else { continue };
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: part.format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * (slot as usize + i) };
                device.CreateShaderResourceView(part.texture, Some(&desc), at);
            }
            let bright = laid.white > 0.0;
            let mut what = 0;
            if bright && !laid.under.bright {
                what |= UNDER_IS_PLAIN;
            }
            if let Some(over) = &laid.over {
                what |= COVERED | if bright && !over.bright { OVER_IS_PLAIN } else { 0 };
            }
            let [w, h, x, y] = [shown[0], shown[1], begins[0], begins[1]].map(|n| (n as f32).to_bits());
            let constants = [slot, slot + 1, what, laid.white.to_bits(), w, h, x, y, CORRECTED.load(Relaxed), sharpened()];
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.signature);
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: size[0] as f32, Height: size[1] as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { right: size[0] as i32, bottom: size[1] as i32, ..Default::default() }]);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Pictures of the window for the test scenes
// ---------------------------------------------------------------------------

/// For whoever asked for one ([`pictures`]).
pub(super) struct Asked;

impl Shots for Asked {
    fn wants(&self, frame: u64) -> bool {
        pictures::wanted(frame)
    }

    fn take(&self, frame: u64, shot: Shot) {
        pictures::give(frame, move || {
            let [width, height] = shot.size.map(|n| n as usize);
            let order = if shot.format == DXGI_FORMAT_B8G8R8A8_UNORM { [2, 1, 0] } else { [0, 1, 2] };
            let texels = plain(&shot).map(|rows| {
                let rows = rows.chunks(shot.pitch).take(height).flat_map(|row| row[..4 * width].chunks_exact(4));
                rows.flat_map(|t| order.map(|c| t[c])).collect()
            });
            texels.map(|texels| (shot.size, texels)).ok_or_else(|| format!("a picture of format {} is not written down", shot.format.0))
        });
    }
}

/// The picture with eight bits a colour, as an ordinary screen would show it.
fn plain(shot: &Shot) -> Option<Vec<u8>> {
    match shot.format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM => Some(shot.rows.clone()),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let word = |w: &[u8]| {
                let w = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                let c = [w & 1023, w >> 10 & 1023, w >> 20 & 1023].map(|c| f64::from(c) / 1023.0);
                let [r, g, b] = if shot.white > 0.0 { dimmed(c, f64::from(shot.white)) } else { c }.map(|c| (c * 255.0).round() as u8);
                [r, g, b, 255]
            };
            Some(shot.rows.chunks_exact(4).flat_map(word).collect())
        }
        _ => None,
    }
}

/// A colour for a screen in HDR as an ordinary one shows it, where white is `white` nits: brighter ones are white.
fn dimmed(c: [f64; 3], white: f64) -> [f64; 3] {
    let nits = c.map(|c| {
        let p = c.powf(1.0 / 78.84375);
        10000.0 * ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(1.0 / 0.1593017578125)
    });
    // BT.2020 to BT.709.
    const NARROW: [[f64; 3]; 3] = [[1.6604910, -0.5876411, -0.0728499], [-0.1245505, 1.1328999, -0.0083494], [-0.0181508, -0.1005789, 1.1187297]];
    NARROW.map(|row| (row.iter().zip(nits).map(|(m, n)| m * n).sum::<f64>() / white).clamp(0.0, 1.0).powf(1.0 / 2.2))
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
