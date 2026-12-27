//! Setup draws with the same K mark, icons, rasterizer and text layout as
//! the main window. The client area deliberately leaves the caption to Windows.
use super::*;
use crate::view::{brand, symbol, Icon};
use clevo_engine::lighting::mix;
use ui::color;

const ACCENT: u32 = 0xbba6ff;
const CORAL: u32 = 0xff9b9f;
const HEADER: u32 = 0xf5f4fa;
const CARD: Rect = Rect(32., 203., 632., 159.);
pub(super) fn background() -> u32 {
    color(0x14151d, 0xf5f6fa)
}
fn ink() -> u32 {
    color(0xf5f4fa, 0x222438)
}
fn muted() -> u32 {
    color(0xb1b0c2, 0x5d6075)
}
fn card() -> u32 {
    color(0x1d1e29, 0xffffff)
}
fn border() -> u32 {
    color(0x323340, 0xdcdde8)
}
fn accent() -> u32 {
    color(ACCENT, 0x6245b7)
}
fn good() -> u32 {
    color(0x82e3cc, 0x08765e)
}
fn danger() -> u32 {
    color(CORAL, 0xbc354a)
}
fn row_text(c: &Canvas, r: Rect, label: &str, bold: bool, col: u32) {
    c.text(r, label, if bold { 15 } else { 13 }, bold, col, Left);
}
fn tint(u: f32) -> u32 {
    let colors = [0x5ff2e8, 0x73c3ff, 0x9182ff, 0xbc88fb, 0xff90c5];
    let p = u.clamp(0., 0.99999) * 4.;
    mix(colors[p as usize], colors[p as usize + 1], p.fract() as f64)
}
fn waves(c: &Canvas) {
    c.clip(Rect(284., 0., WIDTH - 284., 118.), || {
        c.glow(Rect(305., -89., 442., 322.), 0x7154f6, 0.24);
        c.glow(Rect(438., -31., 299., 192.), 0xd659d3, 0.108);
        for j in 0..26 {
            let a = j as f32 / 25.;
            let mut prev = None;
            for i in 0..=114 {
                let u = i as f32 / 114.;
                let x = 288. + u * 420.;
                let envelope = (u * 3.8).min(1.);
                let y = 65.
                    + (0.9 * (u * 11. - 1.1 + a * 1.36).sin()
                        + 0.52 * (15.8 * u + 1.35 - a * 1.9).sin()
                        + 0.21 * (5.4 * u + a * 0.83).cos())
                        * 23.
                        * envelope
                    + 19. * (a - 0.5) * (1. + (u * 10. + 2.7).cos());
                let stroke = mix(
                    0x25213c,
                    tint(u),
                    ((0.22 + 0.62 * (1. - (a - 0.5).abs() * 1.9)) * (u * 2.).min(1.)) as f64,
                );
                if let Some(p) = prev {
                    c.line(p, (x, y), stroke, 0.82);
                }
                prev = Some((x, y));
            }
        }
    });
}

