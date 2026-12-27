#![windows_subsystem = "windows"]
#[macro_export]
macro_rules! local_fmt{
    ($zh:literal,$en:literal $(,$value:expr)* $(,)?)=>{{
        if $crate::interface::en(){format!($en $(,$value)*)}else{format!($zh $(,$value)*)}
    }};
}
mod audio;
mod bridge;
mod commands;
mod config;
mod data_paths;
mod desktop;
mod device;
mod history;
mod interface;
mod keyboard;
mod media;
mod online;
mod paint;
mod profile;
mod runtime;
mod setup;
mod source;
mod view;

use config::{request, Config};
use serde_json::{json, Value};
use std::io;
use windows::{
    core::{w, HSTRING},
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;
const TRAY: u32 = WM_APP + 1;

fn show(message: &str) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("Klyra"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == TRAY && matches!(l.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
        let _ = PostMessageW(hwnd, WM_APP + 2, WPARAM(0), LPARAM(0));
        return LRESULT(0);
    }
    if msg == WM_CLOSE || msg == WM_DESTROY {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, w, l)
}

struct Menu(HMENU);
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

fn popup(hwnd: HWND, config: &Config, read_only: bool) -> Outcome<usize> {
    unsafe {
        let menu = Menu(CreatePopupMenu()?);
        let add = |id, label: &str, checked| {
            AppendMenuW(
                menu.0,
                if checked { MF_CHECKED } else { MF_STRING },
                id,
                &HSTRING::from(label),
            )
        };
        let line = || AppendMenuW(menu.0, MF_SEPARATOR, 0, None);
        AppendMenuW(
            menu.0,
            MF_DISABLED,
            0,
            if read_only {
                if crate::interface::en() {
                    w!("Service unavailable · Read-only")
                } else {
                    w!("服务暂不可用 · 只读 · 再次打开时重试")
                }
            } else {
                if crate::interface::en() {
                    w!("Classic controls")
                } else {
                    w!("原版快捷控制")
                }
            },
        )?;
        line()?;
        add(
            10,
            crate::interface::label("节奏律动", "Music"),
            config.active && config.music.response == 0,
        )?;
        add(
            11,
            crate::interface::label("鼓点响应", "Beats"),
            config.active && config.music.response == clevo_engine::music::BEAT,
        )?;
        add(
            12,
            crate::interface::label("自适应", "Adaptive"),
            config.active && config.music.response == clevo_engine::music::ADAPTIVE,
        )?;
        for (id, name) in [
            (1, crate::interface::label("固定颜色", "Solid")),
            (2, crate::interface::label("流彩渐变", "Color drift")),
            (3, crate::interface::label("柔和呼吸", "Breathe")),
            (4, crate::interface::label("定时轮色", "Color steps")),
            (7, crate::interface::label("单拍闪烁", "Single pulse")),
            (8, crate::interface::label("双拍心跳", "Double beat")),
            (5, crate::interface::label("关闭灯光", "Off")),
        ] {
            add(
                id,
                name,
                !config.active && config.effect.kind as usize == id - 1,
            )?;
        }
        line()?;
        let brightness = if config.active {
            config.peak
        } else {
            config.brightness
        };
        let submenu = |name: &str,
                       start: usize,
                       items: &[&str],
                       current: Option<usize>|
         -> windows::core::Result<()> {
            let sub = CreatePopupMenu()?;
            AppendMenuW(menu.0, MF_POPUP, sub.0 as usize, &HSTRING::from(name))?;
            for (i, label) in items.iter().enumerate() {
                AppendMenuW(
                    sub,
                    if Some(i) == current {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    start + i,
                    &HSTRING::from(*label),
                )?;
            }
            Ok(())
        };
        submenu(
            crate::interface::label("恒亮", "Steady"),
            40,
            &[
                crate::interface::label("白", "White"),
                crate::interface::label("红", "Red"),
                crate::interface::label("蓝", "Blue"),
                crate::interface::label("绿", "Green"),
                crate::interface::label("橙", "Orange"),
            ],
            None,
        )?;
        submenu(
            if config.active {
                crate::interface::label("峰值亮度", "Peak brightness")
            } else {
                crate::interface::label("亮度", "Brightness")
            },
            20,
            &["0%", "25%", "50%", "75%", "100%"],
            [0, 25, 50, 75, 100].iter().position(|&v| v == brightness),
        )?;
        submenu(
            crate::interface::label("音乐灵敏度", "Sensitivity"),
            30,
            &["1.0", "2.0", "2.8", "4.0"],
            [1., 2., 2.8, 4.]
                .iter()
                .position(|&v| v == config.music.sensitivity),
        )?;
        line()?;
        if read_only {
            for pos in 0..GetMenuItemCount(menu.0) {
                let _ = EnableMenuItem(menu.0, pos as u32, MF_BYPOSITION | MF_GRAYED);
            }
        }
        add(99, crate::interface::label("退出", "Quit"), false)?;
        let mut pos = POINT::default();
        GetCursorPos(&mut pos)?;
        let _ = SetForegroundWindow(hwnd);
        Ok(TrackPopupMenu(
            menu.0,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            0,
            hwnd,
            None,
        )
        .0 as usize)
    }
}

struct Tray(NOTIFYICONDATAW);
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
            let _ = DestroyIcon(self.0.hIcon);
            let _ = DestroyWindow(self.0.hWnd);
        }
    }
}

