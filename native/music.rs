//! Streaming analysis. WASAPI packet boundaries and LED refresh times are independent.
mod adaptive;
mod vocal;
use adaptive::{Dynamics, Features, Palette, Pitch};

/// C ABI values match MusicResponseMapping.
pub const RHYTHM: u32 = 0;
pub const BEAT: u32 = 1;
pub const ADAPTIVE: u32 = 2;
use std::f64::consts::{FRAC_1_SQRT_2, PI};

/// Stateful stereo downmix. An out-of-phase mix must not turn a full-level
/// drum into silence. Crossfade towards the left channel only if side energy
/// persistently dominates. State advances per sample, never per packet.
pub struct Downmix {
    alpha: f32,
    mid: f32,
    side: f32,
    recovery: f32,
}

impl Downmix {
    pub fn new(rate: u32) -> Self {
        Self {
            alpha: 1. - (-95. / rate.max(1) as f32).exp(),
            mid: 0.,
            side: 0.,
            recovery: 0.,
        }
    }

    pub fn sample(&mut self, left: f32, right: f32) -> f32 {
        let clean = |x: f32| if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
        let (l, r) = (clean(left), clean(right));
        let m = (l + r) * 0.5;
        let s = (l - r) * 0.5;
        self.mid += self.alpha * (m * m - self.mid);
        self.side += self.alpha * (s * s - self.side);
        let target = ((self.side / (self.mid + 1e-10) - 3.) / 6.).clamp(0., 1.);
        self.recovery += (self.alpha * 5.).min(1.) * (target - self.recovery);
        m + self.recovery * s
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub sensitivity: f64,
    pub gate: f64,
    pub threshold: f64,
    pub attack: u32,
    pub release: u32,
    pub hold: u32,
    pub low: u32,
    pub high: u32,
    pub response: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sensitivity: 2.8,
            gate: 0.,
            threshold: 0.02,
            attack: 20,
            release: 80,
            hold: 90,
            low: 50,
            high: 5024,
            response: 0,
        }
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct Frame {
    pub envelope: f64,
    pub color: u32,
    pub triggered: u32,
}

/// One completed 10 ms analysis window, independent of the audio packet
/// and display boundaries. Band order is bass, midrange, treble.
#[derive(Clone, Copy, Debug, Default)]
pub struct Block {
    pub end_sample: u64,
    pub rms: [f64; 3],
    pub edge: f64,
    pub edge_band: usize,
    pub pitch_hz: Option<f64>,
    pub treble_attack: f64,
}

/// Evidence actually consumed by the most recent display tick. This is a
/// Rust-only view to keep the public C ABI stable. No sample data escapes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Observation {
    pub rms: [f64; 3],
    pub level: f64,
    pub novelty: f64,
    pub threshold: f64,
    pub voice: f64,
    pub pitch_hz: Option<f64>,
    pub edge_band: Option<usize>,
    pub hold_ms: f64,
    pub release_ms: f64,
    pub treble_attack: f64,
    pub treble_threshold: f64,
    pub treble_trigger: bool,
}

fn unit(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0., 1.)
    } else {
        0.
    }
}
fn follow(current: f64, target: f64, dt: f64, ms: f64) -> f64 {
    current + (target - current) * (1. - (-dt / ms.max(1.)).exp())
}

