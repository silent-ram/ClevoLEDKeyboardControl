//! Synthetic sources shared by the engine tests. Everything is generated
//! here; nothing is read from disk or from a playing application.
#![allow(dead_code)]

use clevo_engine::music::{brightness, Engine, Frame, Settings};
use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};

pub const RATE: u32 = 48000;
pub const TICK_MS: usize = 25;
pub const PUSH_MS: usize = 15;

pub fn adaptive() -> Settings {
    Settings {
        response: clevo_engine::music::ADAPTIVE,
        ..Settings::default()
    }
}

pub struct Noise(u64);

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// White noise in [-1, 1].
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2. - 1.
    }
}

pub fn samples(ms: usize) -> usize {
    ms * RATE as usize / 1000
}

/// One sample of a sung vowel: 5.5 Hz vibrato, three formants, harmonics to 4 kHz.
pub fn voice_sample(t: f64, hz: f64) -> f64 {
    let phase = TAU * hz * (t - 0.025 * (TAU * 5.5 * t).cos() / (TAU * 5.5));
    let mut value = 0.;
    for k in 1..=(4000. / hz) as usize {
        let f = k as f64 * hz;
        let weight = [(730., 110.), (1090., 160.), (2440., 220.)]
            .into_iter()
            .map(|(formant, width)| (-((f - formant) / width).powi(2)).exp())
            .sum::<f64>()
            + 0.08;
        value += weight / (k as f64).sqrt() * (k as f64 * phase).sin();
    }
    value
}

/// Syllables of 300 ms: a brief unvoiced consonant, then a vowel that swells.
pub fn syllable(t: f64, noise: &mut Noise) -> f64 {
    let unit = (t / 0.3).fract();
    if unit < 0.2 {
        0.12 * noise.next()
    } else {
        let vowel = (unit - 0.2) / 0.8;
        0.6 + 0.4 * (PI * vowel).sin()
    }
}

/// Phrases of `on` seconds separated by `off` seconds of silence. The pitch
/// moves between phrases the way a melody does.
pub fn singing(ms: usize, hz: f64, amplitude: f64, on: f64, off: f64) -> Vec<f32> {
    let mut noise = Noise::new(7);
    let raw: Vec<f64> = (0..samples(ms))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let phrase = (t / (on + off)) as usize;
            let note = [1., 1.25, 1.5, 1.125][phrase % 4];
            if t % (on + off) < on {
                syllable(t, &mut noise) * voice_sample(t % on, hz * note)
            } else {
                0.
            }
        })
        .collect();
    let loudest = raw.iter().fold(0f64, |a, v| a.max(v.abs()));
    raw.iter().map(|v| (v / loudest * amplitude) as f32).collect()
}

pub fn pure_tone(ms: usize, hz: f64, amplitude: f64) -> Vec<f32> {
    (0..samples(ms))
        .map(|i| (amplitude * (TAU * hz * i as f64 / RATE as f64).sin()) as f32)
        .collect()
}

/// Sawtooth with twelve harmonics: a synth or brass pad.
pub fn saw(ms: usize, hz: f64, amplitude: f64) -> Vec<f32> {
    (0..samples(ms))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            (amplitude * 0.5
                * (1..=12)
                    .map(|k| (TAU * k as f64 * hz * t).sin() / k as f64)
                    .sum::<f64>())
                as f32
        })
        .collect()
}

/// Decaying kick: pitch sweeps down from 162 Hz to 57 Hz.
pub fn kick(amplitude: f64) -> Vec<f32> {
    (0..samples(220))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            (amplitude * 0.8 * (TAU * (57. * t + 3. * (1. - (-35. * t).exp()))).sin()
                * (-16. * t).exp()) as f32
        })
        .collect()
}

/// Snare: noise over a 190 Hz body.
pub fn snare(amplitude: f64) -> Vec<f32> {
    let mut noise = Noise::new(11);
    (0..samples(180))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            (amplitude
                * (0.6 * noise.next() * (-30. * t).exp()
                    + 0.5 * (TAU * 190. * t).sin() * (-26. * t).exp())) as f32
        })
        .collect()
}

/// Closed hi-hat: bright noise with a short decay.
pub fn hat(amplitude: f64) -> Vec<f32> {
    let mut noise = Noise::new(13);
    let mut previous = 0.;
    (0..samples(60))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let current = noise.next();
            let high = current - previous;
            previous = current;
            (amplitude * 0.45 * high * (-95. * t).exp()) as f32
        })
        .collect()
}

/// Finger-picked string: harmonics fade faster the higher they are.
pub fn pluck(amplitude: f64, hz: f64) -> Vec<f32> {
    (0..samples(700))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            (amplitude
                * 0.6
                * (1..=12)
                    .map(|k| {
                        (TAU * k as f64 * hz * t).sin() * (-(4. + 1.8 * k as f64) * t).exp()
                            / (k as f64).powf(1.1)
                    })
                    .sum::<f64>()) as f32
        })
        .collect()
}