fn checkbox(c: &Canvas, y: f32, on: bool, red: bool, enabled: bool) {
    let b = Rect(52., y - 9., 18., 18.);
    if on {
        c.fill(b, 4.2, if red { danger() } else { accent() });
        c.connected(
            &[(56.1, y - 0.4), (59.6, y + 3.2), (66., y - 4.)],
            color(0x201936, 0xffffff),
            1.9,
        )
    } else {
        c.stroke(
            b.inset(0.6),
            4.,
            if enabled {
                color(0x9795ac, 0x77758b)
            } else {
                border()
            },
            1.45,
        );
    }
}
impl Panel {
    pub(super) fn draw(&self, c: &Canvas) {
        c.fill(Rect(0., 0., WIDTH, HEIGHT), 0., background());
        c.surface(Rect(0., 0., WIDTH, 118.), 0., 0x212033, 0x191923);
        waves(c);
        c.transform(1.42, 32., 31.);
        brand(c, 4., 3.);
        c.transform(1., 0., 0.);
        c.text(
            Rect(105., 22., 280., 48.),
            self.mode.title(),
            28,
            true,
            HEADER,
            Left,
        );
        let installed = self
            .installed_version
            .as_deref()
            .unwrap_or(env!("CARGO_PKG_VERSION"));
        let version = if self.remove() {
            installed
        } else {
            env!("CARGO_PKG_VERSION")
        };
        c.text(
            Rect(106., 63., 340., 30.),
            &format!("{version}    ·    Windows x64"),
            12,
            false,
            0xc1bfd4,
            Left,
        );
        c.line((0., 118.), (WIDTH, 118.), 0x333044, 1.);
        if self.state == State::Ready {
            let lang = self.bounds(Control::Language);
            c.fill(
                lang,
                7.,
                if self.hover == Some(Control::Language) {
                    0x3c335a
                } else {
                    0x29253e
                },
            );
            c.stroke(lang, 7., 0x4e4766, 1.);
            c.text(lang, t("English", "简体中文"), 12, false, HEADER, Center);
        }
        match self.state {
            State::Ready => {
                c.fill(CARD, 12., card());
                c.stroke(CARD, 12., border(), 1.);
                if self.remove() {
                    self.removal(c)
                } else {
                    self.installation(c)
                }
            }
            State::ConfirmErase => self.confirm_erase(c),
            State::Working(step) => self.progress(c, step),
            State::Done(status) => self.complete(c, status),
            State::Error(problem) => self.problem(c, problem),
        }
        self.footer(c);
        if self.keyboard {
            if let Some(id) = self.focus.filter(|id| self.controls().contains(id)) {
                let inset = if matches!(
                    id,
                    Control::Desktop
                        | Control::Startup
                        | Control::Open
                        | Control::Cache
                        | Control::Erase
                ) {
                    3.
                } else {
                    -2.4
                };
                c.stroke(
                    self.bounds(id).inset(inset),
                    9.,
                    if id == Control::Language {
                        ACCENT
                    } else {
                        accent()
                    },
                    1.6,
                );
            }
        }
    }

    fn hover_row(&self, c: &Canvas, id: Control) {
        if self.hover == Some(id) {
            c.fill(self.bounds(id).inset(3.), 9., color(0x29283a, 0xf0edfb));
        }
    }
    fn installation(&self, c: &Canvas) {
        if self.mode == Operation::Replace {
            row_text(
                c,
                Rect(32., 128., 632., 34.),
                t(
                    "先卸载经典版，再安装 Klyra",
                    "Klyra will replace the Classic app and keyboard service.",
                ),
                true,
                ink(),
            );
            row_text(c,Rect(32.,157.,632.,30.),t("保留灯效与音源设置，多应用规则和定时计划需要重新设置。","Keep lighting and audio. Recreate multi-app rules and schedules after upgrading."),false,muted());
        } else {
            let label = if self.mode == Operation::Upgrade {
                let from = self.installed_version.as_deref().unwrap_or("Klyra");
                format!(
                    "{}  {from}    ·    {}",
                    t("当前版本", "Installed"),
                    t("保留个人设置", "Keep personal settings")
                )
            } else {
                t("安装位置", "Install location").to_owned()
            };
            c.text(Rect(32., 127., 631., 34.), &label, 14, true, ink(), Left);
            symbol(c, Icon::Folder, 41., 174., 18., accent());
            c.text(
                Rect(59., 158., 405., 32.),
                &self.folder,
                14,
                false,
                color(0xdddce9, 0x393c50),
                Left,
            );
            let (glyph, label, col) = if self.driver {
                (
                    Icon::Check,
                    t("已检测到键盘驱动", "Driver detected"),
                    good(),
                )
            } else {
                (
                    Icon::Info,
                    t("未找到键盘驱动", "Driver not found"),
                    danger(),
                )
            };
            let x = if ui::en() { 535. } else { 523. };
            symbol(c, glyph, x, 174., 16., col);
            c.text(
                Rect(x + 13., 159., WIDTH - x - 35., 30.),
                label,
                13,
                false,
                col,
                Left,
            );
        }
        let open = t("安装后打开 Klyra", "Open Klyra after installation");
        let after = if self.mode == Operation::Upgrade {
            t("更新后打开 Klyra", "Open Klyra after updating")
        } else {
            open
        };
        let rows = [
            (
                Control::Desktop,
                self.choices.desktop,
                t("创建桌面快捷方式", "Create a desktop shortcut"),
                t("从桌面打开 Klyra", "Launch Klyra from your desktop"),
            ),
            (
                Control::Startup,
                self.choices.startup,
                t("开机自启动", "Start with Windows"),
                t(
                    "登录 Windows 后在后台运行",
                    "Start in the tray when you sign in",
                ),
            ),
            (
                Control::Open,
                self.choices.open,
                after,
                t("立即设置键盘灯光", "Set up your keyboard lighting"),
            ),
        ];
        for (id, on, title, desc) in rows {
            let r = self.bounds(id);
            let y = r.center().1;
            self.hover_row(c, id);
            if id != Control::Desktop {
                c.line((52., r.1), (643., r.1), border(), 0.85);
            }
            checkbox(c, y, on, false, true);
            c.text(Rect(84., y - 15., 260., 30.), title, 14, true, ink(), Left);
            c.text(
                Rect(345., y - 15., 298., 30.),
                desc,
                13,
                false,
                muted(),
                Right,
            );
        }
    }

