//! Windows shell. No window callbacks or locks on the audio thread.
mod actions;
mod input;
use crate::{
    app_icon, bridge,
    commands::{self, Intent, Menus},
    device,
    paint::Canvas,
    profile::{Profile, Store},
    runtime::{Mode, Runtime},
    view::{self, Action, Layout, Page, View, BG, HEIGHT, WIDTH},
    Outcome,
};
use clevo_engine::flow::{Context, Controller, Scene};
use input::{Changes, Editor};
use std::{
    cell::RefCell,
    env,
    mem::size_of,
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW, WinRT::*},
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::*,
            Input::{KeyboardAndMouse::*, *},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

pub(crate) const CLASS: PCWSTR = w!("ClevoLightingFlow.Window.1");
pub(crate) const PREVIEW_CLASS: PCWSTR = w!("ClevoLightingFlow.Preview.1");
fn class_name(mode: Mode) -> PCWSTR {
    if mode == Mode::Preview {
        PREVIEW_CLASS
    } else {
        CLASS
    }
}
const TRAY_MESSAGE: u32 = WM_APP + 11;
const OPEN: u32 = WM_APP + 12;
const MENU: u32 = WM_APP + 13;
// Setup posts this to the installed image's window before removing it.
// Unlike WM_CLOSE it always exits instead of hiding to the tray.
pub(crate) const EXIT: u32 = WM_APP + 14;
const PULSE: usize = 1;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(
    WS_OVERLAPPED.0
        | WS_CAPTION.0
        | WS_SYSMENU.0
        | WS_MINIMIZEBOX.0
        | WS_MAXIMIZEBOX.0
        | WS_THICKFRAME.0
        | WS_CLIPCHILDREN.0,
);

struct Desktop {
    hwnd: HWND,
    view: View,
    editor: Option<Editor>,
    changes: Changes,
    canvas: Canvas,
    runtime: Runtime,
    online: Option<crate::online::Client>,
    generation: u64,
    mode: Mode,
    store: Option<Store>,
    dirty: Option<Instant>,
    notice_until: Option<Instant>,
    tray: NOTIFYICONDATAW,
    taskbar_message: u32,
    scale: f32,
    hidden: bool,
    saved: Profile,
    last_tooltip: String,
    last_refresh: Instant,
    last_graphics: Instant,
    last_palette: Option<usize>,
    hidden_by_other: bool,
    pending_redraw: bool,
}

thread_local! {static APP:RefCell<Option<Desktop>>=const {RefCell::new(None)};}

