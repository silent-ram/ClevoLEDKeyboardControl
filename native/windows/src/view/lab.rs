//! Deterministic visual A/B. A is always the actual historical RGB, never a
//! re-render of today's settings. B uses the live processor on recorded Drive
//! values; raw samples, titles and application paths are neither needed nor saved.
use super::*;
use crate::history::{Review, Sample};

pub struct Lab {
    pub review: Review,
    pub tuning: Tuning,
    pub motion: Motion,
    pub example: bool,
    pub has_spectrum: bool,
    pub running: Option<(Instant, u64)>,
    pub half: bool,
    pub trial: Vec<u32>,
    pub initial: Tuning,
    pub initial_motion: Motion,
}

impl Lab {
    fn new(review: Review, p: &Preferences, example: bool) -> Self {
        let tuning = p.tuning.unwrap_or_else(|| Tuning::preset(p.motion));
        let has_spectrum = review
            .history
            .frames
            .iter()
            .any(|s| s.drive.is_some() && s.spectrum);
        let mut lab = Self {
            review,
            tuning,
            motion: p.motion,
            initial: tuning,
            initial_motion: p.motion,
            example,
            has_spectrum,
            running: None,
            half: false,
            trial: vec![],
        };
        lab.recompute();
        lab
    }
    fn recompute(&mut self) {
        let mut processor = Response::default();
        self.trial.clear();
        self.trial.extend(
            self.review
                .history
                .frames
                .iter()
                .map(|sample| match sample.drive {
                    Some(drive) => processor.replay(drive, self.motion, self.tuning),
                    None => {
                        processor = Response::default();
                        sample.rgb
                    }
                }),
        );
    }
    pub fn tick(&mut self, now: Instant) -> bool {
        let Some((start, position)) = self.running else {
            return false;
        };
        let elapsed = now.saturating_duration_since(start).as_millis() as u64;
        let ms = position + if self.half { elapsed / 2 } else { elapsed };
        if ms >= self.review.end {
            self.running = None;
            self.review.seek(1.);
        } else if let Some(i) = self.review.history.nearest(ms) {
            self.review.index = i;
        }
        true
    }
    fn playback(&mut self) {
        if self.running.take().is_some() {
            return;
        }
        if self.review.selected().ms + 10 >= self.review.end {
            self.review.seek(0.);
        }
        self.running = Some((Instant::now(), self.review.selected().ms));
    }
    fn update(&mut self, action: Action) {
        match action {
            Action::LabPlay => self.playback(),
            Action::Half => {
                self.half = !self.half;
                if self.running.is_some() {
                    self.running = Some((Instant::now(), self.review.selected().ms));
                }
            }
            Action::Beat(next) => {
                self.running = None;
                self.review.step(next, true);
            }
            Action::TuneMotion(m) => {
                self.motion = m;
                self.tuning = Tuning::preset(m);
                self.recompute();
            }
            Action::Emphasis(v) if self.has_spectrum => {
                self.tuning.emphasis = v.min(3);
                self.recompute();
            }
            Action::ResetTune => {
                self.tuning = self.initial;
                self.motion = self.initial_motion;
                self.recompute();
            }
            _ => {}
        }
    }
    fn selected(&self) -> (Sample, u32) {
        (self.review.selected(), self.trial[self.review.index])
    }
    fn adjust(&mut self, a: Action, value: f32) {
        let progress = value.clamp(0., 1.);
        match a {
            Action::History => {
                self.running = None;
                self.review.seek(progress);
                return;
            }
            Action::Floor => self.tuning.floor = (progress * 80.).round() as u8,
            Action::Tail => self.tuning.tail_ms = (progress * 80.).round() as u16 * 5,
            _ => return,
        }
        self.recompute();
    }
}

fn brightness(rgb: u32) -> f32 {
    rgb.to_le_bytes().into_iter().max().unwrap_or(0) as f32 / 255.
}

