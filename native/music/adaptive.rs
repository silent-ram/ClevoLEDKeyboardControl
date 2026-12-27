//! Adaptive response for both loopback audio and isolated peak meters.
//! All history is bounded per input. There is no tempo-based synthetic trigger.
use super::{follow, unit, Settings};
use crate::lighting::mix;

#[derive(Default)]
pub(super) struct Dynamics {
    // A decaying reference and a slower background estimate measure different
    // things: the size of a good attack vs. ordinary movement between attacks.
    reference: f64,
    movement: f64,
    interval: f64,
    quiet_ms: f64,
    pcm: Option<bool>,
    pub threshold: f64,
}

impl Dynamics {
    pub fn observe(
        &mut self,
        edge: f64,
        signal: f64,
        pcm: bool,
        dt: f64,
        s: &Settings,
    ) -> Option<f64> {
        if self.pcm != Some(pcm) {
            *self = Self {
                pcm: Some(pcm),
                ..Self::default()
            };
        }
        if signal < 0.001 {
            self.quiet_ms += dt;
        } else {
            self.quiet_ms = 0.;
        }
        if self.quiet_ms >= 700. {
            self.reference = 0.;
            self.movement = 0.;
            self.interval = 0.;
        }
        let gain = s.sensitivity.clamp(0.5, 4.);
        let min_edge = (0.010 + 0.1 * unit(s.threshold) + unit(s.gate)) / gain;
        self.reference *= (-dt / 950.).exp();
        let adaptive_floor = (self.reference * 0.15).max(1.75 * self.movement);
        // The input floor and estimated fluctuation often describe the
        // same noise. Adding both hides soft repeated notes.
        let threshold = min_edge.hypot(adaptive_floor * (2.8 / gain).sqrt());
        self.threshold = threshold;
        // Limit the influence of a single loud note. Fast subdivisions with
        // occasional quiet notes should still clear the threshold.
        self.movement = follow(self.movement, edge.min(self.reference * 0.6), dt, 420.);
        let scale = self.reference.max(0.042);
        self.reference = self.reference.max(edge.min(0.35));
        if edge <= threshold || signal * gain <= s.gate {
            return None;
        }
        let relative = (edge - threshold) / scale;
        // Leave headroom for accents above the normal onset strength.
        Some(unit(0.23 + 0.77 * (1. - (-relative * gain * 0.91).exp())))
    }

    pub fn on_beat(&mut self, since: f64) {
        if (85.0..=1250.).contains(&since) {
            self.interval = if self.interval == 0. {
                since
            } else {
                // Shorten the tail quickly on a tempo increase and relax slowly.
                self.interval
                    + (since - self.interval) * if since < self.interval { 0.75 } else { 0.25 }
            };
        } else {
            self.interval = 0.;
        }
    }

    pub fn timings(&self, s: &Settings) -> (f64, f64) {
        // Before two events have established a tempo leave room for
        // a 125 ms subdivision, including one refresh of timing jitter.
        let gap = if self.interval == 0. {
            240.
        } else {
            self.interval
        };
        let hold = (s.hold as f64).min((gap * 0.19).clamp(18., 90.));
        let release = (s.release as f64 * 0.38).min((gap * 0.14).clamp(12., 100.));
        (hold, release)
    }
}

/// Short-window periodicity estimate for shading the middle band only.
/// At about 8 kHz the history covers 40 ms. Compare equal length windows
/// and accept a stable first minimum, not an arbitrary pitch on every block.
pub(super) struct Pitch {
    ring: [f32; 320],
    cursor: usize,
    count: usize,
    stride: u32,
    skipped: u32,
    rate: f64,
    last: Option<f64>,
    pub hz: Option<f64>,
}

impl Default for Pitch {
    fn default() -> Self {
        Self::new(48000)
    }
}