fn keyboard_events(hwnd: HWND, on: bool) -> windows::core::Result<()> {
    // WM_INPUT is used as an activity bit. We never request the key data.
    unsafe {
        RegisterRawInputDevices(
            &[RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 6,
                dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
                hwndTarget: if on { hwnd } else { HWND::default() },
            }],
            size_of::<RAWINPUTDEVICE>() as u32,
        )
    }
}
fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}
fn coords(l: LPARAM, scale: f32) -> (f32, f32) {
    (
        (l.0 as i16) as f32 / scale,
        ((l.0 >> 16) as i16) as f32 / scale,
    )
}
fn update_window(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn fit(work: RECT, dpi: u32) -> (i32, i32, f32) {
    let mut borders = RECT::default();
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut borders, STYLE, false, WINDOW_EX_STYLE(0), dpi);
    }
    let (bw, bh) = (borders.right - borders.left, borders.bottom - borders.top);
    // The interface scale is the density the design is drawn at. The layout
    // never shows less than the design, so a larger interface needs a larger
    // window; a small screen still shrinks it to fit.
    let scale = (dpi as f32 / 96. * crate::interface::scale())
        .min((work.right - work.left - bw - 12) as f32 / WIDTH as f32)
        .min((work.bottom - work.top - bh - 12) as f32 / HEIGHT as f32)
        .max(0.4);
    (
        (WIDTH as f32 * scale).round() as i32 + bw,
        (HEIGHT as f32 * scale).round() as i32 + bh,
        scale,
    )
}
fn work_area(hwnd: HWND) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = if hwnd.is_invalid() {
            MonitorFromPoint(cursor(), MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcWork
}

impl Desktop {
    fn apply_appearance(&mut self) {
        self.view.interface.activate();
        unsafe {
            let dark = i32::from(!crate::interface::light());
            let title = crate::interface::color(0x171211, 0xf9f5f4);
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                std::ptr::from_ref(&dark).cast(),
                4,
            );
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CAPTION_COLOR,
                std::ptr::from_ref(&title).cast(),
                4,
            );
        }
        update_window(self.hwnd);
    }
    // The layout always shows the whole design, so the interface scale sets
    // the window size. Keep the window's centre and stay inside the work area.
    fn zoom(&mut self) {
        unsafe {
            let work = work_area(self.hwnd);
            let (width, height, _) = fit(work, GetDpiForWindow(self.hwnd));
            if IsZoomed(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let mut rect = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut rect);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                ((rect.left + rect.right - width) / 2).max(work.left),
                ((rect.top + rect.bottom - height) / 2).max(work.top),
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    fn notice(&mut self, text: impl Into<String>) {
        self.view.notice = text.into();
        self.notice_until = Some(Instant::now() + Duration::from_secs(4));
        update_window(self.hwnd);
    }
    fn save(&mut self) {
        if let Some(store) = &self.store {
            if store.save(&self.view.profile).is_err() {
                self.dirty = Some(Instant::now() + Duration::from_secs(5));
                self.notice(crate::interface::label(
                    "保存失败，正在重试",
                    "Could not save. Retrying…",
                ));
                return;
            }
        }
        self.saved = self.view.profile.clone();
        self.dirty = None;
        self.view.dirty = false;
        update_window(self.hwnd);
    }
    fn edited(&mut self, before: Profile) {
        self.render_changes(before, true);
    }
    fn show(&mut self, visible: bool) {
        if !visible {
            self.finish_edit();
            self.view.stop_demo();
            if self.view.is_sources() {
                self.runtime.watch_apps(false)
            }
        }
        self.hidden = !visible;
        if !visible && self.dirty.is_some() {
            self.save();
        }
        unsafe {
            let _ = SetTimer(self.hwnd, PULSE, if visible { 25 } else { 800 }, None);
            let _ = ShowWindow(self.hwnd, if visible { SW_RESTORE } else { SW_HIDE });
            if visible {
                let _ = SetForegroundWindow(self.hwnd);
                if self.view.is_sources() {
                    self.runtime.watch_apps(true)
                }
                self.refresh();
                update_window(self.hwnd);
            }
        }
    }
    fn refresh(&mut self) {
        let now = Instant::now();
        if let Some(client) = &mut self.online {
            if client.poll(now, &mut self.view.online) && !self.hidden {
                update_window(self.hwnd);
            }
        }
        if self.dirty.is_some_and(|deadline| now >= deadline) {
            self.save();
        }
        if self.notice_until.is_some_and(|deadline| now >= deadline) {
            self.notice_until = None;
            self.view.notice.clear();
            update_window(self.hwnd);
        }
        let visible = !self.hidden && !unsafe { IsIconic(self.hwnd) }.as_bool();
        let obscured = visible && self.canvas.occluded();
        let mut redraw = self.hidden_by_other && !obscured;
        self.hidden_by_other = obscured;
        if let Some(snapshot) = self.runtime.snapshot(self.generation) {
            self.generation = snapshot.generation;
            let old = &self.view.status;
            let s = &snapshot.status;
            let failure = s.media_error != old.media_error;
            let art_changed = !std::sync::Arc::ptr_eq(&s.art.pixels, &old.art.pixels);
            if visible && art_changed && self.view.palette_open() && self.view.overlay.is_none() {
                update_window(self.hwnd)
            }
            let refreshed = !std::sync::Arc::ptr_eq(&old.apps, &s.apps);
            redraw |= old.device != s.device
                || old.out.quiet != s.out.quiet
                || (refreshed && self.view.is_sources())
                || old.out.scene != s.out.scene
                || old.source != s.source
                || old.notification_denied != s.notification_denied
                || old.minute != s.minute
                || old.out.night != s.out.night
                || (matches!(
                    self.view.page,
                    Page::Home | Page::Lights | Page::Device | Page::Sound | Page::Feedback
                ) && s.out.rgb != old.out.rgb)
                || (self.view.page == Page::Device && old.idle != s.idle)
                || (matches!(self.view.page, Page::Sound | Page::Home)
                    && (old.track != s.track
                        || old.artist != s.artist
                        || old.cover != s.cover
                        || old.transport != s.transport
                        || refreshed));
            self.view.status = snapshot.status;
            if failure {
                self.notice(crate::interface::label(
                    "播放器暂不支持此操作",
                    "Playback control unavailable.",
                ));
            }
            if refreshed && self.view.is_sources() {
                self.view.refresh_sheet();
            }
        }
        if visible && !obscured && self.view.overlay.is_none() {
            let showing = self.view.sheet.is_none() || self.view.zoomed();
            if showing && matches!(self.view.page, Page::Sound | Page::Home) {
                let id = self.view.meter.live.source;
                let changed = self.runtime.read_history(&mut self.view.meter.live);
                if self.view.meter.live.source != id {
                    self.view.meter.reset_source();
                }
                redraw |= changed
                    && self.view.demo.is_none()
                    && self.view.lab.is_none()
                    && (self.view.page == Page::Sound
                        || self.view.status.out.scene == Scene::Listening);
            }
            let preview = self.view.sequence_frame();
            if preview != self.last_palette {
                self.last_palette = preview;
                if preview.is_some() {
                    update_window(self.hwnd);
                }
            }
            let frame_interval = if self.view.is_sources() {
                220
            } else if self.view.lab.is_some()
                || self.view.demo.is_some()
                || self.view.daily_motion()
                || self.view.status.out.scene == Scene::Listening
                    && (!self.view.status.out.quiet
                        || (self.view.page == Page::Home && self.view.visual.easing()))
            {
                if self.view.software_surface {
                    24
                } else {
                    0
                }
            } else if self.view.software_surface {
                80
            } else {
                49
            };
            let animate = showing && self.view.animate(now);
            self.pending_redraw |= redraw || animate;
            if self.pending_redraw
                && (showing || self.view.is_sources())
                && now.duration_since(self.last_graphics) >= Duration::from_millis(frame_interval)
            {
                self.pending_redraw = false;
                self.last_graphics = now;
                update_window(self.hwnd);
            }
        }
        if self.last_refresh.elapsed() >= Duration::from_millis(800) {
            self.last_refresh = now;
            let info = &self.view.status;
            let scene = match info.out.scene {
                Scene::Off => crate::interface::label("已关闭", "Off"),
                Scene::Idle => crate::interface::label("空闲关灯", "Idle"),
                Scene::Focus => crate::interface::label("专注常亮", "Focus"),
                Scene::Listening if info.out.quiet => crate::interface::label("暂无声音", "Quiet"),
                Scene::Listening => crate::interface::label("随声律动", "Music"),
                Scene::Returning => crate::interface::label("恢复日常", "Returning"),
                Scene::Daily => view::rest_name(self.view.profile.lights.rest),
            };
            let dest = match info.device {
                view::Device::Service => crate::interface::label("键盘服务", "Keyboard service"),
                view::Device::Direct => crate::interface::label("直连", "Direct"),
                _ => crate::interface::label("仅预览", "Preview"),
            };
            let text = format!("Klyra · {scene} · {}% · {dest}", info.out.limit);
            if text != self.last_tooltip {
                self.last_tooltip = text;
                self.tray.szTip.fill(0);
                for (out, ch) in self
                    .tray
                    .szTip
                    .iter_mut()
                    .zip(self.last_tooltip.encode_utf16())
                {
                    *out = ch;
                }
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &self.tray);
                }
            }
        }
    }
    fn level(&mut self, level: u32) {
        if self.view.profile.lights.brightness == level {
            return;
        }
        let before = self.view.profile.clone();
        self.view.profile.lights.brightness = level.min(100);
        self.edited(before);
    }
    // Save first. Unsaved edits still ask, whether the request came from the
    // tray menu, WM_CLOSE or setup.
    fn quit(&mut self) {
        if self.dirty.is_some() {
            self.save();
        }
        if self.dirty.is_some() {
            let leave = unsafe {
                MessageBoxW(
                    self.hwnd,
                    if crate::interface::en() {
                        w!("Unsaved changes will be lost. Quit anyway?")
                    } else {
                        w!("修改未保存，仍要退出吗？")
                    },
                    if crate::interface::en() {
                        w!("Unsaved settings")
                    } else {
                        w!("设置未保存")
                    },
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                )
            };
            if leave != IDYES {
                self.show(true);
                return;
            }
            self.dirty = None;
        }
        unsafe {
            PostQuitMessage(0);
        }
    }
    fn toggle_startup(&mut self) {
        if self.mode == Mode::Preview {
            return;
        }
        let enable = !commands::startup();
        if commands::set_startup(enable, self.mode).is_err() {
            self.notice(crate::interface::label(
                "无法修改登录启动设置",
                "Could not change startup settings.",
            ))
        } else {
            self.view.startup = enable;
            self.notice(if enable {
                crate::interface::label("已开启登录启动", "Start at sign-in enabled")
            } else {
                crate::interface::label("已关闭登录启动", "Start at sign-in disabled")
            })
        }
    }
    fn invoke(&mut self, action: Option<Action>, pos: POINT) {
        let before = self.view.profile.clone();
        let result = if let Some(intent) = action.and_then(|a| self.handle_action(a)) {
            Ok(intent)
        } else {
            Menus {
                hwnd: self.hwnd,
                view: &mut self.view,
                mode: self.mode,
            }
            .run(action, pos)
        };
        match result {
            Ok(Intent::Quit) => self.quit(),
            Ok(Intent::Open(a)) => {
                if matches!(a, Action::Look(_)) && !self.view.modal() {
                    if let Action::Look(i) = a {
                        if let Some(look) = self.view.profile.looks.get(i) {
                            let name = look.name.clone();
                            look.apply(&mut self.view.profile.lights);
                            if !self.hidden {
                                self.notice(crate::local_fmt!(
                                    "已应用「{name}」",
                                    "Applied “{name}”"
                                ));
                            }
                        }
                    }
                } else {
                    self.show(true);
                    if self.view.modal() {
                        self.notice(crate::interface::label(
                            "请先完成当前操作",
                            "Finish the open dialog first.",
                        ));
                    } else if a == Action::CheckUpdate {
                        self.view.show_page(Page::About);
                        if !self.view.online.update.found() {
                            self.online_action(a);
                        }
                    } else {
                        if self.view.lab.is_some() && !matches!(a, Action::Tab(_)) {
                            self.view.show_page(Page::Sound);
                        }
                        if self.handle_action(a).is_none() {
                            commands::simple(&mut self.view, a);
                        }
                    }
                }
            }
            Ok(Intent::Show) => self.show(true),
            Ok(Intent::Hide) => self.show(false),
            Ok(Intent::Restore) => {
                let answer = unsafe {
                    MessageBoxW(
                        self.hwnd,
                        if crate::interface::en() {
                            w!("Reset lighting, source and rules? Saved looks, palettes and app preferences will be kept.")
                        } else {
                            w!("重置灯光、音源和场景？\n\n保留已存搭配、色序和本机偏好。")
                        },
                        if crate::interface::en() {
                            w!("Reset lighting")
                        } else {
                            w!("恢复默认设置")
                        },
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    )
                };
                if answer == IDYES {
                    self.view.profile = Profile {
                        looks: std::mem::take(&mut self.view.profile.looks),
                        palettes: std::mem::take(&mut self.view.profile.palettes),
                        ..Default::default()
                    };
                }
            }
            Ok(Intent::ToggleStartup) => self.toggle_startup(),
            Ok(Intent::Info) => self.view.open(view::Overlay::Guide),
            Ok(Intent::Legacy) => {
                if env::current_exe()
                    .and_then(|exe| Command::new(exe).arg("--legacy").spawn())
                    .is_err()
                {
                    self.notice(crate::interface::label(
                        "无法打开旧版快捷控制",
                        "Cannot open Classic controls",
                    ))
                } else {
                    self.notice(crate::interface::label(
                        "请在托盘查看原版快捷控制",
                        "Classic controls are in the tray",
                    ));
                }
            }
            Err(_) => self.notice(crate::interface::label(
                "无法打开此菜单，请重试",
                "Could not open the menu. Try again.",
            )),
            _ => {}
        }
        self.view.pressed = None;
        self.render_changes(before, !matches!(action, Some(Action::Undo | Action::Redo)));
    }
    fn keyboard(&mut self, v: u16, repeat: bool) {
        let key = VIRTUAL_KEY(v);
        if repeat && !matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
            return;
        }
        let control = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        if control && !self.view.modal() {
            let shortcut = match key {
                VK_Z => Some(Action::Undo),
                VK_Y => Some(Action::Redo),
                VK_S => Some(Action::SaveLook),
                VK_1 => Some(Action::Tab(Page::Lights)),
                VK_2 => Some(Action::Tab(Page::Sound)),
                VK_3 => Some(Action::Tab(Page::Scenes)),
                VK_4 => Some(Action::Tab(Page::Settings)),
                _ => None,
            };
            if let Some(a) = shortcut {
                self.invoke(Some(a), cursor());
                return;
            }
        }
        match key {
            VK_PRIOR | VK_NEXT | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT
                if matches!(self.view.overlay, Some(view::Overlay::Licenses(..))) =>
            {
                self.view.popup_action(Action::LicensePage(matches!(
                    key,
                    VK_NEXT | VK_DOWN | VK_RIGHT
                )));
            }
            VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_UP | VK_DOWN
                if self.view.page == Page::Settings && !self.view.modal() =>
            {
                let page = self.view.settings_page();
                let max = self.view.settings_limit();
                let delta = match key {
                    VK_HOME => -max,
                    VK_END => max,
                    VK_PRIOR => -page,
                    VK_NEXT => page,
                    VK_UP => -67.,
                    _ => 67.,
                };
                self.view.scroll_settings(delta);
            }
            VK_TAB => {
                let forward = unsafe { GetKeyState(VK_SHIFT.0 as i32) >= 0 };
                self.view.tab(forward);
            }
            VK_ESCAPE if self.view.policy_menu_open() => {
                self.view.policy_change(Action::Cancel);
            }
            VK_ESCAPE if matches!(self.view.overlay, Some(view::Overlay::Welcome(_))) => {
                self.invoke(Some(Action::Close), cursor())
            }
            VK_ESCAPE if self.view.overlay.is_some() => {
                self.finish_edit();
                self.view.dismiss();
            }
            VK_ESCAPE if self.view.sheet.is_some() => self.invoke(Some(Action::Cancel), cursor()),
            VK_ESCAPE if self.view.lab.is_some() => self.invoke(Some(Action::CancelTune), cursor()),
            VK_ESCAPE if self.view.meter.review.is_some() => {
                self.view.meter.review = None;
            }
            VK_ESCAPE if self.view.demo.is_some() => self.view.stop_demo(),
            VK_ESCAPE => self.show(false),
            VK_SPACE
                if self.view.lab.is_some() && !self.view.modal() && self.view.focus.is_none() =>
            {
                self.invoke(Some(Action::LabPlay), cursor())
            }
            VK_SPACE | VK_RETURN => {
                if let Some(action) = self.view.focus {
                    if action != Action::Level {
                        let mut pos = self
                            .view
                            .hits
                            .iter()
                            .find(|(_, a)| *a == action)
                            .map(|(r, _)| POINT {
                                x: (r.0 * self.scale) as i32,
                                y: ((r.1 + r.3) * self.scale) as i32,
                            })
                            .unwrap_or_default();
                        unsafe {
                            let _ = ClientToScreen(self.hwnd, &mut pos);
                        }
                        self.invoke(Some(action), pos);
                    }
                }
            }
            VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN | VK_HOME | VK_END => {
                let forward = matches!(key, VK_DOWN | VK_RIGHT | VK_END);
                if self.view.lab.is_some()
                    && self.view.overlay.is_none()
                    && (self.view.focus.is_none()
                        || matches!(
                            self.view.focus,
                            Some(Action::History | Action::Floor | Action::Tail)
                        ))
                {
                    self.view.tune_step(
                        self.view.focus.unwrap_or(Action::History),
                        forward,
                        control,
                    );
                } else if (self.view.focus == Some(Action::History)
                    || (self.view.meter.review.is_some()
                        && matches!(self.view.page, Page::Home | Page::Sound)
                        && self.view.focus.is_none()))
                    && !self.view.modal()
                {
                    self.view.meter.step(forward, control);
                } else if matches!(self.view.focus, Some(Action::PickHue | Action::PickSv)) {
                    let action = self.view.focus.unwrap();
                    if let (Some(r), Some(view::Overlay::Color(p))) =
                        (self.view.rect(action), self.view.overlay.as_ref())
                    {
                        let step = if forward { 1. } else { -1. };
                        let x = if action == Action::PickHue {
                            p.h * r.2 + step
                        } else {
                            p.s * r.2
                                + if matches!(key, VK_LEFT | VK_RIGHT) {
                                    step
                                } else {
                                    0.
                                }
                        };
                        let y = (1. - p.v) * r.3
                            + if matches!(key, VK_UP | VK_DOWN) {
                                step
                            } else {
                                0.
                            };
                        self.view.drag_picker(action, r.0 + x, r.1 + y);
                    }
                } else if matches!(self.view.focus, Some(Action::Floor | Action::Tail))
                    && !self.view.modal()
                {
                    let old = self.view.profile.clone();
                    self.view.music_tune_step(self.view.focus.unwrap(), forward);
                    self.edited(old);
                } else if self.view.focus == Some(Action::Split) {
                    let before = self.view.profile.clone();
                    self.view.profile.split_percent = (before.split_percent as i16
                        + if forward { 2 } else { -2 })
                    .clamp(39, 62) as u8;
                    self.edited(before);
                } else if self.view.focus == Some(Action::Seek) {
                    let t = &self.view.status.transport;
                    let pos = if forward {
                        t.position().saturating_add(5000).min(t.duration_ms)
                    } else {
                        t.position().saturating_sub(5000)
                    };
                    self.runtime
                        .transport(&t.owner, crate::media::Command::Seek(pos));
                } else if self.view.focus == Some(Action::Level) {
                    let level = self.view.profile.lights.brightness;
                    self.level(match key {
                        VK_HOME => 0,
                        VK_END => 100,
                        _ if forward => (level + 1).min(100),
                        _ => level.saturating_sub(1),
                    })
                } else {
                    self.view.tab(forward);
                }
            }
            _ => {}
        }
        update_window(self.hwnd);
    }
    fn drag_at(&mut self, x: f32, y: f32) {
        match self.view.pressed {
            Some(Action::SettingsScroll) => {
                self.view.scroll_grab(y);
                update_window(self.hwnd);
            }
            Some(Action::Level) => self.level(self.view.brightness_at(x)),
            Some(Action::Split) => {
                let before = self.view.profile.clone();
                self.view.split_at(x);
                self.edited(before);
            }
            Some(Action::Seek) => {
                if let Some(r) = self.view.rect(Action::Seek) {
                    self.view.drag_seek = Some(((x - r.0) / r.2).clamp(0., 1.));
                    update_window(self.hwnd);
                }
            }

            Some(a @ (Action::PickSv | Action::PickHue)) => {
                self.view.drag_picker(a, x, y);
                update_window(self.hwnd);
            }
            Some(a @ (Action::History | Action::Floor | Action::Tail))
                if self.view.lab.is_some() =>
            {
                self.view.tune_drag(a, x);
                self.view.focus = Some(a);
                update_window(self.hwnd);
            }
            Some(a @ (Action::Floor | Action::Tail)) => {
                let old = self.view.profile.clone();
                self.view.music_tune_drag(a, x);
                self.view.focus = Some(a);
                self.edited(old);
            }
            Some(Action::History) => {
                self.view.scrub(x);
                self.view.focus = Some(Action::History);
                update_window(self.hwnd);
            }
            _ => {}
        }
    }
    fn mouse(&mut self, msg: u32, l: LPARAM) {
        let (x, y) = coords(l, self.scale);
        let hit = self.view.hit(x, y);
        match msg {
            WM_MOUSEMOVE => {
                if self.view.palette_drag_move(x, y) {
                    update_window(self.hwnd);
                }
                if hit != self.view.hover {
                    self.view.set_hover(hit);
                    update_window(self.hwnd);
                }
                self.drag_at(x, y);
                unsafe {
                    let mut tracking = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut tracking);
                    if let Ok(cur) = LoadCursorW(
                        None,
                        if hit == Some(Action::Split) {
                            IDC_SIZEWE
                        } else if hit == Some(Action::Search) {
                            IDC_IBEAM
                        } else if hit.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        },
                    ) {
                        let _ = SetCursor(cur);
                    }
                }
            }
            WM_LBUTTONDOWN => {
                self.finish_edit();
                if self.view.policy_menu_open() && hit.is_none() {
                    self.view.policy_change(Action::Cancel);
                    update_window(self.hwnd);
                    return;
                }
                self.view.focus = None;
                self.view.pressed = hit;
                self.view.palette_drag_start(x, y);
                if matches!(
                    hit,
                    Some(Action::Level | Action::Split | Action::Floor | Action::Tail)
                ) && self.view.lab.is_none()
                {
                    self.changes.start_drag(&self.view.profile);
                }
                if hit.is_some() {
                    unsafe {
                        let _ = SetCapture(self.hwnd);
                    }
                }
                self.drag_at(x, y);
                update_window(self.hwnd);
            }
            WM_LBUTTONUP => {
                let pressed = self.view.pressed.take();
                let dragged = self.view.palette_pointer.take().is_some();
                self.view.palette_origin = None;
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.changes.finish_drag(&self.view.profile);
                self.changes.describe(&mut self.view);
                if let Some(start) = pressed {
                    self.view.palette_drop(start, hit);
                }
                self.view.palette_pointer = None;
                self.view.settings_grip = None;
                if pressed == Some(Action::Seek) {
                    if let Some(ratio) = self.view.drag_seek.take() {
                        let t = &self.view.status.transport;
                        self.runtime.transport(
                            &t.owner,
                            crate::media::Command::Seek((ratio * t.duration_ms as f32) as u64),
                        )
                    }
                }
                if !dragged
                    && pressed.is_some()
                    && pressed == hit
                    && !matches!(
                        hit,
                        Some(
                            Action::Level
                                | Action::Seek
                                | Action::Split
                                | Action::SettingsScroll
                                | Action::PickSv
                                | Action::PickHue
                                | Action::History
                                | Action::Floor
                                | Action::Tail
                        )
                    )
                {
                    self.invoke(hit, cursor());
                }
                update_window(self.hwnd);
            }
            _ => {}
        }
    }
    fn handle(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let hwnd = self.hwnd;
        unsafe {
            match msg {
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut paint);
                    let mut r = RECT::default();
                    let _ = GetClientRect(hwnd, &mut r);
                    if r.right > 0 && r.bottom > 0 {
                        (self.view.layout, self.scale) = Layout::fit(
                            r.right as f32,
                            r.bottom as f32,
                            GetDpiForWindow(hwnd) as f32,
                        );
                        let fitted = self.canvas.fit_bitmap(r.right, r.bottom);
                        if fitted.is_err()
                            || self
                                .canvas
                                .draw(dc, r.right, r.bottom, self.scale * 96., BG, |c| {
                                    self.view.draw(c)
                                })
                                .is_err()
                        {
                            if let Ok(canvas) = Canvas::for_window(hwnd, self.view.compat_draw) {
                                self.view.software_surface = canvas.software_surface();
                                self.canvas = canvas;
                                update_window(hwnd);
                            }
                        }
                    }
                    let _ = EndPaint(hwnd, &paint);
                }
                WM_ERASEBKGND => return Some(LRESULT(1)),
                WM_GETMINMAXINFO if l.0 != 0 => {
                    let limits = &mut *(l.0 as *mut MINMAXINFO);
                    let work = work_area(hwnd);
                    let dpi = GetDpiForWindow(hwnd) as f32 / 96.;
                    limits.ptMinTrackSize.x =
                        ((755. * dpi) as i32).min(work.right - work.left - 10);
                    limits.ptMinTrackSize.y =
                        ((618. * dpi) as i32).min(work.bottom - work.top - 10);
                    return Some(LRESULT(0));
                }
                WM_SETTINGCHANGE | WM_THEMECHANGED => self.apply_appearance(),
                WM_SIZE => {
                    self.view.policy_anchor = None;
                    self.finish_edit();
                    update_window(hwnd);
                }
                WM_CTLCOLOREDIT => {
                    if let Some(editor) = &self.editor {
                        let dc = HDC(w.0 as *mut _);
                        SetTextColor(dc, COLORREF(crate::interface::color(0xf8f3f2, 0x332320)));
                        SetBkColor(dc, COLORREF(crate::interface::color(0x1e1615, 0xfffaf9)));
                        return Some(LRESULT(editor.background.0 as isize));
                    }
                    return None;
                }
                WM_COMMAND if (w.0 >> 16) as u32 == EN_CHANGE => {
                    if let Some(editor) =
                        self.editor.as_ref().filter(|f| f.owns(HWND(l.0 as *mut _)))
                    {
                        self.view.text_changed(editor.action, editor.value());
                        update_window(hwnd);
                    }
                }
                WM_RBUTTONUP => {
                    let (x, y) = coords(l, self.scale);
                    if let Some(a) = self.view.hit(x, y) {
                        if self.view.palette_right_click(a) {
                            self.finish_edit();
                            update_window(hwnd);
                        } else if let Action::Look(i) = a {
                            self.invoke(Some(Action::LookMenu(i)), cursor());
                        }
                    }
                }
                WM_MOUSEWHEEL if matches!(self.view.overlay, Some(view::Overlay::Licenses(..))) => {
                    self.view
                        .popup_action(Action::LicensePage(((w.0 >> 16) as i16) < 0));
                    update_window(hwnd);
                }
                WM_MOUSEWHEEL if self.view.page == Page::Settings && !self.view.modal() => {
                    let delta = -((w.0 >> 16) as i16 as f32) * 1.1;
                    self.view.scroll_settings(delta);
                    update_window(hwnd);
                }
                WM_MOUSEWHEEL if self.view.is_sources() && self.view.overlay.is_none() => {
                    self.view
                        .sheet_action(Action::FilterPage(((w.0 >> 16) as i16) < 0));
                    update_window(hwnd);
                }
                WM_MOUSEWHEEL
                    if matches!(self.view.page, Page::Home | Page::Sound) && !self.view.modal() =>
                {
                    let mut point = cursor();
                    let _ = ScreenToClient(hwnd, &mut point);
                    if self
                        .view
                        .hit(point.x as f32 / self.scale, point.y as f32 / self.scale)
                        == Some(Action::History)
                    {
                        let forward = (w.0 >> 16) as i16 > 0;
                        if self.view.lab.is_some() {
                            self.view.tune_step(Action::History, forward, false);
                        } else {
                            self.view.meter.step(forward, false);
                        }
                        update_window(hwnd);
                    }
                }
                WM_DPICHANGED => {
                    let suggested = *(l.0 as *const RECT);
                    let mut info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let monitor = MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST);
                    let _ = GetMonitorInfoW(monitor, &mut info);
                    let a = info.rcWork;
                    let (width, height, _) = fit(a, (w.0 & 0xffff) as u32);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left.min(a.right - width).max(a.left),
                        suggested.top.min(a.bottom - height).max(a.top),
                        width,
                        height,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    update_window(hwnd);
                }
                WM_TIMER if w.0 == PULSE => self.refresh(),
                WM_KEYDOWN => self.keyboard(w.0 as u16, l.0 & (1 << 30) != 0),
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => self.mouse(msg, l),
                WM_MOUSELEAVE => {
                    self.view.hover = None;
                    update_window(hwnd);
                }
                WM_CAPTURECHANGED => {
                    self.view.palette_pointer = None;
                    self.view.palette_origin = None;
                    self.view.settings_grip = None;
                    self.view.drag_seek = None;
                    self.changes.finish_drag(&self.view.profile);
                    self.changes.describe(&mut self.view);
                    self.view.pressed = None;
                    update_window(hwnd);
                }
                WM_CLOSE if self.view.interface.tray => self.show(false),
                WM_CLOSE => self.invoke(Some(Action::Quit), cursor()),
                EXIT => self.quit(),
                WM_QUERYENDSESSION => {
                    if self.dirty.is_some() {
                        self.save();
                    }
                    return Some(LRESULT(isize::from(self.dirty.is_none())));
                }
                WM_ENDSESSION if w.0 != 0 => {
                    if self.dirty.is_some() {
                        self.save();
                    }
                    PostQuitMessage(0);
                }
                WM_DESTROY => PostQuitMessage(0),
                WM_INPUT => {
                    if self.view.profile.lights.typing {
                        self.runtime.key();
                    }
                    return None;
                }
                OPEN => self.show(true),
                MENU => self.invoke(None, cursor()),
                TRAY_MESSAGE => {
                    let command = match l.0 as u32 {
                        WM_LBUTTONUP => OPEN,
                        WM_RBUTTONUP => MENU,
                        _ => return None,
                    };
                    let _ = PostMessageW(hwnd, command, WPARAM(0), LPARAM(0));
                }
                _ if self.taskbar_message != 0 && msg == self.taskbar_message => {
                    let _ = Shell_NotifyIconW(NIM_ADD, &self.tray);
                }
                _ => return None,
            }
        }
        Some(LRESULT(0))
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        if self.dirty.is_some() {
            self.save();
        }
        unsafe {
            self.editor.take();
            let _ = KillTimer(self.hwnd, PULSE);
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.tray);
            let _ = DestroyWindow(self.hwnd);
            let _ = DestroyIcon(self.tray.hIcon);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Native menus and file pickers pump nested messages. Decline re-entry
    // instead of holding a mutable alias to a live window during a callback.
    let result = APP.with(|slot| {
        slot.try_borrow_mut()
            .ok()
            .and_then(|mut s| s.as_mut()?.handle(msg, w, l))
    });
    result.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
}

