//! Direct2D desktop. Rendering and input share the same table of hit areas.
mod ambient;
mod art;
mod automation;
mod help;
mod home;
mod lab;
mod lights;
mod looks;
pub(crate) fn brand(c: &Canvas, x: f32, y: f32) {
    art::logo(c, x, y)
}
mod music;
mod options;
use crate::interface::{self as ui, label as t};
pub use options::Section;
mod popup;
mod scenes;
mod settings;
mod studio;
#[cfg(test)]
mod tests;
mod visualizer;
use crate::{
    commands, keyboard,
    paint::{Align::*, Canvas, Rect},
    profile::{Profile, MAX_LOOKS},
};
pub(crate) use art::{symbol, Icon};
use clevo_engine::{flow::*, lighting::mix};
pub use popup::{Overlay, Picker};
use std::time::Instant;

pub const WIDTH: i32 = 1260;
pub const HEIGHT: i32 = 770;
pub const BG: u32 = 0x101014;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Home,
    Lights,
    Looks,
    Feedback,
    About,
    Sound,
    Scenes,
    Settings,
    Device,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Web {
    Project,
    Issues,
    Releases,
    Mirror,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Tab(Page),
    Power,
    Jump(Page),
    ModeSource,
    SetupSource,
    ShortcutColor,
    ColorMusic,
    ColorDaily,
    Details,
    Expand,
    Split,
    Transport(crate::media::Command),
    Seek,
    Speed(Speed),
    Search,
    Browse,
    OnlyActive,
    Refresh,
    SelectApp(usize),
    Unbind,
    Policy(ReturnPolicy),
    PolicyMenu,
    FilterPage(bool),
    Fallback(Paint),
    PaletteTab(Paint),
    FlowTab(bool),
    FlowEditor,
    PaletteMode(Paint),
    Preset(usize),
    EditColor,
    EditFallback,
    ToggleChildren,
    Rest(Rest),
    Swatch(u32),
    Level,
    Sound,
    Source,
    Motion(Motion),
    Idle(u32),
    Night,
    Focus,
    Typing,
    Notify,
    Output,
    QuickSave,
    NewLook,
    GoSound,
    GoCompare,
    GoEffects,
    Cancel,
    SaveLook,
    Look(usize),
    LookMenu(usize),
    ReplaceLook(bool),
    Undo,
    Redo,
    Startup,
    Interface(ui::Edit),
    Section(Section),
    SettingsScroll,
    TrayOnClose(bool),
    Rule(u8, Page),
    Welcome,
    PrivacyDetails,
    DataFolder,
    License,
    LicenseTab(u8),
    LicensePage(bool),
    CompatDraw,
    OpenWeb(Web),
    CheckUpdate,
    UpdateNow,
    CancelDownload,
    Usage,
    CheckEvery(crate::online::Interval),
    Import,
    Export,
    ExportFrames,
    Restore,
    Quit,
    Hide,
    Info,
    Legacy,
    Diagnose,
    Demo,
    Listen,
    History,
    Span(usize),
    Beat(bool),
    PickSv,
    PickHue,
    PickHex,
    Channel(usize),
    Original,
    PickSample(u32),
    Close,
    Accept,
    Lab,
    LabPlay,
    Half,
    TuneMotion(Motion),
    Emphasis(u8),
    Floor,
    Tail,
    ResetTune,
    CancelTune,
    ApplyTune,
    Bank(usize),
    EditTile(usize),
    Place(usize),
    Shelf(usize),
    ShelfPage(usize),
    ClearOrder,
    PreviewSequence,
    SaveSequence,
    ManageSequence(usize),
    MySequence(usize),
    UseCover,
    RemoveStep(usize),
    NewStep,
    Item(usize),
    Name,
    Time(usize, i16),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Device {
    #[default]
    Preview,
    Direct,
    Service,
    Legacy,
    Missing,
    Lost,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Starting,
    Mix,
    Session,
    Process,
    Meter,
    Waiting,
    Unavailable,
    Muted,
    Paused,
}

#[derive(Default, Clone, Debug)]
pub struct Status {
    pub out: Output,
    pub sampled_at: Option<Instant>,
    pub device: Device,
    pub source: Source,
    pub cover: Option<u32>,
    pub art: crate::media::Art,
    pub transport: crate::media::Transport,
    pub apps: std::sync::Arc<[crate::source::App]>,
    pub media_error: u64,
    pub notification_denied: bool,
    pub track: String,
    pub artist: String,
    pub minute: u16,
    pub idle: u32,
}
impl Status {
    pub fn scene(&self, p: &Preferences) -> &'static str {
        match self.out.scene {
            Scene::Off => crate::interface::label("灯光已关闭", "Lights off"),
            Scene::Idle => crate::interface::label("空闲关灯", "Idle"),
            Scene::Focus => crate::interface::label("专注常亮", "Focus"),
            Scene::Listening if self.out.quiet => crate::interface::label("暂无声音", "Quiet"),
            Scene::Listening => crate::interface::label("随声律动", "Music"),
            Scene::Returning => crate::interface::label("恢复日常", "Returning"),
            Scene::Daily => rest_name(p.rest),
        }
    }
    pub fn device_label(&self) -> (&'static str, u32) {
        match self.device {
            Device::Service => (
                crate::interface::label("服务已连接", "Connected"),
                ui::green(),
            ),
            Device::Direct => (crate::interface::label("驱动直连", "Direct"), ui::green()),
            Device::Preview => (crate::interface::label("仅预览", "Preview"), ui::accent()),
            Device::Legacy => (
                crate::interface::label("原版运行中", "Classic in use"),
                ui::amber(),
            ),
            Device::Lost => (
                crate::interface::label("正在重连", "Reconnecting"),
                ui::amber(),
            ),
            Device::Missing => (crate::interface::label("缺少驱动", "No driver"), ui::red()),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub compact: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            width: WIDTH as f32,
            height: HEIGHT as f32,
            compact: false,
        }
    }
}
impl Layout {
    pub fn fit(width: f32, height: f32, dpi: f32) -> (Self, f32) {
        let density = (dpi / 96.).max(0.5) * ui::scale();
        let compact = width / density < 955. || width / height < 1.23;
        let min = if compact { 990. } else { 1070. };
        let scale = (width / min)
            .min(height / (HEIGHT as f32 + Self::nav_height()))
            .min(
                density.max(
                    (width / WIDTH as f32 * ui::scale())
                        .min(height / (HEIGHT as f32 + Self::nav_height()) * ui::scale())
                        .min(density * 1.45),
                ),
            )
            .max(0.2);
        (
            Self {
                width: width / scale,
                height: height / scale,
                compact,
            },
            scale,
        )
    }
    fn nav_height() -> f32 {
        if ui::top() {
            56.
        } else {
            0.
        }
    }
    fn rail(self) -> f32 {
        if ui::top() {
            return 0.;
        }
        if self.compact {
            76.
        } else {
            90.
        }
    }
    fn body(self) -> (f32, f32) {
        let gap = if self.compact { 21. } else { 33. };
        let room = self.width - self.rail();
        let w = (room - 2. * gap).min(1480.);
        (self.rail() + (room - w) * 0.5, w)
    }
    fn extra(self) -> f32 {
        (self.height - HEIGHT as f32 - Self::nav_height()).clamp(0., 190.)
    }
    fn top(self) -> f32 {
        Self::nav_height()
            + (self.height - HEIGHT as f32 - self.extra() - Self::nav_height()).max(0.) * 0.38
    }
}

