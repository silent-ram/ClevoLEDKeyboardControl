//! Mouse, keyboard, tray and native popup menus all dispatch the same edits.
use crate::{
    media,
    runtime::Mode,
    view::{self, Action, Device, Page, Source, View},
    Menu,
};
use clevo_engine::flow::Rest;
use std::{env, path::Path};
use windows::{
    core::{w, Result, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::*,
        System::Registry::*,
        UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
    },
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    #[default]
    None,
    Show,
    Open(Action),
    Quit,
    Hide,
    Restore,
    ToggleStartup,
    Legacy,
    Info,
}

enum Item {
    Sub(Choices),
    Click(Action),
    BrowseFocus,
    FocusApp(String),
    RemoveFocus(usize),
    ClearFocus,
    SetLevel(u32),
    Command(Intent),
}
#[derive(Default)]
struct Choices(Vec<(String, bool, Option<Item>)>);
impl Choices {
    fn add(&mut self, label: impl Into<String>, checked: bool, action: Item) {
        self.0
            .push((label.into().replace('&', "&&"), checked, Some(action)))
    }
    fn divider(&mut self) {
        self.0.push((String::new(), false, None))
    }
    fn note(&mut self, s: &str) {
        self.0.push((s.to_string(), false, None))
    }
    fn build(self, actions: &mut Vec<Item>) -> Result<Menu> {
        unsafe {
            let menu = Menu(CreatePopupMenu()?);
            for (label, checked, item) in self.0 {
                let title = HSTRING::from(&label);
                match item {
                    None => AppendMenuW(
                        menu.0,
                        if label.is_empty() {
                            MF_SEPARATOR
                        } else {
                            MF_DISABLED | MF_GRAYED
                        },
                        0,
                        &title,
                    )?,
                    Some(Item::Sub(entries)) => {
                        let child = entries.build(actions)?;
                        AppendMenuW(menu.0, MF_POPUP, child.0 .0 as usize, &title)?;
                        // The parent HMENU now owns and destroys this submenu.
                        std::mem::forget(child);
                    }
                    Some(action) => {
                        actions.push(action);
                        AppendMenuW(
                            menu.0,
                            if checked { MF_CHECKED } else { MF_STRING },
                            actions.len(),
                            &title,
                        )?;
                    }
                }
            }
            Ok(menu)
        }
    }
    fn show(self, hwnd: HWND, pos: POINT, tray: bool) -> Result<Option<Item>> {
        let mut actions = Vec::new();
        let menu = self.build(&mut actions)?;
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let flags = TPM_RETURNCMD
                | TPM_RIGHTBUTTON
                | if tray {
                    TPM_BOTTOMALIGN | TPM_RIGHTALIGN
                } else {
                    TPM_LEFTALIGN
                };
            let index = TrackPopupMenu(menu.0, flags, pos.x, pos.y, 0, hwnd, None).0;
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            Ok(if index > 0 {
                actions.into_iter().nth(index as usize - 1)
            } else {
                None
            })
        }
    }
}