fn app_icon() -> windows::core::Result<HICON> {
    // Read the 32px image entry from the same multi-resolution ICO as the setup EXE.
    const ICON: &[u8] = include_bytes!("../../../assets/klyra.ico");
    let entries = u16::from_le_bytes([ICON[4], ICON[5]]) as usize;
    let image = ICON[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(entries)
        .find(|e| e[0] == 32)
        .ok_or(windows::core::Error::from(E_FAIL))?;
    let size = u32::from_le_bytes(image[8..12].try_into().unwrap()) as usize;
    let start = u32::from_le_bytes(image[12..16].try_into().unwrap()) as usize;
    unsafe {
        CreateIconFromResourceEx(
            &ICON[start..start + size],
            true,
            0x30000,
            32,
            32,
            LR_DEFAULTCOLOR,
        )
    }
}

fn tray() -> Outcome<Tray> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            hInstance: instance.into(),
            lpszClassName: w!("ClevoRGB.Rust.Tray"),
            lpfnWndProc: Some(procedure),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("Klyra"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            None,
        )?;
        let mut icon = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: app_icon()?,
            ..Default::default()
        };
        let tip = crate::interface::label("原版快捷控制", "Classic controls");
        for (out, c) in icon.szTip.iter_mut().zip(tip.encode_utf16()) {
            *out = c;
        }
        Shell_NotifyIconW(NIM_ADD, &icon).ok()?;
        Ok(Tray(icon))
    }
}

fn settings(remote: bool) -> io::Result<Value> {
    let v = if remote {
        request("GetSettings", json!({}))?
    } else {
        config::load()?
    };
    if !v["Effect"].is_object() || !v["Effect"]["Music"].is_object() {
        return Err(io::Error::other(crate::interface::label(
            "配置格式不正确",
            "Invalid settings",
        )));
    }
    Ok(v)
}

// Remote-only compatibility for the pre-Flow .NET service. It never shares
// an output path or writes the Rust desktop profile.
fn legacy() -> Outcome<()> {
    if !device::service_running()? {
        return Err(crate::interface::label(
            "旧版服务未启动，请直接打开 Klyra。",
            "Classic service not running. Open Klyra.",
        )
        .into());
    }
    let mut state = settings(true).or_else(|_| settings(false))?;
    let mutex = unsafe { CreateMutexW(None, false, w!(r"Local\ClevoRGB.Rust.Tray"))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(mutex);
        }
        return Ok(());
    }
    let tray = tray()?;
    let hwnd = tray.0.hWnd;
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if msg.message == WM_APP + 2 {
            let mut read_only = false;
            match settings(true) {
                Ok(v) => state = v,
                Err(_) => read_only = true,
            }
            let id = popup(hwnd, &Config::parse(&state), read_only)?;
            if id == 99 {
                break;
            }
            if id == 0 || read_only {
                continue;
            }
            if let Err(err) = settings(true).and_then(|mut current| {
                config::apply(&mut current, id);
                request("SaveSettings", current)
            }) {
                show(&crate::local_fmt!(
                    "未能确认保存，请重新打开菜单检查。\n{err}",
                    "Check the menu again to verify saving.\n{err}"
                ));
            }
        } else {
            unsafe {
                DispatchMessageW(&msg);
            }
        }
    }
    unsafe {
        let _ = CloseHandle(mutex);
    }
    Ok(())
}

