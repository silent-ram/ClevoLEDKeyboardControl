use super::*;

impl View {
    pub fn brightness_at(&self, x: f32) -> u32 {
        let Some(r) = self.rect(Action::Level) else {
            return self.profile.lights.brightness;
        };
        ((x - r.0 - 10.) / (r.2 - 20.) * 100.)
            .round()
            .clamp(0., 100.) as u32
    }
    pub(super) fn lights(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let y = self.layout.top() + 84.;
        let end = x + w;
        let h = 273. + self.layout.extra() * 0.58;
        self.board_panel(c, Rect(x, y, w, h), false);
        let top = y + h + 18.;
        let height = HEIGHT as f32 - 112. + self.layout.extra() - h - 18.;
        panel(c, Rect(x, top, w, height));
        let p = self.profile.lights.clone();
        section(
            c,
            x + 23.,
            top + 13.,
            crate::interface::label("日常灯效", "Daily lighting"),
        );
        c.text(
            Rect(end - 494., top + 14., 470., 30.),
            if self.status.out.scene == Scene::Listening {
                crate::interface::label(
                    "音乐结束后使用此灯效",
                    "Changes take effect when music stops",
                )
            } else if !p.enabled {
                crate::interface::label(
                    "灯已关闭，设置会保留",
                    "Lights are off. Changes are saved.",
                )
            } else {
                ""
            },
            13,
            false,
            ui::secondary(),
            Right,
        );
        let step = (w - 35.) / 6.;
        for (i, rest) in [
            Rest::Solid,
            Rest::Breathe,
            Rest::Cycle,
            Rest::Pulse,
            Rest::Heartbeat,
            Rest::Sequence,
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect(x + 23. + i as f32 * step, top + 55., step - 11., 85.);
            let a = Action::Rest(rest);
            let on = p.rest == rest;
            c.fill(
                r,
                10.,
                if on {
                    ui::selected()
                } else if self.hot(a) {
                    ui::hover()
                } else {
                    ui::color(0x23232e, 0xf4f5fb)
                },
            );
            c.stroke(
                r,
                10.,
                if on {
                    ui::accent()
                } else {
                    ui::color(0x383745, 0xd7daeb)
                },
                1.,
            );
            let phase = if ui::motion() && self.hot(a) {
                self.hover_since
                    .map_or(0., |t| t.elapsed().as_secs_f32().min(0.8) / 0.8)
            } else {
                0.
            };
            art::illustration(c, rest, Rect(r.center().0 - 36., r.1 + 5., 72., 43.), phase);
            c.text(
                Rect(r.0, r.1 + 50., r.2, 27.),
                rest_name(rest),
                14,
                on,
                if on { ui::accent() } else { ui::text() },
                Center,
            );
            self.register(r, a);
        }
        let (title, info) = match p.rest {
            Rest::Cycle => (
                crate::interface::label("流彩配色", "Drift colors"),
                crate::interface::label(
                    "在所选颜色之间连续渐变",
                    "Blend continuously between colors",
                ),
            ),
            Rest::Breathe => (
                crate::interface::label("柔和呼吸配色", "Breathing colors"),
                crate::interface::label("多色时，每次呼吸换一色", "One color per breath"),
            ),
            Rest::Pulse => (
                crate::interface::label("单拍闪烁配色", "Pulse colors"),
                crate::interface::label("多色时，每次闪烁换一色", "One color per pulse"),
            ),
            Rest::Heartbeat => (
                crate::interface::label("双拍心跳配色", "Heartbeat colors"),
                crate::interface::label("多色时，每组双跳换一色", "One color per double beat"),
            ),
            Rest::Sequence => (
                crate::interface::label("颜色顺序", "Color order"),
                crate::interface::label(
                    "停留片刻，再渐变到下一色",
                    "Hold each color, then fade to the next",
                ),
            ),
            _ => (
                crate::interface::label("灯光颜色", "Color"),
                crate::interface::label("整板固定一种颜色", "One color for the whole keyboard"),
            ),
        };
        let rh = (height - 155.) / if p.rest == Rest::Solid { 2. } else { 3. };
        for i in 0..if p.rest == Rest::Solid { 2 } else { 3 } {
            let cy = top + 149. + rh * (i as f32 + 0.5);
            if i > 0 {
                divide(c, x + 23., cy - rh / 2., w - 46.)
            }
            let (label, detail, icon) = match i {
                0 => (title, info, Icon::Color),
                1 => (
                    crate::interface::label("亮度", "Brightness"),
                    crate::interface::label(
                        "日常与音乐共用亮度上限",
                        "Shared by daily lighting and music",
                    ),
                    Icon::Sun,
                ),
                _ => (crate::interface::label("速度", "Speed"), "", Icon::Clock),
            };
            badge(c, x + 23., cy, icon, ui::accent());
            caption(c, x + 78., cy, w - 486., label, detail);
            let r = Rect(end - 383., cy - 21., 360., 42.);
            match i {
                0 => self.color_control(c, r, false),
                1 => self.level_control(c, r),
                _ => self.speed_control(c, r),
            }
        }
    }
}
