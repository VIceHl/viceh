//! The processor's clock and what it takes, from the counters Windows keeps for everybody (PDH). They need no rights. The clock is there on every PC, the
//! power only where Windows reads the processor's own meter. What is not wanted has no counter, and without one nothing is asked.
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::Power::{CallNtPowerInformation, PROCESSOR_POWER_INFORMATION, ProcessorInformation};
use windows_sys::core::w;

/// Counters that are asked together.
pub(super) struct Counters {
    query: PDH_HQUERY,
    /// How fast the cores run, in percent of their base clock, and that clock (MHz).
    speed: Option<(PDH_HCOUNTER, f32)>,
    /// What each meter reads (milliwatts).
    meters: Option<PDH_HCOUNTER>,
    asked: Option<Instant>,
    /// The clock (MHz) and the power (watts).
    said: [Option<f32>; 2],
}

/// Percentages over a hundred stay as they are. (`PDH_FMT_NOCAP100`, which windows-sys does not have.)
const UNCAPPED: PDH_FMT = 0x8000;

impl Counters {
    /// So often they are asked: Windows takes ten milliseconds and more to answer while the game runs.
    const OVER: Duration = Duration::from_millis(1900);

    /// Those for the clock and for the power, as far as they are wanted. Nothing: this PC has none of them.
    pub(super) fn new([clock, power]: [bool; 2]) -> Option<Counters> {
        let mut query = std::ptr::null_mut();
        // SAFETY: room for the answer.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        // (From here on it is closed when it goes.)
        let mut all = Counters { query, speed: None, meters: None, asked: None, said: [None; 2] };
        let add = |path| {
            let mut counter = std::ptr::null_mut();
            // SAFETY: an open query, a path that ends, room for the answer.
            (unsafe { PdhAddEnglishCounterW(query, path, 0, &mut counter) } == 0).then_some(counter)
        };
        if clock {
            all.speed = base_clock().and_then(|base| Some((add(w!(r"\Processor Information(_Total)\% Processor Performance"))?, base)));
        }
        if power {
            all.meters = add(w!(r"\Energy Meter(*)\Power"));
        }
        (all.speed.is_some() || all.meters.is_some()).then_some(all)
    }

    /// What they say now, or said when they were last asked.
    pub(super) fn now(&mut self, now: Instant) -> [Option<f32>; 2] {
        if self.asked.is_none_or(|before| now.saturating_duration_since(before) >= Self::OVER) {
            self.asked = Some(now);
            // SAFETY: an open query.
            let known = unsafe { PdhCollectQueryData(self.query) } == 0;
            self.said = if known { [self.clock(), self.power()] } else { [None; 2] };
        }
        self.said
    }

    fn clock(&self) -> Option<f32> {
        let (counter, base) = self.speed?;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // (Above the base clock it is more than a hundred.) SAFETY: a counter of the query, and room for the answer.
        let known = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE | UNCAPPED, std::ptr::null_mut(), &mut value) } == 0 && good(value.CStatus);
        // SAFETY: it was asked for as such.
        let percent = known.then(|| unsafe { value.Anonymous.doubleValue } as f32)?;
        Some(base * percent / 100.0).filter(|&mhz| mhz > 0.0)
    }

    fn power(&self) -> Option<f32> {
        let counter = self.meters?;
        let (mut bytes, mut count) = (0, 0);
        // SAFETY: a question about the room that is needed, then one with that room, aligned as its entries are.
        unsafe {
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, std::ptr::null_mut()) != PDH_MORE_DATA {
                return None;
            }
            // (Behind the entries stand their names.)
            let mut room = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())];
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, room.as_mut_ptr()) != 0 {
                return None;
            }
            let entries = room.iter().take(count as usize).filter(|e| good(e.FmtValue.CStatus) && !e.szName.is_null());
            let read = entries.map(|e| (windows::core::PCWSTR(e.szName).to_string().unwrap_or_default(), e.FmtValue.Anonymous.doubleValue));
            packages(read)
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: its own query, once; the counters go with it.
        unsafe { PdhCloseQuery(self.query) };
    }
}

fn good(status: u32) -> bool {
    status == PDH_CSTATUS_VALID_DATA || status == PDH_CSTATUS_NEW_DATA
}

/// What the processor takes as a whole, in watts. There are meters for its cores and other parts of it as well, and on some PCs for quite other things.
fn packages(meters: impl Iterator<Item = (String, f64)>) -> Option<f32> {
    let whole = meters.filter(|(name, _)| name.to_ascii_uppercase().contains("PKG")).map(|(_, milliwatts)| milliwatts);
    let sum: f64 = whole.sum();
    (sum > 0.0).then_some((sum / 1000.0) as f32)
}

/// The clock the processor is sold with (MHz): of its fastest cores, if they differ.
fn base_clock() -> Option<f32> {
    // (As many as one group of processors can have.)
    let mut each = [PROCESSOR_POWER_INFORMATION::default(); 64];
    let count = std::thread::available_parallelism().map_or(1, |n| n.get()).min(64);
    // SAFETY: room for an entry for each processor, and its size.
    let known = unsafe { CallNtPowerInformation(ProcessorInformation, std::ptr::null(), 0, each.as_mut_ptr().cast(), size_of_val(&each) as u32) } == 0;
    let most = each[..count].iter().map(|p| p.MaxMhz).max()?;
    (known && most > 0).then_some(most as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_processor_counts_and_not_its_parts() {
        let of = |all: &[(&str, f64)]| packages(all.iter().map(|&(name, n)| (name.to_owned(), n)));
        assert_eq!(of(&[("RAPL_Package0_PKG", 63_200.0), ("RAPL_Package0_PP0", 41_000.0), ("RAPL_Package0_DRAM", 5000.0), ("_Total", 109_200.0)]), Some(63.2));
        assert_eq!(of(&[("RAPL_Package0_PKG", 60_000.0), ("RAPL_Package1_PKG", 40_000.0)]), Some(100.0));
        assert_eq!((of(&[]), of(&[("Battery", 9000.0)]), of(&[("RAPL_Package0_PKG", 0.0)])), (None, None, None));
    }

    /// Whatever this PC has: what it says is possible.
    #[test]
    fn windows_says_how_the_processor_does() {
        assert!(Counters::new([false; 2]).is_none(), "nothing is wanted");
        let Some(mut counters) = Counters::new([true; 2]) else { return println!("no counters here") };
        let t = Instant::now();
        counters.now(t);
        std::thread::sleep(Duration::from_millis(1950));
        let before = Instant::now();
        let said = counters.now(before);
        println!("{said:?}, asked in {:?}", before.elapsed());
        let [mhz, watts] = said;
        assert!(mhz.is_none_or(|m| (100.0..10_000.0).contains(&m)) && watts.is_none_or(|w| (0.0..2000.0).contains(&w)), "{said:?}");
        assert_eq!(counters.now(before + Duration::from_millis(100)), said, "not asked again so soon");
    }
}