#[derive(Default)]
pub struct View {
    pub temporary: bool,
    pub profile: Profile,
    pub page: Page,
    pub status: Status,
    pub hover: Option<Action>,
    pub focus: Option<Action>,
    pub pressed: Option<Action>,
    pub palette_pointer: Option<(f32, f32)>,
    pub palette_origin: Option<(f32, f32)>,
    pub notice: String,
    pub hits: Vec<(Rect, Action)>,
    pub layout: Layout,
    pub dirty: bool,
    pub startup: bool,
    pub interface: ui::Preferences,
    pub settings_offset: f32,
    pub settings_grip: Option<f32>,
    pub welcome_usage: bool,
    pub compat_draw: bool,
    pub online: crate::online::Panel,
    pub software_surface: bool,
    pub undo: bool,
    pub redo: bool,
    pub overlay: Option<Overlay>,
    pub replace_look: bool,
    pub meter: music::Meter,
    pub(super) visual: visualizer::Signal,
    pub lab: Option<lab::Lab>,
    pub demo: Option<Instant>,
    pub hover_since: Option<Instant>,
    pub check: Option<Result<String, String>>,
    pub sheet: Option<studio::Sheet>,
    pub drag_seek: Option<f32>,
    pub policy_anchor: Option<Rect>,
}
pub fn rest_name(rest: Rest) -> &'static str {
    match rest {
        Rest::Solid => crate::interface::label("恒亮", "Steady"),
        Rest::Breathe => crate::interface::label("柔和呼吸", "Breathe"),
        Rest::Cycle => crate::interface::label("流彩渐变", "Color drift"),
        Rest::Pulse => crate::interface::label("单拍闪烁", "Single pulse"),
        Rest::Heartbeat => crate::interface::label("双拍心跳", "Double beat"),
        Rest::Sequence => crate::interface::label("定时轮色", "Color steps"),
    }
}
pub fn clock(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}
pub fn short(label: &str, limit: usize) -> String {
    if label.chars().count() <= limit {
        label.to_string()
    } else {
        format!(
            "{}…",
            label
                .chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
}
impl View {
    pub fn frame_report(&self) -> Option<String> {
        if let Some(lab) = &self.lab {
            return Some(lab.review.csv(Some(&lab.trial)));
        }
        if let Some(review) = &self.meter.review {
            return Some(review.csv(None));
        }
        self.meter.pin(1.).map(|r| r.csv(None))
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|v| v.1)
    }
    pub fn rect(&self, action: Action) -> Option<Rect> {
        self.hits.iter().find(|(_, a)| *a == action).map(|v| v.0)
    }
    pub fn tab(&mut self, forward: bool) {
        let n = self.hits.len();
        if n == 0 {
            return;
        }
        let pos = self.hits.iter().position(|(_, a)| Some(*a) == self.focus);
        let next = if forward {
            pos.map_or(0, |i| (i + 1) % n)
        } else {
            pos.map_or(n - 1, |i| (i + n - 1) % n)
        };
        self.focus = Some(self.hits[next].1);
    }
    fn register(&mut self, r: Rect, a: Action) {
        self.hits.push((r, a));
    }
    fn hot(&self, a: Action) -> bool {
        self.hover == Some(a) || self.pressed == Some(a)
    }
    pub fn show_page(&mut self, page: Page) {
        if self.page == Page::Settings && page == Page::Settings {
            self.settings_offset = 0.;
        }
        self.settings_grip = None;
        self.lab = None;
        self.policy_anchor = None;
        self.sheet = None;
        self.drag_seek = None;
        self.page = page;
        self.hover = None;
        self.focus = None;
        self.pressed = None;
        self.overlay = None;
        self.stop_demo();
        self.hits.clear();
    }
    pub fn set_hover(&mut self, action: Option<Action>) {
        self.hover = action;
        self.hover_since = action.map(|_| Instant::now());
    }
    pub fn draw(&mut self, c: &Canvas) {
        self.hits.clear();
        if ui::light() {
            c.fill(
                Rect(0., 0., self.layout.width, self.layout.height),
                0.,
                0xf4f5f9,
            );
        }
        self.sidebar(c);
        self.header(c);
        match self.page {
            _ if self.lab.is_some() => self.draw_lab(c),
            Page::Home => self.home(c),
            Page::Looks => self.looks(c),
            Page::Feedback => self.feedback(c),
            Page::About => self.about(c),
            Page::Lights => self.lights(c),
            Page::Sound => self.music(c),
            Page::Scenes => self.scenes(c),
            Page::Settings => self.settings(c),
            Page::Device => self.device(c),
        }
        if let Some(anchor) = self.policy_anchor {
            self.hits.clear();
            self.rule_list(c, anchor);
        } else {
            if self.sheet.is_some() {
                self.hits.clear();
                self.draw_sheet(c);
            }
            if self.overlay.is_some() {
                self.hits.clear();
                self.dialog(c);
            }
        }
        if let Some(r) = self.focus.and_then(|a| self.rect(a)) {
            c.stroke(r.inset(-2.), 8., ui::color(0xddd7ff, 0x6135af), 1.7);
        }
        if !self.notice.is_empty() {
            let (x, w) = self.layout.body();
            let tw = (ui::width(&self.notice, 14.) + 78.).clamp(208., w - 24.);
            let ty = self.layout.height - 68.;
            let left = x + (w - tw) / 2.;
            c.shade(Rect(left - 2., ty + 4., tw + 4., 46.), 12., 0x050509, 0.44);
            c.fill(Rect(left, ty, tw, 46.), 12., ui::color(0x333443, 0xffffff));
            c.stroke(
                Rect(left, ty, tw, 46.),
                12.,
                ui::color(0x4c5067, 0xc5cbd8),
                1.,
            );
            symbol(c, Icon::Info, left + 25., ty + 23., 19., ui::accent());
            c.text(
                Rect(left + 43., ty, tw - 54., 46.),
                &self.notice,
                14,
                false,
                ui::text(),
                Left,
            );
        }
    }
    pub fn modal(&self) -> bool {
        self.overlay.is_some() || self.sheet.is_some() || self.policy_anchor.is_some()
    }
    fn top_navigation(&mut self, c: &Canvas) {
        let width = self.layout.width;
        c.fill(Rect(0., 0., width, 56.), 0., ui::rail());
        divide(c, 0., 55., width);
        art::logo(c, 24., 12.);
        let step = ((width - 88.) / 9.).min(154.);
        let start = (width - 9. * step) * 0.5 + 23.;
        for (i, (page, icon, label)) in [
            (Page::Home, Icon::Home, t("首页", "Home")),
            (Page::Lights, Icon::Keyboard, t("灯效", "Lights")),
            (Page::Sound, Icon::Wave, t("音乐", "Music")),
            (Page::Scenes, Icon::Orbit, t("场景", "Scenes")),
            (Page::Feedback, Icon::Bolt, t("反馈", "Events")),
            (Page::Looks, Icon::Stack, t("搭配", "Looks")),
            (Page::Device, Icon::Shield, t("诊断", "Device")),
            (Page::Settings, Icon::Settings, t("设置", "Settings")),
            (Page::About, Icon::Info, t("关于", "About")),
        ]
        .into_iter()
        .enumerate()
        {
            let a = Action::Tab(page);
            let r = Rect(start + step * i as f32, 7., step - 4., 42.);
            let on = if self.lab.is_some() {
                page == Page::Sound
            } else {
                page == self.page
            };
            if on || self.hot(a) {
                c.fill(r, 8., if on { ui::selected() } else { ui::field() });
            }
            let col = if on {
                ui::accent()
            } else if self.hot(a) {
                ui::text()
            } else {
                ui::secondary()
            };
            let icon_width = if ui::en() && step < 116. { 0. } else { 23. };
            if icon_width > 0. {
                symbol(
                    c,
                    icon,
                    r.center().0 - ui::width(label, 13.) / 2. - 4.,
                    28.,
                    16.,
                    col,
                );
            }
            c.text(
                Rect(r.0 + icon_width, r.1, r.2 - icon_width, r.3),
                label,
                13,
                on,
                col,
                Center,
            );
            if page == Page::About && self.online.update.found() {
                c.dot(r.0 + r.2 - 7., r.1 + 6., 3., ui::green());
            }
            self.register(r, a);
        }
    }
    fn sidebar(&mut self, c: &Canvas) {
        if ui::top() {
            return self.top_navigation(c);
        }
        let rail = self.layout.rail();
        let h = self.layout.height;
        c.fill(Rect(0., 0., rail, h), 0., ui::rail());
        c.fill(
            Rect(rail - 1., 0., 1., h),
            0.,
            ui::color(0x2a2a34, 0xd9dce7),
        );
        art::logo(c, rail / 2. - 15., 20.);
        let nav = [
            (
                Page::Home,
                Icon::Home,
                crate::interface::label("首页", "Home"),
                70.,
            ),
            (
                Page::Lights,
                Icon::Keyboard,
                crate::interface::label("灯效", "Lights"),
                138.,
            ),
            (
                Page::Sound,
                Icon::Wave,
                crate::interface::label("音乐", "Music"),
                206.,
            ),
            (
                Page::Scenes,
                Icon::Orbit,
                crate::interface::label("场景", "Scenes"),
                274.,
            ),
            (
                Page::Feedback,
                Icon::Bolt,
                crate::interface::label("反馈", "Events"),
                342.,
            ),
            (
                Page::Looks,
                Icon::Stack,
                crate::interface::label("搭配", "Looks"),
                410.,
            ),
            (
                Page::Device,
                Icon::Shield,
                crate::interface::label("诊断", "Device"),
                493.,
            ),
            (
                Page::Settings,
                Icon::Settings,
                crate::interface::label("设置", "Settings"),
                h - 149.,
            ),
            (
                Page::About,
                Icon::Info,
                crate::interface::label("关于", "About"),
                h - 81.,
            ),
        ];
        divide(c, rail / 2. - 20., 481., 40.);
        for (page, icon, label, y) in nav {
            let a = Action::Tab(page);
            let selected = if self.lab.is_some() {
                page == Page::Sound
            } else {
                self.page == page
            };
            let r = Rect(11., y, rail - 22., 60.);
            if selected || self.hot(a) {
                c.fill(
                    r,
                    11.,
                    if selected {
                        ui::color(0x342b47, 0xdfd7f9)
                    } else {
                        ui::field()
                    },
                );
            }
            let ink = if selected {
                ui::color(0xc5aeff, 0x603bb7)
            } else if self.hot(a) {
                ui::text()
            } else {
                ui::color(0xacacbd, 0x535b6f)
            };
            symbol(c, icon, rail / 2., y + 20., 21., ink);
            if page == Page::About && self.online.update.found() {
                c.dot(rail / 2. + 13., y + 10., 3.5, ui::green());
            }
            c.text(
                Rect(3., y + 34., rail - 6., 21.),
                label,
                12,
                selected,
                ink,
                Center,
            );
            self.register(r, a);
        }
    }
    fn header(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let right = x + w;
        let y = self.layout.top() + 42.;
        let p = &self.profile.lights;
        let title = match self.page {
            _ if self.lab.is_some() => crate::interface::label("对比调校", "Compare"),
            Page::Home => match self.status.out.scene {
                Scene::Listening if !p.rhythm => {
                    crate::interface::label("日常灯效", "Daily lighting")
                }
                Scene::Listening if self.status.out.quiet => {
                    crate::interface::label("暂无声音", "Quiet")
                }
                Scene::Listening => crate::interface::label("正在律动", "Music active"),
                Scene::Off if p.enabled => crate::interface::label("亮度为零", "Brightness 0%"),
                Scene::Off => crate::interface::label("键盘灯已关闭", "Lights off"),
                Scene::Idle => crate::interface::label("空闲关灯", "Idle"),
                Scene::Focus => crate::interface::label("专注常亮", "Focus"),
                _ => crate::interface::label("日常灯效", "Daily lighting"),
            },
            Page::Lights => crate::interface::label("灯效设置", "Lighting"),
            Page::Sound => crate::interface::label("音乐模式", "Music mode"),
            Page::Scenes => crate::interface::label("场景", "Scenes"),
            Page::Feedback => crate::interface::label("事件反馈", "Events"),
            Page::Looks => crate::interface::label("我的搭配", "Saved looks"),
            Page::Settings => crate::interface::label("设置", "Settings"),
            Page::About => crate::interface::label("关于 Klyra", "About Klyra"),
            Page::Device => crate::interface::label("设备诊断", "Diagnostics"),
        };
        c.text(
            Rect(x, y - 26., 245., 52.),
            title,
            27,
            true,
            ui::text(),
            Left,
        );
        if self.page == Page::Settings || self.page == Page::About {
            let (label, ink) = self.status.device_label();
            let r = Rect(right - 186., y - 17., 186., 34.);
            if self.hot(Action::Jump(Page::Device)) {
                c.fill(r, 8., ui::field());
            }
            c.dot(right - ui::width(label, 13.) - 23., y, 3.4, ink);
            c.text(
                Rect(right - 178., y - 15., 168., 30.),
                label,
                13,
                false,
                ui::secondary(),
                Right,
            );
            self.register(r, Action::Jump(Page::Device));
            return;
        }
        if self.page == Page::Home && self.lab.is_none() {
            let label = self.source_name();
            let px = x + ui::width(title, 27.) + 22.;
            let tw = (ui::width(&label, 13.) + 64.)
                .clamp(122., 238.)
                .min(right - px - 486.);
            if tw > 80. {
                let r = Rect(px, y - 15., tw, 31.);
                c.fill(
                    r,
                    8.,
                    if self.hot(Action::ModeSource) {
                        ui::hover()
                    } else {
                        ui::color(0x221f2c, 0xf2eefb)
                    },
                );
                c.stroke(r, 8., ui::color(0x3a3448, 0xdcd4f3), 1.);
                symbol(c, Icon::Sound, px + 17., y, 16., ui::accent());
                c.text(
                    Rect(px + 32., y - 16., tw - 54., 32.),
                    &short(&label, 20),
                    13,
                    false,
                    ui::color(0xcfc2e3, 0x563c88),
                    Left,
                );
                symbol(c, Icon::Down, px + tw - 14., y, 14., ui::secondary());
                self.register(r, Action::ModeSource);
            }
        }
        let (label, ink) = self.status.device_label();
        let device = Rect(right - 404., y - 17., 118., 34.);
        if self.hot(Action::Jump(Page::Device)) {
            c.fill(device, 8., ui::field())
        }
        c.dot(device.0 + 12., y, 3.5, ink);
        c.text(
            Rect(device.0 + 22., y - 17., 94., 34.),
            if self.dirty {
                crate::interface::label("正在保存", "Saving")
            } else if self.temporary {
                crate::interface::label("临时预览", "Preview")
            } else {
                label
            },
            13,
            false,
            ui::secondary(),
            Left,
        );
        self.register(device, Action::Jump(Page::Device));
        for (a, px, icon, enabled) in [
            (Action::Undo, right - 477., Icon::Back, self.undo),
            (Action::Redo, right - 439., Icon::Restore, self.redo),
        ] {
            if enabled && self.lab.is_none() {
                self.icon_action(c, Rect(px, y - 16., 32., 32.), icon, a, 17.);
            }
        }
        c.text(
            Rect(right - 280., y - 20., 78., 40.),
            crate::interface::label("音乐模式", "Music mode"),
            14,
            false,
            ui::text(),
            Center,
        );
        self.switch(
            c,
            right - 175.,
            y,
            Action::Sound,
            self.profile.lights.rhythm,
        );
        c.fill(Rect(right - 128., y - 10., 1., 20.), 0., ui::divider());
        c.text(
            Rect(right - 115., y - 20., 60., 40.),
            crate::interface::label("键盘灯", "Lights"),
            14,
            false,
            ui::text(),
            Center,
        );
        self.switch(
            c,
            right - 22.,
            y,
            Action::Power,
            self.profile.lights.enabled,
        );
    }
    fn icon_action(&mut self, c: &Canvas, r: Rect, icon: Icon, action: Action, size: f32) {
        if self.hot(action) {
            c.fill(r, 7., ui::hover())
        }
        symbol(
            c,
            icon,
            r.center().0,
            r.center().1,
            size,
            if self.hot(action) {
                ui::text()
            } else {
                ui::secondary()
            },
        );
        self.register(r, action);
    }
    fn switch(&mut self, c: &Canvas, x: f32, y: f32, a: Action, on: bool) {
        let r = Rect(x - 26., y - 19., 52., 38.);
        let col = match (on, self.hot(a)) {
            (true, true) => ui::color(0xd3cbff, 0x5632a7),
            (true, _) => ui::accent(),
            (false, true) => ui::color(0x626678, 0x7d879e),
            _ => ui::color(0x414552, 0x99a1b4),
        };
        c.fill(Rect(x - 21., y - 11.5, 42., 23.), 11.5, col);
        c.dot(
            x + if on { 9.5 } else { -9.5 },
            y,
            if self.pressed == Some(a) { 7.7 } else { 8.5 },
            if on {
                ui::color(0x262138, 0xffffff)
            } else {
                ui::color(0xf0f1f7, 0xffffff)
            },
        );
        self.register(r, a);
    }
    fn button(
        &mut self,
        c: &Canvas,
        r: Rect,
        caption: &str,
        a: Action,
        icon: Option<Icon>,
        strong: bool,
    ) {
        let hot = self.hot(a);
        let color = if strong {
            ui::color(0x201c31, 0xffffff)
        } else if hot {
            ui::text()
        } else {
            ui::color(0xd4d6e4, 0x32394f)
        };
        c.fill(
            r,
            8.,
            if strong {
                if hot {
                    ui::color(0xd5ceff, 0x5129a9)
                } else {
                    ui::accent()
                }
            } else if hot {
                ui::hover()
            } else {
                ui::field()
            },
        );
        let off = if let Some(icon) = icon.filter(|_| ui::width(caption, 14.) + 33. < r.2) {
            let group_width = ui::width(caption, 14.) + 24.;
            symbol(
                c,
                icon,
                r.0 + (r.2 - group_width) / 2. + 8.,
                r.center().1,
                16.,
                color,
            );
            24.
        } else {
            0.
        };
        c.text(
            Rect(r.0 + off, r.1, r.2 - off, r.3),
            caption,
            14,
            strong,
            color,
            Center,
        );
        self.register(r, a);
    }
    fn select(&mut self, c: &Canvas, r: Rect, caption: &str, a: Action) {
        c.fill(
            r,
            8.,
            if self.hot(a) {
                ui::hover()
            } else {
                ui::field()
            },
        );
        c.stroke(
            r,
            8.,
            if self.hot(a) {
                ui::accent()
            } else {
                ui::color(0x363946, 0xd9dce7)
            },
            1.,
        );
        c.text(
            Rect(r.0 + 15., r.1, r.2 - 58., r.3),
            &ui::fit(caption, r.2 - 52., 14.),
            14,
            false,
            ui::text(),
            Left,
        );
        symbol(
            c,
            Icon::Down,
            r.0 + r.2 - 19.,
            r.center().1,
            16.,
            ui::secondary(),
        );
        self.register(r, a);
    }
    fn segment(&mut self, c: &Canvas, r: Rect, items: &[(&str, Action)], selected: Action) {
        c.fill(r, 9., ui::color(0x14151c, 0xe9ebf1));
        let w = (r.2 - 6.) / items.len() as f32;
        for (i, (label, a)) in items.iter().enumerate() {
            let area = Rect(r.0 + 3. + i as f32 * w, r.1 + 3., w - 0.2, r.3 - 6.);
            let on = *a == selected;
            if on || self.hot(*a) {
                c.fill(area, 7., if on { ui::selected() } else { ui::field() });
            }
            c.text(
                area,
                label,
                14,
                on,
                if on { ui::accent() } else { ui::secondary() },
                Center,
            );
            self.register(area, *a);
        }
    }
}

fn section(c: &Canvas, x: f32, y: f32, title: &str) {
    c.text(Rect(x, y, 355., 32.), title, 17, true, ui::text(), Left);
}
fn caption(c: &Canvas, x: f32, y: f32, w: f32, title: &str, detail: &str) {
    c.text(Rect(x, y - 25., w, 26.), title, 15, true, ui::text(), Left);
    c.text(
        Rect(x, y + 2., w, 24.),
        detail,
        13,
        false,
        ui::secondary(),
        Left,
    );
}
fn divide(c: &Canvas, x: f32, y: f32, w: f32) {
    c.line((x, y + 0.5), (x + w, y + 0.5), ui::divider(), 1.);
}
fn panel(c: &Canvas, r: Rect) {
    c.fill(r, 14., ui::panel());
    c.stroke(r, 14., ui::color(0x292b36, 0xdce1ed), 1.);
}
fn badge(c: &Canvas, x: f32, y: f32, icon: Icon, color: u32) {
    c.fill(
        Rect(x, y - 19., 38., 38.),
        10.,
        mix(ui::panel(), color, 0.12),
    );
    symbol(c, icon, x + 19., y, 21., color);
}
fn check(c: &Canvas, x: f32, y: f32, col: u32) {
    symbol(c, Icon::Check, x, y, 15., col);
}