fn check_app(compatible: bool) -> Outcome<()> {
    setup::probe()?;
    unsafe {
        DestroyIcon(app_icon()?)?;
    }
    let _ = if compatible {
        paint::Canvas::bitmap(32, 32)?
    } else {
        paint::Canvas::new()?
    };
    let mut controller = clevo_engine::flow::Controller::default();
    controller.feed(&[0.4; 960], 48000);
    let frame = controller.tick(
        &Default::default(),
        clevo_engine::flow::Context {
            playing: true,
            ..Default::default()
        },
        None,
        20.,
    );
    if frame.rgb == 0
        || frame.frame.triggered != 1
        || clevo_engine::lighting::slot(0x123456, 2) != 0xf2561234
    {
        return Err(
            crate::interface::label("Rust 灯光自检失败", "Lighting self-test failed").into(),
        );
    }
    Ok(())
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let has = |arg: &str| args.iter().any(|s| s == arg);
    let check = has("--check");
    // An explicit read-only integration probe. It never instantiates the
    // desktop, statistics client, installer or audio devices.
    if has("--check-releases") && !has("--service") {
        std::process::exit(match online::Update::check() {
            online::Update::CheckFailed => 1,
            online::Update::NoRelease => 2,
            online::Update::Current => 0,
            online::Update::Available(_) => 3,
            online::Update::Manual(_) => 4,
            _ => 1,
        });
    }
    let installer = std::env::current_exe().ok().is_some_and(|exe| {
        exe.file_name().is_some_and(|name| {
            name.eq_ignore_ascii_case("KlyraSetup.exe")
                || name.eq_ignore_ascii_case("ClevoFlowSetup.exe")
                || name.eq_ignore_ascii_case("ClevoLEDKeyboardControlSetup.exe")
        })
    });
    let result = if has("--preview-setup") || has("--preview-uninstall") {
        setup::preview(has("--preview-uninstall"))
    } else if has("--service") {
        bridge::dispatch().map_err(Into::into)
    } else if check {
        check_app(profile::Store::user().is_ok_and(|s| s.compatibility()))
    } else if has("--apply-install") || has("--apply-remove") {
        setup::apply(has("--apply-remove"), has("--replace-classic"))
    } else if has("--install") || has("--uninstall") || (installer && args.is_empty()) {
        setup::prompt(
            has("--uninstall"),
            installer && has("--confirmed-update") && has("--install"),
        )
    } else if has("--legacy") {
        legacy()
    } else {
        let preview = std::env::current_exe().ok().is_some_and(|exe| {
            exe.file_name().is_some_and(|name| {
                name.eq_ignore_ascii_case("KlyraPreview.exe")
                    || name.eq_ignore_ascii_case("ClevoFlowPreview.exe")
            })
        });
        let mode = if has("--preview") || preview {
            runtime::Mode::Preview
        } else if has("--standalone") {
            runtime::Mode::Standalone
        } else {
            runtime::Mode::Auto
        };
        desktop::run(
            mode,
            has("--background"),
            if has("--compat-render") {
                Some(true)
            } else if has("--default-render") {
                Some(false)
            } else {
                None
            },
        )
    };
    if let Err(e) = result {
        if !check
            && !has("--service")
            && !has("--confirmed-update")
            && !args.iter().any(|s| s.starts_with("--progress="))
        {
            show(&e.to_string());
        }
        std::process::exit(1)
    }
}
