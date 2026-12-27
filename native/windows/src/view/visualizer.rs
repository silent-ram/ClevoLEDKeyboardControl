//! The home card reads only the already captured signal. Its animation clock
//! belongs to the window, never to the device worker or to the replay cursor.
use super::*;
use crate::{history::History, interface::Visual};
use std::f32::consts::TAU;

#[derive(Default)]
pub(crate) struct Signal {
    last: Option<Instant>,
    source: u64,
    pub(super) phase: f32,
    pub(super) energy: f32,
    speed: f32,
    bands: [f32; 3],
    accent: f32,
    last_onset: Option<u64>,
}

fn amplitude(value: f32) -> f32 {
    if value.is_finite() {
        (value.max(0.).sqrt() * 1.85).min(1.)
    } else {
        0.
    }
}
fn follow(now: f32, target: f32, dt: f32, attack: f32, release: f32) -> f32 {
    let time = if target > now { attack } else { release };
    let next = now + (target - now) * (1. - (-dt / time).exp());
    if target == 0. && next < 0.001 {
        0.
    } else {
        next
    }
}
impl Signal {
    pub(super) fn update(&mut self, now: Instant, history: &History, s: &Status, motion: bool) {
        if self.source != history.source {
            *self = Self {
                source: history.source,
                phase: self.phase,
                ..Self::default()
            };
        }
        let dt = self.last.replace(now).map_or(1. / 40., |t| {
            now.saturating_duration_since(t).as_secs_f32().min(0.075)
        });
        let quiet = s.out.quiet;
        // Include transients between two paints. Never re-fire a held onset.
        let last = history.latest().ms;
        let mut energy = if quiet {
            0.
        } else {
            amplitude(s.out.observation.level as f32)
        };
        let mut bands =
            s.out
                .observation
                .rms
                .map(|v| if quiet { 0. } else { amplitude(v as f32 * 1.5) });
        let mut hit = false;
        if !quiet {
            for sample in history
                .frames
                .iter()
                .rev()
                .take_while(|v| last - v.ms <= 50)
            {
                energy = energy.max(amplitude(sample.level));
                if sample.spectrum {
                    for (b, value) in bands.iter_mut().zip(sample.bands) {
                        *b = b.max(amplitude(value * 1.5));
                    }
                }
                if sample.hit && self.last_onset.is_none_or(|t| sample.ms > t) {
                    self.last_onset = Some(sample.ms);
                    hit = true;
                }
            }
        }
        self.energy = follow(self.energy, energy, dt, 0.042, 0.215);
        for (out, value) in self.bands.iter_mut().zip(bands) {
            *out = follow(*out, value, dt, 0.038, 0.175);
        }
        self.accent = if hit {
            1.
        } else {
            follow(self.accent, 0., dt, 0.02, 0.16)
        };
        // Stop at the current phase once the sound has faded. The same phase
        // is reused when playback resumes, even after minutes of silence.
        let speed = if !motion || quiet {
            0.
        } else {
            1.04 + 1.1 * self.energy + 0.34 * self.accent
        };
        self.speed = follow(self.speed, speed, dt, 0.14, 0.29);
        if motion {
            self.phase = (self.phase + self.speed * dt) % (TAU * 100.);
        } else {
            self.speed = 0.;
        }
    }
    pub(crate) fn easing(&self) -> bool {
        self.speed > 0.1 || self.energy > 0.025 || self.accent > 0.025
    }
}