pub fn profile_file(hwnd: HWND, save: bool) -> Option<std::path::PathBuf> {
    choose_file(hwnd, save, false)
}
pub fn report_file(hwnd: HWND) -> Option<std::path::PathBuf> {
    choose_file(hwnd, true, true)
}
fn choose_file(hwnd: HWND, save: bool, report: bool) -> Option<std::path::PathBuf> {
    let mut path = vec![0u16; 32768];
    if save {
        for (target, ch) in path.iter_mut().zip(
            if report {
                crate::interface::label("Klyra 逐帧报告.csv", "Klyra frames.csv")
            } else {
                crate::interface::label("Klyra 设置.json", "Klyra settings.json")
            }
            .encode_utf16(),
        ) {
            *target = ch;
        }
    }
    let filter: Vec<_> = if report {
        crate::interface::label(
            "Klyra 逐帧报告 (*.csv)\0*.csv\0\0",
            "Klyra frames (*.csv)\0*.csv\0\0",
        )
    } else {
        crate::interface::label(
            "Klyra 设置 (*.json)\0*.json\0\0",
            "Klyra settings (*.json)\0*.json\0\0",
        )
    }
    .encode_utf16()
    .collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrDefExt: if report { w!("csv") } else { w!("json") },
        lpstrTitle: if report {
            if crate::interface::en() {
                w!("Export lighting frames")
            } else {
                w!("导出逐帧报告")
            }
        } else if save {
            if crate::interface::en() {
                w!("Export Klyra settings")
            } else {
                w!("导出 Klyra 设置")
            }
        } else {
            if crate::interface::en() {
                w!("Import Klyra settings")
            } else {
                w!("导入 Klyra 设置")
            }
        },
        Flags: OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let chosen = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if !chosen.as_bool() {
        return None;
    }
    let text = String::from_utf16_lossy(&path[..path.iter().position(|v| *v == 0)?]);
    Some(std::path::PathBuf::from(text))
}
pub fn browse(hwnd: HWND) -> Option<String> {
    let mut path = vec![0u16; 32768];
    let filter: Vec<_> = crate::interface::label(
        "应用程序 (*.exe)\0*.exe\0\0",
        "Applications (*.exe)\0*.exe\0\0",
    )
    .encode_utf16()
    .collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrTitle: if crate::interface::en() {
            w!("Choose an app")
        } else {
            w!("选择应用程序")
        },
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        return None;
    }
    let value =
        String::from_utf16_lossy(&path[..path.iter().position(|c| *c == 0)?]).to_lowercase();
    value.ends_with(".exe").then_some(value)
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const ENTRY: PCWSTR = w!("ClevoLightingFlow");
pub fn startup() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            ENTRY,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut 0),
        ) == ERROR_SUCCESS
    }
}
pub fn set_startup(enable: bool, mode: Mode) -> crate::Outcome<()> {
    unsafe {
        if enable {
            let arg = if mode == Mode::Standalone {
                " --standalone"
            } else {
                ""
            };
            let command = format!("\"{}\"{arg} --background\0", env::current_exe()?.display());
            let data: Vec<u16> = command.encode_utf16().collect();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                ENTRY,
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                (data.len() * 2) as u32,
            )
            .ok()?;
        } else {
            let status = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, ENTRY);
            if status != ERROR_FILE_NOT_FOUND {
                status.ok()?;
            }
        }
    }
    Ok(())
}

pub fn simple(view: &mut View, action: Action) -> bool {
    let p = &mut view.profile.lights;
    match action {
        Action::Tab(page) | Action::Jump(page) => {
            view.show_page(page);
        }
        Action::Power => p.enabled = !p.enabled,
        Action::Rest(rest) => p.rest = rest,
        Action::Speed(speed) => p.speed = speed,
        Action::Swatch(color) => p.color = color,
        Action::Sound => {
            p.rhythm = !p.rhythm;
            view.policy_anchor = None;
        }
        Action::Motion(motion) => {
            p.motion = motion;
            p.tuning = None;
        }
        Action::Idle(minutes) => p.idle_minutes = minutes,
        Action::Typing => p.typing = !p.typing,
        Action::Notify => p.notifications = !p.notifications,
        _ => return false,
    }
    true
}

pub fn source_label(source: Source) -> &'static str {
    match source {
        Source::Starting => crate::interface::label("连接音源中", "Connecting to audio"),
        Source::Mix => crate::interface::label("系统声音 · 分频", "System · bands"),
        Source::Meter => crate::interface::label("系统声音 · 仅音量", "System · level only"),
        Source::Session => crate::interface::label("指定应用 · 仅音量", "App · level only"),
        Source::Process => crate::interface::label("指定应用 · 分频", "App · bands"),
        Source::Waiting => {
            crate::interface::label("等待指定应用播放", "Waiting for the selected app")
        }
        Source::Unavailable => crate::interface::label("音源不可用", "No audio source"),
        Source::Muted => crate::interface::label("播放已静音", "Muted"),
        Source::Paused => crate::interface::label("音乐已暂停", "Music paused"),
    }
}

