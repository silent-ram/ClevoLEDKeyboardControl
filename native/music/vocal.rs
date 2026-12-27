//! Estimate *voiced* activity, not a source separator. Analyze only a short
//! rolling window, looking for multiple harmonics and a stable pitch. Pure
//! notes, isolated drum hits and unvoiced consonants are poor evidence.
use super::{follow, unit, Filter};
use std::f64::consts::TAU;

pub(super) struct Vocal {
    rate: u32,
    stride: usize,
    skip: usize,
    high: Filter,
    low: Filter,
    samples: [f64; 320],
    used: usize,
    pitch: f64,
    movement: f64,
    level: f64,
    quiet_samples: usize,
}

impl Default for Vocal {
    fn default() -> Self {
        Self::new(48000)
    }
}
impl Vocal {
    fn new(rate: u32) -> Self {
        Self {
            rate,
            stride: ((rate + 4000) / 8000).max(1) as usize,
            skip: 0,
            high: Filter::new(270, rate, true),
            low: Filter::new(3100, rate, false),
            samples: [0.; 320],
            used: 0,
            pitch: 0.,
            movement: 0.,
            level: 0.,
            quiet_samples: 0,
        }
    }

    pub fn feed(&mut self, pcm: &[f32], rate: u32) -> f64 {
        if !(8000..=384000).contains(&rate) {
            return 0.;
        }
        if rate != self.rate {
            *self = Self::new(rate);
        }
        for &sample in pcm {
            let x = if sample.is_finite() {
                sample.clamp(-1., 1.) as f64
            } else {
                0.
            };
            // Release a true pause promptly. Brief unvoiced consonants in
            // otherwise active audio should not break a sustained phrase.
            if x.abs() < 0.0001 {
                self.quiet_samples = self.quiet_samples.saturating_add(1);
            } else {
                self.quiet_samples = 0;
            }
            let x = self.low.run(self.high.run(x));
            self.skip += 1;
            if self.skip < self.stride {
                continue;
            }
            self.skip = 0;
            self.samples[self.used] = x;
            self.used += 1;
            if self.used == self.samples.len() {
                let (pitch, evidence, resonance) = self.estimate();
                let dt = 160000. * self.stride as f64 / self.rate as f64;
                let delta = if self.pitch > 0. {
                    (pitch / self.pitch - 1.).abs()
                } else {
                    1.
                };
                self.pitch = pitch;
                // A stable synthesized note may have many harmonics. Look for
                // either vocal-range resonances or small, sustained pitch motion.
                // A discontinuous pitch jump alone is not evidence of vibrato.
                let motion = if delta < 0.06 {
                    unit((delta - 0.0008) / 0.003)
                } else {
                    0.
                };
                self.movement = follow(self.movement, motion, dt, 75.);
                let support = resonance.max(unit(self.movement * 1.8));
                let target = if delta < 0.16 { evidence * support } else { 0. };
                self.level = follow(
                    self.level,
                    target,
                    dt,
                    if self.quiet_samples >= (self.rate / 32) as usize {
                        23.
                    } else if target > self.level {
                        46.
                    } else {
                        160.
                    },
                );
                self.samples.copy_within(160.., 0);
                self.used = 160;
            }
        }
        self.level
    }

    fn estimate(&self) -> (f64, f64, f64) {
        let x = &self.samples;
        let rate = self.rate as f64 / self.stride as f64;
        let energy = x.iter().map(|v| v * v).sum::<f64>();
        if energy < 0.001 {
            return (0., 0., 0.);
        }
        // Find a candidate period, preferring the first strong local maximum.
        let mut scores = [0.; 116];
        let max = ((rate / 92.) as usize).min(scores.len() - 1);
        let mut best = 0;
        for lag in 2..=max {
            let mut dot = 0.;
            let mut norm = 0.;
            for (&a, &b) in x[116..].iter().zip(&x[116 - lag..]) {
                dot += a * b;
                norm += a * a + b * b;
            }
            scores[lag] = 2. * dot / norm.max(1e-9);
            let i = lag - 1;
            if scores[i] > scores[i - 1]
                && scores[i] >= scores[lag]
                && scores[i] > scores[best] + 0.055
            {
                best = i;
            }
        }
        if best == 0 || scores[best] < 0.42 {
            return (0., 0., 0.);
        }
        let (a, b, c) = (scores[best - 1], scores[best], scores[best + 1]);
        let period = best as f64 + 0.5 * (c - a) / (2. * b - a - c).max(1e-8);
        let hz = rate / period;
        if !(92.0..=650.).contains(&hz) {
            return (0., 0., 0.);
        }
        // Measure the harmonic stack with short Goertzel filters. Reject
        // single partials, bass-only energy, and broadband noise.
        let mut total = 0.;
        let mut largest = 0_f64;
        let mut upper = 0.;
        let mut lower = 0.;
        let mut formants = 0.;
        for k in 1..=(3200. / hz) as usize {
            let freq = k as f64 * hz;
            let coeff = 2. * (TAU * freq / rate).cos();
            let (mut q1, mut q2) = (0., 0.);
            for &v in x {
                let q = v + coeff * q1 - q2;
                q2 = q1;
                q1 = q;
            }
            let power = (q1 * q1 + q2 * q2 - coeff * q1 * q2).max(0.);
            total += power;
            largest = largest.max(power);
            if (550.0..=2900.).contains(&freq) {
                formants += power;
            }
            if freq > 1050. {
                upper += power;
            }
            if (250.0..=1050.).contains(&freq) {
                lower += power;
            }
        }
        let fraction = total * 2. / (energy * x.len() as f64);
        let total = total.max(1e-9);
        let richness = unit((1. - largest / total - 0.055) / 0.24);
        let balance = unit(upper / total * 25.) * unit(lower / total * 5.);
        let score = unit((b - 0.42) / 0.36) * unit((fraction - 0.16) / 0.38) * richness * balance;
        let resonance = unit((formants / total - 0.50) / 0.34);
        (hz, score.sqrt(), resonance)
    }
}