impl Pitch {
    pub fn new(rate: u32) -> Self {
        let stride = ((rate + 4000) / 8000).max(1);
        Self {
            ring: [0.; 320],
            cursor: 0,
            count: 0,
            stride,
            skipped: 0,
            rate: rate as f64 / stride as f64,
            last: None,
            hz: None,
        }
    }
    pub fn push(&mut self, x: f64) {
        self.skipped += 1;
        if self.skipped < self.stride {
            return;
        }
        self.skipped = 0;
        self.ring[self.cursor] = x as f32;
        self.cursor = (self.cursor + 1) % self.ring.len();
        self.count += 1;
        if self.count >= 320 {
            self.count -= 160;
            let estimate = self.estimate();
            self.hz =
                estimate.filter(|hz| self.last.is_some_and(|last| (hz / last - 1.).abs() < 0.09));
            self.last = estimate;
        }
    }
    fn estimate(&self) -> Option<f64> {
        let mut window = [0f32; 320];
        let (end, start) = self.ring.split_at(self.cursor);
        window[..start.len()].copy_from_slice(start);
        window[start.len()..].copy_from_slice(end);
        let current = &window[128..];
        let energy = current.iter().map(|v| v * v).sum::<f32>();
        if energy < 0.002 {
            return None;
        }
        let mut prev = 1f32;
        let mut falling = false;
        let max_lag = (self.rate / 100.) as usize;
        for lag in 2..=max_lag.min(128) {
            let shifted = &window[128 - lag..320 - lag];
            let mut diff = 0f32;
            let mut power = energy;
            for (&a, &b) in current.iter().zip(shifted) {
                diff += (a - b) * (a - b);
                power += b * b;
            }
            let score = diff / power;
            if falling && score >= prev && prev < 0.13 {
                let hz = self.rate / (lag - 1) as f64;
                return (100.0..=1000.).contains(&hz).then_some(hz);
            }
            falling = score < prev;
            prev = score;
        }
        None
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Features {
    pub edge: f64,
    pub signal: f64,
    pub band: usize,
    pub dominant: usize,
    pub pitch: Option<f64>,
    pub rms: [f64; 3],
    pub treble_attack: f64,
}

impl Features {
    pub fn accumulate(&mut self, frame: Self) {
        self.treble_attack = self.treble_attack.max(frame.treble_attack);
        for (value, next) in self.rms.iter_mut().zip(frame.rms) {
            *value = value.max(next);
        }
        if frame.edge > self.edge {
            self.edge = frame.edge;
            self.band = frame.band;
        }
        if frame.signal >= self.signal {
            self.signal = frame.signal;
            self.dominant = frame.dominant;
            self.pitch = frame.pitch;
        }
    }
}

#[derive(Default)]
pub(super) struct Palette {
    pub rgb: u32,
    sustained: usize,
    stable_ms: f64,
}

impl Palette {
    pub fn update(&mut self, f: Features, triggered: bool, since: f64, dt: f64) {
        if f.signal < 0.003 {
            return;
        }
        if f.dominant != self.sustained {
            self.sustained = f.dominant;
            self.stable_ms = 0.;
        }
        self.stable_ms += dt;
        let band = if triggered { f.band } else { self.sustained };
        let target = match band {
            0 => 0xff420f,
            1 => {
                let tone = f.pitch.map_or(0.42, |hz| (hz / 140.).log2() / 2.7);
                mix(0x00f5cd, 0x3860ff, tone)
            }
            _ => 0xd691ff,
        };
        if triggered || self.rgb == 0 {
            self.rgb = target;
        } else if since >= 110. && self.stable_ms >= 90. {
            self.rgb = mix(self.rgb, target, 1. - (-dt / 145.).exp());
        }
    }
}

/// Lift dark preset colors on attacks. Black stays off. The brightness
/// limiter is applied afterwards, identically to uncompensated colors.
pub fn accent_color(rgb: u32, envelope: f64) -> u32 {
    let [b, g, r, _] = rgb.to_le_bytes();
    let max = r.max(g).max(b);
    if max == 0 {
        return rgb;
    }
    let gain = 1. + ((255. / max as f64).min(3.) - 1.) * unit(envelope * 2.5);
    let channel = |v: u8| (v as f64 * gain).round() as u8;
    let boosted = u32::from_le_bytes([channel(b), channel(g), channel(r), 0]);
    // A full blue channel can still look dimmer than the preceding green
    // trough. Add a bounded tint only at the crest, leaving the base intact.
    let light =
        (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) / f64::from(max);
    let tint = unit((0.52 - light) / 0.45) * unit((envelope - 0.06) * 2.2) * 0.48;
    mix(boosted, 0xffffff, tint * unit(f64::from(max) / 80.))
}
