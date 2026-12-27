//! Desktop settings are local. Rules use the same live profile and undo history
//! as the dashboard. A setting has a single owner even when linked from About.
use super::*;
use crate::interface::{label as t, Edit, Language, Start, Theme};
use crate::online::Interval;
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    #[default]
    Appearance,
    Startup,
    Rules,
    Privacy,
    Updates,
}
impl Section {
    fn name(self) -> &'static str {
        match self {
            Self::Appearance => t("语言与外观", "Appearance"),
            Self::Startup => t("启动与后台", "Startup & tray"),
            Self::Rules => t("灯光规则", "Lighting rules"),
            Self::Privacy => t("数据与隐私", "Data & privacy"),
            Self::Updates => t("软件更新", "Updates"),
        }
    }
    fn rows(self) -> usize {
        match self {
            Self::Appearance => 7,
            Self::Startup | Self::Rules | Self::Privacy => 5,
            Self::Updates => 2,
        }
    }
}
const ORDER: [Section; 5] = [
    Section::Appearance,
    Section::Startup,
    Section::Rules,
    Section::Privacy,
    Section::Updates,
];
const CAP: f32 = 46.;
const GAP: f32 = 22.;
fn edit(a: Edit) -> Action {
    Action::Interface(a)
}
fn heading(c: &Canvas, r: Rect, label: &str, detail: &str, space: f32) {
    let (x, y) = (r.0 + 21., r.center().1);
    let width = r.2 - space - 59.;
    if detail.is_empty() {
        c.text(
            Rect(x, y - 15., width, 30.),
            label,
            15,
            true,
            ui::text(),
            Left,
        );
    } else {
        caption(c, x, y, width, label, detail);
    }
}
impl View {
    fn pref_viewport(&self) -> Rect {
        let (left, width) = self.layout.body();
        let y = self.layout.top() + 78.;
        let w = (width - 22.).min(1110.);
        Rect(
            left + (width - w - 16.) / 2.,
            y,
            w,
            (self.layout.height - y - 20.).max(40.),
        )
    }
    fn row_height(&self) -> f32 {
        64. + (self.interface.font as f32 - 12.) * 3.
    }
    fn relative_top(&self, sec: Section) -> f32 {
        ORDER
            .iter()
            .take_while(|&&s| s != sec)
            .map(|s| CAP + s.rows() as f32 * self.row_height() + GAP)
            .sum()
    }
    pub fn settings_limit(&self) -> f32 {
        (self.relative_top(Section::Updates) + CAP + 2. * self.row_height()
            - self.pref_viewport().3
            + 5.)
            .max(0.)
    }
    pub fn jump_settings(&mut self, section: Section) {
        self.settings_offset = self.relative_top(section).min(self.settings_limit());
        self.hover = None;
        self.focus = None;
    }
    pub fn scroll_settings(&mut self, delta: f32) {
        self.settings_offset = (self.settings_offset + delta).clamp(0., self.settings_limit());
        self.hover = None;
        self.focus = None;
    }
    pub fn settings_page(&self) -> f32 {
        self.pref_viewport().3 - self.row_height()
    }
    fn scroll_geometry(&self) -> (Rect, Rect) {
        let Rect(x, y, w, h) = self.pref_viewport();
        let limit = self.settings_limit();
        let track = Rect(x + w + 4., y, 14., h);
        let handle = (h * h / (h + limit)).clamp(32., h);
        let top = y + (h - handle) * self.settings_offset / limit.max(1.);
        (track, Rect(track.0 + 4., top, 6., handle))
    }
    pub fn scroll_grab(&mut self, y: f32) {
        let (bar, handle) = self.scroll_geometry();
        let shift = *self.settings_grip.get_or_insert_with(|| {
            if (handle.1..=handle.1 + handle.3).contains(&y) {
                y - handle.1
            } else {
                handle.3 * 0.5
            }
        });
        self.settings_offset = ((y - bar.1 - shift) / (bar.3 - handle.3).max(1.)).clamp(0., 1.)
            * self.settings_limit();
        self.focus = None;
    }
    pub(super) fn settings(&mut self, c: &Canvas) {
        let clip = self.pref_viewport();
        self.settings_offset = self.settings_offset.clamp(0., self.settings_limit());
        let first = self.hits.len();
        let row_height = self.row_height();
        c.clip(clip, || {
            for active in ORDER {
                let y = clip.1 + self.relative_top(active) - self.settings_offset;
                if y >= clip.1 + clip.3 || y + CAP + active.rows() as f32 * row_height <= clip.1 {
                    continue;
                }
                self.settings_group(c, Rect(clip.0 + 1., y, clip.2 - 2., row_height), active);
            }
        });
        let visible = self.hits.split_off(first);
        for (r, a) in visible {
            let y = r.1.max(clip.1);
            let bottom = (r.1 + r.3).min(clip.1 + clip.3);
            if bottom - y > 9. {
                self.register(Rect(r.0, y, r.2, bottom - y), a);
            }
        }
        if self.settings_limit() > 0. {
            let (track, thumb) = self.scroll_geometry();
            if self.hot(Action::SettingsScroll) {
                c.fill(track.inset(2.), 5., ui::field());
            }
            c.fill(
                thumb,
                3.,
                if self.hot(Action::SettingsScroll) {
                    ui::accent()
                } else {
                    ui::color(0x515260, 0xb1b6c6)
                },
            );
            self.register(track, Action::SettingsScroll);
        }
    }
    fn settings_group(&mut self, c: &Canvas, bounds: Rect, active: Section) {
        let Rect(x, y, w, row_height) = bounds;
        let right = x + w;
        let top = y + CAP;
        c.text(
            Rect(x + 2., y, w - 360., 37.),
            active.name(),
            17,
            true,
            ui::text(),
            Left,
        );
        if active == Section::Startup {
            self.link(
                c,
                Rect(right - 135., y + 1., 135., 34.),
                t("启动引导", "Quick start"),
                Action::Welcome,
            );
            self.link(
                c,
                Rect(right - 276., y + 1., 125., 34.),
                t("快捷键", "Shortcuts"),
                Action::Info,
            );
        }
        if active == Section::Appearance {
            self.link(
                c,
                Rect(right - 162., y + 1., 160., 35.),
                t("恢复默认外观", "Reset appearance"),
                edit(Edit::ResetAppearance),
            );
        }
        let pref = self.interface;
        let row = |i: usize| Rect(x, top + row_height * i as f32, w, row_height);
        let control =
            |r: Rect, width: f32| Rect(right - width - 21., r.center().1 - 19., width, 38.);
        let sep = |i: usize| divide(c, x + 20., row(i).1, w - 40.);
        let group = |count: usize| panel(c, Rect(x, top, w, row_height * count as f32));
        match active {
            Section::Appearance => {
                group(7);
                for i in 1..7 {
                    sep(i);
                }
                let size = (w * 0.51).clamp(322., 391.);
                heading(c, row(0), t("界面语言", "Language"), "", size);
                self.segment(
                    c,
                    control(row(0), size),
                    &[
                        (
                            t("跟随系统", "System"),
                            edit(Edit::Language(Language::System)),
                        ),
                        ("简体中文", edit(Edit::Language(Language::Chinese))),
                        ("English", edit(Edit::Language(Language::English))),
                    ],
                    edit(Edit::Language(pref.language)),
                );
                heading(c, row(1), t("主题", "Theme"), "", size);
                self.segment(
                    c,
                    control(row(1), size),
                    &[
                        (t("跟随系统", "System"), edit(Edit::Theme(Theme::System))),
                        (t("浅色", "Light"), edit(Edit::Theme(Theme::Light))),
                        (t("深色", "Dark"), edit(Edit::Theme(Theme::Dark))),
                    ],
                    edit(Edit::Theme(pref.theme)),
                );
                heading(c, row(2), t("导航栏位置", "Navigation"), "", size);
                self.segment(
                    c,
                    control(row(2), size),
                    &[
                        (t("左侧", "Left"), edit(Edit::Top(false))),
                        (t("顶部", "Top"), edit(Edit::Top(true))),
                    ],
                    edit(Edit::Top(pref.top)),
                );
                heading(
                    c,
                    row(3),
                    t("界面缩放", "Scale"),
                    t(
                        "窗口随界面一起缩放，超出屏幕时自动适应",
                        "Resizes the window with the interface. Fits the screen.",
                    ),
                    size,
                );
                self.segment(
                    c,
                    control(row(3), size),
                    &[
                        ("90%", edit(Edit::Scale(90))),
                        ("100%", edit(Edit::Scale(100))),
                        ("110%", edit(Edit::Scale(110))),
                        ("125%", edit(Edit::Scale(125))),
                    ],
                    edit(Edit::Scale(pref.scale)),
                );
                heading(c, row(4), t("文字大小", "Text size"), "", size);
                self.segment(
                    c,
                    control(row(4), size),
                    &[
                        ("12 px", edit(Edit::Font(12))),
                        ("13 px", edit(Edit::Font(13))),
                        ("14 px", edit(Edit::Font(14))),
                        ("15 px", edit(Edit::Font(15))),
                    ],
                    edit(Edit::Font(pref.font)),
                );
                heading(
                    c,
                    row(5),
                    t("界面动效", "Interface motion"),
                    t(
                        "关闭后，波形和灯光仍实时更新",
                        "Live audio and keyboard feedback stay on.",
                    ),
                    68.,
                );
                self.switch(
                    c,
                    right - 47.,
                    row(5).center().1,
                    edit(Edit::Motion),
                    pref.motion,
                );
                heading(
                    c,
                    row(6),
                    t("兼容绘制", "Compatibility rendering"),
                    if self.software_surface && !self.compat_draw {
                        t(
                            "当前设备已自动使用软件绘制",
                            "Software rendering is active on this device.",
                        )
                    } else {
                        t(
                            "出现游戏浮窗时开启，可能增加 CPU 占用",
                            "Try this for game overlay conflicts. CPU usage may increase.",
                        )
                    },
                    68.,
                );
                self.switch(
                    c,
                    right - 47.,
                    row(6).center().1,
                    Action::CompatDraw,
                    self.compat_draw,
                );
            }
            Section::Startup => {
                group(5);
                for i in 1..5 {
                    sep(i);
                }
                heading(
                    c,
                    row(0),
                    t("登录 Windows 时启动", "Start at sign-in"),
                    if self.temporary {
                        t("预览版不改动启动项", "Unavailable in preview.")
                    } else {
                        ""
                    },
                    60.,
                );
                if !self.temporary {
                    self.switch(
                        c,
                        right - 47.,
                        row(0).center().1,
                        Action::Startup,
                        self.startup,
                    );
                }
                heading(
                    c,
                    row(1),
                    t("登录后在托盘运行", "Start in the tray"),
                    if self.startup {
                        t(
                            "需要时点托盘图标打开窗口",
                            "Click the tray icon to open the window.",
                        )
                    } else {
                        t("先开启登录启动", "Enable start at sign-in first.")
                    },
                    60.,
                );
                if self.startup && !self.temporary {
                    self.switch(
                        c,
                        right - 47.,
                        row(1).center().1,
                        edit(Edit::Minimized),
                        pref.minimized,
                    );
                } else {
                    c.text(
                        control(row(1), 122.),
                        t("未启用", "Off"),
                        13,
                        false,
                        ui::secondary(),
                        Right,
                    );
                }
                heading(
                    c,
                    row(2),
                    t("关闭窗口后", "When closing"),
                    t("收起到托盘可保持灯效", "Tray mode keeps lighting active."),
                    250.,
                );
                self.segment(
                    c,
                    control(row(2), 250.),
                    &[
                        (t("收起到托盘", "Minimize to tray"), edit_if_tray(true)),
                        (t("退出程序", "Quit"), edit_if_tray(false)),
                    ],
                    edit_if_tray(pref.tray),
                );
                let size = (w * 0.59).min(402.);
                heading(c, row(3), t("启动页", "Start page"), "", size);
                self.segment(
                    c,
                    control(row(3), size),
                    &[
                        (t("首页", "Home"), edit(Edit::Start(Start::Home))),
                        (t("灯效", "Lights"), edit(Edit::Start(Start::Lights))),
                        (t("音乐", "Music"), edit(Edit::Start(Start::Music))),
                        (t("搭配", "Looks"), edit(Edit::Start(Start::Looks))),
                    ],
                    edit(Edit::Start(pref.start)),
                );
                let r = row(4);
                heading(c, r, t("当前会话", "This session"), "", 320.);
                self.button(
                    c,
                    Rect(right - 311., r.center().1 - 19., 150., 38.),
                    t("收起到托盘", "Hide to tray"),
                    Action::Hide,
                    Some(Icon::Down),
                    false,
                );
                self.button(
                    c,
                    Rect(right - 150., r.center().1 - 19., 129., 38.),
                    t("退出 Klyra", "Quit Klyra"),
                    Action::Quit,
                    None,
                    false,
                );
            }
            Section::Rules => {
                group(5);
                for i in 1..5 {
                    sep(i);
                }
                let p = self.profile.lights.clone();
                let idle = if p.idle_minutes == 0 {
                    t("从不关灯", "Never").to_owned()
                } else if ui::en() {
                    format!("{} min", p.idle_minutes)
                } else {
                    format!("{} 分钟", p.idle_minutes)
                };
                let night = p.night.map_or(t("已关闭", "Off").into(), |(a, b)| {
                    format!("{} – {}   ·   20%", clock(a), clock(b))
                });
                let focus = match self.profile.focus_apps.len() {
                    0 => t("未选择应用", "No apps selected").into(),
                    n => {
                        if ui::en() {
                            format!("{n} apps")
                        } else {
                            format!("{n} 个应用")
                        }
                    }
                };
                let quiet = if p.rhythm {
                    studio::rule_label(p.return_policy)
                } else {
                    t("音乐模式已关闭", "Music mode is off").into()
                };
                for (i, (title, note, page)) in [
                    (
                        t("无声后切回灯效", "Return after silence"),
                        quiet,
                        Page::Sound,
                    ),
                    (
                        t("夜间亮度上限", "Night brightness limit"),
                        night,
                        Page::Scenes,
                    ),
                    (t("键鼠空闲后关灯", "Idle timeout"), idle, Page::Scenes),
                    (t("专注应用", "Focus apps"), focus, Page::Scenes),
                    (
                        t("敲字与通知", "Typing and notifications"),
                        t(
                            "日常灯效下短暂提亮或闪烁",
                            "Brief lighting effects in daily mode.",
                        )
                        .to_owned(),
                        Page::Feedback,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    heading(c, row(i), title, &note, 132.);
                    self.link(
                        c,
                        control(row(i), 126.),
                        t("调整", "Edit"),
                        Action::Rule(i as u8, page),
                    );
                }
            }
            Section::Privacy => {
                group(5);
                for i in 1..5 {
                    sep(i);
                }
                heading(
                    c,
                    row(0),
                    t("使用统计", "Usage statistics"),
                    if self.online.available {
                        t(
                            "仅发送随机安装 ID、版本和安装、升级或每日活跃事件",
                            "Sends a random ID, version and install, update or daily active event.",
                        )
                    } else {
                        t("预览版不发送统计", "Disabled in preview.")
                    },
                    64.,
                );
                if self.online.available {
                    self.switch(
                        c,
                        right - 47.,
                        row(0).center().1,
                        Action::Usage,
                        self.online.usage,
                    );
                }
                heading(
                    c,
                    row(1),
                    t("声音与历史", "Audio & history"),
                    t(
                        "只分析播放声音，最近两分钟的特征仅存于内存",
                        "Playback only. Audio features stay in memory for up to two minutes.",
                    ),
                    118.,
                );
                self.link(
                    c,
                    control(row(1), 100.),
                    t("隐私说明", "Details"),
                    Action::PrivacyDetails,
                );
                heading(
                    c,
                    row(2),
                    t("灯光配置", "Lighting profile"),
                    t(
                        "包含色序、搭配和已绑定的应用路径",
                        "Includes colors, looks and app paths.",
                    ),
                    234.,
                );
                self.button(
                    c,
                    Rect(right - 246., row(2).center().1 - 19., 105., 38.),
                    t("导入", "Import"),
                    Action::Import,
                    Some(Icon::Import),
                    false,
                );
                self.button(
                    c,
                    control(row(2), 109.),
                    t("导出", "Export"),
                    Action::Export,
                    Some(Icon::Export),
                    false,
                );
                heading(
                    c,
                    row(3),
                    t("本机数据", "Local data"),
                    t("查看配置和安装日志", "Settings and setup logs"),
                    150.,
                );
                self.button(
                    c,
                    control(row(3), 148.),
                    t("打开文件夹", "Open folder"),
                    Action::DataFolder,
                    Some(Icon::Folder),
                    false,
                );
                heading(
                    c,
                    row(4),
                    t("重置灯光", "Reset lighting"),
                    t(
                        "保留已存搭配、色序和本机偏好",
                        "Keeps saved looks, palettes and app preferences.",
                    ),
                    146.,
                );
                self.button(
                    c,
                    control(row(4), 143.),
                    t("恢复默认", "Reset lighting"),
                    Action::Restore,
                    Some(Icon::Restore),
                    false,
                );
            }
            Section::Updates => {
                group(2);
                sep(1);
                self.link(
                    c,
                    Rect(right - 278., y + 1., 138., 34.),
                    t("发布记录", "Releases"),
                    Action::OpenWeb(Web::Releases),
                );
                self.link(
                    c,
                    Rect(right - 130., y + 1., 130., 34.),
                    t("备用下载", "Mirror"),
                    Action::OpenWeb(Web::Mirror),
                );
                let (status, desc, _) = self.online.update.card();
                let normal = matches!(
                    self.online.update,
                    crate::online::Update::Idle
                        | crate::online::Update::NoRelease
                        | crate::online::Update::Current
                );
                let name = if normal {
                    let status = if matches!(self.online.update, crate::online::Update::Idle) {
                        "Klyra".to_owned()
                    } else {
                        status
                    };
                    format!("{}    {}", status, env!("CARGO_PKG_VERSION"))
                } else {
                    status
                };
                let note = if !self.online.available {
                    t("预览版不检查更新", "Disabled in preview.").to_owned()
                } else if normal {
                    format!("{}   ·   GitHub", self.online.check_time())
                } else {
                    desc
                };
                heading(
                    c,
                    row(0),
                    &name,
                    &note,
                    if self.online.update.found() {
                        288.
                    } else {
                        155.
                    },
                );
                self.update_button(c, right, row(0).center().1);
                let interval = self.online.interval;
                let hint = match interval {
                    Interval::Daily => t("每天检查，安装前询问", "Daily. Ask before installing."),
                    Interval::Weekly => t("每周检查，安装前询问", "Weekly. Ask before installing."),
                    Interval::Monthly => {
                        t("每月检查，安装前询问", "Monthly. Ask before installing.")
                    }
                    Interval::Never => t("仅手动检查", "Manual checks only"),
                };
                heading(
                    c,
                    row(1),
                    t("自动检查更新", "Check automatically"),
                    if self.online.available { hint } else { "" },
                    72.,
                );
                if self.online.available {
                    self.switch(
                        c,
                        right - 47.,
                        row(1).center().1,
                        Action::CheckEvery(if interval == Interval::Never {
                            self.online.previous_interval
                        } else {
                            Interval::Never
                        }),
                        interval != Interval::Never,
                    );
                }
            }
        }
    }
}
fn edit_if_tray(on: bool) -> Action {
    Action::TrayOnClose(on)
}
