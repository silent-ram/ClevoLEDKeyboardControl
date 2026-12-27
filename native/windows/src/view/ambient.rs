//! A compact timeline of the current daily effect. The phase comes from the
//! controller clock, including when the next RGB byte hasn't changed yet.
use super::*;
use std::f32::consts::TAU;

fn period(p: &Preferences) -> f64 {
    let n = p.daily_palette().len().clamp(1, MAX_COLORS) as f64;
    match p.rest {
        Rest::Cycle if n > 1. => f64::from(FLOW_STEP_MS) * n,
        Rest::Cycle => 6. / (0.00015 * f64::from(SPECTRUM_STEP)),
        Rest::Breathe => f64::from(BREATH_MS),
        Rest::Sequence => f64::from(COLOR_HOLD_MS + COLOR_FADE_MS) * n,
        Rest::Pulse | Rest::Heartbeat => f64::from(BEAT_MS),
        Rest::Solid => 1.,
    }
}
fn phase(p: &Preferences, ms: f64) -> f32 {
    (ms * p.speed.ratio() / period(p)).rem_euclid(1.) as f32
}

struct Dial<'a> {
    c: &'a Canvas,
    x: f32,
    y: f32,
    r: f32,
    surface: u32,
}
impl Dial<'_> {
    fn point(&self, turn: f32, r: f32) -> (f32, f32) {
        let (s, c) = (turn * TAU).sin_cos();
        (self.x + self.r * r * s, self.y - self.r * r * c)
    }
    fn line(&self, a: f32, b: f32, r: f32, color: u32, width: f32) {
        self.c
            .line(self.point(a, r), self.point(b, r), color, width)
    }
    fn dot(&self, u: f32, r: f32, size: f32, color: u32) {
        let (x, y) = self.point(u, r);
        self.c.dot(x, y, self.r * size, color)
    }
    fn glow(&self, r: f32, color: u32, alpha: f32) {
        let size = self.r * r;
        self.c.glow(
            Rect(self.x - size, self.y - size, 2. * size, 2. * size),
            color,
            alpha,
        );
    }
    fn ring(&self, r: f32, color: u32, width: f32) {
        self.c.ring(self.x, self.y, self.r * r, color, width)
    }
    fn marker(&self, u: f32, r: f32, col: u32) {
        for i in 0..22 {
            let t = i as f32 / 22.;
            let a = u - 0.205 * (1. - t);
            self.line(
                a,
                a + 0.0096,
                r,
                mix(self.surface, col, t.powi(2) as f64),
                0.7 + 2. * t,
            )
        }
        self.dot(u, r, 0.061, mix(self.surface, col, 0.35));
        self.dot(u, r, 0.041, col);
        self.dot(u, r, 0.019, 0xffffff);
    }
    fn wheel(&self, p: &Preferences, u: f32, rgb: u32) {
        let length = period(p) / p.speed.ratio();
        let n = 128;
        // The palette stays in order, with the current colour under the bead.
        // The rotating inner filaments move continuously even for close hues.
        let color_at = |t: f32| daily(p, t.rem_euclid(1.) as f64 * length);
        for i in 0..n {
            let a = i as f32 / n as f32;
            let b = (i + 1) as f32 / n as f32;
            let tone = color_at(a);
            let lit = mix(
                tone,
                ui::color(0xffffff, 0x585689),
                if ui::light() { 0.12 } else { 0.22 },
            );
            let range = ((a - u + 0.5).rem_euclid(1.) - 0.5).abs();
            let light = (1. - range * 3.6).max(0.);
            self.line(
                a,
                b + 0.0006,
                0.692,
                mix(self.surface, lit, (0.63 + 0.37 * light) as f64),
                self.r * (0.087 + 0.035 * light * light),
            );
        }
        for i in 0..48 {
            let angle = i as f32 / 48.;
            self.c.line(
                self.point(angle, 0.803),
                self.point(angle, if i % 4 == 0 { 0.857 } else { 0.827 }),
                mix(
                    self.surface,
                    color_at(angle),
                    if i % 4 == 0 { 0.57 } else { 0.31 },
                ),
                1.25,
            );
        }
        let col = mix(rgb, ui::color(0xffffff, 0x5942b6), 0.32);
        self.marker(u, 0.937, col);
        self.dot(u, 0.692, 0.082, self.surface);
        self.dot(u, 0.692, 0.062, ui::color(0xffffff, 0x564973));
        self.dot(u, 0.692, 0.045, rgb);
        self.glow(0.58, rgb, 0.32);
        for arm in 0..3 {
            let tone = mix(
                color_at(u + arm as f32 / 3.),
                ui::color(0xffffff, 0x553382),
                0.29,
            );
            let mut prev = None;
            for i in 0..=41 {
                let f = i as f32 / 41.;
                let a = u * 2. + arm as f32 / 3. + f * 0.38;
                let pt = self.point(a, 0.136 + 0.382 * f);
                if let Some(last) = prev {
                    let t = (f * std::f32::consts::PI).sin().max(0.);
                    self.c.line(
                        last,
                        pt,
                        mix(self.surface, tone, (0.27 + 0.61 * t) as f64),
                        0.7 + self.r * 0.039 * t,
                    );
                }
                prev = Some(pt);
            }
        }
        self.c.dot(self.x, self.y, self.r * 0.066, col);
    }
    fn steps(&self, p: &Preferences, u: f32, rgb: u32) {
        let colors = p.daily_palette();
        let count = colors.len().max(1) as f32;
        let position = u * count;
        let fade = ((position.fract()
            - COLOR_HOLD_MS as f32 / (COLOR_HOLD_MS + COLOR_FADE_MS) as f32)
            * (COLOR_HOLD_MS + COLOR_FADE_MS) as f32
            / COLOR_FADE_MS as f32)
            .clamp(0., 1.);
        let cursor = (position.floor() + fade) / count;
        for (i, &col) in colors.iter().enumerate() {
            let start = i as f32 / count;
            let steps = (100. / count).round() as usize;
            let distance = (cursor - start + 0.5).rem_euclid(1.) - 0.5;
            let amount = (1. - (distance * count).abs()).clamp(0., 1.);
            let tone = mix(
                self.surface,
                mix(col, ui::color(0xfefeff, 0x403652), 0.14),
                (0.57 + amount * 0.43) as f64,
            );
            for j in 0..steps {
                let point = |k: usize| (i as f32 + 0.055 + 0.89 * k as f32 / steps as f32) / count;
                self.line(
                    point(j),
                    point(j + 1) + 0.0006,
                    0.7 + 0.043 * amount,
                    tone,
                    self.r * (0.105 + 0.058 * amount),
                );
            }
        }
        self.marker(
            (u + 0.5 / count).rem_euclid(1.),
            0.925,
            mix(rgb, ui::text(), 0.45),
        );
        self.glow(0.58, rgb, 0.55);
        self.c.dot(self.x, self.y, self.r * 0.31, rgb);
        self.ring(0.31, mix(rgb, ui::text(), 0.32), 1.2);
    }
    fn pulse(&self, p: &Preferences, u: f32, rgb: u32) {
        let colors = p.daily_palette();
        let tone = if colors.is_empty() {
            p.color
        } else {
            colors[(u as usize) % colors.len()]
        };
        let phase = u.fract();
        let white = ui::color(0xffffff, 0x564778);
        let accent = mix(tone, white, 0.24);
        let level = home::intensity(rgb) as f32 / home::intensity(tone).max(1) as f32;
        let level = level.clamp(0., 1.);
        let ink = mix(self.surface, accent, (0.32 + level * 0.68) as f64);
        self.glow(0.48 + level * 0.48, accent, 0.11 + 0.35 * level);
        match p.rest {
            Rest::Breathe => {
                for i in 0..4 {
                    let k = i as f32 / 3.;
                    let radius = 0.17 + 0.34 * k + level * (0.065 + 0.3 * k);
                    self.ring(
                        radius,
                        mix(self.surface, ink, (0.96 - k * 0.58) as f64),
                        1.9 - k * 0.9,
                    );
                }
                self.c
                    .dot(self.x, self.y, (0.066 + 0.049 * level) * self.r, ink);
                self.marker(phase, 0.953, ink);
            }
            Rest::Heartbeat | Rest::Pulse => {
                let peaks: &[f32] = if p.rest == Rest::Pulse {
                    &[0.20]
                } else {
                    &[0.125, 0.475]
                };
                for (i, &start) in peaks.iter().enumerate() {
                    let age = (phase - start).rem_euclid(1.);
                    let t = (age / 0.63).min(1.);
                    let v = (1. - t).powi(2) * if i == 0 { 0.86 } else { 0.55 };
                    if v > 0.005 {
                        self.ring(
                            0.37 + 0.55 * t,
                            mix(self.surface, accent, v as f64),
                            2.65 - 1.5 * t,
                        )
                    }
                }
                if p.rest == Rest::Pulse {
                    for j in -6..=6 {
                        let a = j as f32 / 6.;
                        let strength = (-a * a * 3.4).exp();
                        let h = (0.045 + strength * (0.14 + level * 0.55)) * self.r;
                        self.c.fill(
                            Rect(
                                self.x + a * self.r * 0.61 - self.r * 0.026,
                                self.y - h * 0.5,
                                self.r * 0.052,
                                h,
                            ),
                            self.r * 0.024,
                            mix(self.surface, ink, (0.52 + 0.48 * strength) as f64),
                        );
                    }
                } else {
                    let points = [
                        (-0.68, 0.),
                        (-0.4, 0.),
                        (-0.28, -0.17),
                        (-0.16, 0.2),
                        (0., -0.42),
                        (0.13, 0.14),
                        (0.26, -0.12),
                        (0.36, 0.),
                        (0.68, 0.),
                    ]
                    .map(|(x, y)| {
                        (
                            self.x + self.r * x,
                            self.y + self.r * y * (0.53 + level * 0.53),
                        )
                    });
                    self.c.connected(&points, ink, self.r * 0.032);
                }
            }
            _ => {}
        }
    }
}
impl View {
    pub(crate) fn daily_motion(&self) -> bool {
        self.page == Page::Home
            && self.lab.is_none()
            && !self.modal()
            && ui::motion()
            && self.status.out.scene == Scene::Daily
            && self.profile.lights.enabled
            && self.profile.lights.brightness > 0
            && self.profile.lights.rest != Rest::Solid
    }
    pub(super) fn ambient_art(&self, c: &Canvas, x: f32, y: f32, r: f32) {
        let p = &self.profile.lights;
        let out = self.status.out;
        let d = Dial {
            c,
            x,
            y,
            r,
            surface: mix(ui::panel(), out.rgb, 0.12),
        };
        if out.scene == Scene::Focus || p.rest == Rest::Solid || !ui::motion() {
            d.ring(0.78, mix(ui::panel(), out.rgb, 0.28), 1.);
            d.ring(0.943, mix(ui::panel(), out.rgb, 0.45), 1.);
            c.transform(1.7, x, y);
            art::illustration(
                c,
                if out.scene == Scene::Focus {
                    Rest::Solid
                } else {
                    p.rest
                },
                Rect(-41., -23., 82., 46.),
                0.,
            );
            c.transform(1., 0., 0.);
            return;
        }
        let ms = out.time_ms as f64
            + self
                .status
                .sampled_at
                .map_or(0., |t| t.elapsed().as_secs_f64() * 1000.);
        let u = phase(p, ms);
        d.ring(0.942, mix(ui::divider(), out.rgb, 0.19), 1.);
        match p.rest {
            Rest::Cycle => d.wheel(p, u, out.rgb),
            Rest::Sequence => d.steps(p, u, out.rgb),
            Rest::Breathe | Rest::Pulse | Rest::Heartbeat => {
                let n = p.daily_palette().len().max(1);
                let long = (ms * p.speed.ratio() / period(p)).rem_euclid(n as f64) as f32;
                d.pulse(p, long, out.rgb)
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dial_tracks_the_actual_loop_for_each_speed_and_palette() {
        let mut p = Preferences::default();
        for speed in [Speed::Slow, Speed::Normal, Speed::Fast] {
            p.speed = speed;
            for effect in [
                Rest::Cycle,
                Rest::Breathe,
                Rest::Pulse,
                Rest::Heartbeat,
                Rest::Sequence,
            ] {
                p.rest = effect;
                for colors in [&[][..], &[0xb7ffcc, 0xaf27ca, 0x003344][..]] {
                    p.set_daily_palette(colors);
                    let duration = period(&p) / p.speed.ratio();
                    assert!((phase(&p, duration * 2.3) - 0.3).abs() < 0.0001);
                    let n = if matches!(effect, Rest::Cycle | Rest::Sequence) {
                        1
                    } else {
                        p.daily_palette().len().max(1)
                    };
                    let before = daily(&p, 151.35);
                    let after = daily(&p, 151.35 + duration * n as f64);
                    assert_eq!(before, after, "{effect:?} at {speed:?}");
                    if effect == Rest::Cycle {
                        let current = duration * 0.798;
                        let sample = phase(&p, current) as f64 * duration;
                        assert_eq!(daily(&p, current), daily(&p, sample));
                    }
                }
            }
        }
    }
    #[test]
    fn motion_is_confined_to_an_active_daily_card() {
        let mut v = View::default();
        v.profile.lights.rest = Rest::Cycle;
        assert!(v.daily_motion());
        for scene in [Scene::Off, Scene::Focus, Scene::Idle, Scene::Listening] {
            v.status.out.scene = scene;
            assert!(!v.daily_motion());
        }
        v.status.out.scene = Scene::Daily;
        v.page = Page::Sound;
        assert!(!v.daily_motion());
    }
}
