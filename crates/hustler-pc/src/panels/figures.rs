//! How the game runs, in a corner of the picture (F9): how long its frames take, and what they cost the PC. `larp-overlay` draws it.
use larp_overlay::perf::{Cpu, Full, Lows, Pipelines};
use larp_overlay::{Limiter, PerfView, Vram};

/// Which of them the full panel shows. The player has a switch for each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Which(pub(super) u32);

impl Which {
    pub(super) const EVERY: Which = Which(1);
    pub(super) const FRAMES: Which = Which(1 << 1);
    pub(super) const CARD: Which = Which(1 << 2);
    pub(super) const CARD_CLOCK: Which = Which(1 << 3);
    pub(super) const CARD_WARMTH: Which = Which(1 << 4);
    pub(super) const CARD_POWER: Which = Which(1 << 5);
    pub(super) const CARD_MEMORY: Which = Which(1 << 6);
    pub(super) const PROCESSOR: Which = Which(1 << 7);
    pub(super) const PROCESSOR_CLOCK: Which = Which(1 << 8);
    pub(super) const PROCESSOR_POWER: Which = Which(1 << 9);
    pub(super) const THREAD: Which = Which(1 << 10);
    pub(super) const MEMORY: Which = Which(1 << 11);
    pub(super) const RESERVED: Which = Which(1 << 12);
    pub(super) const LARGE: Which = Which(1 << 13);
    pub(super) const LIMIT: Which = Which(1 << 14);
    pub(super) const STUTTERS: Which = Which(1 << 15);
    pub(super) const PICTURE: Which = Which(1 << 16);

