use super::*;
use crate::history::{History, Review, Sample};

#[derive(Default)]
pub struct Meter {
    pub live: History,
    pub review: Option<Review>,
    pub span: usize,
    demo_history: History,
    demo_out: Option<Output>,
    engine: Controller,
    demo_ticks: usize,
}
const SPANS: [u64; 3] = [8_000, 2_000, 4_000];

pub(super) fn example_frames(p: &Preferences) -> History {
    let mut demo = Meter::default();
    demo.simulate(399, p);
    demo.demo_history
}

impl Meter {
    pub(super) fn visible_ms(&self) -> u64 {
        let (_, from, to) = self.range();
        to.saturating_sub(from)
    }
    pub(super) fn seconds(&self) -> u64 {
        SPANS[self.span] / 1000
    }
    pub(super) fn live_sample(&self) -> Sample {
        self.active().latest()
    }
    pub(super) fn pin(&self, ratio: f32) -> Option<Review> {
        Review::pin(self.active(), SPANS[self.span], ratio)
    }

    #[cfg(test)]
    pub(super) fn demo_time(&self) -> u64 {
        self.demo_history.latest().ms
    }
    #[cfg(test)]
    pub(super) fn demo_copy(&self) -> History {
        self.demo_history.clone()
    }
    fn simulate(&mut self, time: usize, p: &Preferences) {
        let mut prefs = p.clone();
        prefs.enabled = true;
        prefs.rhythm = true;
        prefs.idle_minutes = 0;
        prefs.night = None;
        // Diagnostic impulses confined to memory. No sound or alternate
        // preferences ever reach the live audio or keyboard worker.
        for n in self.demo_ticks..=time {
            let start = n * 20;
            let length = match start {
                0..=1999 => 500,
                2000..=3999 => 250,
                4000..=5999 => 125,
                _ => 500,
            };
            let index = (start % 2000) / length;
            let age = (start % 2000) % length;
            let hz = match index % 4 {
                1 => 725.,
                3 => 5200.,
                _ => 72.,
            };
            let mut block = [0f32; 960];
            for (i, x) in block.iter_mut().enumerate() {
                let ms = age as f32 + i as f32 / 48.;
                let global = start as f32 + i as f32 / 48.;
                let carrier = 0.032
                    * (std::f32::consts::TAU * 0.332 * global).sin()
                    * (0.6 + 0.4 * (global * 0.009).sin());
                *x = carrier
                    + if ms < 90. {
                        let body = (std::f32::consts::TAU * hz * ms / 1000.).sin()
                            * 0.44
                            * (-ms / 26.).exp();
                        let snap =
                            (std::f32::consts::TAU * 4.8 * ms).sin() * 0.065 * (-ms / 12.).exp();
                        body + snap
                    } else {
                        0.
                    };
            }
            self.engine.feed(&block, 48000);
            let out = self.engine.tick(
                &prefs,
                Context {
                    playing: true,
                    cover: Some(0xff9677),
                    cover_palette: [0xffb182, 0xf68d97, 0xb67ee9, 0x7865cf, 0x838de9, 0, 0, 0],
                    ..Context::default()
                },
                None,
                20.,
            );
            self.demo_history
                .push(Sample::frame(start as u64, out, true));
            self.demo_out = Some(out);
        }
        self.demo_ticks = time + 1;
    }
    fn active(&self) -> &History {
        if self.demo_out.is_some() {
            &self.demo_history
        } else {
            &self.live
        }
    }
    pub fn seek(&mut self, ratio: f32) {
        if let Some(review) = self.review.as_mut() {
            review.seek(ratio);
        } else {
            self.review = Review::pin(self.active(), SPANS[self.span], ratio);
        }
    }
    pub fn step(&mut self, forward: bool, beat: bool) {
        if self.review.is_none() {
            self.seek(1.);
        }
        if let Some(r) = self.review.as_mut() {
            r.step(forward, beat);
        }
    }
    pub fn reset_source(&mut self) {
        if self.demo_out.is_none() {
            self.review = None;
        }
    }
    fn range(&self) -> (&History, u64, u64) {
        if let Some(review) = &self.review {
            (&review.history, review.start, review.end)
        } else {
            let data = self.active();
            let end = data.latest().ms;
            (data, end.saturating_sub(data.span(SPANS[self.span])), end)
        }
    }
}