    fn removal(&self, c: &Canvas) {
        row_text(
            c,
            Rect(32., 130., 633., 34.),
            t(
                "将移除应用、键盘服务、快捷方式和登录启动项。",
                "The app, keyboard service, shortcuts and startup entry will be removed.",
            ),
            true,
            ink(),
        );
        let desc = if self.choices.erase {
            t(
                "Klyra 会先自动退出。你选择了删除设置，下一步需要确认。",
                "Klyra will close first. You’ll confirm the deletion in the next step.",
            )
        } else {
            t(
                "Klyra 会先自动退出。重新安装后可以继续使用保留的设置。",
                "Klyra will close first. Your settings will be available if you reinstall.",
            )
        };
        row_text(c, Rect(32., 159., 633., 31.), desc, false, muted());
        let cache = self.bounds(Control::Cache).center().1;
        let erase = self.bounds(Control::Erase).center().1;
        let enabled = self.cache.is_some_and(|info| info.files > 0);
        let size = match self.cache {
            Some(info) if info.files > 0 => format!(
                "{}  {}",
                t(
                    "删除已下载的安装包，可释放",
                    "Remove downloaded installers to free"
                ),
                info.size()
            ),
            Some(_) => t("没有已下载的安装包", "No downloaded installers").into(),
            None => t(
                "无法读取更新缓存，已跳过",
                "Update cache unavailable. It will be skipped.",
            )
            .into(),
        };
        self.hover_row(c, Control::Cache);
        self.hover_row(c, Control::Erase);
        c.line((51., 282.5), (645., 282.5), border(), 0.9);
        checkbox(c, cache, self.choices.cache, false, enabled);
        row_text(
            c,
            Rect(85., cache - 26., 520., 30.),
            t("清理更新缓存", "Clear update cache"),
            true,
            if enabled { ink() } else { muted() },
        );
        row_text(c, Rect(85., cache - 2., 540., 30.), &size, false, muted());
        let delete = self.choices.erase;
        checkbox(c, erase, delete, true, true);
        row_text(
            c,
            Rect(85., erase - 26., 440., 30.),
            t("同时删除个人设置", "Also delete personal settings"),
            true,
            if delete { danger() } else { ink() },
        );
        row_text(
            c,
            Rect(85., erase - 2., 450., 30.),
            t(
                "包括灯效、色序、搭配、音源绑定和界面偏好",
                "Effects, palettes, looks, audio sources and appearance",
            ),
            false,
            muted(),
        );
        let (icon, tag, col) = if delete {
            (Icon::Trash, t("不可恢复", "Permanent"), danger())
        } else {
            (Icon::Shield, t("默认保留", "Keep settings"), good())
        };
        let x = if ui::en() { 535. } else { 563. };
        symbol(c, icon, x, erase, 17., col);
        c.text(
            Rect(x + 16., erase - 15., WIDTH - x - 54., 30.),
            tag,
            13,
            false,
            col,
            Left,
        );
    }