fn setup(mode: Mode, background: bool, render_override: Option<bool>) -> Outcome<Desktop> {
    let store =
        if mode == Mode::Preview {
            None
        } else {
            let store = Store::user()?;
            crate::data_paths::migrate(&store.local_dir()).map_err(|e| {
                crate::local_fmt!("无法迁移个人设置。请关闭占用设置文件的程序，再打开 Klyra。\n{e}",
                "Could not move your settings. Close apps using these files and reopen Klyra.\n{e}")
            })?;
            Some(store)
        };
    let interface = if cfg!(test) {
        crate::interface::Preferences {
            language: crate::interface::Language::Chinese,
            ..Default::default()
        }
    } else {
        crate::interface::native()
    };
    interface.activate();
    let mut invalid = false;
    let (profile, recovered) = if let Some(s) = &store {
        match s.load() {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                invalid = true;
                let mut safe = Profile::default();
                safe.lights.enabled = false;
                safe.lights.rhythm = false;
                (safe, false)
            }
            Err(e) => return Err(e.into()),
        }
    } else {
        (Profile::default(), false)
    };
    let compatibility =
        render_override.unwrap_or_else(|| Store::user().is_ok_and(|s| s.compatibility()));
    let mut view = View {
        compat_draw: compatibility,
        profile: profile.clone(),
        page: interface.start.page(),
        interface,
        ..Default::default()
    };
    view.status.out =
        Controller::default().tick(&profile.lights, Context::default(), Some(0.), 20.);
    view.temporary = mode == Mode::Preview;
    view.startup = !view.temporary && commands::startup();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icon = app_icon()?;
        let class = WNDCLASSW {
            hInstance: instance.into(),
            lpszClassName: class_name(mode),
            lpfnWndProc: Some(proc),
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        let a = work_area(HWND::default());
        let (width, height, _) = fit(a, GetDpiForSystem());
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name(mode),
            w!("Klyra"),
            STYLE,
            (a.left + a.right - width) / 2,
            (a.top + a.bottom - height) / 2,
            width,
            height,
            None,
            None,
            instance,
            None,
        )?;
        let (width, height, scale) = fit(a, GetDpiForWindow(hwnd));
        let _ = SetWindowPos(
            hwnd,
            None,
            (a.left + a.right - width) / 2,
            (a.top + a.bottom - height) / 2,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&1i32).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            std::ptr::from_ref(&0x171211u32).cast(),
            4,
        );
        let canvas = Canvas::for_window(hwnd, compatibility || cfg!(test))?;
        view.software_surface = canvas.software_surface();
        if let (Some(store), Some(on)) = (&store, render_override) {
            store.set_compatibility(on)?;
        }
        let mut tray = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_MESSAGE,
            hIcon: icon,
            ..Default::default()
        };
        for (out, value) in tray.szTip.iter_mut().zip("Klyra".encode_utf16()) {
            *out = value;
        }
        if !cfg!(test) {
            Shell_NotifyIconW(NIM_ADD, &tray).ok()?;
        }
        let taskbar_message = RegisterWindowMessageW(w!("TaskbarCreated"));
        let runtime = Runtime::start(profile.clone(), mode);
        let online = store
            .as_ref()
            .and_then(|s| crate::online::Client::open(s.local_dir(), &mut view.online));
        if let Some(ref client) = online {
            if client.needs_notice() || !view.interface.welcome {
                view.welcome_usage = view.online.usage;
                view.open(view::Overlay::Welcome(client.needs_notice()));
            }
        }
        let mut app = Desktop {
            online,
            hwnd,
            canvas,
            runtime,
            store,
            view,
            changes: Changes::default(),
            editor: None,
            mode,
            dirty: None,
            generation: 0,
            tray,
            taskbar_message,
            scale,
            hidden: background,
            saved: profile,
            notice_until: None,
            last_tooltip: String::new(),
            last_refresh: Instant::now(),
            last_graphics: Instant::now(),
            last_palette: None,
            hidden_by_other: false,
            pending_redraw: false,
        };
        app.apply_appearance();
        if app.view.profile.lights.typing && keyboard_events(hwnd, true).is_err() {
            app.notice(crate::interface::label(
                "未能启用敲字提亮",
                "Typing glow unavailable",
            ));
        }
        if invalid {
            app.notice(crate::interface::label(
                "无法读取设置，已暂停灯光",
                "Cannot read settings. Lighting paused.",
            ));
        } else if recovered {
            app.notice(if app.view.profile.player.is_none() {
                crate::interface::label(
                    "设置已恢复。请确认音源后再打开音乐模式。",
                    "Settings restored. Check the source before turning on Music.",
                )
            } else {
                crate::interface::label("已恢复上次有效设置", "Recovered the last valid settings.")
            });
        }
        Ok(app)
    }
}

