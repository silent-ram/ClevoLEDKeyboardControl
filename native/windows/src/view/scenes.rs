use super::*;

impl View {
    pub(super) fn scenes(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let p = self.profile.lights.clone();
        let now = self.status.minute;
        let extra = self.layout.extra();
        let y = self.layout.top() + 84.;
        let h = 191. + extra * 0.32;
        let end = x + w;
        panel(c, Rect(x, y, w, h));
        badge(c, x + 22., y + 43., Icon::Moon, ui::accent());
        caption(
            c,
            x + 76.,
            y + 43.,
            w - 370.,
            crate::interface::label("夜间降亮", "Night dimming"),
            if self.status.out.night {
                crate::interface::label(
                    "已生效，亮度上限 20%",
                    "Active · brightness limited to 20%",
                )
            } else {
                crate::interface::label(
                    "指定时段内，亮度不超过 20%",
                    "Limit brightness to 20% during this time",
                )
            },
        );
        let night = p
            .night
            .map(|(start, end)| format!("{} – {}", clock(start), clock(end)))
            .unwrap_or_else(|| crate::interface::label("不启用", "Off").to_string());
        self.select(
            c,
            Rect(end - 263., y + 22., 240., 42.),
            &night,
            Action::Night,
        );
        let bx = x + 35.;
        let bw = w - 70.;
        let by = y + h * 0.605;
        let range = Rect(bx, by - 9., bw, 18.);
        c.ramp(
            range,
            8.,
            &[
                0x474573, 0x7772a3, 0xf6b48e, 0xf2cf94, 0xf4c280, 0xf7ab7f, 0x7863a3, 0x444675,
            ],
        );
        if let Some((start, finish)) = p.night {
            for i in 0..144 {
                let x = bx + bw * i as f32 / 144.;
                if in_window(i * 10, (start, finish)) {
                    c.shade(Rect(x, by - 11., bw / 144. + 0.4, 22.), 0., 0x332969, 0.86);
                }
            }
            for mark in [start, finish] {
                let x = bx + bw * mark as f32 / 1440.;
                c.fill(Rect(x - 2., by - 13., 4., 26.), 2., ui::accent());
            }
        }
        for i in 0..=24 {
            let x = bx + bw * i as f32 / 24.;
            if i % 6 == 0 {
                c.text(
                    Rect(x - 24., by + 16., 48., 23.),
                    &format!("{i:02}:00"),
                    12,
                    false,
                    ui::secondary(),
                    Center,
                );
            } else {
                c.line(
                    (x, by + 13.),
                    (x, by + 16.),
                    ui::color(0x545567, 0xaaaebc),
                    1.,
                );
            }
        }
        let px = bx + bw * now as f32 / 1440.;
        let tx = px.clamp(bx + 19., end - 54.);
        c.fill(Rect(px - 1., by - 17., 2., 33.), 1., 0xf6f3ff);
        c.dot(px, by, 5., ui::text());
        c.dot(px, by, 3., ui::color(0x2f3053, 0xd4d6fa));
        c.text(
            Rect(tx - 29., by - 44., 58., 25.),
            &clock(now),
            13,
            true,
            ui::text(),
            Center,
        );
        let sy = y + h + 19. + extra * 0.09;
        let rh = 94. + extra * 0.12;
        panel(c, Rect(x, sy, w, 2. * rh));
        divide(c, x + 22., sy + rh, w - 44.);
        let a = sy + rh * 0.5;
        badge(c, x + 22., a, Icon::Clock, 0x87cbff);
        caption(
            c,
            x + 76.,
            a,
            w - 485.,
            crate::interface::label("空闲关灯", "Idle"),
            crate::interface::label("播放音乐时保持点亮", "Keep lights on during music playback"),
        );
        let custom = !matches!(p.idle_minutes, 0 | 5 | 10 | 30);
        let t = if custom { p.idle_minutes } else { 10 };
        self.segment(
            c,
            Rect(end - 411., a - 22., 388., 44.),
            &[
                (crate::interface::label("5 分钟", "5 min"), Action::Idle(5)),
                (&crate::local_fmt!("{t} 分钟", "{t} min"), Action::Idle(t)),
                (
                    crate::interface::label("30 分钟", "30 min"),
                    Action::Idle(30),
                ),
                (crate::interface::label("从不", "Never"), Action::Idle(0)),
            ],
            Action::Idle(p.idle_minutes),
        );
        let b = a + rh;
        badge(c, x + 22., b, Icon::Monitor, 0x88e3c5);
        caption(
            c,
            x + 76.,
            b,
            w - 395.,
            crate::interface::label("专注应用", "Focus apps"),
            crate::interface::label(
                "前台使用时常亮，暂停律动和闪光",
                "Keep a steady light while these apps are active",
            ),
        );
        let apps = match self.profile.focus_apps.as_slice() {
            [] => crate::interface::label("选择应用", "Choose app").into(),
            [one] => file_label(one),
            all => crate::local_fmt!(
                "{} 等 {} 个应用",
                "{} + others ({} apps)",
                short(&file_label(&all[0]), 8),
                all.len()
            ),
        };
        self.select(
            c,
            Rect(end - 274., b - 20., 251., 40.),
            &apps,
            Action::Focus,
        );
        let top = sy + rh * 2. + 19. + extra * 0.08;
        let h = 238. + extra * 0.2;
        panel(c, Rect(x, top, w, h));
        section(
            c,
            x + 23.,
            top + 13.,
            crate::interface::label("音乐模式", "Music mode"),
        );
        let cy = top + h * 0.407;
        badge(c, x + 22., cy, Icon::Sound, 0x86dec6);
        caption(
            c,
            x + 76.,
            cy,
            w - 345.,
            crate::interface::label("声音来源", "Source"),
            &self.source_name(),
        );
        self.button(
            c,
            Rect(end - 182., cy - 20., 160., 40.),
            crate::interface::label("选择音源", "Choose source"),
            Action::Source,
            Some(Icon::Search),
            false,
        );
        divide(c, x + 22., top + h * 0.596, w - 44.);
        let cy = top + h * 0.774;
        badge(c, x + 22., cy, Icon::Restore, ui::accent());
        let rule = if p.rhythm {
            studio::rule_label(p.return_policy)
        } else {
            crate::interface::label("音乐模式已关闭", "Music mode is off").into()
        };
        caption(
            c,
            x + 76.,
            cy,
            w - 343.,
            crate::interface::label("无声后切回灯效", "Return delay"),
            &rule,
        );
        self.rule_control(c, Rect(end - 202., cy - 20., 180., 40.))
    }
    pub(super) fn feedback(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let end = x + w;
        let y = self.layout.top() + 84.;
        let extra = self.layout.extra();
        self.board_panel(c, Rect(x, y, w, 303. + extra * 0.56), false);
        let p = self.profile.lights.clone();
        let top = y + 321. + extra * 0.56;
        let h = 337. + extra * 0.44;
        panel(c, Rect(x, top, w, h));
        section(
            c,
            x + 23.,
            top + 13.,
            crate::interface::label("灯光反馈", "Lighting events"),
        );
        c.text(
            Rect(end - 370., top + 14., 346., 31.),
            crate::interface::label(
                "音乐、专注或空闲关灯时暂停",
                "Paused during music, focus or idle shutoff",
            ),
            13,
            false,
            ui::secondary(),
            Right,
        );
        let a = top + 52. + (h - 56.) * 0.25;
        let b = top + 52. + (h - 56.) * 0.75;
        divide(c, x + 22., (a + b) * 0.5, w - 44.);
        badge(c, x + 22., a, Icon::Keys, 0x77d6ee);
        caption(
            c,
            x + 76.,
            a,
            w - 210.,
            crate::interface::label("敲字提亮", "Typing glow"),
            crate::interface::label(
                "按键时短暂提亮，不记录内容",
                "Briefly brighten the keyboard as you type",
            ),
        );
        self.switch(c, end - 48., a, Action::Typing, p.typing);
        badge(c, x + 22., b, Icon::Bell, 0xffbe7e);
        caption(
            c,
            x + 76.,
            b,
            w - 210.,
            crate::interface::label("通知闪光", "Notification flash"),
            if p.notifications && self.status.notification_denied {
                crate::interface::label(
                    "请先在 Windows 中允许访问通知",
                    "Allow notification access in Windows",
                )
            } else {
                crate::interface::label(
                    "收到通知闪两次，不读取正文",
                    "Flash twice without reading message text",
                )
            },
        );
        self.switch(c, end - 48., b, Action::Notify, p.notifications);
    }
}
pub(super) fn file_label(path: &str) -> String {
    let part = path.rsplit(['\\', '/']).next().unwrap_or(path);
    part.strip_suffix(".exe").unwrap_or(part).to_owned()
}