    fn confirm_erase(&self, c: &Canvas) {
        c.fill(Rect(32., 146., 632., 211.), 13., color(0x271e28, 0xfff0f1));
        c.stroke(
            Rect(32., 146., 632., 211.),
            13.,
            color(0x593142, 0xf0cad1),
            1.,
        );
        symbol(c, Icon::Trash, 70., 186., 25., danger());
        c.text(
            Rect(96., 166., 538., 40.),
            t(
                "卸载并永久删除个人设置？",
                "Uninstall and permanently delete settings?",
            ),
            21,
            true,
            danger(),
            Left,
        );
        for (i,label) in [
            t("当前 Windows 用户的灯效、色序、搭配、音源绑定和界面偏好将被删除。","This removes your effects, palettes, looks, audio bindings and interface settings."),
            t("重新安装后会从默认设置开始。此操作无法撤销。","Reinstalling starts with defaults. This action cannot be undone."),
            t("手动导出的文件、经典版配置和统计选择会保留。","Your exports, Classic files and privacy choice will be kept."),
        ].iter().enumerate(){
            c.text(Rect(57.,214.+i as f32*37.,590.,34.),label,14,i==1,if i==1{ink()}else{muted()},Left);
        }
    }
    fn progress(&self, c: &Canvas, step: usize) {
        let steps = self.mode.steps();
        let title = match self.mode {
            Operation::Remove => t("正在卸载 Klyra", "Uninstalling Klyra"),
            Operation::Install => t("正在安装 Klyra", "Installing Klyra"),
            _ => t("正在更新 Klyra", "Updating Klyra"),
        };
        c.text(Rect(32., 142., 632., 40.), title, 22, true, ink(), Left);
        c.text(
            Rect(460., 142., 203., 40.),
            &format!("{} / 4", step + 1),
            15,
            true,
            accent(),
            Right,
        );
        c.fill(CARD, 12., card());
        c.stroke(CARD, 12., border(), 1.);
        for (i, label) in steps.iter().enumerate() {
            let x = 111. + 158. * i as f32;
            let col = if i < step {
                good()
            } else if i == step {
                accent()
            } else {
                muted()
            };
            if i > 0 {
                c.line(
                    (x - 134., 262.),
                    (x - 24., 262.),
                    if i <= step { good() } else { border() },
                    2.,
                );
            }
            if i == step {
                c.ring(x, 262., 20., accent(), 1.4);
            }
            c.dot(x, 262., 15., if i <= step { col } else { border() });
            if i < step {
                symbol(c, Icon::Check, x, 262., 19., color(0x161729, 0xffffff));
            } else {
                c.text(
                    Rect(x - 17., 246., 34., 32.),
                    &(i + 1).to_string(),
                    14,
                    true,
                    if i == step {
                        color(0x161729, 0xffffff)
                    } else {
                        muted()
                    },
                    Center,
                );
            }
            c.text(
                Rect(x - 77., 289., 154., 33.),
                label,
                13,
                i == step,
                col,
                Center,
            );
        }
    }

    fn complete(&self, c: &Canvas, status: Finish) {
        let title = match self.mode {
            Operation::Remove => t("卸载完成", "Uninstalled"),
            Operation::Install => t("安装完成", "Installation complete"),
            _ => t("更新完成", "Update complete"),
        };
        let col = if status.ok() {
            good()
        } else {
            color(0xffc88d, 0x99531b)
        };
        c.dot(WIDTH / 2., 182., 28., mix(background(), col, 0.13));
        symbol(
            c,
            if status.ok() { Icon::Check } else { Icon::Info },
            WIDTH / 2.,
            182.,
            31.,
            col,
        );
        c.text(Rect(30., 216., 636., 42.), title, 24, true, ink(), Center);
        let detail = if self.demo {
            t(
                "预览结束，电脑上的程序和设置未改变。",
                "Preview complete. No apps or settings were changed.",
            )
        } else if self.remove() && status.settings_failed {
            t(
                "部分设置未能删除。请查看安装日志。",
                "Some settings could not be deleted. See the setup log.",
            )
        } else if self.remove() && self.choices.erase {
            t(
                "已删除当前用户的 Klyra 个人设置。",
                "Your Klyra settings have been removed.",
            )
        } else if self.remove() {
            t(
                "已保留个人设置，重新安装后可继续使用。",
                "Your settings have been kept for your next installation.",
            )
        } else if status.open_failed || !self.choices.open {
            t(
                "可以从 Windows 开始菜单打开 Klyra。",
                "You can open Klyra from the Windows Start menu.",
            )
        } else {
            t("正在打开 Klyra…", "Opening Klyra…")
        };
        c.text(
            Rect(31., 264., 634., 31.),
            detail,
            14,
            false,
            muted(),
            Center,
        );
        let issues = [
            (status.startup_failed, t("开机自启动", "Startup")),
            (status.shortcut_failed, t("快捷方式", "Shortcuts")),
            (status.cache_failed, t("清理更新缓存", "Cache")),
            (status.settings_failed, t("删除个人设置", "Settings")),
            (status.open_failed, t("打开 Klyra", "Launch")),
        ]
        .into_iter()
        .filter_map(|(failed, label)| failed.then_some(label))
        .collect::<Vec<_>>();
        if !issues.is_empty() {
            let note = format!(
                "{}  {}",
                t("未完成", "Skipped or failed"),
                issues.join("  ·  ")
            );
            c.text(
                Rect(20., 307., 656., 34.),
                &note,
                14,
                true,
                danger(),
                Center,
            );
        }
        if status.deferred {
            c.text(
                Rect(22., 343., 652., 30.),
                t(
                    "部分程序文件仍被占用，下次安装时会再清理。",
                    "Files still in use will be checked again at the next installation.",
                ),
                13,
                false,
                muted(),
                Center,
            );
        }
    }
    fn problem(&self, c: &Canvas, problem: Problem) {
        c.dot(WIDTH / 2., 182., 28., mix(background(), danger(), 0.13));
        symbol(c, Icon::Info, WIDTH / 2., 182., 30., danger());
        let title = match problem {
            Problem::Driver => t("未检测到键盘驱动", "Keyboard driver not found"),
            Problem::Settings => t("已暂停升级", "Upgrade paused"),
            _ if self.remove() => t("卸载未完成", "Uninstall incomplete"),
            _ => t("安装未完成", "Setup incomplete"),
        };
        c.text(Rect(26., 216., 644., 42.), title, 23, true, ink(), Center);
        c.text(
            Rect(24., 266., 648., 37.),
            problem.message(),
            14,
            false,
            muted(),
            Center,
        );
        if self.controls().contains(&Control::Log) {
            c.text(
                Rect(22., 308., 652., 30.),
                r"%LOCALAPPDATA%\Klyra\setup.log",
                13,
                false,
                muted(),
                Center,
            );
        }
    }