impl View {
    pub fn stop_demo(&mut self) {
        if self.demo.take().is_some() {
            self.meter.demo_history = History::default();
            self.meter.demo_out = None;
            self.meter.engine = Controller::default();
            self.meter.demo_ticks = 0;
            self.meter.review = None;
        }
    }
    pub fn toggle_demo(&mut self) {
        if self.demo.is_some() {
            self.stop_demo();
        } else {
            self.meter.review = None;
            self.demo = Some(Instant::now());
            self.meter.simulate(0, &self.profile.lights);
        }
    }
    pub fn animate(&mut self, now: Instant) -> bool {
        if self.overlay.is_some() {
            return false;
        }
        if let Some(lab) = &mut self.lab {
            return lab.tick(now);
        }
        if self.page == Page::Home {
            return self.daily_motion();
        }
        if self.page == Page::Lights {
            return ui::motion()
                && matches!(self.hover, Some(Action::Rest(_)))
                && self
                    .hover_since
                    .is_some_and(|t| t.elapsed().as_millis() < 830);
        }
        if self.page != Page::Sound {
            return false;
        }

        if let Some(start) = self.demo {
            let time = now.saturating_duration_since(start).as_millis() as usize / 20;
            if time >= 400 {
                self.stop_demo();
                return true;
            }
            self.meter.simulate(time, &self.profile.lights);
            return true;
        }
        false
    }
    pub fn scrub(&mut self, x: f32) {
        if let Some(r) = self.rect(Action::History) {
            self.meter.seek((x - r.0) / r.2);
        }
    }
    pub(super) fn trace(&mut self, c: &Canvas, r: Rect) {
        let Rect(x, y, w, h) = r;
        let (history, start, end) = self.meter.range();
        let span = (end - start).max(1);
        let review = self.meter.review.as_ref();
        let n = ((w / 3.6).floor() as usize).clamp(1, (span / 20).max(8) as usize);
        let columns = history.columns(start, end, n);
        let step = w / n as f32;
        c.fill(r, 9., ui::color(0x12131b, 0xf7f8fc));
        let base = y + h - 16.;
        let top = y + 12.;
        let center = (base + top) * 0.5;
        for i in 1..8 {
            let gx = x + w * i as f32 / 8.;
            c.line(
                (gx, y + 4.),
                (gx, base + 5.),
                ui::color(0x282a38, 0xdde0eb),
                0.8,
            );
        }
        for i in 1..4 {
            let gy = top + (base - top) * i as f32 / 4.;
            c.line((x, gy), (x + w, gy), ui::color(0x232632, 0xdbe2ee), 0.7);
        }
        let mut prev = None;
        let mut active = false;
        for (i, s) in columns.iter().enumerate() {
            let px = x + (i as f32 + 0.5) * step;
            let Some(s) = s else {
                prev = None;
                continue;
            };
            let value = (s.level.sqrt() * 1.6).min(1.);
            let height = (h - 30.) * value * 0.47;
            if height > 0.35 {
                active = true;
                c.fill(
                    Rect(px - step * 0.31, center - height, step * 0.62, height * 2.),
                    1.,
                    mix(
                        ui::color(0x534a7b, 0xb9acdb),
                        ui::color(0xc5adff, 0x6741ac),
                        value as f64,
                    ),
                );
            } else {
                c.dot(px, center, 0.8, ui::color(0x363448, 0xd1cde3));
            }
            let pt = (px, base - (base - top) * s.response);
            if let Some(last) = prev {
                c.line(
                    last,
                    pt,
                    if s.response > 0. || last.1 < base {
                        ui::color(0x7de3cd, 0x08785b)
                    } else {
                        ui::color(0x384448, 0xaccac6)
                    },
                    1.45,
                );
            }
            if s.hit {
                c.dot(px, pt.1, 2.35, ui::color(0x93f6df, 0x076852));
            }
            prev = Some(pt);
            if s.rgb != 0 {
                c.fill(Rect(px - step * 0.5, y + h - 7., step + 0.2, 5.), 0., s.rgb);
            }
        }
        if !active && review.is_none() {
            let text = match self.status.source {
                _ if !self.profile.lights.enabled => {
                    crate::interface::label("键盘灯已关闭", "Lights off")
                }
                _ if !self.profile.lights.rhythm => {
                    crate::interface::label("音乐模式已关闭", "Music mode is off")
                }
                Source::Muted => crate::interface::label("播放已静音", "Muted"),
                Source::Waiting => {
                    crate::interface::label("等待绑定应用播放", "Waiting for the selected app")
                }
                Source::Unavailable => {
                    crate::interface::label("没有可用的播放设备", "No playback device")
                }
                Source::Paused => {
                    crate::interface::label("专注模式已暂停律动", "Focus paused music")
                }
                _ => crate::interface::label("等待音源播放", "Waiting for audio"),
            };
            c.fill(
                Rect(x + w / 2. - 127., center - 17., 254., 34.),
                7.,
                ui::color(0x181924, 0xeef0fa),
            );
            c.text(
                Rect(x, center - 17., w, 34.),
                text,
                13,
                false,
                ui::secondary(),
                Center,
            );
        }
        if let Some(held) = review {
            let frame = held.selected();
            let px = x + w * (frame.ms.saturating_sub(start) as f32 / span as f32).clamp(0., 1.);
            let py = base - (base - top) * frame.response;
            c.shade(
                Rect(px, y + 1., (x + w - px).max(0.), h - 2.),
                0.,
                0x080912,
                0.26,
            );
            c.line(
                (px, y + 2.),
                (px, y + h - 2.),
                ui::color(0xe9e2ff, 0x54379d),
                1.4,
            );
            c.dot(px, py, 4.5, ui::color(0xf9f8ff, 0x4e4873));
            c.dot(px, py, 3., frame.rgb);
            let box_x = (px - 60.).clamp(x + 4., x + w - 124.);
            let seconds = (end - frame.ms.min(end)) as f64 / 1000.;
            c.fill(
                Rect(box_x, y + 5., 120., 26.),
                5.,
                ui::color(0x39334d, 0xdfdcf3),
            );
            c.text(
                Rect(box_x, y + 5., 120., 26.),
                &crate::local_fmt!(
                    "−{seconds:.2} 秒  ·  {:.0}%",
                    "−{seconds:.2} s  ·  {:.0}%",
                    frame.response * 100.
                ),
                12,
                true,
                ui::text(),
                Center,
            );
        }
        if !history.frames.is_empty() {
            self.register(r, Action::History);
        }
    }
    pub(super) fn music(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let y = self.layout.top() + 84.;
        let h = 287. + self.layout.extra() * 0.54;
        let width = w * 0.534;
        self.history_panel(c, Rect(x, y, width - 9., h), true);
        self.board_panel(c, Rect(x + width + 9., y, w - width - 9., h), false);
        let ty = y + h + 16.;
        let height = HEIGHT as f32 - 112. + self.layout.extra() - h - 16.;
        let p = self.profile.lights.clone();
        let tune = p.tuning.unwrap_or_else(|| Tuning::preset(p.motion));
        let rh = (height - 58.) / 4.;
        let cell = (w - 17.) / 2.;
        for position in 0..2 {
            let column = 1 - position;
            let left = x + position as f32 * (cell + 17.);
            let end = left + cell - 18.;
            let start = left + 20.;
            panel(c, Rect(left, ty, cell, rh * 4.));
            let width = if column == 0 {
                (cell - 177.).clamp(224., 363.)
            } else {
                (cell - 155.).clamp(248., 363.)
            };
            let anchor = end - width;
            for row in 0..4 {
                let cy = ty + (row as f32 + 0.5) * rh;
                if row != 0 {
                    divide(c, start, cy - rh / 2., cell - 38.)
                }
                let (name, icon) = match (column, row) {
                    (0, 0) => (crate::interface::label("声音来源", "Source"), Icon::Sound),
                    (0, 1) => (
                        crate::interface::label("无声后切回灯效", "Return after"),
                        Icon::Restore,
                    ),
                    (0, 2) => (
                        crate::interface::label("律动配色", "Music colors"),
                        Icon::Color,
                    ),
                    (0, 3) => (crate::interface::label("亮度上限", "Brightness"), Icon::Sun),
                    (1, 0) => (crate::interface::label("明暗风格", "Contrast"), Icon::Sun),
                    (1, 1) => (crate::interface::label("底光", "Base glow"), Icon::Sun),
                    (1, 2) => (crate::interface::label("余辉", "Afterglow"), Icon::Clock),
                    _ => (
                        crate::interface::label("强调频段", "Band focus"),
                        Icon::Wave,
                    ),
                };
                symbol(c, icon, start + 9., cy, 17., ui::accent());
                c.text(
                    Rect(start + 28., cy - 14., 108., 28.),
                    name,
                    14,
                    true,
                    if (column, row) == (0, 1) && !p.rhythm {
                        ui::secondary()
                    } else {
                        ui::text()
                    },
                    Left,
                );
                let control = Rect(anchor, cy - 20., width, 40.);
                match (column, row) {
                    (0, 0) => self.select(c, control, &self.app_label(), Action::Source),
                    (0, 1) => self.rule_control(c, control),
                    (0, 2) => self.color_control(c, control, true),
                    (0, 3) => self.level_control(c, control),
                    (1, 0) => self.segment(
                        c,
                        control,
                        &[
                            (
                                crate::interface::label("柔和", "Soft"),
                                Action::Motion(Motion::Gentle),
                            ),
                            (
                                crate::interface::label("均衡", "Balanced"),
                                Action::Motion(Motion::Balanced),
                            ),
                            (
                                crate::interface::label("鲜明", "Punchy"),
                                Action::Motion(Motion::Punchy),
                            ),
                        ],
                        Action::Motion(p.motion),
                    ),
                    (1, 1) => self.music_tune_slider(c, control, Action::Floor, tune),
                    (1, 2) => self.music_tune_slider(c, control, Action::Tail, tune),
                    _ => self.segment(
                        c,
                        control,
                        &[
                            (crate::interface::label("全部", "All"), Action::Emphasis(0)),
                            (crate::interface::label("低频", "Bass"), Action::Emphasis(1)),
                            (crate::interface::label("中频", "Mid"), Action::Emphasis(2)),
                            (crate::interface::label("高频", "High"), Action::Emphasis(3)),
                        ],
                        Action::Emphasis(tune.emphasis),
                    ),
                }
            }
        }
        let cy = ty + height - 20.;
        c.text(
            Rect(x + 1., cy - 17., w - 320., 34.),
            if self.demo.is_some() {
                crate::interface::label(
                    "仅窗口演示，键盘保持原灯效",
                    "Demo only. Your keyboard is unchanged.",
                )
            } else if matches!(self.status.source, Source::Session | Source::Meter) {
                crate::interface::label(
                    "当前仅有音量，暂时无法区分频段",
                    "Band focus needs frequency data.",
                )
            } else {
                crate::interface::label(
                    "底光是两拍间的亮度，余辉是重音后的渐暗时间。",
                    "Base glow sets light between beats. Afterglow controls fade time.",
                )
            },
            13,
            false,
            ui::secondary(),
            Left,
        );
        self.button(
            c,
            Rect(x + w - 281., cy - 19., 123., 38.),
            if self.demo.is_some() {
                crate::interface::label("结束演示", "Stop demo")
            } else {
                crate::interface::label("灯光演示", "Demo")
            },
            Action::Demo,
            Some(if self.demo.is_some() {
                Icon::Stop
            } else {
                Icon::Play
            }),
            false,
        );
        self.button(
            c,
            Rect(x + w - 145., cy - 19., 145., 38.),
            crate::interface::label("预览与调校", "Compare & tune"),
            Action::Lab,
            Some(Icon::Wave),
            true,
        );
    }
}