/// Piano-like tone with a long sustain.
pub fn piano(amplitude: f64, hz: f64) -> Vec<f32> {
    (0..samples(1600))
        .map(|i| {
            let t = i as f64 / RATE as f64;
            (amplitude
                * 0.7
                * (1..=10)
                    .map(|k| {
                        (TAU * k as f64 * hz * t).sin() * (-(1.2 + 0.9 * k as f64) * t).exp()
                            / k as f64
                    })
                    .sum::<f64>()) as f32
        })
        .collect()
}

pub fn white_noise(ms: usize, amplitude: f64, seed: u64) -> Vec<f32> {
    let mut noise = Noise::new(seed);
    (0..samples(ms)).map(|_| (amplitude * noise.next()) as f32).collect()
}

pub fn silence(ms: usize) -> Vec<f32> {
    vec![0.; samples(ms)]
}

/// Add `sound` at `at_ms`, scaled by `gain`. Clip on purpose: loud masters clip.
pub fn place(buffer: &mut [f32], at_ms: usize, sound: &[f32], gain: f64) {
    let start = samples(at_ms);
    for (i, &v) in sound.iter().enumerate() {
        if start + i >= buffer.len() {
            break;
        }
        buffer[start + i] = ((buffer[start + i] as f64 + gain * v as f64).clamp(-1., 1.)) as f32;
    }
}

/// Repeat `sound` every `spacing_ms` for the whole buffer.
pub fn repeat(buffer: &mut [f32], spacing_ms: usize, sound: &[f32], gain: f64, offset_ms: usize) {
    let mut at = offset_ms;
    while at * RATE as usize / 1000 < buffer.len() {
        place(buffer, at, sound, gain);
        at += spacing_ms;
    }
}

pub fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as f64 + *y as f64).clamp(-1., 1.) as f32)
        .collect()
}

/// LED ticks at 25 ms, exactly as Worker.RunMusicAsync paces them.
pub struct Steps {
    pub ms: usize,
    pub end_ms: usize,
}

impl Steps {
    pub fn new(pcm: &[f32]) -> Self {
        Self { ms: 0, end_ms: pcm.len() * 1000 / RATE as usize }
    }
}

impl Iterator for Steps {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        self.ms += TICK_MS;
        (self.ms <= self.end_ms).then_some(self.ms)
    }
}

/// The unbound path: loopback PCM reaches the service, which consumes 10 ms blocks.
pub struct Loopback<'a> {
    pcm: &'a [f32],
    cursor: usize,
}

impl<'a> Loopback<'a> {
    pub fn new(pcm: &'a [f32]) -> Self {
        Self { pcm, cursor: 0 }
    }

    pub fn tick(&mut self, engine: &mut Engine, s: &Settings, now_ms: usize, colors: u32) -> Frame {
        let end = samples(now_ms).min(self.pcm.len());
        engine.feed(&self.pcm[self.cursor..end], RATE, s);
        self.cursor = end;
        engine.tick(s, None, 1., colors, TICK_MS as f64)
    }
}

/// The bound path. The tray analyzes its own copy of the player's stream and
/// pushes the peak and vocal strength every 15 ms; the service keeps the
/// strongest peak between its 25 ms ticks. Raw audio never crosses.
pub struct BoundPlayer {
    pcm: Vec<f32>,
    tray: Engine,
    cursor: usize,
    pushes: VecDeque<(usize, f64, f64)>,
    pending: f64,
    voice: f64,
}

impl BoundPlayer {
    pub fn new(pcm: Vec<f32>) -> Self {
        Self { pcm, tray: Engine::default(), cursor: 0, pushes: VecDeque::new(), pending: 0., voice: 0. }
    }

    pub fn tick(&mut self, service: &mut Engine, s: &Settings, now_ms: usize, colors: u32) -> Frame {
        loop {
            let end = self.cursor + samples(PUSH_MS);
            if end > samples(now_ms) || end > self.pcm.len() {
                break;
            }
            let block = &self.pcm[self.cursor..end];
            let voice = self.tray.analyze_voice(block, RATE);
            let peak = block.iter().fold(0f32, |a, &v| a.max(v.abs())) as f64;
            self.pushes.push_back((end * 1000 / RATE as usize, peak, voice));
            self.cursor = end;
        }
        while self.pushes.front().is_some_and(|(time, ..)| *time <= now_ms) {
            let (_, peak, voice) = self.pushes.pop_front().unwrap();
            self.pending = self.pending.max(peak);
            self.voice = voice;
        }
        service.set_voice(self.voice);
        let frame = service.tick(s, Some(self.pending), 1., colors, TICK_MS as f64);
        self.pending = 0.;
        frame
    }
}

pub fn led(frame: &Frame) -> u32 {
    brightness(frame.envelope, false, 30, 100)
}

/// Relative luminance of a packed 0x00RRGGBB color, 0..1.
pub fn luma(rgb: u32) -> f64 {
    (0.2126 * f64::from((rgb >> 16) as u8)
        + 0.7152 * f64::from((rgb >> 8) as u8)
        + 0.0722 * f64::from(rgb as u8))
        / 255.
}

/// Median of a slice.
pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    if sorted.is_empty() {
        return 0.;
    }
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        (sorted[mid - 1] + sorted[mid]) / 2.
    } else {
        sorted[mid]
    }
}