// Values between captured frames are interpolated only for the decorative
// time strips. Analysis, frame export and the actual keyboard keep raw data.
#[derive(Clone, Copy, Default)]
struct Point {
    level: f32,
    bands: [f32; 3],
    hit: bool,
}
fn trail(history: &History, count: usize) -> Vec<Point> {
    let mut points = vec![Point::default(); count];
    if count == 0 || history.frames.is_empty() {
        return points;
    }
    let end = history.latest().ms;
    // A short weighted window keeps the crest moving smoothly through adjacent
    // columns even when the scheduler alternates between 20 and 40 ms.
    let window = 2100.;
    for s in history
        .frames
        .iter()
        .rev()
        .take_while(|s| end - s.ms <= 2180)
    {
        let x = (count - 1) as f32 - (end - s.ms) as f32 * count as f32 / window;
        let i = x.floor() as i32;
        for j in (i - 1).max(0)..=(i + 2).min(count as i32 - 1) {
            let target = &mut points[j as usize];
            let d = (x - j as f32).abs();
            let weight = (1. - d * 0.54).max(0.);
            target.level = target.level.max(amplitude(s.level) * weight);
            if s.spectrum {
                for (b, v) in target.bands.iter_mut().zip(s.bands) {
                    *b = b.max(amplitude(v * 1.65) * weight);
                }
            }
            target.hit |= s.hit && d < 0.5;
        }
    }
    points
}

fn tint(u: f32) -> u32 {
    let a = ui::color(0x65e5d1, 0x168f92);
    let b = ui::color(0x9e91ff, 0x7154d1);
    let d = ui::color(0xff9ec8, 0xce477e);
    if u < 0.54 {
        mix(a, b, (u / 0.54) as f64)
    } else {
        mix(b, d, ((u - 0.54) / 0.46) as f64)
    }
}
fn base() -> u32 {
    ui::color(0x302b43, 0xebe6f7)
}
fn quiet_ink() -> u32 {
    ui::color(0x645c80, 0xb6aacf)
}

fn bars(c: &Canvas, r: Rect, hist: &History) {
    let Rect(x, y, w, h) = r;
    let cy = y + h * 0.5;
    let n = (w / 7.).round().clamp(28., 82.) as usize;
    let step = w / n as f32;
    for (i, p) in trail(hist, n).iter().enumerate() {
        let u = (i as f32 + 0.5) / n as f32;
        let px = x + step * (i as f32 + 0.5);
        let color = mix(
            base(),
            tint(u),
            ((0.28 + p.level * 0.98).min(1.) * (0.28 + 0.72 * (u * 5.).min(1.))) as f64,
        );
        let size = 1.45 + p.level * h * 0.405;
        let thickness = step * 0.53;
        c.fill(
            Rect(px - thickness * 0.5, cy - size, thickness, 2. * size),
            thickness.min(size) * 0.5,
            color,
        );
        if p.hit {
            c.dot(px, cy - size - 5.5, 1.75, ui::color(0xb9fff1, 0x107763));
        }
    }
}
fn halo(c: &Canvas, r: Rect, signal: &Signal, hist: &History, rgb: u32) {
    let (cx, cy) = r.center();
    let radius = r.2.min(r.3) * 0.476;
    let core = radius * (0.59 + 0.024 * signal.energy);
    let ink = mix(ui::accent(), rgb, 0.42);
    c.glow(
        Rect(cx - radius, cy - radius, 2. * radius, 2. * radius),
        ink,
        0.21,
    );
    c.ring(cx, cy, core, mix(base(), ink, 0.74), 1.);
    c.ring(cx, cy, core * 0.945, mix(base(), ink, 0.36), 0.8);
    let n = 100;
    let samples = trail(hist, n);
    for (i, p) in samples.iter().enumerate() {
        let u = i as f32 / n as f32;
        let (dy, dx) = (u * TAU - TAU * 0.25).sin_cos();
        let d = core + 6.;
        let size =
            radius * (0.045 + 0.174 * p.level + 0.06 * signal.energy + 0.045 * signal.accent);
        let color = mix(
            base(),
            tint(1. - (u * 2. - 1.).abs()),
            (0.47 + 0.53 * p.level) as f64,
        );
        c.line(
            (cx + dx * d, cy + dy * d),
            (cx + dx * (d + size), cy + dy * (d + size)),
            color,
            if p.hit { 3.1 } else { 2.15 },
        );
        if p.hit {
            c.dot(
                cx + dx * (d + size + 3.5),
                cy + dy * (d + size + 3.5),
                1.55,
                ui::green(),
            )
        }
    }
    let label = format!("{}%", home::intensity(rgb));
    c.text(
        Rect(cx - core, cy - 32., core * 2., 44.),
        &label,
        if radius < 96. { 23 } else { 28 },
        true,
        ui::text(),
        Center,
    );
    c.text(
        Rect(cx - core, cy + 7., core * 2., 24.),
        t("灯光亮度", "Light output"),
        12,
        false,
        ui::secondary(),
        Center,
    );
}
fn bands(c: &Canvas, r: Rect, hist: &History, signal: &Signal, spectrum: bool) {
    if !spectrum {
        bars(c, Rect(r.0, r.1, r.2, r.3 - 28.), hist);
        c.text(
            Rect(r.0, r.1 + r.3 - 29., r.2, 24.),
            t("当前音源仅提供音量", "Only volume is available"),
            12,
            false,
            ui::secondary(),
            Center,
        );
        return;
    }
    let Rect(x, y, w, h) = r;
    let step = (h / 3.).min(71.);
    let cy = y + h * 0.5;
    let width = w - 64.;
    let n = (width / 6.4).floor().clamp(20., 70.) as usize;
    let dx = width / n as f32;
    let points = trail(hist, n);
    for (j, label) in [t("低频", "Bass"), t("中频", "Mid"), t("高频", "High")]
        .iter()
        .enumerate()
    {
        let py = cy + (j as f32 - 1.) * step;
        let tone = ui::color(home::SPECTRUM[j], [0xbe541e, 0x087d74, 0x8146bd][j]);
        c.text(Rect(x, py - 14., 45., 28.), label, 13, true, tone, Left);
        for (i, p) in points.iter().enumerate() {
            let amt = p.bands[j];
            let px = x + 43. + (i as f32 + 0.5) * dx;
            let sy = 1.05 + amt * step * 0.356;
            let col = mix(base(), tone, (0.29 + amt * 0.81).min(1.) as f64);
            c.fill(Rect(px - dx * 0.26, py - sy, dx * 0.52, sy * 2.), 1.48, col)
        }
        let peak = step * 0.313;
        c.fill(Rect(x + w - 8., py - peak, 3., peak * 2.), 1.5, quiet_ink());
        let height = signal.bands[j] * peak * 2.;
        if height > 0.5 {
            c.fill(Rect(x + w - 8., py + peak - height, 3., height), 1.5, tone)
        }
    }
}

