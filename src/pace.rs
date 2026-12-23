//! How long the parts of an office take this reader.
//!
//! Every kind of part has a usual length. What is learned is how the reader's
//! own time compares with it, from the last few times. The shortest and the
//! longest of them are left out, so one odd day changes little.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How many of the last times are looked at.
const KEPT: usize = 15;
/// Until there are this many, the usual time is taken.
const ENOUGH: usize = 3;
/// Limits of what can be a reader's own pace, in percent of the usual time.
const SLOWEST: u32 = 220;
const QUICKEST: u32 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Verse,
    Prayer,
    Psalm,
    Reading,
    Memory,
}

/// One part as it was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Timing {
    words: u32,
    /// Seconds it usually takes.
    usual: u32,
    /// Seconds it took.
    seconds: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Pace(BTreeMap<Kind, Vec<Timing>>);

impl Pace {
    /// Remembers how long something took. Parts only leafed through, or left
    /// open, say nothing about reading.
    pub fn record(&mut self, kind: Kind, words: u32, usual: u32, seconds: u32) {
        if usual == 0 || seconds < usual / 4 || seconds > usual * 4 {
            return;
        }
        let timings = self.0.entry(kind).or_default();
        timings.push(Timing { words, usual, seconds });
        let extra = timings.len().saturating_sub(KEPT);
        timings.drain(..extra);
    }

    /// The reader's time in percent of the usual one.
    pub fn percent(&self, kind: Kind) -> u32 {
        let Some(timings) = self.0.get(&kind).filter(|t| t.len() >= ENOUGH) else {
            return 100;
        };
        let mut shares: Vec<u32> = timings
            .iter()
            .filter(|t| t.usual > 0)
            .map(|t| (t.seconds.saturating_mul(100) / t.usual).clamp(QUICKEST, SLOWEST))
            // The usual time has a say until enough is known.
            .chain([100; 3])
            .collect();
        shares.sort_unstable();
        let cut = shares.len() / 4;
        let middle = &shares[cut..shares.len() - cut];
        middle.iter().sum::<u32>() / middle.len() as u32
    }

    /// Seconds this reader needs for what usually takes `usual`.
    pub fn seconds(&self, kind: Kind, usual: u32) -> u32 {
        (usual * self.percent(kind) + 50) / 100
    }

    /// The other way round: what usually takes this long fills `seconds`.
    pub fn usual(&self, kind: Kind, seconds: u32) -> u32 {
        seconds * 100 / self.percent(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(times: &[u32]) -> u32 {
        let mut pace = Pace::default();
        for seconds in times {
            pace.record(Kind::Reading, 317, 100, *seconds);
        }
        pace.percent(Kind::Reading)
    }

    #[test]
    fn a_pace_is_learned_step_by_step() {
        assert_eq!(after(&[]), 100);
        assert_eq!(after(&[150, 150]), 100, "too early to tell");
        let some = after(&[150; 4]);
        assert!((110..150).contains(&some), "{some}");
        assert_eq!(after(&[150; 15]), 150);
        assert_eq!(after(&[70; 30]), 70);
    }

    #[test]
    fn one_odd_day_changes_little() {
        let usual = [98, 104, 110, 95, 102, 99, 107, 101];
        let calm = after(&usual);
        for odd in [26, 390] {
            let mut times = usual.to_vec();
            times.push(odd);
            assert!(after(&times).abs_diff(calm) <= 3);
        }
    }

    #[test]
    fn skipping_and_leaving_it_open_do_not_count() {
        assert_eq!(after(&[5; 15]), 100);
        assert_eq!(after(&[900; 15]), 100);
        assert_eq!(after(&[390; 15]), SLOWEST, "within limits");
        assert_eq!(after(&[26; 15]), QUICKEST);
        let pace = Pace::default();
        assert_eq!(pace.usual(Kind::Psalm, 60), pace.seconds(Kind::Psalm, 60));
    }
}