// Second order Butterworth sections, transposed direct form II.
// Coefficients change only when the endpoint or the user's passband changes.
#[derive(Default)]
struct Filter {
    b0: f64,
    b1: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Filter {
    fn new(hz: u32, rate: u32, high_pass: bool) -> Self {
        let omega = 2. * PI * (hz as f64 / rate as f64).clamp(0.00001, 0.49);
        let (sin, cos) = omega.sin_cos();
        let alpha = sin * FRAC_1_SQRT_2;
        let sign = if high_pass { -1. } else { 1. };
        let b0 = (1. - sign * cos) * 0.5 / (1. + alpha);
        Self {
            b0,
            b1: 2. * sign * b0,
            a1: -2. * cos / (1. + alpha),
            a2: (1. - alpha) / (1. + alpha),
            ..Self::default()
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b0 * x - self.a2 * y;
        y
    }
}

#[derive(Default)]
struct Band {
    mean: f64,
    deviation: f64,
    previous: f64,
}

impl Band {
    // Compare *unsaturated* amplitudes. A loud sustained passage must not
    // generate another onset merely because a cooldown has elapsed.
    fn observe(&mut self, amplitude: f64, dt: f64) -> f64 {
        let rise = (amplitude - self.previous).max(0.);
        let excess = (amplitude - 1.22 * self.mean - 1.4 * self.deviation).max(0.);
        let novelty = excess.min(1.6 * rise);
        self.deviation = follow(self.deviation, (amplitude - self.mean).abs(), dt, 160.);
        self.mean = follow(self.mean, amplitude, dt, 140.);
        self.previous = amplitude;
        novelty
    }
}

/// Session/endpoint meters are already peaks. A rolling RMS comparison
/// penalizes rapid repeated notes because the preceding hits raise the floor.
/// Instead compare each positive edge with the local jitter and the preceding
/// upward slope. A constant ramp then has only one attack.
#[derive(Default)]
struct PeakDetector {
    previous: f64,
    rise_per_ms: f64,
    jitter: f64,
}

impl PeakDetector {
    fn observe(&mut self, amplitude: f64, dt: f64) -> f64 {
        let change = amplitude - self.previous;
        let rise = change.max(0.);
        let predicted = 1.35 * self.rise_per_ms * dt;
        let floor = (0.09 * self.previous).max(1.5 * self.jitter);
        let edge = (rise - floor.max(predicted)).max(0.);
        // Cap each contribution so a drum hit does not mask the next hit.
        let local_change = change.abs().min(0.055 * self.previous);
        self.jitter = follow(self.jitter, local_change, dt, 140.);
        self.rise_per_ms = rise / dt;
        self.previous = amplitude;
        edge
    }
}

/// Apply the same response curve in the service and the native tray.
pub fn brightness(envelope: f64, single_color: bool, base: u32, peak: u32) -> u32 {
    music_percent(envelope, single_color, base, peak).round_ties_even() as u32
}

pub fn music_percent(envelope: f64, single_color: bool, base: u32, peak: u32) -> f64 {
    let peak = peak.min(100);
    let base = base.min(peak).min(if single_color { 8 } else { 100 });
    let exponent = if single_color { 0.45 } else { 0.55 };
    base as f64 + (peak - base) as f64 * unit(envelope).powf(exponent)
}

#[derive(Default)]
struct Spectrum {
    format: (u32, u32, u32),
    high_pass: Filter,
    low_pass: Filter,
    bass: Filter,
    bass_isolation: Filter,
    treble: Filter,
    upper: [Filter; 2],
    upper_power: f64,
    upper_history: [f64; 4],
    mid_low: Filter,
    mid_high: Filter,
    pitch: Pitch,
    sums: [f64; 3],
    count: u32,
    samples: u64,
    phase: u32,
    bands: [Band; 3],
}

impl Spectrum {
    fn new((rate, low, high): (u32, u32, u32)) -> Self {
        Self {
            format: (rate, low, high),
            high_pass: Filter::new(low, rate, true),
            low_pass: Filter::new(high, rate, false),
            bass: Filter::new(180, rate, false),
            bass_isolation: Filter::new(180, rate, false),
            treble: Filter::new(2000, rate, true),
            upper: [Filter::new(4400, rate, true), Filter::new(4400, rate, true)],
            mid_low: Filter::new(180, rate, true),
            mid_high: Filter::new(2000, rate, false),
            pitch: Pitch::new(rate),
            ..Self::default()
        }
    }

    fn push(&mut self, x: f64, adaptive: bool) -> Option<Features> {
        let x = self.low_pass.run(self.high_pass.run(x));
        let low = self.bass.run(x);
        // Suppress midrange leakage that would otherwise mask a quiet kick.
        let low = if adaptive {
            self.bass_isolation.run(low)
        } else {
            low
        };
        let high = self.treble.run(x);
        // Quiet stick attacks can be an order of magnitude below the
        // keyboard or bass part. Measure their own noise floor instead of
        // turning up the gain of all bands. Narrow passbands opt out.
        let wide = adaptive && self.format.0 >= 12000 && self.format.2 >= 6000;
        if wide {
            let upper = self.upper[0].run(x);
            let upper = self.upper[1].run(upper);
            self.upper_power += upper * upper;
        }
        let mid = if adaptive {
            let mid = self.mid_high.run(self.mid_low.run(x));
            self.pitch.push(mid);
            mid
        } else {
            x - low - high
        };
        for (sum, v) in self.sums.iter_mut().zip([low, mid, high]) {
            *sum += v * v;
        }
        self.count += 1;
        self.samples += 1;
        // Carry fractional samples across windows (e.g. 22050 Hz alternates
        // 221/220). Flooring the window length drifts against the audio clock.
        self.phase += 100;
        if self.phase < self.format.0 {
            return None;
        }
        self.phase -= self.format.0;
        let mut features = Features {
            pitch: self.pitch.hz,
            ..Features::default()
        };
        if wide {
            let rms = (self.upper_power / self.count as f64).sqrt();
            // Leave the last 10 ms out of the baseline: a soft attack may
            // grow over two windows and should not raise its own threshold.
            let local = self.upper_history[1..].iter().sum::<f64>() / 3.;
            let last = self.upper_history[0];
            let floor = (1.70 * local).max(1.10 * last);
            features.treble_attack = (rms - floor).max(0.);
            self.upper_history.rotate_right(1);
            self.upper_history[0] = rms;
            self.upper_power = 0.;
        }
        for (i, weight) in [1.35, 0.85, 0.55].into_iter().enumerate() {
            let rms = (self.sums[i] / self.count as f64).sqrt();
            features.rms[i] = rms;
            let band = &mut self.bands[i];
            // A sharp jump from a quiet trough can arrive before a previous
            // note has left the running mean. Catch it in this 10 ms block.
            let jump = if adaptive && rms > band.mean && rms > 3.0 * band.previous {
                (rms - 2.0 * band.previous).max(0.)
            } else {
                0.
            };
            let edge = weight * band.observe(rms, 10.).max(jump);
            if edge > features.edge {
                features.edge = edge;
                features.band = i;
            }
            if rms > features.signal {
                features.signal = rms;
                features.dominant = i;
            }
            self.sums[i] = 0.;
        }
        self.count = 0;
        Some(features)
    }
}

#[derive(Default)]
pub struct Engine {
    spectrum: Spectrum,
    peak: PeakDetector,
    pcm_idle_ms: f64,
    received_pcm: bool,
    pending: Features,
    dynamics: Dynamics,
    palette: Palette,
    using_pcm: bool,
    vocal: vocal::Vocal,
    voice: f64,
    pending_voice: f64,
    attack_peak: f64,
    vocal_at_attack: f64,
    last_beat: Option<f64>,
    level: f64,
    accent: f64,
    color: Option<u32>,
    time: f64,
    observation: Observation,
    last_input_pcm: Option<bool>,
}

impl Engine {
    pub fn analyze_voice(&mut self, pcm: &[f32], rate: u32) -> f64 {
        self.vocal.feed(pcm, rate)
    }

    pub fn set_voice(&mut self, level: f64) {
        self.pending_voice = unit(level);
    }

    pub fn feed(&mut self, pcm: &[f32], rate: u32, s: &Settings) {
        self.feed_traced(pcm, rate, s, |_| {});
    }

    pub fn observation(&self) -> Observation {
        self.observation
    }

    pub fn feed_traced(
        &mut self,
        pcm: &[f32],
        rate: u32,
        s: &Settings,
        mut trace: impl FnMut(Block),
    ) {
        if !(8000..=384000).contains(&rate) {
            return;
        }
        if pcm.is_empty() {
            return;
        }
        self.received_pcm = true;
        let format = (rate, s.low, s.high);
        if self.spectrum.format != format {
            if self.spectrum.format.0 != 0 || self.last_input_pcm == Some(false) {
                *self = Self::default();
                self.received_pcm = true;
            }
            self.spectrum = Spectrum::new(format);
            self.pending = Features::default();
            self.dynamics = Dynamics::default();
            self.palette = Palette::default();
        }
        if s.response == ADAPTIVE {
            self.pending_voice = self.vocal.feed(pcm, rate);
        }
        for &x in pcm {
            let sample = if x.is_finite() {
                x.clamp(-1., 1.) as f64
            } else {
                0.
            };
            if let Some(frame) = self.spectrum.push(sample, s.response == ADAPTIVE) {
                trace(Block {
                    end_sample: self.spectrum.samples,
                    rms: frame.rms,
                    edge: frame.edge,
                    edge_band: frame.band,
                    pitch_hz: frame.pitch,
                    treble_attack: frame.treble_attack,
                });
                self.pending.accumulate(frame);
            }
        }
    }

    pub fn adaptive_color(&self, preset: u32, spectrum_colors: bool) -> u32 {
        let rgb = if spectrum_colors && self.using_pcm && self.palette.rgb != 0 {
            self.palette.rgb
        } else {
            adaptive::accent_color(preset, self.level)
        };
        // Leave the attack color intact. Bring out the vocal phrase in
        // the gap between beats without changing the preset sequence.
        if spectrum_colors && rgb != 0 {
            // Crossfade back to the phrase as the LED actually fades.
            // The attack must retain its color even on a quiet accent.
            let space = if self.accent > 0. {
                0.
            } else {
                unit((0.77 - self.level) / 0.50)
            };
            let weight = unit((self.voice - 0.12) * 1.8) * space;
            crate::lighting::mix(rgb, 0xff4f9e, weight)
        } else {
            rgb
        }
    }

    /// None selects the continuous PCM path, Some selects a session or endpoint meter.
    pub fn tick(
        &mut self,
        s: &Settings,
        peak: Option<f64>,
        volume: f64,
        colors: u32,
        dt_ms: f64,
    ) -> Frame {
        if self.last_input_pcm == Some(true) && peak.is_some() {
            // A meter fallback must not consume the last loopback hit or
            // inherit its cooldown. A host can supply an isolated voice value.
            let voice = self.pending_voice;
            *self = Self::default();
            self.pending_voice = voice;
        }
        self.last_input_pcm = Some(peak.is_none());
        let dt = if dt_ms.is_finite() {
            dt_ms.clamp(1., 2000.)
        } else {
            1.
        };
        self.time += dt;
        let volume = unit(volume);
        let gain = s.sensitivity.clamp(0.5, 4.);
        let gate = unit(s.gate).min(0.5);
        let threshold = (0.016 + unit(s.threshold) * 0.10 + gate) / gain;
        // WASAPI may stop sending packets entirely on pause. Forget the old
        // spectrum after a gap, while retaining palette position and release.
        if std::mem::take(&mut self.received_pcm) {
            self.pcm_idle_ms = 0.;
        } else if self.spectrum.format.0 != 0 {
            self.pcm_idle_ms += dt;
            if self.pcm_idle_ms >= 120. {
                self.spectrum = Spectrum::default();
                self.vocal = vocal::Vocal::default();
            }
        }
        let mut pending = std::mem::take(&mut self.pending);
        let adaptive = s.response == ADAPTIVE;
        if self.using_pcm != peak.is_none() {
            self.peak = PeakDetector::default();
            self.using_pcm = peak.is_none();
        }
        let (novelty, level) = match peak {
            Some(p) => {
                let amplitude = unit(p) * volume;
                let rise = self.peak.observe(amplitude, dt);
                let above_gate = (amplitude * gain - gate).max(0.);
                (rise, above_gate / (1. - gate + above_gate))
            }
            None => (pending.edge * volume, 0.),
        };
        // Decouple visual hold from detection. Even 125ms subdivisions can
        // advance the palette with the factory 90ms hold setting.
        let since = self.last_beat.map_or(f64::INFINITY, |t| self.time - t);
        let signal = peak.map_or(pending.signal, unit) * volume;
        let voice = std::mem::take(&mut self.pending_voice);
        self.voice = if adaptive && signal * gain > gate && signal > 0.001 {
            voice * volume
        } else {
            0.
        };
        let onset = if adaptive {
            self.dynamics
                .observe(novelty, signal, self.using_pcm, dt, s)
        } else if novelty > threshold {
            Some(unit(1. - (-3.5 * (novelty - threshold) * gain).exp()))
        } else {
            None
        };
        let treble_attack = if self.using_pcm {
            pending.treble_attack * volume
        } else {
            0.
        };
        let treble_threshold = (0.00145 + 0.008 * unit(s.threshold) + gate) / gain;
        let extra = adaptive
            && onset.is_none()
            && signal * gain > gate
            && signal >= 0.003
            && treble_attack > treble_threshold;
        let onset = if extra {
            pending.band = 2;
            // These are secondary accents. Preserve headroom for a coincident
            // drum, and let a stronger broadband crest complete the flash.
            Some(0.18 + 0.49 * (1. - (-(treble_attack - treble_threshold) / 0.0035).exp()))
        } else {
            onset
        };
        let accent = onset.filter(|_| since >= 85.);
        if let Some(value) = accent {
            self.last_beat = Some(self.time);
            self.color = Some(self.color.map_or(0, |i| i.wrapping_add(1) % colors.max(1)));
            self.accent = value;
            self.attack_peak = signal;
            self.vocal_at_attack = self.voice;
            if adaptive {
                self.dynamics.on_beat(since);
            }
        }
        let triggered = accent.is_some();
        let (hold, release) = if adaptive {
            if self.using_pcm && signal * gain > gate {
                self.palette.update(pending, triggered, since, dt);
            }
            let (hold, release) = self.dynamics.timings(s);
            // A vowel before the first drum can make one long interval
            // resemble a slow beat. Limit the plateau while voices lift the
            // background, preserving headroom for the next subdivision.
            let vocal_hold = 90. - 42. * unit(self.vocal_at_attack * 1.6);
            (hold.min(vocal_hold), release)
        } else {
            (s.hold as f64, s.release as f64 * 0.38)
        };
        self.observation = Observation {
            rms: if self.using_pcm { pending.rms } else { [0.; 3] },
            level: signal,
            novelty,
            threshold: if adaptive {
                self.dynamics.threshold
            } else {
                threshold
            },
            voice: self.voice,
            pitch_hz: self.using_pcm.then_some(pending.pitch).flatten(),
            edge_band: (self.using_pcm && (novelty > 0. || extra)).then_some(pending.band),
            hold_ms: hold,
            release_ms: release,
            treble_attack,
            treble_threshold,
            treble_trigger: extra && triggered,
        };
        // The first edge can precede the main peak by 1–3 refreshes.
        // Complete that flash without firing a second palette change.
        let rising_peak = adaptive
            && !self.using_pcm
            && since <= 75.
            && since < s.hold as f64
            && signal > self.attack_peak * 1.1
            && signal * gain > gate;
        if adaptive && !triggered && since < s.hold as f64 && (since <= 35. || rising_peak) {
            self.accent = self.accent.max(onset.unwrap_or_default());
            if rising_peak {
                let extra = unit((signal - self.attack_peak) * gain * 1.6);
                self.accent += (1. - self.accent) * extra;
                self.attack_peak = signal;
            }
        }
        if !triggered && since >= hold && !rising_peak {
            self.accent = 0.;
        }
        let bed = match s.response {
            RHYTHM => level * 0.38,
            ADAPTIVE => {
                unit((signal * gain - gate) * 0.5) * 0.025
                    + self.voice * unit(signal * gain * 2.) * 0.23
            }
            _ => 0.,
        };
        let target = bed + (1. - bed) * self.accent;
        let tau = if target > self.level {
            s.attack as f64 * 0.25
        } else {
            release
        };
        // If a hold ends between two LED ticks only decay for the part
        // after the deadline. Using a full tick here creates a large step.
        let elapsed = if adaptive && target < self.level && since >= hold {
            dt.min(since - hold)
        } else {
            dt
        };
        self.level = follow(self.level, target, elapsed, tau);
        if self.level < 0.005 && target == 0. {
            self.level = 0.;
        }
        Frame {
            envelope: unit(self.level),
            color: self.color.unwrap_or(0) % colors.max(1),
            triggered: triggered as u32,
        }
    }
}