fn visible_apps() -> Vec<String> {
    unsafe extern "system" fn visit(hwnd: HWND, l: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool()
            || GetWindowTextLengthW(hwnd) == 0
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
        {
            return TRUE;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return TRUE;
        }
        // EnumWindows is synchronous. Only executable paths are needed.
        let list = &mut *(l.0 as *mut Vec<String>);
        if let Ok(file) = crate::audio::path(pid) {
            if !list.contains(&file) && !file.ends_with(r"\applicationframehost.exe") {
                list.push(file);
            }
        }
        BOOL::from(list.len() < 12)
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(std::ptr::from_mut(&mut list) as isize));
    }
    list
}

pub struct Menus<'a> {
    pub hwnd: HWND,
    pub view: &'a mut View,
    pub mode: Mode,
}
fn tray_choices(v: &View) -> Choices {
    let p = &v.profile.lights;
    let mut menu = Choices::default();
    let show = |a| Item::Command(Intent::Open(a));
    menu.add(
        crate::interface::label("打开 Klyra", "Open Klyra"),
        false,
        Item::Command(Intent::Show),
    );
    menu.note(&format!(
        "{}    ·    {}",
        v.status.device_label().0,
        view::short(&v.source_name(), 21)
    ));
    menu.divider();
    menu.add(
        crate::interface::label("键盘灯", "Lights"),
        p.enabled,
        Item::Click(Action::Power),
    );
    menu.add(
        crate::interface::label("音乐模式", "Music mode"),
        p.rhythm,
        Item::Click(Action::Sound),
    );
    let mut lights = Choices::default();
    for rest in [
        Rest::Solid,
        Rest::Breathe,
        Rest::Cycle,
        Rest::Pulse,
        Rest::Heartbeat,
        Rest::Sequence,
    ] {
        lights.add(
            view::rest_name(rest),
            p.rest == rest,
            Item::Click(Action::Rest(rest)),
        );
    }
    lights.divider();
    lights.add(
        crate::interface::label("颜色与速度…", "Color and speed…"),
        false,
        show(Action::Tab(Page::Lights)),
    );
    menu.add(
        crate::local_fmt!(
            "日常灯效    {}",
            "Daily effect    {}",
            view::rest_name(p.rest)
        ),
        false,
        Item::Sub(lights),
    );
    let mut levels = Choices::default();
    let mut values = vec![10, 25, 50, 70, 85, 100, p.brightness];
    values.sort_unstable();
    values.dedup();
    for b in values {
        levels.add(format!("{b}%"), b == p.brightness, Item::SetLevel(b));
    }
    menu.add(
        crate::local_fmt!("亮度上限    {}%", "Brightness    {}%", p.brightness),
        false,
        Item::Sub(levels),
    );
    menu.add(
        crate::interface::label("选择音源…", "Audio source…"),
        false,
        show(Action::Source),
    );
    let mut looks = Choices::default();
    for (i, l) in v.profile.looks.iter().enumerate() {
        looks.add(&l.name, l.matches(p), show(Action::Look(i)));
    }
    if !v.profile.looks.is_empty() {
        looks.divider();
    }
    if v.profile.looks.len() < crate::profile::MAX_LOOKS {
        looks.add(
            crate::interface::label("保存当前搭配…", "Save current look…"),
            false,
            show(Action::SaveLook),
        );
    }
    looks.add(
        crate::interface::label("管理搭配…", "Manage looks…"),
        false,
        show(Action::Tab(Page::Looks)),
    );
    menu.add(
        crate::interface::label("我的搭配", "Saved looks"),
        false,
        Item::Sub(looks),
    );
    let mut scenes = Choices::default();
    scenes.add(
        crate::interface::label("音乐调校…", "Colors and tuning…"),
        false,
        show(Action::Tab(Page::Sound)),
    );
    scenes.add(
        crate::interface::label("专注、夜间与空闲…", "Focus, night and idle…"),
        false,
        show(Action::Tab(Page::Scenes)),
    );
    scenes.divider();
    scenes.add(
        crate::interface::label("敲字提亮", "Typing glow"),
        p.typing,
        Item::Click(Action::Typing),
    );
    scenes.add(
        crate::interface::label("通知闪光", "Notification flash"),
        p.notifications,
        Item::Click(Action::Notify),
    );
    scenes.add(
        crate::interface::label("事件反馈设置…", "Event settings…"),
        false,
        show(Action::Tab(Page::Feedback)),
    );
    menu.add(
        crate::interface::label("场景与反馈", "Scenes and events"),
        false,
        Item::Sub(scenes),
    );
    menu.divider();
    menu.add(
        crate::interface::label("设置", "Settings"),
        false,
        show(Action::Tab(Page::Settings)),
    );
    menu.add(
        crate::interface::label("设备诊断", "Diagnostics"),
        false,
        show(Action::Tab(Page::Device)),
    );
    if v.online.available {
        menu.add(
            if v.online.update.found() {
                crate::interface::label("查看新版 Klyra…", "View Klyra update…")
            } else {
                crate::interface::label("检查更新…", "Check for updates…")
            },
            false,
            show(Action::CheckUpdate),
        );
    }
    menu.add(
        crate::interface::label("关于 Klyra", "About Klyra"),
        false,
        show(Action::Tab(Page::About)),
    );
    menu.divider();
    menu.add(
        crate::interface::label("退出 Klyra", "Quit Klyra"),
        false,
        Item::Command(Intent::Quit),
    );
    menu
}
impl Menus<'_> {
    pub fn run(&mut self, action: Option<Action>, pos: POINT) -> Result<Intent> {
        let mut menu = Choices::default();
        let profile = &self.view.profile;
        let status = &self.view.status;
        let tray = action.is_none();
        match action {
            None => menu = tray_choices(self.view),
            Some(Action::Focus) => {
                if !profile.focus_apps.is_empty() {
                    menu.note(crate::interface::label(
                        "点击应用即可移除",
                        "Click an app to remove it",
                    ));
                    for (i, path) in profile.focus_apps.iter().enumerate() {
                        let stem = Path::new(path)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy();
                        menu.add(stem, true, Item::RemoveFocus(i));
                    }
                    menu.divider();
                }
                if profile.focus_apps.len() < 32 {
                    let visible = visible_apps();
                    let mut any = false;
                    for path in visible
                        .iter()
                        .filter(|path| !profile.focus_apps.contains(path))
                        .take(8)
                    {
                        if !any {
                            menu.note(crate::interface::label("正在运行", "Running"));
                            any = true;
                        }
                        let file = Path::new(path)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy();
                        menu.add(file, false, Item::FocusApp(path.clone()));
                    }
                    if any {
                        menu.divider();
                    }
                    menu.add(
                        crate::interface::label("添加应用…", "Add an app…"),
                        false,
                        Item::BrowseFocus,
                    );
                }
                if !profile.focus_apps.is_empty() {
                    menu.add(
                        crate::interface::label("清空专注列表", "Clear focus apps"),
                        false,
                        Item::ClearFocus,
                    );
                }
            }
            Some(Action::Startup) if self.mode != Mode::Preview => {
                return Ok(Intent::ToggleStartup)
            }
            Some(Action::Quit) => return Ok(Intent::Quit),
            Some(Action::Hide) => return Ok(Intent::Hide),
            Some(Action::Restore) => return Ok(Intent::Restore),
            Some(Action::Legacy) => return Ok(Intent::Legacy),
            Some(Action::Output) => {
                menu.note(source_label(status.source));
                menu.note(&crate::local_fmt!(
                    "输出  #{:06X}    亮度上限  {}%",
                    "Output  #{:06X}    Limit  {}%",
                    status.out.rgb,
                    status.out.limit
                ));
                menu.divider();
                match status.device {
                    Device::Legacy => {
                        menu.note(crate::interface::label(
                            "旧版正在控制键盘，Klyra 只预览",
                            "Classic controls the keyboard. Preview only.",
                        ));
                        menu.add(
                            crate::interface::label("原版快捷控制", "Classic controls"),
                            false,
                            Item::Command(Intent::Legacy),
                        );
                    }
                    Device::Service => menu.note(crate::interface::label(
                        "键盘服务已连接",
                        "Keyboard service connected",
                    )),
                    Device::Direct => menu.note(crate::interface::label(
                        "直连厂商驱动",
                        "Using the device driver directly",
                    )),
                    Device::Lost => menu.note(crate::interface::label(
                        "连接中断，正在重连",
                        "Connection lost. Reconnecting…",
                    )),
                    Device::Missing => menu.note(crate::interface::label(
                        "未找到厂商驱动",
                        "Driver not found",
                    )),
                    Device::Preview => menu.note(crate::interface::label(
                        "仅窗口预览，不写入键盘",
                        "Preview only. No hardware output.",
                    )),
                };
                menu.add(
                    crate::interface::label("快捷键", "Shortcuts"),
                    false,
                    Item::Command(Intent::Info),
                );
            }
            Some(a) => return self.pick(Item::Click(a)),
        }
        if let Some(item) = menu.show(self.hwnd, pos, tray)? {
            self.pick(item)
        } else {
            Ok(Intent::None)
        }
    }
    fn pick(&mut self, item: Item) -> Result<Intent> {
        let p = &mut self.view.profile;
        match item {
            Item::Command(command) => return Ok(command),
            Item::Sub(_) => return Ok(Intent::None),
            Item::Click(action) => {
                if action == Action::Notify && !p.lights.notifications && self.mode != Mode::Preview
                {
                    let _ = media::request_notifications();
                }
                simple(self.view, action);
            }
            Item::SetLevel(v) => p.lights.brightness = v,
            Item::BrowseFocus => {
                if let Some(path) = browse(self.hwnd) {
                    if !p.focus_apps.contains(&path) {
                        p.focus_apps.push(path);
                    }
                }
            }
            Item::RemoveFocus(i) => {
                if i < p.focus_apps.len() {
                    p.focus_apps.remove(i);
                }
            }
            Item::FocusApp(path) => {
                if p.focus_apps.len() < 32 && !p.focus_apps.contains(&path) {
                    p.focus_apps.push(path);
                }
            }
            Item::ClearFocus => p.focus_apps.clear(),
        }
        Ok(Intent::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use clevo_engine::flow::{Motion, Paint};
    #[test]
    fn nested_tray_commands_have_unique_windows_ids_and_never_mix_music_and_effects() -> Result<()>
    {
        let mut v = View::default();
        v.online.available = true;
        v.profile.looks.push(crate::profile::Look::capture(
            "A&B".into(),
            &v.profile.lights,
        ));
        let mut ids = Vec::new();
        let menu = tray_choices(&v).build(&mut ids)?;
        assert!(unsafe { GetMenuItemCount(menu.0) } > 10);
        assert!(ids
            .iter()
            .any(|a| matches!(a, Item::Command(Intent::Open(Action::Source)))));
        assert!(ids
            .iter()
            .any(|a| matches!(a, Item::Command(Intent::Open(Action::CheckUpdate)))));
        assert!(ids
            .iter()
            .any(|a| matches!(a, Item::Command(Intent::Open(Action::Look(0))))));
        assert_eq!(
            ids.iter()
                .filter(|a| matches!(a, Item::Click(Action::Rest(_))))
                .count(),
            6
        );
        let policy = v.profile.lights.return_policy;
        simple(&mut v, Action::Sound);
        simple(&mut v, Action::Rest(Rest::Cycle));
        assert!(!v.profile.lights.rhythm);
        assert_eq!(v.profile.lights.return_policy, policy);
        Ok(())
    }
    #[test]
    fn navigation_and_power_do_not_overwrite_independent_preferences() {
        let mut v = View::default();
        v.color_sheet(true);
        v.sheet_action(Action::PaletteTab(Paint::Fixed));
        v.sheet_action(Action::Accept);
        for a in [
            Action::Swatch(0x123456),
            Action::Rest(Rest::Breathe),
            Action::Tab(Page::Sound),
            Action::Motion(Motion::Gentle),
            Action::Power,
            Action::Tab(Page::Scenes),
            Action::Idle(0),
            Action::Power,
        ] {
            assert!(simple(&mut v, a));
        }
        let p = v.profile.lights;
        assert_eq!(
            (
                p.enabled,
                p.color,
                p.rest,
                p.motion,
                p.paint,
                p.idle_minutes
            ),
            (
                true,
                0x123456,
                Rest::Breathe,
                Motion::Gentle,
                Paint::Fixed,
                0
            )
        );
    }
}
