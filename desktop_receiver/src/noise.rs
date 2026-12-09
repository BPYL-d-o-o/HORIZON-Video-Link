//! The Ground's noise scan (its "N" lines) per frequency, and what it means for the link: the noise on the link's
//! channels against what a quiet site reads on this receiver. The Settings window's noise estimate (ui/app.js
//! noiseEstimate) uses the same rules.
use serde::Serialize;
use std::collections::VecDeque;

/// Per point: the median and the fifth and 95th percentiles of the values from the last KEEP_S seconds.
#[derive(Clone, Default, Serialize)]
pub struct Noise {
    pub lo_hz: u64,
    pub step_hz: u64,
    pub auto: bool,
    /// the receiver scans full time (no video)
    pub full: bool,
    pub dbm: Vec<Option<f32>>,
    pub p5: Vec<Option<f32>>,
    pub p95: Vec<Option<f32>>,
    #[serde(skip)]
    hist: Vec<VecDeque<(f64, f32)>>,
    /// unix time of the newest measurement
    pub updated: f64,
}
pub const KEEP_S: f64 = 10.0;

/// Which of the scans to show: the one whose range has `freq_hz` furthest inside it (a plan's own scan range is
/// centred on it), else the newest.
pub fn shown(plans: &[Noise], freq_hz: Option<u64>) -> Option<usize> {
    let newest = (0..plans.len()).max_by(|&a, &b| plans[a].updated.total_cmp(&plans[b].updated));
    let Some(f) = freq_hz else { return newest };
    let margin = |p: &Noise| {
        let hi = p.lo_hz + p.step_hz * p.dbm.len().saturating_sub(1) as u64;
        (f >= p.lo_hz && f <= hi).then(|| (f - p.lo_hz).min(hi - f))
    };
    (0..plans.len()).filter(|&i| margin(&plans[i]).is_some()).max_by_key(|&i| margin(&plans[i])).or(newest)
}

impl Noise {
    /// The published curves, without the samples used to compute them.
    pub(crate) fn snapshot(&self) -> Self {
        Self {
            lo_hz: self.lo_hz,
            step_hz: self.step_hz,
            auto: self.auto,
            full: self.full,
            dbm: self.dbm.clone(),
            p5: self.p5.clone(),
            p95: self.p95.clone(),
            hist: Vec::new(),
            updated: self.updated,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, lo_hz: u64, step_hz: u64, n: usize, first: usize, flags: u32, dbm: &[Option<f32>], t: f64) {
        if lo_hz != self.lo_hz || step_hz != self.step_hz || n != self.dbm.len() {
            *self = Noise {
                lo_hz,
                step_hz,
                dbm: vec![None; n],
                p5: vec![None; n],
                p95: vec![None; n],
                hist: vec![Default::default(); n],
                ..Default::default()
            };
        }
        let full = flags & 2 != 0;
        if full != self.full {
            // live and full scans measure differently: do not mix them
            self.hist.iter_mut().for_each(|h| h.clear());
            self.dbm.iter_mut().for_each(|v| *v = None);
            self.p5.fill(None);
            self.p95.fill(None);
        }
        self.auto = flags & 1 != 0;
        self.full = full;
        self.updated = t;
        for (k, h) in self.hist.iter_mut().enumerate() {
            let new_value = k.checked_sub(first).and_then(|i| dbm.get(i)).copied().flatten();
            let expired = h.front().is_some_and(|(at, _)| t - at > KEEP_S);
            if let Some(v) = new_value {
                h.push_back((t, v));
            } else if !expired {
                continue;
            }
            while h.front().is_some_and(|(at, _)| t - at > KEEP_S) {
                h.pop_front();
            }
            let mut vals: Vec<f32> = h.iter().map(|x| x.1).collect();
            vals.sort_by(|a, b| a.total_cmp(b));
            self.dbm[k] = median(&vals);
            self.p5[k] = percentile(&vals, 0.05);
            self.p95[k] = percentile(&vals, 0.95);
        }
    }
}

fn percentile(sorted: &[f32], fraction: f32) -> Option<f32> {
    let last = sorted.len().checked_sub(1)?;
    let rank = last as f32 * fraction;
    let low = rank.floor() as usize;
    let high = rank.ceil() as usize;
    Some(sorted[low] + rank.fract() * (sorted[high] - sorted[low]))
}

fn median(sorted: &[f32]) -> Option<f32> {
    percentile(sorted, 0.5)
}

/// What a quiet site reads on this receiver (as the bench scans).
pub fn target_dbm(hz: u64) -> f32 {
    if hz >= 1_500_000_000 {
        -107.0
    } else {
        -110.0
    }
}

/// The link's channels in Hz: the hop plan's (as the firmware's hop_hz), or the one frequency.
pub fn link_channels(freq_hz: u64, hop: Option<(u32, u64)>) -> Vec<u64> {
    match hop {
        Some((n, step)) if n > 0 => {
            let first = freq_hz as i64 - (n / 2) as i64 * step as i64;
            (0..n as i64).map(|k| (first + k * step as i64) as u64).collect()
        }
        _ => vec![freq_hz],
    }
}

/// The noise on the link and what it costs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Estimate {
    /// median over the link's channels (the whole scan when they are outside it)
    pub dbm: f32,
    pub target: f32,
    /// dB above the target (0 at or below it)
    pub rise: f32,
    pub on_link: bool,
    pub count: usize,
    /// the noisiest of the link's channels: (Hz, dBm)
    pub worst: Option<(u64, f32)>,
    /// from the full-time scan (no video)
    pub full: bool,
    /// share of a quiet site's line-of-sight range (free space: 20 dB per decade)
    pub range_factor: f32,
}