    fn footer(&self, c: &Canvas) {
        c.line((0., 390.), (WIDTH, 390.), border(), 1.);
        if self.controls().contains(&Control::Log) {
            let r = self.bounds(Control::Log);
            symbol(c, Icon::Folder, 41., 430., 18., accent());
            c.text(
                Rect(57., 410., 168., 40.),
                t("查看安装日志", "View setup log"),
                13,
                false,
                accent(),
                Left,
            );
            if self.hover == Some(Control::Log) {
                c.stroke(r, 8., accent(), 1.);
            }
        } else if !matches!(self.state, State::Done(_)) {
            let (icon, label) = if self.demo {
                (
                    Icon::Info,
                    t("仅预览，不会改动电脑", "Preview only. No changes."),
                )
            } else if matches!(self.state, State::Working(_)) {
                (
                    Icon::Clock,
                    t("请等待操作完成", "Please wait for setup to finish"),
                )
            } else {
                (
                    Icon::Shield,
                    t("需要 Windows 管理员授权", "Administrator approval required"),
                )
            };
            symbol(c, icon, 40., 430., 17., muted());
            c.text(Rect(55., 414., 280., 32.), label, 12, false, muted(), Left);
        }
        let (main, back) = match self.state {
            State::Working(_) => return,
            State::Done(_) => (t("完成", "Done"), None),
            State::ConfirmErase => (
                t("卸载并删除设置", "Uninstall and delete"),
                Some(t("返回", "Back")),
            ),
            State::Error(_) => (t("重试", "Retry"), Some(t("返回", "Back"))),
            State::Ready => (self.mode.action(), Some(t("取消", "Cancel"))),
        };
        if let Some(label) = back {
            let b = self.bounds(Control::Back);
            c.fill(
                b,
                8.,
                if self.hover == Some(Control::Back) {
                    color(0x333447, 0xdadcec)
                } else {
                    color(0x252632, 0xe8eaf3)
                },
            );
            c.text(b, label, 14, false, ink(), Center);
        }
        let primary = self.bounds(Control::Primary);
        let destructive = self.remove() && !matches!(self.state, State::Done(_));
        let mut fill = if destructive { danger() } else { accent() };
        if self.hover == Some(Control::Primary) {
            fill = mix(fill, if ui::light() { 0x14121c } else { 0xffffff }, 0.13);
        }
        c.fill(primary, 8., fill);
        c.text(
            primary,
            main,
            14,
            true,
            color(if destructive { 0x3f141b } else { 0x231a37 }, 0xffffff),
            Center,
        );
    }
}
