//! A single, unelevated installer window. The helper gets only fixed operations
//! and a random event prefix. These events change the progress display only.
use super::*;
use crate::{
    interface as ui,
    interface::label as t,
    paint::{Align::*, Canvas, Rect},
};
use std::{
    mem::size_of,
    time::{Duration, Instant},
};
use windows::Win32::{
    Graphics::Gdi::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*},
};

const WIDTH: f32 = 650.;
const HEIGHT: f32 = 438.;
const DISMISS: u32 = WM_APP + 42;

const PRIMARY: Rect = Rect(460., 367., 158., 43.);
const BACK: Rect = Rect(343., 367., 105., 43.);
const LANG: Rect = Rect(502., 25., 116., 33.);
fn signal(token: &str, n: usize) -> HSTRING {
    HSTRING::from(format!(r"Local\Klyra.Install.{token}.{n}"))
}
pub(super) fn report(n: usize) {
    let Some(token) =
        env::args().find_map(|arg| arg.strip_prefix("--progress=").map(str::to_owned))
    else {
        return;
    };
    if token.len() != 32 || !token.bytes().all(|v| v.is_ascii_hexdigit()) {
        return;
    }
    unsafe {
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &signal(&token, n)) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Job {
    process: Owned,
    events: Vec<Owned>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Install,
    Upgrade,
    Replace,
    Remove,
}
impl Operation {
    fn choose(remove: bool, upgrade: bool, replace: bool) -> Self {
        if remove {
            Self::Remove
        } else if replace {
            Self::Replace
        } else if upgrade {
            Self::Upgrade
        } else {
            Self::Install
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Remove => t("卸载 Klyra", "Uninstall Klyra"),
            Self::Replace => t("从经典版升级", "Upgrade from Classic"),
            Self::Upgrade => t("更新 Klyra", "Update Klyra"),
            Self::Install => t("安装 Klyra", "Install Klyra"),
        }
    }
    fn action(self) -> &'static str {
        match self {
            Self::Remove => t("卸载", "Uninstall"),
            Self::Replace => t("保留设置并升级", "Keep settings & upgrade"),
            Self::Upgrade => t("立即更新", "Update now"),
            Self::Install => t("安装", "Install"),
        }
    }
    fn steps(self) -> [&'static str; 4] {
        let check = t("检查环境", "Check system");
        match self {
            Self::Replace => [
                check,
                t("卸载经典版", "Remove Classic"),
                t("安装 Klyra", "Install Klyra"),
                t("验证服务", "Verify service"),
            ],
            Self::Install => [
                check,
                t("检查驱动", "Check driver"),
                t("安装程序", "Install app"),
                t("验证服务", "Verify service"),
            ],
            Self::Upgrade => [
                check,
                t("退出旧版", "Close app"),
                t("更新程序", "Update app"),
                t("验证服务", "Verify service"),
            ],
            Self::Remove => [
                check,
                t("停止服务", "Stop service"),
                t("卸载程序", "Remove app"),
                t("保留设置", "Keep settings"),
            ],
        }
    }
}
// ShellExecute runs in a different context. The visible LocalAppData path
// can be an overlay provided by the original launcher's app package. Resolve
// the existing image before UAC; do not construct a path from a package name.
pub(super) fn shell_path(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path.to_owned();
    };
    let mut normal = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:\\", letter as char)),
        Prefix::VerbatimUNC(server, share) => {
            let mut unc = std::ffi::OsString::from(r"\\");
            unc.push(server);
            unc.push(r"\");
            unc.push(share);
            PathBuf::from(unc)
        }
        _ => return path.to_owned(),
    };
    for part in parts {
        if let Component::Normal(name) = part {
            normal.push(name);
        }
    }
    normal
}
fn launch_paths(exe: &Path, system: &Path) -> io::Result<(HSTRING, HSTRING)> {
    if !exe.is_absolute()
        || !system.is_absolute()
        || !fs::metadata(exe)?.is_file()
        || !fs::metadata(system)?.is_dir()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid installer or working directory",
        ));
    }
    let resolved = shell_path(&fs::canonicalize(exe)?);
    if !resolved.is_absolute() || !fs::metadata(&resolved)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Cannot locate the current installer image",
        ));
    }
    Ok((
        HSTRING::from(resolved.as_os_str()),
        HSTRING::from(system.as_os_str()),
    ))
}
fn launch(hwnd: HWND, mode: Operation) -> Outcome<Option<Job>> {
    // Never inherit a removed update directory, a mapped drive or the
    // caller's current directory across elevation. Keep Windows' UAC prompt.
    let (file, working) = launch_paths(&env::current_exe()?, &known(&FOLDERID_System)?)?;
    let op = match mode {
        Operation::Remove => "--apply-remove",
        Operation::Replace => "--apply-install --replace-classic",
        _ => "--apply-install",
    };
    let token = format!("{:032x}", GUID::new()?.to_u128());
    let mut events = vec![];
    for n in 1..=3 {
        events.push(Owned(unsafe {
            CreateEventW(None, true, false, &signal(&token, n))?
        }));
    }
    let params = HSTRING::from(format!("{op} --progress={token}"));
    unsafe {
        let mut run = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            hwnd,
            fMask: SEE_MASK_NOCLOSEPROCESS
                | SEE_MASK_NOASYNC
                | SEE_MASK_FLAG_NO_UI
                | SEE_MASK_UNICODE,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: PCWSTR(working.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let result = ShellExecuteExW(&mut run);
        CoUninitialize();
        if let Err(e) = result {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(e.into());
        }
        if run.hProcess.is_invalid() {
            return Err("Windows 未返回安装进程。".into());
        }
        Ok(Some(Job {
            process: Owned(run.hProcess),
            events,
        }))
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Working(usize),
    Done,
    Error(&'static str),
}
struct Panel {
    mode: Operation,
    state: State,
    focus: usize,
    hover: usize,
}
impl Panel {
    fn draw(&self, c: &Canvas) {
        let title = ui::color(0xf2f3f8, 0x202333);
        let sub = ui::color(0xadaebf, 0x585f73);
        let fill = ui::color(0x1d1e28, 0xffffff);
        let accent = ui::color(0xbea8ff, 0x6340b5);
        let green = ui::color(0x78e5cb, 0x08775f);
        let field = ui::color(0x292b38, 0xe8eaf4);
        let running = matches!(self.state, State::Working(_));
        crate::view::brand(c, 36., 24.);
        c.text(Rect(87., 19., 308., 34.), "Klyra", 20, true, title, Left);
        c.text(
            Rect(87., 48., 322., 22.),
            env!("CARGO_PKG_VERSION"),
            12,
            false,
            sub,
            Left,
        );
        if !running && self.state != State::Done {
            c.fill(LANG, 8., field);
            c.text(LANG, t("English", "简体中文"), 13, false, title, Center);
        }
        c.text(
            Rect(32., 87., 590., 43.),
            self.mode.title(),
            26,
            true,
            title,
            Left,
        );
        let (a, b) = match self.mode {
            Operation::Replace => (
                t(
                    "先移除 ClevoLEDKeyboardControl，再安装 Klyra。",
                    "Classic will be removed before Klyra is installed.",
                ),
                t(
                    "保留原配置。多应用规则和计划需要重新设置。",
                    "Settings stay in place. Recreate multi-app rules and schedules.",
                ),
            ),
            Operation::Upgrade => (
                t(
                    "更新后自动打开 Klyra。灯效、音源和启动偏好保持不变。",
                    "Your lighting, audio source and startup choices will be kept.",
                ),
                t(
                    "请先保存正在编辑的内容。",
                    "Save any unfinished edits before continuing.",
                ),
            ),
            Operation::Install => (
                t(
                    "安装键盘应用和服务，登录 Windows 时在后台启动。",
                    "Install the app and keyboard service. Start in the tray at sign-in.",
                ),
                t(
                    "需要机型对应的 Control Center 驱动。",
                    "Requires the Control Center driver for this model.",
                ),
            ),
            Operation::Remove => (
                t(
                    "移除程序和键盘服务，保留个人配置。",
                    "The app and service will be removed. Settings will stay on this PC.",
                ),
                t(
                    "正在运行的 Klyra 会先自动退出。",
                    "Running Klyra windows close first.",
                ),
            ),
        };
        for (i, label) in [a, b].into_iter().enumerate() {
            c.text(
                Rect(33., 136. + i as f32 * 27., 584., 25.),
                label,
                14,
                false,
                sub,
                Left,
            );
        }
        c.fill(Rect(32., 209., 586., 104.), 13., fill);
        let current = match self.state {
            State::Working(n) => n,
            State::Done => 4,
            _ => 0,
        };
        for (i, label) in self.mode.steps().iter().enumerate() {
            let x = 106. + i as f32 * 146.;
            let done = i < current;
            let selected = i == current;
            if i > 0 {
                c.line(
                    (x - 127., 244.),
                    (x - 19., 244.),
                    if done || selected { green } else { field },
                    2.,
                );
            }
            let col = if done {
                green
            } else if selected {
                accent
            } else {
                sub
            };
            c.dot(x, 244., 13., if selected || done { col } else { field });
            let step = if done {
                "✓".into()
            } else {
                (i + 1).to_string()
            };
            c.text(
                Rect(x - 16., 230., 32., 28.),
                &step,
                13,
                true,
                if done || selected {
                    ui::color(0x12131c, 0xffffff)
                } else {
                    sub
                },
                Center,
            );
            c.text(
                Rect(x - 71., 265., 142., 32.),
                label,
                13,
                selected,
                col,
                Center,
            );
        }
        let (status, ink) = match self.state {
            State::Ready => (
                t(
                    "需要 Windows 管理员授权",
                    "Windows will ask for administrator access",
                ),
                sub,
            ),
            State::Working(n) => (self.mode.steps()[n], accent),
            State::Done => (
                if self.mode == Operation::Remove {
                    t("卸载完成", "Uninstalled")
                } else {
                    t("安装完成，正在打开 Klyra…", "Opening Klyra…")
                },
                green,
            ),
            State::Error(s) => (s, ui::color(0xff97ab, 0xa92445)),
        };
        c.text(Rect(32., 319., 586., 33.), status, 13, false, ink, Left);
        if !running && self.state != State::Done {
            for (i, (rect, label)) in [(PRIMARY, self.mode.action()), (BACK, t("取消", "Cancel"))]
                .into_iter()
                .enumerate()
            {
                c.fill(rect, 8., if i == 0 { accent } else { field });
                c.text(
                    rect,
                    label,
                    if ui::en() { 12 } else { 14 },
                    true,
                    if i == 0 {
                        ui::color(0x211831, 0xffffff)
                    } else {
                        title
                    },
                    Center,
                );
            }
            for (i, r) in [PRIMARY, BACK, LANG].iter().enumerate() {
                if self.focus == i || self.hover == i {
                    c.stroke(r.inset(-2.), 10., accent, 1.3);
                }
            }
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        let _ = PostMessageW(hwnd, DISMISS, WPARAM(0), LPARAM(0));
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
struct Window(HWND, HICON);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
            let _ = DestroyIcon(self.1);
        }
    }
}
pub(super) fn run(remove: bool, upgrade: bool, replace: bool, confirmed: bool) -> Outcome<bool> {
    let mode = Operation::choose(remove, upgrade, replace);
    let mut prefs = ui::native();
    prefs.activate();
    if confirmed || remove {
        if remove {
            let note=HSTRING::from(t("卸载 Klyra 和键盘服务？\n\n正在运行的 Klyra 会自动退出，个人设置会保留。","Remove Klyra and its keyboard service?\n\nRunning Klyra windows close automatically. Your settings will be kept."));
            if unsafe {
                MessageBoxW(
                    None,
                    &note,
                    w!("Klyra"),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                )
            } != IDYES
            {
                return Ok(false);
            }
        } else {
            let _ = driver()?;
            crate::profile::Store::user()?.check_upgrade(false)?;
        }
        let Some(job) = launch(HWND::default(), mode)? else {
            return Ok(false);
        };
        unsafe {
            if WaitForSingleObject(job.process.0, INFINITE) != WAIT_OBJECT_0 {
                return Err("无法获取安装结果".into());
            }
            let mut code = 1;
            GetExitCodeProcess(job.process.0, &mut code)?;
            if code != 0 {
                return Err(t(
                    "操作未完成，请查看安装日志 setup.log。",
                    "Operation failed. See setup.log.",
                )
                .into());
            }
        }
        return Ok(true);
    }
    let mut panel = Panel {
        mode,
        state: State::Ready,
        focus: 1,
        hover: usize::MAX,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
        let icon = crate::app_icon()?;
        let class = WNDCLASSW {
            hInstance: instance.into(),
            lpszClassName: w!("Klyra.Setup.Window.4"),
            lpfnWndProc: Some(proc),
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        let dpi = GetDpiForSystem();
        let scale = (dpi as f32 / 96.)
            .min((GetSystemMetrics(SM_CXSCREEN) - 40) as f32 / WIDTH)
            .min((GetSystemMetrics(SM_CYSCREEN) - 110) as f32 / HEIGHT)
            .max(0.5);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: (WIDTH * scale) as i32,
            bottom: (HEIGHT * scale) as i32,
        };
        AdjustWindowRectExForDpi(&mut rect, style, false, WINDOW_EX_STYLE(0), dpi)?;
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("Klyra"),
            style,
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
            w,
            h,
            None,
            None,
            instance,
            None,
        )?;
        let _window = Window(hwnd, icon);
        let canvas = Canvas::bitmap((WIDTH * scale) as i32, (HEIGHT * scale) as i32)?;
        let mut job: Option<Job> = None;
        let mut done = None;
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(hwnd, None, false);

        SetTimer(hwnd, 1, 90, None);
        let mut msg = MSG::default();
        let mut pressed = usize::MAX;
        loop {
            let code = GetMessageW(&mut msg, None, 0, 0).0;
            if code <= 0 {
                return Ok(false);
            }
            let hit = || {
                [PRIMARY, BACK, LANG]
                    .iter()
                    .position(|r| {
                        r.contains(
                            msg.lParam.0 as i16 as f32 / scale,
                            (msg.lParam.0 >> 16) as i16 as f32 / scale,
                        )
                    })
                    .unwrap_or(usize::MAX)
            };
            let before = (panel.state, panel.hover, panel.focus, ui::en());
            let mut command = usize::MAX;
            match msg.message {
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut paint);
                    let mut rect = RECT::default();
                    GetClientRect(hwnd, &mut rect)?;
                    let result = canvas.draw(
                        dc,
                        rect.right,
                        rect.bottom,
                        scale * 96.,
                        ui::color(0x14151c, 0xf4f5f9),
                        |c| panel.draw(c),
                    );
                    let _ = EndPaint(hwnd, &paint);
                    result?;
                }
                WM_TIMER => {
                    if let Some(task) = &job {
                        let n = task
                            .events
                            .iter()
                            .rposition(|e| WaitForSingleObject(e.0, 0) == WAIT_OBJECT_0)
                            .map_or(0, |i| i + 1);
                        panel.state = State::Working(n);
                        if WaitForSingleObject(task.process.0, 0) == WAIT_OBJECT_0 {
                            let mut code = 1;
                            GetExitCodeProcess(task.process.0, &mut code)?;
                            job = None;
                            if code == 0 {
                                panel.state = State::Done;
                                done = Some(Instant::now());
                            } else {
                                panel.state = State::Error(t(
                                    "操作失败。请退出旧程序后重试，详情见 setup.log。",
                                    "Close the old app and retry. See setup.log for details.",
                                ));
                            }
                        }
                    }
                    if done
                        .is_some_and(|then: Instant| then.elapsed() >= Duration::from_millis(560))
                    {
                        return Ok(true);
                    }
                }
                WM_LBUTTONDOWN => {
                    pressed = hit();
                    panel.focus = pressed;
                }
                WM_LBUTTONUP => {
                    if pressed == hit() {
                        command = pressed;
                    }
                    pressed = usize::MAX;
                }
                WM_MOUSEMOVE => panel.hover = hit(),
                DISMISS => command = 1,

                WM_KEYDOWN => match VIRTUAL_KEY(msg.wParam.0 as u16) {
                    VK_ESCAPE => command = 1,
                    VK_RETURN | VK_SPACE => command = panel.focus,
                    VK_TAB => panel.focus = if panel.focus < 2 { panel.focus + 1 } else { 0 },
                    _ => {}
                },
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if job.is_none() && done.is_none() {
                match command {
                    0 => {
                        if !remove && driver().is_err() {
                            panel.state = State::Error(t(
                                "未找到驱动，请先安装对应机型的 Control Center。",
                                "Install the Control Center driver for this model first.",
                            ));
                        } else if !remove
                            && crate::profile::Store::user()?
                                .check_upgrade(replace)
                                .is_err()
                        {
                            panel.state = State::Error(t(
                                "无法读取原配置，已停止升级。请检查配置文件。",
                                "Cannot read your settings. Check the configuration and retry.",
                            ));
                        } else {
                            match launch(hwnd, mode) {
                                Ok(Some(task)) => {
                                    job = Some(task);
                                    panel.state = State::Working(0);
                                }
                                Ok(None) if confirmed => {
                                    std::process::exit(ERROR_CANCELLED.0 as i32)
                                }
                                Ok(None) => panel.state = State::Ready,
                                Err(e) => {
                                    record_result(
                                        remove,
                                        &Err(format!("启动安装助手失败。{e}").into()),
                                    );
                                    panel.state = State::Error(t(
                                        "无法启动安装助手，请查看 Klyra 文件夹中的 setup.log。",
                                        "Cannot launch setup. See setup.log in the Klyra data folder.",
                                    ))
                                }
                            }
                        }
                    }
                    1 => return Ok(false),
                    2 => {
                        prefs.language = if ui::en() {
                            ui::Language::Chinese
                        } else {
                            ui::Language::English
                        };
                        prefs.activate();
                        panel.state = State::Ready;
                    }
                    _ => {}
                }
            }
            if before != (panel.state, panel.hover, panel.focus, ui::en()) {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_shell_paths_keep_unicode_and_never_hardcode_a_package_name() {
        assert_eq!(
            shell_path(Path::new(
                r"\\?\C:\Users\Test Name\AppData\Local\Packages\宿主\LocalCache\Local\Klyra\KlyraSetup.exe"
            )),
            Path::new(
                r"C:\Users\Test Name\AppData\Local\Packages\宿主\LocalCache\Local\Klyra\KlyraSetup.exe"
            )
        );
        assert_eq!(
            shell_path(Path::new(r"\\?\UNC\server\share\folder\KlyraSetup.exe")),
            Path::new(r"\\server\share\folder\KlyraSetup.exe")
        );
        assert_eq!(
            shell_path(Path::new(r"D:\build\KlyraSetup.exe")),
            Path::new(r"D:\build\KlyraSetup.exe")
        );
    }
    #[test]
    fn helper_uses_an_existing_absolute_directory_with_no_dependency_on_the_parent() -> Outcome<()>
    {
        let file = env::current_exe()?;
        let dir = known(&FOLDERID_System)?;
        let (exe, work) = launch_paths(&file, &dir)?;
        assert_eq!(
            fs::canonicalize(exe.to_os_string())?,
            fs::canonicalize(&file)?
        );
        assert_eq!(work.to_os_string(), dir.as_os_str());
        assert!(launch_paths(Path::new("KlyraSetup.exe"), &dir).is_err());
        assert!(launch_paths(&file, Path::new(".")).is_err());
        assert!(launch_paths(&file, &file).is_err());
        assert!(launch_paths(&file.with_file_name("missing-setup-file-test.exe"), &dir).is_err());
        Ok(())
    }
    #[test]
    fn classic_replacement_is_a_single_ordered_flow() -> Outcome<()> {
        let op = Operation::choose(false, true, true);
        assert_eq!(op, Operation::Replace);
        assert_eq!(
            op.steps(),
            ["检查环境", "卸载经典版", "安装 Klyra", "验证服务"]
        );
        assert_eq!(Operation::choose(true, true, true), Operation::Remove);
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        let c = Canvas::bitmap(650, 438)?;
        if let Some(path) = env::var_os("CLEVO_FLOW_SHOTS") {
            fs::create_dir_all(&path)?;
            for (label, state) in [
                ("setup", State::Ready),
                ("setup-progress", State::Working(1)),
            ] {
                let panel = Panel {
                    mode: op,
                    state,
                    focus: usize::MAX,
                    hover: usize::MAX,
                };
                crate::paint::snapshot(
                    &c,
                    &PathBuf::from(&path).join(format!("{label}.png")),
                    650,
                    438,
                    96.,
                    0x14151c,
                    |c| panel.draw(c),
                )?;
            }
        }
        drop(c);
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
}
