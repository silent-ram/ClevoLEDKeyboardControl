use super::*;
impl View {
    pub(super) fn device(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let right = x + w;
        let y = self.layout.top() + 84.;
        let extra = self.layout.extra();
        let (label, col) = self.status.device_label();
        let h = 142. + extra * 0.19;
        panel(c, Rect(x, y, w, h));
        let cy = y + h / 2.;
        c.glow(Rect(x + 1., y + 4., 146., h - 8.), col, 0.12);
        c.fill(
            Rect(x + 25., cy - 37., 76., 74.),
            17.,
            mix(ui::panel(), col, 0.10),
        );
        symbol(c, Icon::Keys, x + 63., cy, 44., col);
        c.text(
            Rect(x + 126., cy - 36., w - 325., 35.),
            crate::interface::label("Clevo 内置键盘", "Clevo keyboard"),
            21,
            true,
            ui::text(),
            Left,
        );
        c.dot(x + 132., cy + 16., 4., col);
        c.text(
            Rect(x + 147., cy + 2., w - 296., 30.),
            &crate::local_fmt!(
                "{label}   /   单区 RGB 背光",
                "{label}   /   Single-zone RGB"
            ),
            14,
            false,
            col,
            Left,
        );
        self.button(
            c,
            Rect(right - 162., cy - 20., 138., 40.),
            crate::interface::label("自检", "Run check"),
            Action::Diagnose,
            Some(Icon::Shield),
            true,
        );
        let top = y + h + 20.;
        let rh = 78. + extra * 0.13;
        panel(c, Rect(x, top, w, rh * 4.));
        let s = &self.status;
        let surface = match s.device {
            Device::Service => {
                crate::interface::label("已连接键盘服务", "Keyboard service connected")
            }
            Device::Direct => {
                crate::interface::label("直接使用厂商驱动", "Using the device driver directly")
            }
            Device::Lost => crate::interface::label(
                "正在重连。若持续失败，请重新运行安装包。",
                "Reconnecting. Run setup if this continues.",
            ),
            Device::Missing => crate::interface::label(
                "请检查 Control Center 驱动",
                "Check the Control Center driver.",
            ),
            Device::Legacy => crate::interface::label(
                "原版正在控制键盘，当前仅预览",
                "Classic controls the keyboard. Preview only.",
            ),
            Device::Preview if self.temporary => crate::interface::label(
                "临时预览，设置不会保存",
                "Preview only. Changes are temporary.",
            ),
            Device::Preview => crate::interface::label(
                "请运行安装包或检查键盘服务",
                "Run setup or check the keyboard service.",
            ),
        };
        let output = crate::local_fmt!(
            "{}% 上限    ·    #{:06X}",
            "Limit {}%    ·    #{:06X}",
            s.out.limit,
            s.out.rgb
        );
        let count = if s.idle < 60 {
            crate::local_fmt!("{} 秒", "{} s", s.idle)
        } else {
            crate::local_fmt!("{} 分钟", "{} min", s.idle / 60)
        };
        let lamp = format!(
            "{}  /  {}",
            s.scene(&self.profile.lights),
            if s.out.night {
                crate::interface::label("夜间", "Night")
            } else {
                crate::interface::label("常规", "Normal")
            }
        );
        let source = commands::source_label(s.source);
        let input = self.profile.player.as_ref().map_or(
            crate::interface::label("默认播放设备", "Default output"),
            |v| v.name.as_str(),
        );
        for (i, (name, detail, value, icon)) in [
            (
                crate::interface::label("输出设备", "Output device"),
                surface,
                label,
                Icon::Keys,
            ),
            (
                crate::interface::label("声音来源", "Source"),
                source,
                input,
                Icon::Sound,
            ),
            (
                crate::interface::label("当前灯光", "Lighting"),
                lamp.as_str(),
                output.as_str(),
                Icon::Sun,
            ),
            (
                crate::interface::label("空闲时间", "Time idle"),
                crate::interface::label(
                    "自上次键鼠操作起",
                    "Since the last keyboard or mouse input",
                ),
                count.as_str(),
                Icon::Clock,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = top + rh * (i as f32 + 0.5);
            if i > 0 {
                divide(c, x + 23., top + rh * i as f32, w - 46.);
            }
            symbol(c, icon, x + 37., cy, 20., ui::secondary());
            caption(c, x + 68., cy, w - 327., name, detail);
            c.text(
                Rect(right - 254., cy - 19., 229., 38.),
                &short(value, 20),
                14,
                true,
                if i == 0 { col } else { ui::text() },
                Right,
            );
        }
        let top = top + rh * 4. + 20.;
        let h = 154. + extra * 0.27;
        panel(c, Rect(x, top, w, h));
        let (check_text, detail, tint) = match &self.check {
            None => (
                crate::interface::label("自检","System check"),
                crate::interface::label("检查服务、界面和灯光计算，不写入键盘。","Tests the service, display and lighting logic without writing to the keyboard."),
                ui::secondary(),
            ),
            Some(Ok(note)) => (crate::interface::label("自检通过","Check passed"), note.as_str(), ui::green()),
            Some(Err(note)) => (crate::interface::label("自检未通过","Check failed"), note.as_str(), ui::red()),
        };
        c.text(
            Rect(x + 24., top + 14., w - 60., 28.),
            check_text,
            16,
            true,
            if self.check.is_none() {
                ui::text()
            } else {
                tint
            },
            Left,
        );
        c.text(
            Rect(x + 24., top + 48., w - 48., 27.),
            &short(detail, 52),
            13,
            false,
            ui::secondary(),
            Left,
        );
        self.button(
            c,
            Rect(x + 24., top + h - 57., 145., 37.),
            crate::interface::label("运行详情", "Details"),
            Action::Output,
            Some(Icon::Info),
            false,
        );
        self.button(
            c,
            Rect(right - 186., top + h - 57., 161., 37.),
            crate::interface::label("导出逐帧报告", "Export CSV"),
            Action::ExportFrames,
            Some(Icon::Export),
            false,
        );
        if self.status.device == Device::Legacy {
            self.button(
                c,
                Rect(x + 185., top + h - 57., 183., 37.),
                crate::interface::label("原版快捷控制", "Classic controls"),
                Action::Legacy,
                None,
                false,
            );
        }
    }
}
impl View {
    pub(super) fn update_button(&mut self, c: &Canvas, right: f32, cy: f32) {
        let (_, _, button) = self.online.update.card();
        if self.online.available {
            if let crate::online::Update::Downloading(ref release) = self.online.update {
                let total = release.size().max(1);
                let loaded = self.online.received.min(total);
                let progress = loaded as f32 / total as f32;
                let px = right - 291.;
                c.text(
                    Rect(px, cy - 23., 144., 25.),
                    &format!(
                        "{:.0}%   {:.1} / {:.1} MB",
                        progress * 100.,
                        loaded as f32 / 1048576.,
                        total as f32 / 1048576.
                    ),
                    12,
                    true,
                    ui::text(),
                    Left,
                );
                c.fill(Rect(px, cy + 10., 145., 5.), 2.5, ui::divider());
                if progress > 0. {
                    c.fill(Rect(px, cy + 10., 145. * progress, 5.), 2.5, ui::green());
                }
                self.button(
                    c,
                    Rect(right - 125., cy - 19., 101., 38.),
                    crate::interface::label("取消下载", "Cancel"),
                    Action::CancelDownload,
                    None,
                    false,
                );
            } else if self.online.update.busy() {
                c.text(
                    Rect(right - 199., cy - 19., 172., 38.),
                    button,
                    14,
                    true,
                    ui::secondary(),
                    Right,
                );
            } else {
                if self.online.update.found() {
                    self.button(
                        c,
                        Rect(right - 274., cy - 19., 106., 38.),
                        if matches!(self.online.update, crate::online::Update::Failed(_)) {
                            crate::interface::label("重新下载", "Retry")
                        } else {
                            crate::interface::label("重新检查", "Recheck")
                        },
                        Action::CheckUpdate,
                        None,
                        false,
                    );
                }
                self.button(
                    c,
                    Rect(right - 155., cy - 19., 131., 38.),
                    button,
                    Action::UpdateNow,
                    None,
                    true,
                );
            }
        } else {
            c.text(
                Rect(right - 183., cy - 19., 154., 38.),
                crate::interface::label("预览中不可用", "Preview only"),
                13,
                false,
                ui::secondary(),
                Right,
            );
        }
    }
    pub(super) fn about(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let y = self.layout.top() + 84.;
        let right = x + w;
        let extra = self.layout.extra();
        let total = HEIGHT as f32 - 112. + extra;
        let head = 156. + extra * 0.16;
        panel(c, Rect(x, y, w, head));
        let cy = y + head * 0.5;
        c.glow(Rect(x + 3., cy - 72., 146., 144.), ui::accent(), 0.13);
        art::logo(c, x + 39., cy - 17.);
        c.text(
            Rect(x + 99., cy - 47., w - 308., 45.),
            "Klyra",
            29,
            true,
            ui::text(),
            Left,
        );
        c.text(
            Rect(x + 195., cy - 42., w - 390., 42.),
            "/ˈklaɪ.rə/",
            16,
            false,
            ui::secondary(),
            Left,
        );
        c.text(
            Rect(x + 100., cy + 1., w - 320., 26.),
            t(
                "Clevo 单区 RGB 键盘灯光控制",
                "Lighting for single-zone Clevo RGB keyboards",
            ),
            15,
            false,
            ui::text(),
            Left,
        );
        c.text(
            Rect(x + 100., cy + 30., w - 314., 26.),
            concat!(env!("CARGO_PKG_VERSION"), "    ·    Windows x64"),
            13,
            false,
            ui::secondary(),
            Left,
        );
        self.button(
            c,
            Rect(right - 176., cy - 20., 150., 40.),
            t("启动引导", "Quick start"),
            Action::Welcome,
            Some(Icon::Play),
            false,
        );
        let top = y + head + 16.;
        let uh = 100. + extra * 0.16;
        let mid = top + uh * 0.5;
        panel(c, Rect(x, top, w, uh));
        let (mut name, mut note, _) = self.online.update.card();
        if matches!(self.online.update, crate::online::Update::Idle) {
            name = t("软件更新", "Updates").to_owned();
            note = self.online.check_time();
        }
        badge(
            c,
            x + 23.,
            mid,
            Icon::Cloud,
            if self.online.update.found() {
                ui::green()
            } else {
                ui::accent()
            },
        );
        caption(
            c,
            x + 79.,
            mid,
            w - 396.,
            &name,
            if self.online.available {
                &note
            } else {
                t(
                    "预览版不联网检查更新",
                    "Update checks are disabled in preview.",
                )
            },
        );
        self.update_button(c, right, mid);
        let top = top + uh + 16.;
        let h = total - (top - y);
        panel(c, Rect(x, top, w, h));
        let rh = h / 4.;
        for (i, (name, note, icon, button, a)) in [
            (
                t("项目与作者", "Project & authors"),
                "Klyra   ·   silent-ram",
                Icon::Stack,
                t("项目主页", "GitHub"),
                Action::OpenWeb(Web::Project),
            ),
            (
                t("许可证与致谢", "Licenses & credits"),
                t(
                    "GNU GPL v3   ·   可自由再分发，不提供担保",
                    "GNU GPL v3   ·   Redistribution permitted. No warranty.",
                ),
                Icon::Shield,
                t("查看详情", "View details"),
                Action::License,
            ),
            (
                t("问题反馈", "Report a problem"),
                t(
                    "在 GitHub 提交问题，可附上设备诊断结果",
                    "Include the device status when reporting a problem.",
                ),
                Icon::Bell,
                t("反馈问题", "Report issue"),
                Action::OpenWeb(Web::Issues),
            ),
            (
                t("更新设置", "Update preferences"),
                t(
                    "自动检查、发布记录和备用下载",
                    "Automatic checks and release history",
                ),
                Icon::Clock,
                t("管理更新", "Manage"),
                Action::Section(Section::Updates),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = top + (i as f32 + 0.5) * rh;
            if i > 0 {
                divide(c, x + 21., cy - rh * 0.5, w - 42.);
            }
            badge(c, x + 23., cy, icon, ui::accent());
            caption(c, x + 79., cy, w - 282., name, note);
            self.link(c, Rect(right - 173., cy - 19., 149., 38.), button, a);
        }
    }
}