pub fn estimate(nz: &Noise, freq_hz: u64, hop: Option<(u32, u64)>) -> Option<Estimate> {
    if nz.dbm.is_empty() || nz.step_hz == 0 {
        return None;
    }
    let mut at = Vec::new();
    for f in link_channels(freq_hz, hop) {
        let i = ((f as f64 - nz.lo_hz as f64) / nz.step_hz as f64).round();
        if i < 0.0 || i as usize >= nz.dbm.len() {
            continue;
        }
        let i = i as usize;
        let point = nz.lo_hz + i as u64 * nz.step_hz;
        if point.abs_diff(f) * 2 <= nz.step_hz {
            if let Some(v) = nz.dbm[i] {
                at.push((f, v));
            }
        }
    }
    let on_link = !at.is_empty();
    let mut vals: Vec<f32> = if on_link {
        at.iter().map(|x| x.1).collect()
    } else {
        nz.dbm.iter().flatten().copied().collect()
    };
    vals.sort_by(|a, b| a.total_cmp(b));
    let dbm = median(&vals)?;
    let target = target_dbm(nz.lo_hz);
    let rise = (dbm - target).max(0.0);
    let worst = (at.len() > 1).then(|| at.iter().copied().fold(at[0], |a, b| if b.1 > a.1 { b } else { a }));
    Some(Estimate {
        dbm,
        target,
        rise,
        on_link,
        count: vals.len(),
        worst,
        full: nz.full,
        range_factor: 10f32.powf(-rise / 20.0),
    })
}

/// Alert level of an estimate: 0 fine, 1 noisy (6 dB: half the range), 2 very noisy (12 dB: a quarter). A full-time
/// scan that reads the link's channels far above any noise is the Air unit's own signal (it keeps sending), not
/// noise: no alert from it.
pub fn level(e: &Estimate) -> u8 {
    if e.full && e.on_link && e.dbm > -80.0 {
        0
    } else if e.rise >= 12.0 {
        2
    } else if e.rise >= 6.0 {
        1
    } else {
        0
    }
}