fn lane(c: &Canvas, r: Rect, rgb: u32, name: &str, tint: u32) {
    let Rect(x, y, w, h) = r;
    c.fill(r, 10., ui::color(0x14141c, 0xf2f3f9));
    c.dot(x + 18., y + h * 0.34, 3.4, tint);
    c.text(
        Rect(x + 30., y + h * 0.34 - 14., 114., 28.),
        name,
        13,
        true,
        tint,
        Left,
    );
    c.text(
        Rect(x + 15., y + h * 0.59 - 14., 101., 31.),
        &format!("{:.0}%", brightness(rgb) * 100.),
        22,
        true,
        ui::text(),
        Left,
    );
    c.text(
        Rect(x + 15., y + h - 26., 100., 22.),
        &format!("#{rgb:06X}"),
        12,
        false,
        ui::secondary(),
        Left,
    );
    c.clip(r.inset(2.), || {
        keyboard::draw(c, rgb, Rect(x + 114., y + 7., w - 127., h - 14.))
    });
}
fn graph(c: &Canvas, r: Rect, l: &Lab) {
    let Rect(x, y, w, h) = r;
    let rev = &l.review;
    c.fill(r, 9., ui::color(0x12131a, 0xf2f4fa));
    let span = (rev.end - rev.start).max(1) as f32;
    let count = ((w / 2.).floor() as usize).min(
        rev.history
            .frames
            .iter()
            .filter(|s| s.ms >= rev.start && s.ms <= rev.end)
            .count()
            .max(1),
    );
    let mut points = vec![(0f32, 0f32, 0f32, 0u32, 0u32, false); count];
    let mut drawn = vec![false; count];
    for (j, frame) in rev.history.frames.iter().enumerate() {
        if frame.ms < rev.start || frame.ms > rev.end {
            continue;
        }
        let index = (((frame.ms - rev.start) as f32 / span) * count as f32) as usize;
        drawn[index.min(count - 1)] = true;
        let entry = &mut points[index.min(count - 1)];
        let av = brightness(frame.rgb);
        let bv = brightness(l.trial[j]);
        if av >= entry.0 {
            entry.0 = av;
            entry.3 = frame.rgb;
        }
        if bv >= entry.1 {
            entry.1 = bv;
            entry.4 = l.trial[j];
        }
        entry.2 = entry.2.max(frame.level.sqrt().min(1.));
        entry.5 |= frame.hit;
    }
    for i in 1..count {
        if !drawn[i] {
            points[i] = points[i - 1];
            points[i].5 = false;
        }
    }
    let gy = y + h - 22.;
    for i in 1..=7 {
        let a = x + w * i as f32 / 8.;
        c.line((a, y + 3.), (a, gy), ui::color(0x272936, 0xd7dce9), 0.8);
    }
    for i in [0.25, 0.5, 0.75] {
        let a = y + (h - 22.) * i;
        c.line((x, a), (x + w, a), ui::color(0x242733, 0xd9deeb), 0.8);
    }
    let step = w / count as f32;
    for (i, &(_, _, energy, a, b, hit)) in points.iter().enumerate() {
        let px = x + i as f32 * step;
        c.fill(
            Rect(px, gy - energy * (h - 35.), step * 0.74, energy * (h - 35.)),
            0.6,
            ui::color(0x46405f, 0xc9c4dc),
        );
        if hit {
            c.dot(px + step / 2., y + 5., 1.8, ui::color(0xe9dfff, 0x653bbc));
        }
        c.fill(Rect(px, gy + 4., step + 0.3, 6.), 0., a);
        c.fill(Rect(px, gy + 12., step + 0.3, 6.), 0., b);
    }
    for (trial, tint) in [
        (false, ui::color(0xb1a3ff, 0x7155c0)),
        (true, ui::color(0x72e6cd, 0x027356)),
    ] {
        let mut prev = None;
        for (i, entry) in points.iter().enumerate() {
            let point = (
                x + (i as f32 + 0.5) * step,
                gy - (if trial { entry.1 } else { entry.0 }) * (h - 36.),
            );
            if let Some(last) = prev {
                if !trial || i % 4 != 0 || (entry.0 - entry.1).abs() > 0.03 {
                    c.line(last, point, tint, if trial { 1.8 } else { 1.4 });
                }
            }
            prev = Some(point);
        }
    }
    let sample = rev.selected();
    let px = x + ((sample.ms.saturating_sub(rev.start)) as f32 / span).clamp(0., 1.) * w;
    c.line((px, y + 2.), (px, y + h - 2.), ui::text(), 1.4);
    for (value, tint) in [
        (sample.rgb, ui::accent()),
        (l.trial[rev.index], ui::color(0x72e6cd, 0x027356)),
    ] {
        let py = gy - brightness(value) * (h - 36.);
        c.dot(px, py, 4.4, ui::color(0x161720, 0xf2f3f9));
        c.dot(px, py, 3.1, tint);
    }
}
impl View {
    pub fn open_lab(&mut self) {
        let mut example = self.demo.is_some();
        let pinned = self.meter.review.clone().or_else(|| self.meter.pin(1.));
        let source = if let Some(mut data) = pinned.filter(|r| {
            r.history
                .frames
                .iter()
                .any(|s| s.drive.is_some() && s.ms >= r.start && s.ms <= r.end)
        }) {
            if self.meter.review.is_none() {
                data.step(false, true);
            }
            data
        } else {
            example = true;
            let history = super::music::example_frames(&self.profile.lights);
            let Some(mut sample) = Review::pin(&history, 8000, 0.58) else {
                return;
            };
            sample.step(true, true);
            sample
        };
        self.stop_demo();
        self.lab = Some(Lab::new(source, &self.profile.lights, example));
        self.hover = None;
        self.focus = None;
        self.hits.clear();
    }
    pub fn tune_action(&mut self, a: Action) -> bool {
        let Some(lab) = self.lab.as_mut() else {
            return false;
        };
        match a {
            Action::CancelTune => {
                self.lab = None;
                self.focus = None;
                self.hover = None;
            }
            Action::ApplyTune => {
                self.profile.lights.motion = lab.motion;
                self.profile.lights.tuning =
                    (lab.tuning != Tuning::preset(lab.motion)).then_some(lab.tuning);
                self.lab = None;
                self.focus = None;
                self.hover = None;
            }
            Action::Tab(_)
            | Action::Power
            | Action::Sound
            | Action::Jump(_)
            | Action::Output
            | Action::Look(_)
            | Action::LookMenu(_)
            | Action::NewLook
            | Action::SaveLook
            | Action::QuickSave
            | Action::Undo
            | Action::Redo => return false,
            _ => lab.update(a),
        }
        true
    }
    pub fn tune_drag(&mut self, a: Action, x: f32) {
        let Some(r) = self.rect(a) else { return };
        if let Some(l) = &mut self.lab {
            let edge = if a == Action::History { 0. } else { 10. };
            l.adjust(a, (x - r.0 - edge) / (r.2 - edge * 2.));
        }
    }
    pub fn tune_step(&mut self, a: Action, forward: bool, beat: bool) {
        let Some(l) = &mut self.lab else { return };
        let d = if forward { 1. } else { -1. };
        match a {
            Action::Floor => l.adjust(a, (l.tuning.floor as f32 + d) / 80.),
            Action::Tail => l.adjust(a, (l.tuning.tail_ms as f32 + d * 5.) / 400.),
            _ => {
                l.running = None;
                l.review.step(forward, beat);
            }
        }
    }
    pub(super) fn draw_lab(&mut self, c: &Canvas) {
        let Some(l) = self.lab.as_ref() else { return };
        let (x, w) = self.layout.body();
        let end = x + w;
        let y = self.layout.top() + 84.;
        let top = Rect(x, y, w, 359. + self.layout.extra() * 0.60);
        panel(c, top);
        let example = l.example;
        let is_playing = l.running.is_some();
        let meta = if example {
            crate::interface::label("演示片段", "Demo")
        } else {
            crate::interface::label("播放记录", "Recent playback")
        };
        let (sample, b) = l.selected();
        let secs = (sample.ms.saturating_sub(l.review.start)) as f32 / 1000.;
        let duration = (l.review.end - l.review.start) as f32 / 1000.;
        let motion = l.motion;
        let tune = l.tuning;
        let half = l.half;
        let usable = l.has_spectrum;
        c.text(
            Rect(x + 22., y + 8., 302., 40.),
            &crate::local_fmt!(
                "{meta}     {secs:.2} / {duration:.2} 秒",
                "{meta}     {secs:.2} / {duration:.2} s"
            ),
            14,
            true,
            ui::text(),
            Left,
        );
        c.text(
            Rect(x + 308., y + 9., w - 523., 38.),
            if tune == l.initial && motion == l.initial_motion {
                crate::interface::label(
                    "调整下方参数，对比 B 区效果",
                    "Adjust the settings to compare B",
                )
            } else {
                crate::interface::label("仅预览，不改变键盘", "Preview only")
            },
            13,
            false,
            ui::secondary(),
            Center,
        );
        c.dot(end - 202., y + 28., 3.5, ui::green());
        c.text(
            Rect(end - 192., y + 10., 174., 36.),
            &crate::local_fmt!("实时输出   #{:06X}", "Live   #{:06X}", self.status.out.rgb),
            13,
            false,
            ui::secondary(),
            Right,
        );
        let region = Rect(x + 22., y + 52., w - 44., top.3 - 231.);
        graph(c, region, l);
        self.register(region, Action::History);
        let row = region.1 + region.3 + 10.;
        lane(
            c,
            Rect(x + 22., row, (w - 56.) / 2., 104.),
            sample.rgb,
            crate::interface::label("A   原始灯光", "A   Original"),
            ui::accent(),
        );
        lane(
            c,
            Rect(x + 34. + (w - 56.) / 2., row, (w - 56.) / 2., 104.),
            b,
            crate::interface::label("B   调整预览", "B   Preview"),
            ui::color(0x72e6cd, 0x027356),
        );
        let by = row + 116.;
        self.button(
            c,
            Rect(x + 22., by, 91., 37.),
            if is_playing {
                crate::interface::label("暂停", "Pause")
            } else {
                crate::interface::label("回放", "Play")
            },
            Action::LabPlay,
            Some(if is_playing { Icon::Pause } else { Icon::Play }),
            false,
        );
        self.button(
            c,
            Rect(x + 122., by, 68., 37.),
            if half { "0.5×" } else { "1×" },
            Action::Half,
            None,
            half,
        );
        self.button(
            c,
            Rect(x + 200., by, 83., 37.),
            crate::interface::label("上一拍", "Prev beat"),
            Action::Beat(false),
            None,
            false,
        );
        self.button(
            c,
            Rect(x + 292., by, 83., 37.),
            crate::interface::label("下一拍", "Next beat"),
            Action::Beat(true),
            None,
            false,
        );
        c.text(
            Rect(x + 385., by, w - 409., 37.),
            crate::interface::label(
                "← → 逐帧　Ctrl + ← → 逐拍　仅回放灯光",
                "← → Frame    Ctrl + ← → Beat    ·    Lights only",
            ),
            13,
            false,
            ui::secondary(),
            Right,
        );
        let lower = y + top.3 + 17.;
        let rh = 55. + self.layout.extra() * 0.10;
        panel(c, Rect(x, lower, w, rh * 4.));
        let mid = |i: usize| lower + rh * (i as f32 + 0.5);
        for j in 1..4 {
            divide(c, x + 21., lower + rh * j as f32, w - 42.);
        }
        let left = x + w * 0.425;
        let size = w * 0.575 - 22.;
        caption(
            c,
            x + 22.,
            mid(0),
            w * 0.41,
            crate::interface::label("明暗风格", "Contrast"),
            crate::interface::label(
                "切换风格会重置下方参数",
                "Changing style resets the controls below",
            ),
        );
        self.segment(
            c,
            Rect(left, mid(0) - 20., size, 40.),
            &[
                (
                    crate::interface::label("柔和", "Soft"),
                    Action::TuneMotion(Motion::Gentle),
                ),
                (
                    crate::interface::label("均衡", "Balanced"),
                    Action::TuneMotion(Motion::Balanced),
                ),
                (
                    crate::interface::label("鲜明", "Punchy"),
                    Action::TuneMotion(Motion::Punchy),
                ),
            ],
            Action::TuneMotion(motion),
        );
        for (i, (a, title, description, v, txt)) in [
            (
                Action::Floor,
                crate::interface::label("底光", "Base glow"),
                crate::interface::label("两拍之间的亮度", "Light between beats"),
                tune.floor as f32 / 80.,
                format!("{}%", tune.floor),
            ),
            (
                Action::Tail,
                crate::interface::label("余辉", "Afterglow"),
                crate::interface::label("重音后的渐暗时间", "How slowly accents fade"),
                tune.tail_ms as f32 / 400.,
                if tune.tail_ms == 0 {
                    crate::interface::label("自动", "Auto").to_owned()
                } else {
                    format!("{} ms", tune.tail_ms)
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = mid(i + 1);
            let len = size - 97.;
            caption(c, x + 22., cy, w * 0.4, title, description);
            c.fill(
                Rect(left + 9., cy - 2.5, len, 5.),
                2.5,
                ui::color(0x353846, 0xd6daea),
            );
            if v > 0. {
                c.fill(Rect(left + 9., cy - 2.5, v * len, 5.), 2.5, ui::accent());
            }
            c.dot(
                left + 9. + v * len,
                cy,
                if self.hot(a) { 9.5 } else { 8. },
                ui::text(),
            );
            c.dot(left + 9. + v * len, cy, 4., 0x8b75ef);
            c.text(
                Rect(end - 103., cy - 19., 80., 38.),
                &txt,
                14,
                true,
                ui::text(),
                Right,
            );
            self.register(Rect(left - 1., cy - 20., len + 20., 40.), a);
        }
        caption(
            c,
            x + 22.,
            mid(3),
            w * 0.4,
            crate::interface::label("强调频段", "Band focus"),
            if usable {
                crate::interface::label("减弱其他频段的亮度", "Dim beats outside the selected band")
            } else {
                crate::interface::label(
                    "这段记录没有频段数据",
                    "No frequency data for this session",
                )
            },
        );
        if usable {
            self.segment(
                c,
                Rect(left, mid(3) - 20., size, 40.),
                &[
                    (crate::interface::label("全部", "All"), Action::Emphasis(0)),
                    (crate::interface::label("低频", "Bass"), Action::Emphasis(1)),
                    (crate::interface::label("中频", "Mid"), Action::Emphasis(2)),
                    (crate::interface::label("高频", "High"), Action::Emphasis(3)),
                ],
                Action::Emphasis(tune.emphasis),
            );
        } else {
            c.text(
                Rect(left, mid(3) - 16., size, 32.),
                crate::interface::label("仅电平", "Level only"),
                14,
                false,
                ui::muted(),
                Right,
            );
        }
        let y = lower + 4. * rh + 16.;
        self.button(
            c,
            Rect(x, y, 134., 41.),
            crate::interface::label("重置参数", "Reset"),
            Action::ResetTune,
            Some(Icon::Restore),
            false,
        );
        self.button(
            c,
            Rect(x + 147., y, 156., 41.),
            crate::interface::label("导出逐帧报告", "Export CSV"),
            Action::ExportFrames,
            Some(Icon::Export),
            false,
        );
        self.button(
            c,
            Rect(end - 244., y, 99., 41.),
            crate::interface::label("取消", "Cancel"),
            Action::CancelTune,
            None,
            false,
        );
        self.button(
            c,
            Rect(end - 135., y, 135., 41.),
            crate::interface::label("应用调校", "Apply"),
            Action::ApplyTune,
            Some(Icon::Check),
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_reproduces_original_rgb_and_never_mutates_live_data_before_apply() {
        let mut v = View::default();
        let old = v.profile.clone();
        v.open_lab();
        let l = v.lab.as_ref().unwrap();
        assert!(l.example);
        for (a, &b) in l.review.history.frames.iter().zip(&l.trial) {
            assert_eq!(a.rgb, b);
        }
        v.tune_action(Action::TuneMotion(Motion::Punchy));
        v.tune_action(Action::Emphasis(1));
        let l = v.lab.as_ref().unwrap();
        assert!(l
            .review
            .history
            .frames
            .iter()
            .zip(&l.trial)
            .any(|(a, &b)| a.rgb != b));
        assert_eq!(old, v.profile);
        v.tune_action(Action::CancelTune);
        assert_eq!(old, v.profile);
        v.open_lab();
        v.tune_action(Action::Emphasis(2));
        v.tune_action(Action::ApplyTune);
        assert_eq!(v.profile.lights.tuning.unwrap().emphasis, 2);
    }
}