impl View {
    pub(super) fn sound_art(&self, c: &Canvas, r: Rect) {
        let picked = self.interface.visual;
        let pad = if r.2 < 620. { 0.435 } else { 0.387 };
        let x = r.0 + (r.2 * pad).max(263.);
        let area = Rect(x, r.1 + 21., r.0 + r.2 - x - 24., r.3 - 78.);
        let signal = &self.visual;
        let live = &self.meter.live;
        let status = &self.status;
        match picked {
            Visual::Lines => home::ribbon(
                c,
                Rect(r.0 + r.2 * 0.32, r.1 + 6., r.2 * 0.67, r.3 - 45.),
                signal.phase,
                signal.energy,
                signal.accent,
            ),
            Visual::Bars => bars(c, area, live),
            Visual::Halo => halo(c, area, signal, live, status.out.rgb),
            Visual::Bands => bands(
                c,
                area,
                live,
                signal,
                !matches!(status.source, Source::Session | Source::Meter),
            ),
        }
    }
    pub(super) fn sound_styles(&mut self, c: &Canvas, r: Rect) {
        let width = if ui::en() { 255. } else { 228. };
        let area = Rect(r.0 + r.2 - width - 20., r.1 + r.3 - 47., width, 33.);
        let items = [
            (t("流线", "Flow"), Visual::Lines),
            (t("声柱", "Bars"), Visual::Bars),
            (t("光环", "Halo"), Visual::Halo),
            (t("频段", "Bands"), Visual::Bands),
        ];
        c.shade(area, 10., ui::color(0x14121f, 0xffffff), 0.56);
        c.stroke(area, 10., ui::color(0x46405b, 0xd6cdea), 0.75);
        let w = (area.2 - 6.) / 4.;
        for (i, (label, style)) in items.into_iter().enumerate() {
            let a = Action::Interface(ui::Edit::Visual(style));
            let on = self.interface.visual == style;
            let b = Rect(
                area.0 + 3. + w * i as f32,
                area.1 + 3.,
                w - 0.25,
                area.3 - 6.,
            );
            if on || self.hot(a) {
                c.fill(
                    b,
                    7.,
                    if on {
                        ui::color(0x4b406c, 0xdcd2f8)
                    } else {
                        ui::hover()
                    },
                );
            }
            c.text(
                b,
                label,
                12,
                on,
                if on {
                    ui::color(0xe2d8ff, 0x512aa7)
                } else {
                    ui::color(0xbab6cd, 0x625b78)
                },
                Center,
            );
            self.register(b, a);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Sample;
    use std::time::Duration;

    #[test]
    fn a_pause_coasts_to_rest_and_resumes_from_the_same_phase() {
        let now = Instant::now();
        let mut signal = Signal::default();
        let mut status = Status::default();
        let history = History::default();
        status.out.observation.level = 0.25;
        for i in 0..80 {
            signal.update(now + Duration::from_millis(i * 25), &history, &status, true);
        }
        let active = signal.phase;
        assert!(active > 2.);
        status.out.quiet = true;
        status.out.observation.level = 0.;
        signal.update(now + Duration::from_millis(2000), &history, &status, true);
        assert!(signal.phase > active && signal.phase - active < 0.065);
        assert!(signal.energy > 0.7);
        for i in 81..230 {
            signal.update(now + Duration::from_millis(i * 25), &history, &status, true);
        }
        assert!(!signal.easing());
        let stopped = signal.phase;
        signal.update(now + Duration::from_secs(1800), &history, &status, true);
        assert_eq!(signal.phase, stopped);
        status.out.quiet = false;
        status.out.observation.level = 0.16;
        signal.update(
            now + Duration::from_millis(1800025),
            &history,
            &status,
            true,
        );
        assert!(signal.phase > stopped && signal.phase - stopped < 0.03);
        assert!(signal.energy > 0.25);
    }
    #[test]
    fn brief_pauses_and_sparse_timers_do_not_rewind_or_repeat_beats() {
        let now = Instant::now();
        let mut signal = Signal::default();
        let mut s = Status::default();
        let mut h = History::default();
        let mut time = 0;
        for i in 0..600 {
            time += [22, 25, 26, 41, 27, 32, 36][i % 7];
            s.out.quiet = (i % 26) >= 17;
            s.out.observation.level = if s.out.quiet { 0. } else { 0.15 };
            h.push(Sample {
                ms: time,
                hit: i % 26 == 0,
                level: s.out.observation.level as f32,
                ..Default::default()
            });
            let before = signal.phase;
            signal.update(now + Duration::from_millis(time), &h, &s, true);
            assert!((0.0..0.115).contains(&(signal.phase - before)));
            if i % 26 == 0 {
                assert_eq!(signal.accent, 1.)
            }
            if i % 26 == 1 {
                assert!(signal.accent < 1.)
            }
        }
        let last = signal.phase;
        signal.update(now + Duration::from_secs(2000), &h, &s, false);
        assert_eq!(signal.phase, last);
    }
    #[test]
    fn trail_uses_live_history_and_never_invents_frequency_data() {
        let mut h = History::default();
        h.push(Sample {
            ms: 0,
            level: 1.,
            hit: true,
            bands: [1., 1., 1.],
            ..Sample::default()
        });
        let peak = trail(&h, 48);
        assert!(peak.last().unwrap().hit);
        assert!(peak.iter().all(|p| p.bands == [0.; 3]));
        h.push(Sample {
            ms: 40,
            level: 0.5,
            bands: [0., 0.2, 0.],
            spectrum: true,
            ..Sample::default()
        });
        let columns = trail(&h, 48);
        let last = columns.last().unwrap();
        assert_eq!(last.bands[0], 0.);
        assert!(last.bands[1] > 0.8);
        assert_eq!(last.bands[2], 0.);
        for i in 2..=60 {
            h.push(Sample {
                ms: i * 40,
                ..Sample::default()
            });
        }
        assert!(trail(&h, 48)
            .iter()
            .all(|p| p.level == 0. && !p.hit && p.bands == [0.; 3]));
    }
}