    /// Those that only a [`larp_overlay::Look`] has a place for.
    pub(super) const OF_A_LOOK: [(&'static str, Which); 3] = [("f9_limiter", Self::LIMIT), ("f9_stutters", Self::STUTTERS), ("f9_picture", Self::PICTURE)];

    /// The options' keys (`settings/ours.rs`), in the order the menu has them.
    pub(super) const ALL: [(&'static str, Which); 14] = [
        ("f9_all", Self::EVERY),
        ("f9_frames", Self::FRAMES),
        ("f9_cpu_load", Self::PROCESSOR),
        ("f9_cpu_clock", Self::PROCESSOR_CLOCK),
        ("f9_cpu_power", Self::PROCESSOR_POWER),
        ("f9_busiest_thread", Self::THREAD),
        ("f9_ram", Self::MEMORY),
        ("f9_ram_reserved", Self::RESERVED),
        ("f9_large_pages", Self::LARGE),
        ("f9_gpu_load", Self::CARD),
        ("f9_gpu_clock", Self::CARD_CLOCK),
        ("f9_gpu_temperature", Self::CARD_WARMTH),
        ("f9_gpu_power", Self::CARD_POWER),
        ("f9_vram", Self::CARD_MEMORY),
    ];

    pub(super) fn of(key: &str) -> Option<Which> {
        Self::ALL.iter().chain(&Self::OF_A_LOOK).find(|(k, _)| *k == key).map(|(_, which)| *which)
    }

    /// What has to be known for them in a look, where `few` of them are shown, or all.
    pub(super) fn asks(self, few: bool) -> Which {
        let brief = Self::CARD.0 | Self::PROCESSOR.0 | Self::CARD_MEMORY.0;
        let limit = if self.has(Self::LIMIT) { Self::CARD.0 | Self::THREAD.0 | Self::CARD_MEMORY.0 } else { 0 };
        match few {
            true if self.has(Self::EVERY) => Which(brief | limit),
            true => Which(self.0 & brief | limit),
            false => Which(self.0 | limit),
        }
    }

    /// Whether `one` of them is shown.
    pub(super) fn has(self, one: Which) -> bool {
        self.0 & (one.0 | Self::EVERY.0) != 0
    }
}

/// The numbers. Whatever is not known has no line.
#[derive(Clone, Default, Debug)]
pub(super) struct Figures {
    /// How long a frame took on average in the last second (milliseconds, as all of them here).
    pub(super) frame: Option<f32>,
    /// ... on average the slowest hundredth of the frames of the last minute, the slowest thousandth, and the longest.
    pub(super) slow: Option<[f32; 3]>,
    /// The last frames, one after the other.
    pub(super) last: Vec<f32>,
    /// How many of the last minute's took far longer than those before them.
    pub(super) stutters: u32,
    /// How busy the graphics card is (percent), and its memory: what the game has of it, and what it may have.
    pub(super) card: Option<f32>,
    pub(super) card_memory: Option<[u64; 2]>,
    /// Its clock (MHz), how warm it is (degrees C), and what it takes (percent of its limit).
    pub(super) card_is: [Option<f32>; 3],
    /// How busy the processor is: with the game, with everything.
    pub(super) processor: Option<[f32; 2]>,
    /// Its clock (MHz), what it takes (watts), and how much of one core the busiest thread has (percent).
    pub(super) processor_is: [Option<f32>; 3],
    /// Ordinary memory: what the game has in use, what it has asked Windows for, and what the PC has.
    pub(super) memory: Option<[u64; 3]>,
    /// Memory in large pages, if the player wants them: what is in use, and what there is.
    pub(super) large: Option<[u64; 2]>,
    /// Pipelines that are there, that are being made, and that wait for that.
    pub(super) pipelines: [u64; 3],
}

/// Columns of the graph.
const COLUMNS: usize = 200;

impl Figures {
    /// What the times of the last minute's frames say, the oldest first.
    pub(super) fn of_frames(times: &[f32]) -> Figures {
        let mut second = 0.0;
        let recent = times.iter().rev().take_while(|&&t| {
            let within = second < 1000.0;
            second += t;
            within
        });
        let recent: Vec<_> = recent.copied().collect();
        let mean = |of: &[f32]| of.iter().sum::<f32>() / of.len() as f32;
        let mut sorted = times.to_vec();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let slowest = |part: usize| mean(&sorted[..sorted.len().div_ceil(part)]);
        Figures {
            frame: (!recent.is_empty()).then(|| mean(&recent)),
            slow: (!sorted.is_empty()).then(|| [slowest(100), slowest(1000), sorted[0]]),
            last: times[times.len().saturating_sub(COLUMNS)..].to_vec(),
            stutters: stutters(times),
            ..Figures::default()
        }
    }

    pub(super) fn fps(&self) -> Option<f32> {
        self.frame.filter(|&ms| ms > 0.0).map(|ms| 1000.0 / ms)
    }

    /// The panel: so much of it, or only how fast the game runs. `sizes`: what the game draws at, and what it shows.
    pub(super) fn view(&self, all: Option<Which>, version: &str, sizes: ([u32; 2], [u32; 2])) -> PerfView {
        let frames = all.is_none_or(|which| which.has(Which::FRAMES));
        PerfView {
            version: version.into(),
            fps: self.fps(),
            frame_ms: self.frame,
            frames_ms: if frames { self.last.clone() } else { Vec::new() },
            frame_generation: None,
            render: (sizes.1[0] > 0).then_some(sizes),
            lows: self.slow.filter(|_| frames).map(|[one_percent_ms, tenth_percent_ms, longest_ms]| Lows { one_percent_ms, tenth_percent_ms, longest_ms }),
            limiter: None,
            full: all.map(|which| Box::new(self.full(which))),
            ..PerfView::default()
        }
    }

    /// The same for a panel in a [`larp_overlay::Look`], which has more to show. `few`: only how fast the game runs, and how busy the PC is with it.
    pub(super) fn view_in(&self, few: bool, which: Which, sizes: ([u32; 2], [u32; 2])) -> PerfView {
        const BRIEF: [Which; 3] = [Which::CARD, Which::PROCESSOR, Which::CARD_MEMORY];
        let brief = Which(BRIEF.iter().filter(|one| which.has(**one)).fold(0, |all, one| all | one.0));
        PerfView {
            render: (sizes.1[0] > 0 && which.has(Which::PICTURE)).then_some(sizes),
            limiter: self.limit().filter(|_| which.has(Which::LIMIT)),
            stutters: which.has(Which::STUTTERS).then_some(self.stutters),
            brief: few.then(|| Box::new(self.full(brief))),
            ..self.view((!few).then_some(which), "", sizes)
        }
    }

    /// What the frame rate would be higher without.
    fn limit(&self) -> Option<Limiter> {
        let says = |headline: &str, urgent| Some(Limiter { headline: headline.into(), figure: None, tip: None, urgent });
        if self.card_memory.is_some_and(|[used, budget]| budget > 0 && used as f64 >= 0.97 * budget as f64) {
            return says("VRAM is full", true);
        }
        if self.card.is_some_and(|busy| busy >= 95.0) {
            return says("Limited by GPU", false);
        }
        self.processor_is[2].filter(|&busy| busy >= 90.0).and_then(|_| says("Limited by CPU", false))
    }

    /// What is not shown is taken out here, too: some of it is known all the same.
    fn full(&self, which: Which) -> Full {
        let [ram, reserved, ram_total] = self.memory.unwrap_or_default();
        let shown = |one: Which| self.memory.is_some() && which.has(one);
        let [gpu_mhz, gpu_degrees, gpu_power] = self.card_is;
        let [cpu_mhz, cpu_watts, busiest_thread] = self.processor_is;
        let [ready, making, queued] = self.pipelines;
        Full {
            gpu_percent: self.card.filter(|_| which.has(Which::CARD)),
            gpu_mhz: gpu_mhz.filter(|_| which.has(Which::CARD_CLOCK)),
            gpu_degrees: gpu_degrees.filter(|_| which.has(Which::CARD_WARMTH)),
            gpu_power: gpu_power.filter(|_| which.has(Which::CARD_POWER)),
            cpu: self.processor.filter(|_| which.has(Which::PROCESSOR)).map(|[own, pc]| Cpu { own, pc }),
            cpu_mhz: cpu_mhz.filter(|_| which.has(Which::PROCESSOR_CLOCK)),
            cpu_watts: cpu_watts.filter(|_| which.has(Which::PROCESSOR_POWER)),
            busiest_thread: busiest_thread.filter(|_| which.has(Which::THREAD)),
            ram: shown(Which::MEMORY).then_some(ram),
            ram_reserved: Some(reserved).filter(|&bytes| bytes > 0 && shown(Which::RESERVED)),
            ram_total,
            large_pages: self.large.filter(|_| which.has(Which::LARGE)),
            vram: vram(self.card_memory.filter(|_| which.has(Which::CARD_MEMORY))),
            pipelines: Pipelines { ready, making, queued },
            ..Full::default()
        }
    }
}

/// Frames that took twice as long as the ones before them on average, and long enough to be seen.
fn stutters(times: &[f32]) -> u32 {
    const BEFORE: f32 = 20.0;
    const SEEN: f32 = 8.0;
    let mut usual = None;
    let late = times.iter().filter(|&&t| {
        let before = *usual.get_or_insert(t);
        // (A late one alone does not change what is usual by much.)
        usual = Some(before + (t.min(2.0 * before) - before) / BEFORE);
        t > 2.0 * before && t > before + SEEN
    });
    late.count() as u32
}

/// The card's memory: what the game has of it, and what it may have.
pub(super) fn vram(card: Option<[u64; 2]>) -> Option<Vram> {
    card.map(|[used, budget]| Vram { used, target: None, budget, pools: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_second_and_the_slowest_frames_of_a_minute() {
        // A minute of sixty a second, of which three frames are late, then a second of a hundred.
        let mut times = vec![1000.0 / 60.0; 3600];
        (times[7], times[900], times[1800]) = (300.0, 60.0, 90.0);
        times.extend([10.0; 100]);
        let f = Figures::of_frames(&times);
        assert_eq!((f.frame, f.fps()), (Some(10.0), Some(100.0)));
        let [hundredth, thousandth, longest] = f.slow.unwrap();
        // Thirty-seven of 3700, and four.
        let usual = 1000.0 / 60.0;
        assert!((hundredth - (450.0 + 34.0 * usual) / 37.0).abs() < 1e-2, "{hundredth}");
        assert!((thousandth - (450.0 + usual) / 4.0).abs() < 1e-2, "{thousandth}");
        assert_eq!((longest, f.last.len()), (300.0, COLUMNS));
        // One frame longer than a second is the last second's; and before the first there is nothing.
        assert_eq!(Figures::of_frames(&[5.0, 2000.0]).frame, Some(2000.0));
        let none = Figures::of_frames(&[]);
        assert!(none.fps().is_none() && none.slow.is_none() && none.last.is_empty());
    }

    #[test]
    fn a_stutter_is_a_frame_much_later_than_those_before_it() {
        let mut times = vec![16.7; 600];
        (times[100], times[300], times[301]) = (60.0, 40.0, 24.0);
        assert_eq!(Figures::of_frames(&times).stutters, 2);
        // A place where every frame takes longer is slow, and stutters once at most.
        times.extend([40.0; 300]);
        assert!(Figures::of_frames(&times).stutters <= 14);
        assert_eq!(stutters(&[2.0, 5.0, 2.0]), 0, "nobody sees that");
    }

    #[test]
    fn a_look_gets_what_the_switches_say_and_what_holds_the_rate_back() {
        let mut f = Figures::of_frames(&[20.0; 100]);
        (f.card, f.card_memory, f.processor, f.processor_is) = (Some(97.0), Some([10 << 30, 15 << 30]), Some([41.6, 55.0]), [None, None, Some(95.0)]);
        let sizes = ([1706, 960], [2560, 1440]);
        let of = |f: &Figures, few, which| f.view_in(few, which, sizes);
        let card = of(&f, true, Which(Which::CARD.0 | Which::LIMIT.0));
        let brief = card.brief.as_deref().unwrap();
        assert!(card.full.is_none() && brief.gpu_percent == Some(97.0) && brief.cpu.is_none() && brief.vram.is_none() && card.render.is_none());
        assert_eq!(card.limiter.unwrap().headline, "Limited by GPU");
        let all = of(&f, false, Which::EVERY);
        assert!(all.brief.is_none() && all.render == Some(sizes) && all.stutters == Some(0) && all.full.unwrap().busiest_thread == Some(95.0));
        f.card = Some(70.0);
        assert_eq!(f.limit().unwrap().headline, "Limited by CPU");
        f.card_memory = Some([15 << 30, 15 << 30]);
        assert_eq!(f.limit().map(|l| (l.headline, l.urgent)), Some(("VRAM is full".into(), true)));
        assert!(of(&f, true, Which(0)).limiter.is_none());
    }

    #[test]
    fn a_panel_has_what_is_known_and_can_be_drawn() {
        let mut f = Figures::of_frames(&[20.0; 100]);
        let sizes = ([1706, 960], [2560, 1440]);
        let few = f.view(None, "1", sizes);
        assert!(few.full.is_none() && few.fps == Some(50.0) && few.render == Some(sizes));
        (f.card, f.card_memory, f.processor, f.memory, f.pipelines) = (Some(97.4), Some([11 << 30, 15 << 30]), Some([41.6, 55.0]), Some([13 << 30, 27 << 30, 32 << 30]), [5386, 7, 12]);
        let all = f.view(Some(Which::EVERY), "1", sizes);
        let full = all.full.as_deref().unwrap();
        assert_eq!((full.gpu_percent, (full.pipelines.ready, full.pipelines.making, full.pipelines.queued), full.vram.as_ref().map(|v| v.used)), (Some(97.4), (5386, 7, 12), Some(11 << 30)));
        assert!(all.size().height > few.size().height);
        for view in [few, all, Figures::default().view(Some(Which::EVERY), "", ([0; 2], [0; 2]))] {
            assert!(view.draw(&larp_overlay::Theme::EMBER_VODKA, 1.0).width > 1);
        }
    }

    /// Each switch has its own part of the panel, and with it the panel is as much taller. What nobody knows takes no room.
    #[test]
    fn every_switch_shows_its_own_figure() {
        let mut f = Figures::of_frames(&[20.0; 100]);
        let view = |f: &Figures, which| f.view(Some(which), "1", ([1706, 960], [2560, 1440]));
        assert_eq!(view(&f, Which::EVERY).size(), view(&f, Which::FRAMES).size(), "only the frames are known");
        (f.card, f.card_is, f.card_memory) = (Some(97.4), [Some(2790.0), Some(61.0), Some(88.4)], Some([11 << 30, 15 << 30]));
        (f.processor, f.processor_is, f.memory) = (Some([41.6, 55.0]), [Some(4870.0), Some(63.2), Some(88.0)], Some([10 << 30, 27 << 30, 32 << 30]));
        f.large = Some([1800 << 20, 1948 << 20]);
        let (none, all) = (view(&f, Which(0)), view(&f, Which::EVERY));
        let each = Which::ALL.into_iter().skip(1).map(|(key, which)| {
            let more = view(&f, which).size().height - none.size().height;
            assert!(more > 10.0, "{key}: {more}");
            which.0
        });
        let every = Which(each.fold(0, |a, b| a | b));
        assert_eq!(view(&f, every), all);
        assert_eq!(all.size().width, none.size().width);
        // Whatever is on: it can be drawn.
        for bits in 0..1 << 14 {
            assert!(view(&f, Which(bits)).size().height <= all.size().height, "{bits:b}");
        }
        let full = none.full.unwrap();
        assert_eq!(*full, Full { ram_total: 32 << 30, ..Full::default() });
    }
}
