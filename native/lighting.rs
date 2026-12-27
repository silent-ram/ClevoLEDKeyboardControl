use std::f64::consts::{PI, TAU};

/// Colors are packed as 0x00RRGGBB. Only the hardware boundary uses G,R,B,slot.
pub fn slot(rgb: u32, index: u32) -> u32 {
    let [b, g, r, _] = rgb.to_le_bytes();
    u32::from_le_bytes([g, r, b, 0xf0 | (index & 15) as u8])
}

pub fn scale(rgb: u32, percent: u32) -> u32 {
    let channel = |shift: u32| (((rgb >> shift) & 255) * percent.min(100) / 100) << shift;
    channel(16) | channel(8) | channel(0)
}

pub fn mix(a: u32, b: u32, fraction: f64) -> u32 {
    let channel = |shift: u32| {
        let x = ((a >> shift) & 255) as f64;
        let y = ((b >> shift) & 255) as f64;
        ((x + (y - x) * fraction.clamp(0., 1.)).round_ties_even() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Segment {
    pub rgb: u32,
    pub hold: u32,
    pub fade: u32,
    pub breathe: u32,
}

impl Segment {
    fn duration(&self) -> f64 {
        (self.hold as f64 + self.fade as f64).max(1.)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Effect {
    pub kind: u32,
    pub rgb: u32,
    pub step: u32,
    pub period: u32,
    pub minimum: u32,
    pub blink: u32,
    pub custom: u32,
}

fn wave(phase: f64) -> f64 {
    (1. - (TAU * phase).cos()) * 0.5
}

fn smooth(t: f64) -> f64 {
    t * t * (3. - 2. * t)
}

fn sequence(items: &[Segment], mut ms: f64, breathe: bool) -> u32 {
    if items.is_empty() {
        return 0;
    }
    ms %= items.iter().map(Segment::duration).sum::<f64>();
    for (i, s) in items.iter().enumerate() {
        let duration = s.duration();
        if ms >= duration {
            ms -= duration;
            continue;
        }
        if breathe && s.breathe != 0 {
            return scale(s.rgb, (100. * wave(ms / duration)).round_ties_even() as u32);
        }
        if ms <= s.hold as f64 || s.fade == 0 {
            return s.rgb;
        }
        return mix(
            s.rgb,
            items[(i + 1) % items.len()].rgb,
            (ms - s.hold as f64) / s.fade as f64,
        );
    }
    items[0].rgb
}

impl Effect {
    pub fn render(&self, items: &[Segment], elapsed: f64, utc_ms: f64, brightness: u32) -> u32 {
        let ms = elapsed.max(0.);
        let cycle = ms / self.period.max(1) as f64;
        let phase = cycle.fract();
        let rgb = match self.kind {
            0 => self.rgb,
            1 if self.custom != 0 && !items.is_empty() => sequence(items, ms, false),
            1 => {
                const WHEEL: [u32; 6] = [0xff0000, 0xffff00, 0x00ff00, 0xffff, 0xff, 0xff00ff];
                let hue = (utc_ms * self.step.clamp(1, 20) as f64 * 0.00015).rem_euclid(6.);
                let i = hue as usize % 6;
                mix(WHEEL[i], WHEEL[(i + 1) % 6], hue.fract())
            }
            2 if self.blink != 0 => {
                if phase < 0.5 {
                    self.rgb
                } else {
                    0
                }
            }
            2 => {
                let min = self.minimum.min(100) as f64;
                scale(
                    self.rgb,
                    (min + (100. - min) * wave(phase)).round_ties_even() as u32,
                )
            }
            3 => sequence(items, ms, true),
            6 | 7 if !items.is_empty() => {
                let factor = match self.kind {
                    6 if phase < 0.2 => smooth(phase / 0.2),
                    6 if phase < 0.85 => 1. - smooth((phase - 0.2) / 0.65),
                    7 if phase < 0.25 => (PI * phase / 0.25).sin(),
                    7 if (0.35..0.6).contains(&phase) => 0.65 * (PI * (phase - 0.35) / 0.25).sin(),
                    _ => 0.,
                };
                scale(
                    items[cycle as usize % items.len()].rgb,
                    (factor * 100.).round_ties_even() as u32,
                )
            }
            _ => 0,
        };
        scale(rgb, brightness)
    }
}