pub fn run(mode: Mode, background: bool, render_override: Option<bool>) -> Outcome<()> {
    if mode == Mode::Standalone && (device::service_running()? || bridge::running_pid()?.is_some())
    {
        return Err(crate::interface::label(
            "已有服务在控制键盘。直接打开 Klyra 即可使用服务或预览。",
            "A keyboard service is running. Open Klyra normally.",
        )
        .into());
    }
    unsafe {
        // Own a stable taskbar identity even when launched from an installer.
        let _ = SetCurrentProcessExplicitAppUserModelID(if mode == Mode::Preview {
            w!("Klyra.Preview")
        } else {
            w!("Klyra.Desktop")
        });
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = if mode == Mode::Preview {
            w!(r"Local\ClevoLightingFlow.Preview")
        } else {
            w!(r"Local\ClevoLightingFlow.Desktop")
        };
        let mutex = CreateMutexW(None, false, name)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !background {
                if let Ok(hwnd) = FindWindowW(class_name(mode), None) {
                    let _ = PostMessageW(hwnd, OPEN, WPARAM(0), LPARAM(0));
                }
            }
            let _ = CloseHandle(mutex);
            return Ok(());
        }
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let result = pump(mode, background, render_override);
        RoUninitialize();
        let _ = CloseHandle(mutex);
        result
    }
}
// Create the window and run its message loop until the app quits.
fn pump(mode: Mode, background: bool, render_override: Option<bool>) -> Outcome<()> {
    unsafe {
        let background = background && crate::interface::native().minimized;
        let app = setup(mode, background, render_override)?;
        let hwnd = app.hwnd;
        APP.with(|cell| {
            *cell.borrow_mut() = Some(app);
        });
        let _ = SetTimer(hwnd, PULSE, if background { 800 } else { 25 }, None);
        if !background {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if APP.with(|cell| {
                cell.borrow_mut()
                    .as_mut()
                    .is_some_and(|app| app.field_key(&msg))
            }) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let app = APP.with(|cell| cell.borrow_mut().take());
        drop(app);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_at_high_dpi_remain_inside_the_work_area() {
        for (width, height) in [
            (800, 560),
            (1280, 672),
            (1366, 720),
            (1920, 1040),
            (3840, 2080),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let (w, h, scale) = fit(
                    RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    },
                    dpi,
                );
                assert!(w <= width && h <= height && scale > 0.);
                assert!(scale <= dpi as f32 / 96.);
            }
        }
    }

    #[test]
    fn the_interface_scale_sizes_the_window_and_the_layout_keeps_it() {
        let mut borders = RECT::default();
        unsafe {
            let _ = AdjustWindowRectExForDpi(&mut borders, STYLE, false, WINDOW_EX_STYLE(0), 96);
        }
        let (bw, bh) = (borders.right - borders.left, borders.bottom - borders.top);
        for percent in [90, 100, 110, 125] {
            crate::interface::Preferences {
                scale: percent,
                ..Default::default()
            }
            .activate();
            let wanted = percent as f32 / 100.;
            for (right, bottom) in [(2560, 1400), (1280, 720)] {
                let (width, height, scale) = fit(
                    RECT {
                        left: 0,
                        top: 0,
                        right,
                        bottom,
                    },
                    96,
                );
                assert!(width <= right && height <= bottom, "{percent}% {right}x{bottom}");
                // A window opened at this size draws the design at the chosen
                // density, or at the largest one a small screen allows.
                let expected = wanted.min(scale);
                assert!((scale - expected).abs() < 0.01, "{percent}% {scale}");
                let (_, drawn) =
                    Layout::fit((width - bw) as f32, (height - bh) as f32, 96.);
                assert!((drawn - expected).abs() < 0.01, "{percent}% drawn at {drawn}");
            }
        }
        crate::interface::Preferences::default().activate();
    }

    #[test]
    fn hidden_win32_window_dispatches_drag_tab_power_and_tray_restore() -> Outcome<()> {
        use crate::paint::snapshot;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let mut app = setup(Mode::Preview, true, Some(true))?;
        assert!(app.view.compat_draw && app.canvas.software_surface());
        let saved = app.view.profile.clone();
        app.handle_action(Action::CompatDraw);
        assert!(!app.view.compat_draw);
        app.handle_action(Action::CompatDraw);
        assert!(app.view.compat_draw && app.canvas.software_surface());
        assert_eq!(app.view.profile, saved);
        app.view.notice.clear();
        app.canvas.fit_bitmap(WIDTH, HEIGHT)?;
        let hwnd = app.hwnd;
        let scale = app.scale;
        // Exercise the live HWND path without showing any UI or writing to a device.
        {
            let window = Canvas::window(hwnd)?;
            let start = Instant::now();
            for i in 0..16 {
                let (width, height) = if i < 8 { (WIDTH, HEIGHT) } else { (1024, 800) };
                let (layout, scale) = Layout::fit(width as f32, height as f32, 96.);
                app.view.layout = layout;
                window.draw(HDC::default(), width, height, scale * 96., BG, |c| {
                    app.view.draw(c)
                })?;
                assert!(app.view.rect(Action::Level).is_some());
            }
            eprintln!(
                "Direct2D HWND + resize, 16 hidden paints: {:?}; occluded: {}",
                start.elapsed(),
                window.occluded()
            );
            app.view.layout = Layout::default();
        }
        let file = std::env::temp_dir().join(format!("flow-message-{}.png", std::process::id()));
        snapshot(&app.canvas, &file, WIDTH, HEIGHT, 96., BG, |c| {
            app.view.draw(c)
        })?;
        std::fs::remove_file(&file)?;
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let send =
            |msg, word, point| unsafe { SendMessageW(hwnd, msg, WPARAM(word), LPARAM(point)) };
        let at = |x: f32, y: f32| {
            ((x * scale).round() as isize) | (((y * scale).round() as isize) << 16)
        };
        let click = |x, y| {
            send(WM_LBUTTONDOWN, 1, at(x, y));
            send(WM_LBUTTONUP, 0, at(x, y));
        };
        let rect = |action| APP.with(|s| s.borrow().as_ref().unwrap().view.rect(action).unwrap());
        let tap = |action| {
            let (x, y) = rect(action).center();
            click(x, y)
        };
        let redraw = || -> Outcome<()> {
            APP.with(|s| {
                let mut a = s.borrow_mut();
                let app = a.as_mut().unwrap();
                snapshot(&app.canvas, &file, WIDTH, HEIGHT, 96., BG, |c| {
                    app.view.draw(c)
                })
            })?;
            std::fs::remove_file(&file)?;
            Ok(())
        };
        APP.with(|s| {
            let mut app = s.borrow_mut();
            let v = &mut app.as_mut().unwrap().view;
            v.status.out.scene = Scene::Listening;
            v.status.source = view::Source::Process;
            v.status.track.clear();
            v.status.apps = Default::default();
        });
        redraw()?;
        use crate::interface::{Edit, Visual};
        for choice in [Visual::Bars, Visual::Halo, Visual::Bands, Visual::Lines] {
            tap(Action::Interface(Edit::Visual(choice)));
            redraw()?;
            APP.with(|s| {
                let app = s.borrow();
                let v = &app.as_ref().unwrap().view;
                assert_eq!(v.interface.visual, choice);
                assert_eq!(v.profile, saved);
                assert!(!v.modal());
            });
        }
        APP.with(|s| s.borrow_mut().as_mut().unwrap().view.status.out.scene = Scene::Daily);
        redraw()?;
        tap(Action::Power);
        APP.with(|s| assert!(!s.borrow().as_ref().unwrap().view.profile.lights.enabled));
        tap(Action::Power);
        let slider = rect(Action::Level);
        let y = slider.center().1;
        send(WM_LBUTTONDOWN, 1, at(slider.0 + 11., y));
        send(WM_MOUSEMOVE, 1, at(slider.0 + slider.2 - 5., y));
        send(WM_LBUTTONUP, 0, at(slider.0 + slider.2 - 5., y));
        tap(Action::Swatch(clevo_engine::flow::SWATCHES[1]));
        APP.with(|s| {
            let a = s.borrow();
            let a = a.as_ref().unwrap();
            assert!(a.view.profile.lights.enabled);
            assert_eq!(a.view.profile.lights.brightness, 100);
            assert_eq!(a.view.profile.lights.color, clevo_engine::flow::SWATCHES[1]);
            assert!(a.dirty.is_none());
        });
        tap(Action::PolicyMenu);
        redraw()?;
        tap(Action::Policy(clevo_engine::flow::ReturnPolicy::Minutes(1)));
        redraw()?;
        tap(Action::Sound);
        redraw()?;
        APP.with(|s| {
            let a = s.borrow();
            let v = &a.as_ref().unwrap().view;
            assert!(v.rect(Action::PolicyMenu).is_none());
            assert!(!v.profile.lights.rhythm);
            assert_eq!(
                v.profile.lights.return_policy,
                clevo_engine::flow::ReturnPolicy::Minutes(1)
            );
        });
        tap(Action::Sound);
        redraw()?;
        assert!(rect(Action::PolicyMenu).2 > 40.);
        tap(Action::ModeSource);
        redraw()?;
        APP.with(|s| {
            let a = s.borrow();
            let v = &a.as_ref().unwrap().view;
            assert!(v.rect(Action::PolicyMenu).is_none() && v.rect(Action::Sound).is_none());
        });
        tap(Action::Search);
        APP.with(|s| {
            s.borrow()
                .as_ref()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .enter("msedge")
        });
        APP.with(|s| s.borrow_mut().as_mut().unwrap().finish_edit());
        redraw()?;
        APP.with(|s| {
            assert_eq!(
                s.borrow()
                    .as_ref()
                    .unwrap()
                    .view
                    .edit_field(Action::Search)
                    .unwrap()
                    .1,
                "msedge"
            )
        });
        tap(Action::Cancel);
        redraw()?;
        tap(Action::ColorDaily);
        redraw()?;
        tap(Action::EditColor);
        redraw()?;
        tap(Action::PickHex);
        APP.with(|s| {
            s.borrow()
                .as_ref()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .enter("#45D18A")
        });
        APP.with(|s| s.borrow_mut().as_mut().unwrap().finish_edit());
        redraw()?;
        tap(Action::Accept);
        redraw()?;
        tap(Action::Accept);
        redraw()?;
        APP.with(|s| {
            assert_eq!(
                s.borrow().as_ref().unwrap().view.profile.lights.color,
                0x45d18a
            )
        });
        tap(Action::Tab(Page::Sound));
        redraw()?;
        tap(Action::ColorMusic);
        redraw()?;
        tap(Action::PaletteTab(clevo_engine::flow::Paint::List));
        redraw()?;
        tap(Action::ClearOrder);
        redraw()?;
        tap(Action::Bank(0));
        redraw()?;
        let from = rect(Action::Bank(1)).center();
        let into = rect(Action::Item(0)).center();
        send(WM_LBUTTONDOWN, 1, at(from.0, from.1));
        send(WM_MOUSEMOVE, 1, at(into.0, into.1));
        send(WM_LBUTTONUP, 0, at(into.0, into.1));
        redraw()?;
        APP.with(|s| {
            let a = s.borrow();
            let v = &a.as_ref().unwrap().view;
            assert_eq!(v.sequence_values().unwrap(), [0xff8000, 0xff0000]);
        });
        send(WM_LBUTTONDOWN, 1, at(into.0, into.1));
        send(WM_MOUSEMOVE, 1, at(into.0 + 16., into.1));
        send(WM_LBUTTONUP, 0, at(into.0, into.1));
        redraw()?;
        APP.with(|s| {
            assert_eq!(
                s.borrow()
                    .as_ref()
                    .unwrap()
                    .view
                    .sequence_values()
                    .unwrap()
                    .len(),
                2
            )
        });
        send(WM_RBUTTONUP, 0, at(into.0, into.1));
        redraw()?;
        tap(Action::Cancel);
        redraw()?;
        tap(Action::SaveSequence);
        redraw()?;
        tap(Action::Accept);
        redraw()?;
        tap(Action::Cancel);
        redraw()?;
        APP.with(|s| {
            let a = s.borrow();
            let v = &a.as_ref().unwrap().view;
            assert_eq!(v.profile.palettes[0].colors, [0xff8000, 0xff0000]);
        });
        tap(Action::Tab(Page::Settings));
        redraw()?;
        let scroll = rect(Action::SettingsScroll);
        let offset = || APP.with(|s| s.borrow().as_ref().unwrap().view.settings_offset);
        assert_eq!(offset(), 0.);
        send(WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0);
        redraw()?;
        assert!(offset() > 0.);
        send(WM_KEYDOWN, VK_END.0 as usize, 0);
        redraw()?;
        let at_bottom = offset();
        assert!(at_bottom > 900.);
        APP.with(|s| {
            let app = s.borrow();
            let v = &app.as_ref().unwrap().view;
            assert!(v.rect(Action::CompatDraw).is_none());
            assert!(v.rect(Action::OpenWeb(view::Web::Releases)).is_some());
        });
        let bx = scroll.center().0;
        send(WM_LBUTTONDOWN, 1, at(bx, scroll.1 + scroll.3 - 10.));
        send(WM_MOUSEMOVE, 1, at(bx, scroll.1));
        send(WM_LBUTTONUP, 0, at(bx, scroll.1));
        redraw()?;
        assert!(offset() < 1.);
        tap(Action::Interface(crate::interface::Edit::Theme(
            crate::interface::Theme::Light,
        )));
        redraw()?;
        assert!(crate::interface::light());
        tap(Action::Interface(crate::interface::Edit::Language(
            crate::interface::Language::English,
        )));
        redraw()?;
        assert!(crate::interface::en());
        tap(Action::Interface(crate::interface::Edit::Top(true)));
        redraw()?;
        assert!(crate::interface::top());
        tap(Action::Interface(crate::interface::Edit::Top(false)));
        redraw()?;
        tap(Action::Interface(crate::interface::Edit::Theme(
            crate::interface::Theme::Dark,
        )));
        redraw()?;
        tap(Action::Interface(crate::interface::Edit::Language(
            crate::interface::Language::Chinese,
        )));
        redraw()?;
        tap(Action::Tab(Page::Home));
        redraw()?;
        send(WM_KEYDOWN, VK_TAB.0 as usize, 0);
        send(WM_KEYDOWN, VK_RIGHT.0 as usize, 0);
        send(WM_KEYDOWN, VK_RIGHT.0 as usize, 0);
        send(WM_KEYDOWN, VK_RETURN.0 as usize, 0);
        APP.with(|s| assert_eq!(s.borrow().as_ref().unwrap().view.page, Page::Sound));
        send(WM_CLOSE, 0, 0);
        APP.with(|s| assert!(s.borrow().as_ref().unwrap().hidden));
        send(TRAY_MESSAGE, 0, WM_LBUTTONUP as isize);
        let mut open = MSG::default();
        unsafe {
            assert!(PeekMessageW(&mut open, hwnd, OPEN, OPEN, PM_REMOVE).as_bool());
        }
        assert_eq!(open.message, OPEN);
        // Setup's exit request quits even though closing normally hides to tray.
        // PeekMessage reports WM_QUIT through the message, with a FALSE result.
        send(EXIT, 0, 0);
        let mut quit = false;
        for _ in 0..64 {
            let mut pending = MSG::default();
            let available =
                unsafe { PeekMessageW(&mut pending, None, 0, 0, PM_REMOVE) }.as_bool();
            if pending.message == WM_QUIT {
                quit = true;
                break;
            }
            if !available {
                break;
            }
            unsafe {
                let _ = TranslateMessage(&pending);
                DispatchMessageW(&pending);
            }
        }
        assert!(quit);
        APP.with(|s| assert!(s.borrow().as_ref().unwrap().hidden));
        drop(APP.with(|cell| cell.borrow_mut().take()));
        unsafe {
            RoUninitialize();
        }
        Ok(())
    }

    // Spawned by the setup test as a second process: a hidden preview window
    // that stays open until setup asks it to exit.
    #[test]
    fn child_window_exits_when_setup_asks() -> Outcome<()> {
        if std::env::var_os("KLYRA_SETUP_EXIT_CHILD").is_none() {
            return Ok(());
        }
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let result = pump(Mode::Preview, true, Some(true));
        unsafe {
            RoUninitialize();
        }
        result
    }
}