/// The alert text for an estimate of level 1 or 2.
pub fn alert_text(e: &Estimate) -> String {
    let what = if level(e) >= 2 { "NOISE HIGH" } else { "NOISE ELEVATED" };
    let mut s = format!(
        "{what}: {:.0} dBm, {:.0} dB above a quiet site: about {:.0} % of the range",
        e.dbm,
        e.rise,
        e.range_factor * 100.0
    );
    if let Some((hz, dbm)) = e.worst.filter(|w| w.1 - e.target >= 6.0) {
        s += &format!(" (worst {:.1} MHz, {:.0} dBm)", hz as f64 / 1e6, dbm);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sweep_parts_median_and_percentiles() {
        let mut n = Noise::default();
        n.add(858_000_000, 1_000_000, 3, 0, 1, &[Some(-100.0), Some(-90.0)], 100.0);
        n.add(858_000_000, 1_000_000, 3, 2, 1, &[Some(-101.0)], 100.5);
        assert_eq!(n.dbm, vec![Some(-100.0), Some(-90.0), Some(-101.0)]);
        n.add(858_000_000, 1_000_000, 3, 1, 1, &[Some(-104.0)], 101.0);
        n.add(858_000_000, 1_000_000, 3, 1, 1, &[Some(-106.0)], 102.0);
        assert_eq!((n.dbm[1], n.p5[1]), (Some(-104.0), Some(-105.8)));
        assert_eq!(n.p95[1], Some(-91.4));
        // values older than KEEP_S drop out
        n.add(858_000_000, 1_000_000, 3, 1, 1, &[Some(-105.0)], 100.0 + KEEP_S + 0.5);
        assert_eq!((n.dbm[1], n.p5[1]), (Some(-105.0), Some(-105.9)));
        assert_eq!(n.p95[1], Some(-104.1));
        assert_eq!((n.dbm[0], n.p5[0], n.p95[0]), (None, None, None));
        // a full scan starts over (it measures differently), so does a new range
        n.add(858_000_000, 1_000_000, 3, 0, 3, &[Some(-110.0)], 140.0);
        assert_eq!((n.dbm[0], n.dbm[1], n.full), (Some(-110.0), None, true));
        n.add(863_000_000, 500_000, 2, 0, 0, &[Some(-95.0)], 200.0);
        assert_eq!((n.dbm.len(), n.dbm[1], n.auto, n.full), (2, None, false, false));
    }

    /// The flight of 2026-12-04: 7 channels 6.5 MHz apart around 888 MHz, about -92 dBm on them.
    fn flight() -> Noise {
        let mut n = Noise::default();
        let vals: Vec<Option<f32>> = (0..41).map(|i| Some(-95.0 + (i as f32) * 0.15)).collect();
        n.add(868_000_000, 1_000_000, 41, 0, 1, &vals, 10.0);
        n
    }
    #[test]
    fn link_channels_match_the_firmware() {
        let c = link_channels(888_000_000, Some((7, 6_500_000)));
        assert_eq!(c.first(), Some(&868_500_000));
        assert_eq!(c.last(), Some(&907_500_000));
        assert_eq!(link_channels(868_000_000, None), vec![868_000_000]);
    }
    #[test]
    fn noisy_site_alerts() {
        let e = estimate(&flight(), 888_000_000, Some((7, 6_500_000))).unwrap();
        assert!(e.on_link);
        assert!(e.rise > 12.0, "{e:?}");
        assert_eq!(level(&e), 2);
        assert!(alert_text(&e).starts_with("NOISE HIGH"));
        assert!(e.worst.unwrap().0 >= 900_000_000);
    }
    #[test]
    fn quiet_site_and_own_signal_do_not_alert() {
        let mut n = Noise::default();
        n.add(
            887_000_000,
            1_000_000,
            3,
            0,
            1,
            &[Some(-111.0), Some(-109.0), Some(-110.0)],
            1.0,
        );
        assert_eq!(level(&estimate(&n, 888_000_000, None).unwrap()), 0);
        let mut f = Noise::default();
        f.add(
            887_000_000,
            1_000_000,
            3,
            0,
            3,
            &[Some(-108.0), Some(-45.0), Some(-108.0)],
            1.0,
        );
        let e = estimate(&f, 888_000_000, None).unwrap();
        assert!(e.full && e.dbm > -80.0);
        assert_eq!(level(&e), 0);
    }
}

#[cfg(test)]
mod shown_tests {
    use super::*;
    #[test]
    fn the_saved_plans_range_is_shown() {
        let mut a = Noise::default();
        a.add(848_000_000, 1_000_000, 41, 0, 1, &[Some(-110.0)], 1.0); // 868 fixed: 848..888
        let mut b = Noise::default();
        b.add(868_505_000, 1_000_000, 40, 0, 1, &[Some(-110.0)], 2.0); // 888 hopping: 868.5..907.5
        let plans = [a, b];
        assert_eq!(shown(&plans, Some(888_000_000)), Some(1));
        assert_eq!(shown(&plans, Some(868_000_000)), Some(0));
        assert_eq!(shown(&plans, None), Some(1)); // the newest
        assert_eq!(shown(&plans, Some(2_440_000_000)), Some(1));
    }
}
