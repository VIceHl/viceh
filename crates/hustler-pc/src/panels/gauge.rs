//! How the graphics card does, from Windows itself: how busy it is, its clock, how warm it is and what it takes. The task manager asks the same way, so it holds for
//! every maker's card and needs no library of theirs. A few plain questions once a second, and only
//! those whose answer somebody wants to see.
use std::time::{Duration, Instant};

use windows_sys::Wdk::Graphics::Direct3D::*;
use windows_sys::Win32::Foundation::LUID;

/// What Windows says of the card. What it does not know is not there.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Gauge {
    /// How busy its busiest part is, in percent.
    pub(super) busy: Option<f32>,
    pub(super) mhz: Option<f32>,
    pub(super) degrees: Option<f32>,
    /// Of the most it may take, in percent.
    pub(super) power: Option<f32>,
}

/// The card that is asked, and what each of its parts had run for when that was last asked.
pub(super) struct Card {
    luid: LUID,
    /// Windows' handle of it; nought: it gave none, and there is no warmth to read.
    handle: u32,
    ran: Vec<i64>,
    looked: Option<Instant>,
    asked: Option<Instant>,
    said: Gauge,
}

impl Card {
    /// Shorter than this the times say little.
    const OVER: Duration = Duration::from_millis(900);

    pub(super) fn new([low, high]: [u32; 2]) -> Option<Card> {
        let luid = LUID { LowPart: low, HighPart: high as i32 };
        let all = question(luid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0)?;
        // SAFETY: the answer to that question.
        let parts = unsafe { all.QueryResult.AdapterInformation.NodeCount }.min(64);
        let mut opened = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, hAdapter: 0 };
        // SAFETY: a structure as the call wants it.
        let handle = if unsafe { D3DKMTOpenAdapterFromLuid(&mut opened) } == 0 { opened.hAdapter } else { 0 };
        Some(Card { luid, handle, ran: vec![0; parts as usize], looked: None, asked: None, said: Gauge::default() })
    }

    /// What it does now, or did when it was last asked. `parts`: how busy it is and its clock are wanted; `sensors`: warmth and power are.
    pub(super) fn now(&mut self, [parts, sensors]: [bool; 2], now: Instant) -> Gauge {
        if self.asked.is_some_and(|before| now.saturating_duration_since(before) < Self::OVER) {
            return self.said;
        }
        self.asked = Some(now);
        self.said = Gauge::default();
        if parts && !self.ran.is_empty() {
            let before = self.looked.replace(now);
            let (most, mhz) = self.look();
            if let Some(took) = before.map(|before| now.saturating_duration_since(before)) {
                // (Windows counts in steps of 100 ns.)
                self.said.busy = Some((100.0 * most as f64 / (took.as_nanos() as f64 / 100.0)).clamp(0.0, 100.0) as f32);
                self.said.mhz = mhz;
            }
        } else {
            self.looked = None;
        }
        if sensors {
            [self.said.degrees, self.said.power] = self.sensors();
        }
        self.said
    }

    /// How long the busiest part ran since the last look, and the clock of the one that runs fastest.
    fn look(&mut self) -> (i64, Option<f32>) {
        let (mut most, mut clock) = (0, 0u64);
        for (i, before) in self.ran.iter_mut().enumerate() {
            let Some(said) = question(self.luid, D3DKMT_QUERYSTATISTICS_NODE, i as u32) else { continue };
            // SAFETY: the answer to that question.
            let part = unsafe { said.QueryResult.NodeInformation };
            let ran = part.GlobalInformation.RunningTime;
            if ran - *before > most {
                (most, clock) = (ran - *before, part.NodePerfData.Frequency);
            }
            *before = ran;
        }
        (most, (clock > 0).then_some(clock as f32 / 1e6))
    }

    fn sensors(&self) -> [Option<f32>; 2] {
        if self.handle == 0 {
            return [None; 2];
        }
        let mut said = D3DKMT_ADAPTER_PERFDATA::default();
        let mut asks = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.handle,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&raw mut said).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        // SAFETY: room for the answer, of the size that is told.
        let known = unsafe { D3DKMTQueryAdapterInfo(&mut asks) } == 0;
        // (In tenths. A card that has no such sensor says nought.)
        [said.Temperature, said.Power].map(|tenths| (known && tenths > 0).then_some(tenths as f32 / 10.0))
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if self.handle != 0 {
            // SAFETY: its own handle, once.
            unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.handle }) };
        }
    }
}

fn question(luid: LUID, kind: D3DKMT_QUERYSTATISTICS_TYPE, part: u32) -> Option<D3DKMT_QUERYSTATISTICS> {
    let mut asks = D3DKMT_QUERYSTATISTICS { Type: kind, AdapterLuid: luid, ..Default::default() };
    asks.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: part };
    // SAFETY: a structure as the call wants it; the answer goes into it.
    (unsafe { D3DKMTQueryStatistics(&raw mut asks) } == 0).then_some(asks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever card this PC has: what Windows says of it is possible, and asking costs next to nothing.
    #[test]
    fn windows_says_how_the_card_does() {
        let Some(luid) = crate::render::first_card() else { return println!("no card here") };
        let t = Instant::now();
        let mut card = Card::new(luid).expect("Windows knows it");
        if card.ran.is_empty() {
            return assert_eq!(card.now([true; 2], t), Gauge::default(), "a card without parts says nothing");
        }
        assert_eq!((card.now([true; 2], t).busy, card.said.mhz), (None, None), "too early to say");
        std::thread::sleep(Duration::from_millis(1000));
        let before = Instant::now();
        let said = card.now([true; 2], before);
        println!("{said:?}, asked in {:?}", before.elapsed());
        assert!((0.0..=100.0).contains(&said.busy.unwrap()));
        assert!(said.degrees.is_none_or(|d| (1.0..130.0).contains(&d)) && said.mhz.is_none_or(|m| m < 10_000.0));
        assert!(said.power.is_none_or(|p| (0.0..1000.0).contains(&p)));
        assert_eq!(card.now([true; 2], before + Duration::from_millis(100)), said, "not asked again so soon");
        // What nobody wants is not asked for, and how busy it is counts anew from when somebody does.
        assert_eq!(card.now([false; 2], before + Duration::from_secs(2)), Gauge::default());
        assert_eq!(card.now([true, false], before + Duration::from_secs(4)).busy, None);
    }
}
