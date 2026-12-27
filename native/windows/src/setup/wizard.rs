//! A single, unelevated installer window. The helper gets only fixed operations
//! and a random event prefix. These events change the progress display only.
mod presentation;
use super::*;
use crate::{
    interface as ui,
    interface::label as t,
    paint::{Align::*, Canvas, Rect},
};
use options::{Cache, Choices, Finish};
use std::{
    mem::size_of,
    time::{Duration, Instant},
};
use windows::Win32::{
    Graphics::{Dwm::*, Gdi::*},
    UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*},
};

const WIDTH: f32 = 696.;
const HEIGHT: f32 = 470.;
const CLASS: PCWSTR = w!("Klyra.Setup.Window.4");
const DISMISS: u32 = WM_APP + 42;
const AUTO_START: u32 = WM_APP + 43;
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
            Self::Replace => t("从经典版升级", "Upgrade Classic"),
            Self::Upgrade => t("更新 Klyra", "Update Klyra"),
            Self::Install => t("安装 Klyra", "Install Klyra"),
        }
    }
    fn action(self) -> &'static str {
        match self {
            Self::Remove => t("卸载 Klyra", "Uninstall Klyra"),
            Self::Replace => t("保留设置并升级", "Keep settings & upgrade"),
            Self::Upgrade => t("立即更新", "Update now"),
            Self::Install => t("开始安装", "Install Klyra"),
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
                t("退出并停止服务", "Stop app & service"),
                t("卸载程序", "Remove app"),
                t("清理安装记录", "Finish removal"),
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
    // Events 1–3 report stages. Event 4 is a cleanup notice, never a stage.
    for n in 1..=4 {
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
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Problem {
    Driver,
    Settings,
    Launch,
    Worker,
}
impl Problem {
    fn message(self) -> &'static str {
        match self {
            Self::Driver => t(
                "请先安装此机型的 Control Center 驱动，再重试。",
                "Install the Control Center driver for this model, then retry.",
            ),
            Self::Settings => t(
                "无法读取原有设置。请检查配置文件后重试。",
                "Check the existing settings file and retry.",
            ),
            Self::Launch => t(
                "安装助手无法启动。请检查文件位置和 Windows 权限。",
                "Check the installer location and Windows permissions.",
            ),
            Self::Worker => t(
                "操作未完成。请查看安装日志后重试。",
                "The operation did not finish. Check the log and retry.",
            ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Ready,
    ConfirmErase,
    Working(usize),
    Done(Finish),
    Error(Problem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Language,
    Desktop,
    Startup,
    Open,
    Cache,
    Erase,
    Primary,
    Back,
    Log,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    None,
    SwitchLanguage,
    Start,
    Close,
    ShowLog,
}

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub upgrade: bool,
    pub remove: bool,
    pub classic_start: Option<bool>,
    pub confirmed: bool,
}
impl Request {
    fn mode(self) -> Operation {
        Operation::choose(self.remove, self.upgrade, self.classic_start.is_some())
    }
}
struct Panel {
    mode: Operation,
    state: State,
    choices: Choices,
    cache: Option<Cache>,
    folder: String,
    driver: bool,
    installed_version: Option<String>,
    focus: Option<Control>,
    hover: Option<Control>,
    keyboard: bool,
    demo: bool,
}
impl Panel {
    fn for_setup(req: Request) -> Outcome<Self> {
        let mode = req.mode();
        let cache = if req.remove {
            crate::profile::Store::user()
                .ok()
                .and_then(|s| options::cache(&s.local_dir(), false).ok())
        } else {
            None
        };
        let choices = if req.remove {
            Choices::remove(cache.unwrap_or_default())
        } else {
            let existing = if req.upgrade {
                Some((desktop_present().unwrap_or(false), current_startup()?))
            } else {
                None
            };
            Choices::install(existing, req.classic_start)
        };
        let installed_version = get_value(HKEY_LOCAL_MACHINE, REMOVE, w!("DisplayVersion"))
            .filter(|v| v.len() <= 32 && semver::Version::parse(v).is_ok());
        Ok(Self {
            mode,
            state: State::Ready,
            choices,
            cache,
            folder: install_root()?.display().to_string(),
            driver: !req.remove && driver().is_ok(),
            installed_version,
            focus: Some(if req.remove {
                Control::Back
            } else {
                Control::Primary
            }),
            hover: None,
            keyboard: false,
            demo: false,
        })
    }

    fn demo(mode: Operation) -> Self {
        let cache = Cache {
            files: 2,
            bytes: 8_179_000,
        };
        let remove = mode == Operation::Remove;
        Self {
            mode,
            state: State::Ready,
            cache: Some(cache),
            choices: if remove {
                Choices::remove(cache)
            } else {
                Choices::install(None, None)
            },
            folder: r"C:\Program Files\Klyra".into(),
            driver: true,
            installed_version: (mode == Operation::Upgrade).then(|| "4.0.0-preview.5".into()),
            focus: Some(if remove {
                Control::Back
            } else {
                Control::Primary
            }),
            hover: None,
            keyboard: false,
            demo: true,
        }
    }

    fn remove(&self) -> bool {
        self.mode == Operation::Remove
    }
    fn bounds(&self, id: Control) -> Rect {
        let primary_width = match (self.state, self.mode) {
            (State::ConfirmErase, _) => {
                if ui::en() {
                    203.
                } else {
                    162.
                }
            }
            (State::Ready, Operation::Replace) => {
                if ui::en() {
                    198.
                } else {
                    156.
                }
            }
            _ => {
                if ui::en() {
                    156.
                } else {
                    125.
                }
            }
        };
        let x = WIDTH - 32. - primary_width;
        match id {
            Control::Language => Rect(590., 14., 82., 29.),
            Control::Desktop => Rect(32., 203., 632., 53.),
            Control::Startup => Rect(32., 256., 632., 53.),
            Control::Open => Rect(32., 309., 632., 53.),
            Control::Cache => Rect(32., 203., 632., 79.5),
            Control::Erase => Rect(32., 282.5, 632., 79.5),
            // A repeated click at the old Uninstall position goes back.
            Control::Primary if self.state == State::ConfirmErase => {
                Rect(x - 106., 409., primary_width, 42.)
            }
            Control::Back if self.state == State::ConfirmErase => {
                Rect(WIDTH - 126., 409., 94., 42.)
            }
            Control::Primary => Rect(x, 409., primary_width, 42.),
            Control::Back => Rect(x - 106., 409., 94., 42.),
            Control::Log => Rect(32., 410., 175., 40.),
        }
    }
    fn controls(&self) -> &'static [Control] {
        use Control::*;
        match self.state {
            State::Working(_) => &[],
            State::ConfirmErase => &[Back, Primary],
            State::Done(status) if !status.ok() => &[Log, Primary],
            State::Done(_) => &[Primary],
            State::Error(Problem::Launch | Problem::Worker) => &[Log, Back, Primary],
            State::Error(_) => &[Back, Primary],
            State::Ready if !self.remove() => &[Language, Desktop, Startup, Open, Back, Primary],
            State::Ready if self.cache.is_some_and(|c| c.files > 0) => {
                &[Language, Cache, Erase, Back, Primary]
            }
            State::Ready => &[Language, Erase, Back, Primary],
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<Control> {
        self.controls()
            .iter()
            .copied()
            .find(|id| self.bounds(*id).contains(x, y))
    }
    fn tab(&mut self, backward: bool) {
        let ids = self.controls();
        if ids.is_empty() {
            return;
        }
        let i = ids.iter().position(|c| Some(*c) == self.focus);
        let next = if backward {
            (i.unwrap_or(0) + ids.len() - 1) % ids.len()
        } else {
            i.map_or(0, |v| (v + 1) % ids.len())
        };
        self.keyboard = true;
        self.focus = Some(ids[next]);
    }
    fn set_state(&mut self, state: State) {
        self.state = state;
        self.hover = None;
        self.focus = match state {
            State::Working(_) => None,
            State::Done(_) => Some(Control::Primary),
            State::ConfirmErase | State::Error(_) => Some(Control::Back),
            State::Ready => Some(if self.remove() {
                Control::Back
            } else {
                Control::Primary
            }),
        };
    }
    fn cancel(&mut self) -> Command {
        match self.state {
            State::Working(_) => Command::None,
            State::ConfirmErase | State::Error(_) => {
                self.set_state(State::Ready);
                Command::None
            }
            _ => Command::Close,
        }
    }
    fn activate(&mut self, control: Control) -> Command {
        if !self.controls().contains(&control) {
            return Command::None;
        }
        match control {
            Control::Language => return Command::SwitchLanguage,
            Control::Desktop => self.choices.desktop ^= true,
            Control::Startup => self.choices.startup ^= true,
            Control::Open => self.choices.open ^= true,
            Control::Cache => self.choices.cache ^= true,
            Control::Erase => self.choices.erase ^= true,
            Control::Log => return Command::ShowLog,
            Control::Back => return self.cancel(),
            Control::Primary => match self.state {
                State::Done(_) => return Command::Close,
                State::Ready | State::Error(_) if self.remove() && self.choices.erase => {
                    // A double click or held Return must never confirm deletion.
                    self.set_state(State::ConfirmErase);
                }
                State::Ready | State::ConfirmErase | State::Error(_) => return Command::Start,
                State::Working(_) => {}
            },
        }
        Command::None
    }
    fn before_consent(&mut self) -> Option<Problem> {
        if self.remove() {
            return None;
        }
        self.driver = driver().is_ok();
        if !self.driver {
            return Some(Problem::Driver);
        }
        if crate::profile::Store::user()
            .and_then(|s| s.check_upgrade(self.mode == Operation::Replace))
            .is_err()
        {
            return Some(Problem::Settings);
        }
        None
    }
}
const FRAME: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
fn geometry(work: RECT, dpi: u32) -> windows::core::Result<(i32, i32)> {
    let mut margins = RECT::default();
    unsafe {
        AdjustWindowRectExForDpi(&mut margins, FRAME, false, WINDOW_EX_STYLE(0), dpi)?;
    }
    let ew = margins.right - margins.left;
    let eh = margins.bottom - margins.top;
    let scale = (dpi as f32 / 96.)
        .min((work.right - work.left - ew - 24) as f32 / WIDTH)
        .min((work.bottom - work.top - 24 - eh) as f32 / HEIGHT)
        .max(0.38);
    Ok((
        (WIDTH * scale).round() as i32 + ew,
        (HEIGHT * scale).round() as i32 + eh,
    ))
}
unsafe fn work_area(rect: &RECT) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
        info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = PostMessageW(hwnd, DISMISS, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        WM_DPICHANGED if lp.0 != 0 => {
            let to = *(lp.0 as *const RECT);
            let work = work_area(&to);
            if let Ok((w, h)) = geometry(work, (wp.0 & 0xffff) as u32) {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    to.left.min(work.right - w).max(work.left),
                    to.top.min(work.bottom - h).max(work.top),
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
struct Window(HWND, HICON, HINSTANCE);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
            let _ = UnregisterClassW(CLASS, self.2);
            let _ = DestroyIcon(self.1);
        }
    }
}

fn show_log(hwnd: HWND) -> Outcome<()> {
    let dir = crate::profile::Store::user()?.local_dir();
    let file = dir.join(crate::data_paths::SETUP_LOG);
    ensure_plain(&dir)?;
    ensure_plain(&file)?;
    let path = if file.is_file() { file } else { dir };
    let result = unsafe {
        ShellExecuteW(
            hwnd,
            w!("open"),
            &HSTRING::from(path.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as usize <= 32 {
        return Err("无法打开安装日志".into());
    }
    Ok(())
}

pub(super) fn run(req: Request) -> Outcome<bool> {
    let mut prefs = ui::native();
    prefs.font = 13;
    prefs.activate();
    let panel = Panel::for_setup(req)?;
    run_window(panel, prefs, Some(req))
}
pub(super) fn preview(remove: bool) -> Outcome<()> {
    let prefs = ui::Preferences::default();
    prefs.activate();
    run_window(
        Panel::demo(if remove {
            Operation::Remove
        } else {
            Operation::Install
        }),
        prefs,
        None,
    )?;
    Ok(())
}
enum Task {
    Helper(Job),
    Demo(Instant),
}
impl Task {
    fn poll(&self) -> Outcome<(usize, Option<bool>)> {
        match self {
            Self::Demo(start) => {
                let step = (start.elapsed().as_millis() / 550) as usize;
                Ok((step.min(3), (step >= 4).then_some(true)))
            }
            Self::Helper(job) => unsafe {
                let step = job.events[..3]
                    .iter()
                    .rposition(|e| WaitForSingleObject(e.0, 0) == WAIT_OBJECT_0)
                    .map_or(0, |i| i + 1);
                match WaitForSingleObject(job.process.0, 0) {
                    WAIT_TIMEOUT => Ok((step, None)),
                    WAIT_OBJECT_0 => {
                        let mut code = 1;
                        GetExitCodeProcess(job.process.0, &mut code)?;
                        Ok((step, Some(code == 0)))
                    }
                    _ => Err(windows::core::Error::from_win32().into()),
                }
            },
        }
    }
}
fn run_window(
    mut panel: Panel,
    mut prefs: ui::Preferences,
    request: Option<Request>,
) -> Outcome<bool> {
    // The interactive demo has no Request. Neither privileged work nor any
    // per-user changes are reachable when previewing the wizard.
    let confirmed = request.is_some_and(|r| r.confirmed);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance: HINSTANCE =
            windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?.into();
        let icon = crate::app_icon()?;
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(proc),
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            style: CS_DBLCLKS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        let work = work_area(&RECT {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        });
        let (w, h) = geometry(work, GetDpiForSystem())?;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &HSTRING::from(panel.mode.title()),
            FRAME,
            (work.left + work.right - w) / 2,
            (work.top + work.bottom - h) / 2,
            w,
            h,
            None,
            None,
            instance,
            None,
        )?;
        let _window = Window(hwnd, icon, instance);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&1i32).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            std::ptr::from_ref(&0x181110u32).cast(),
            4,
        );
        let canvas = Canvas::bitmap(w, h)?;
        let mut task: Option<Task> = None;
        let mut close_after = None;
        #[cfg(not(test))]
        {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        #[cfg(test)]
        let test_start = {
            assert!(panel.demo && request.is_none());
            tests::exercise(hwnd, &panel)?;
            Instant::now()
        };
        let _ = InvalidateRect(hwnd, None, false);
        if SetTimer(hwnd, 1, 95, None) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        // The app has already obtained an explicit install confirmation.
        // Only the validated, versioned update path can skip the ready page.
        if confirmed {
            PostMessageW(hwnd, AUTO_START, WPARAM(0), LPARAM(0))?;
        }
        let mut msg = MSG::default();
        let mut pressed = None;
        let mut tracking = false;
        loop {
            let code = GetMessageW(&mut msg, None, 0, 0).0;
            if code < 0 {
                return Err(windows::core::Error::from_win32().into());
            }
            if code == 0 {
                return Ok(matches!(panel.state, State::Done(_)));
            }
            if msg.hwnd != hwnd {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area)?;
            let scale = (area.right as f32 / WIDTH)
                .min(area.bottom as f32 / HEIGHT)
                .max(0.1);
            let hit = |p: &Panel| {
                p.hit(
                    msg.lParam.0 as i16 as f32 / scale,
                    (msg.lParam.0 >> 16) as i16 as f32 / scale,
                )
            };
            let before = (
                panel.state,
                panel.choices,
                panel.focus,
                panel.hover,
                panel.keyboard,
                ui::en(),
            );
            let mut command = Command::None;
            match msg.message {
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut paint);
                    let result = if area.right > 0 && area.bottom > 0 {
                        canvas.draw(
                            dc,
                            area.right,
                            area.bottom,
                            scale * 96.,
                            presentation::background(),
                            |c| panel.draw(c),
                        )
                    } else {
                        Ok(())
                    };
                    let _ = EndPaint(hwnd, &paint);
                    result?;
                }
                WM_TIMER => {
                    #[cfg(test)]
                    {
                        assert!(
                            test_start.elapsed() < Duration::from_secs(10),
                            "preview did not finish"
                        );
                        if matches!(panel.state, State::Done(_)) {
                            assert!(!ui::en());
                            if panel.remove() {
                                assert!(panel.choices.erase && !panel.choices.cache);
                            } else {
                                assert!(
                                    !panel.choices.desktop
                                        && !panel.choices.startup
                                        && !panel.choices.open
                                );
                            }
                            PostMessageW(
                                hwnd,
                                WM_KEYDOWN,
                                WPARAM(VK_RETURN.0 as usize),
                                LPARAM(0),
                            )?;
                        }
                    }
                    if let Some(current) = task.as_ref() {
                        let (step, completed) = current.poll()?;
                        panel.state = State::Working(step);
                        match completed {
                            None => {}
                            Some(false) => {
                                task = None;
                                panel.set_state(State::Error(Problem::Worker));
                            }
                            Some(true) => {
                                let deferred = matches!(current,Task::Helper(job) if WaitForSingleObject(job.events[3].0,0)==WAIT_OBJECT_0);
                                task = None;
                                let mut status = if let Some(req) = request {
                                    options::finish(
                                        panel.choices,
                                        req.remove,
                                        req.upgrade,
                                        req.classic_start,
                                        req.confirmed,
                                    )
                                } else {
                                    Finish::default()
                                };
                                status.deferred = deferred;
                                panel.set_state(State::Done(status));
                                if !panel.demo
                                    && status.ok()
                                    && !panel.remove()
                                    && panel.choices.open
                                {
                                    close_after = Some(Instant::now());
                                }
                            }
                        }
                    }
                    if close_after
                        .is_some_and(|then: Instant| then.elapsed() >= Duration::from_millis(900))
                    {
                        return Ok(true);
                    }
                }
                WM_LBUTTONDOWN => {
                    pressed = hit(&panel);
                    if pressed.is_some() {
                        panel.keyboard = false;
                        panel.focus = pressed;
                        if !cfg!(test) {
                            SetCapture(hwnd);
                        }
                    }
                }
                WM_LBUTTONDBLCLK => pressed = None,
                WM_LBUTTONUP => {
                    let clicked = pressed.take();
                    if !cfg!(test) {
                        let _ = ReleaseCapture();
                    }
                    if let Some(id) = clicked.filter(|_| clicked == hit(&panel)) {
                        command = panel.activate(id);
                    }
                }
                WM_MOUSEMOVE => {
                    if !tracking {
                        let mut event = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            ..Default::default()
                        };
                        tracking = TrackMouseEvent(&mut event).is_ok();
                    }
                    panel.hover = hit(&panel);
                }
                WM_MOUSELEAVE => {
                    panel.hover = None;
                    tracking = false;
                }
                DISMISS => {
                    if !matches!(panel.state, State::Working(_)) {
                        command = Command::Close;
                    }
                }
                AUTO_START if confirmed && panel.state == State::Ready => command = Command::Start,
                WM_KEYDOWN => match VIRTUAL_KEY(msg.wParam.0 as u16) {
                    VK_ESCAPE => command = panel.cancel(),
                    VK_TAB => panel.tab(GetKeyState(VK_SHIFT.0 as i32) < 0),
                    VK_RETURN | VK_SPACE if msg.lParam.0 & (1 << 30) == 0 => {
                        panel.keyboard = true;
                        if let Some(id) = panel.focus {
                            command = panel.activate(id);
                        }
                    }
                    _ => {}
                },
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if task.is_none() {
                match command {
                    Command::Close => return Ok(matches!(panel.state, State::Done(_))),
                    Command::SwitchLanguage => {
                        prefs.language = if ui::en() {
                            ui::Language::Chinese
                        } else {
                            ui::Language::English
                        };
                        prefs.activate();
                        let _ = SetWindowTextW(hwnd, &HSTRING::from(panel.mode.title()));
                    }
                    Command::Start => {
                        if request.is_none() {
                            task = Some(Task::Demo(Instant::now()));
                            panel.set_state(State::Working(0));
                        } else if let Some(problem) = panel.before_consent() {
                            panel.set_state(State::Error(problem));
                        } else {
                            match launch(hwnd, panel.mode) {
                                Ok(Some(job)) => {
                                    task = Some(Task::Helper(job));
                                    panel.set_state(State::Working(0));
                                }
                                Ok(None) if confirmed => return Ok(false),
                                Ok(None) => panel.set_state(State::Ready),
                                Err(e) => {
                                    record_result(
                                        panel.remove(),
                                        &Err(format!("启动安装助手失败。{e}").into()),
                                    );
                                    panel.set_state(State::Error(Problem::Launch));
                                }
                            }
                        }
                    }
                    Command::ShowLog if request.is_some() => {
                        let _ = show_log(hwnd);
                    }
                    _ => {}
                }
            }
            if before
                != (
                    panel.state,
                    panel.choices,
                    panel.focus,
                    panel.hover,
                    panel.keyboard,
                    ui::en(),
                )
            {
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
        Ok(())
    }

    // Drive only our own hidden preview window with real Win32 messages.
    // The test build cannot request elevation or open the user's application.
    pub(super) unsafe fn exercise(hwnd: HWND, p: &Panel) -> Outcome<()> {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r)?;
        let scale = (r.right as f32 / WIDTH).min(r.bottom as f32 / HEIGHT);
        let click = |rect: Rect| -> windows::core::Result<()> {
            let (x, y) = rect.center();
            let xy = LPARAM((x * scale).round() as isize | (((y * scale).round() as isize) << 16));
            PostMessageW(hwnd, WM_MOUSEMOVE, WPARAM(0), xy)?;
            PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), xy)?;
            PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), xy)
        };
        click(p.bounds(Control::Language))?;
        click(p.bounds(Control::Language))?;
        if p.remove() {
            click(p.bounds(Control::Cache))?;
            click(p.bounds(Control::Erase))?;
            click(p.bounds(Control::Primary))?;
            PostMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0))?;
            click(p.bounds(Control::Primary))?;
            PostMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_TAB.0 as usize), LPARAM(0))?;
            PostMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_RETURN.0 as usize), LPARAM(0))?;
        } else {
            click(p.bounds(Control::Desktop))?;
            click(p.bounds(Control::Startup))?;
            click(p.bounds(Control::Open))?;
            click(p.bounds(Control::Primary))?;
        }
        Ok(())
    }
    #[test]
    fn hidden_native_preview_routes_mouse_keyboard_confirmation_and_completion() -> Outcome<()> {
        for mode in [Operation::Install, Operation::Remove] {
            let prefs = ui::Preferences {
                language: ui::Language::Chinese,
                ..Default::default()
            };
            prefs.activate();
            assert!(run_window(Panel::demo(mode), prefs, None)?);
        }
        Ok(())
    }
    #[test]
    fn deletion_requires_a_second_different_action_and_cancel_never_launches() {
        let mut p = Panel::demo(Operation::Remove);
        assert!(!p.choices.erase);
        assert_eq!(p.focus, Some(Control::Back));
        assert_eq!(p.activate(Control::Primary), Command::Start);
        assert_eq!(p.activate(Control::Erase), Command::None);
        assert!(p.choices.erase);
        let (x, y) = p.bounds(Control::Primary).center();
        assert_eq!(p.activate(Control::Primary), Command::None);
        assert_eq!(p.state, State::ConfirmErase);
        assert_ne!(p.hit(x, y), Some(Control::Primary));
        assert_eq!(p.focus, Some(Control::Back));
        assert_eq!(p.activate(p.focus.unwrap()), Command::None);
        assert_eq!(p.state, State::Ready);
        assert_eq!(p.activate(Control::Primary), Command::None);
        assert_eq!(p.activate(Control::Primary), Command::Start);
        p.set_state(State::Working(1));
        assert_eq!(p.activate(Control::Primary), Command::None);
        assert_eq!(p.cancel(), Command::None);
        p.set_state(State::Error(Problem::Worker));
        assert_eq!(p.activate(Control::Primary), Command::None);
        assert_eq!(p.state, State::ConfirmErase);
        assert_eq!(p.cancel(), Command::None);
        assert_eq!(p.cancel(), Command::Close);
    }
    #[test]
    fn options_have_independent_hit_areas_keyboard_order_and_busy_lockout() {
        for mode in [
            Operation::Install,
            Operation::Upgrade,
            Operation::Replace,
            Operation::Remove,
        ] {
            let mut p = Panel::demo(mode);
            let original = p.choices;
            for control in p.controls() {
                let (x, y) = p.bounds(*control).center();
                assert_eq!(p.hit(x, y), Some(*control));
                p.focus = Some(*control);
                p.tab(false);
                p.tab(true);
                assert_eq!(p.focus, Some(*control));
            }
            assert_eq!(p.activate(Control::Language), Command::SwitchLanguage);
            for control in [
                Control::Desktop,
                Control::Startup,
                Control::Open,
                Control::Cache,
                Control::Erase,
            ] {
                let active = p.controls().contains(&control);
                assert_eq!(p.activate(control), Command::None);
                assert_eq!(p.choices != original, active);
                p.activate(control);
                assert_eq!(p.choices, original);
            }
            assert_eq!(p.hit(0., 0.), None);
            assert_eq!(p.hit(696., 470.), None);
            p.set_state(State::Working(2));
            assert!(p.controls().is_empty());
            assert_eq!(p.hit(601., 430.), None);
            p.set_state(State::Done(Finish::default()));
            assert_eq!(p.activate(Control::Primary), Command::Close);
        }
        let mut p = Panel::demo(Operation::Remove);
        for cache in [None, Some(Cache::default())] {
            p.cache = cache;
            p.choices = Choices::remove(cache.unwrap_or_default());
            assert_eq!(p.hit(50., 240.), None);
            assert_eq!(p.activate(Control::Cache), Command::None);
            assert!(!p.choices.cache);
        }
    }
    #[test]
    fn setup_fits_work_area_and_preserves_aspect_at_common_dpi() -> Outcome<()> {
        for (width, height, dpi) in [
            (1024, 700, 96),
            (1280, 680, 144),
            (1920, 1032, 192),
            (3840, 2060, 240),
            (800, 550, 144),
        ] {
            let work = RECT {
                left: -width,
                top: 0,
                right: 0,
                bottom: height,
            };
            let (w, h) = geometry(work, dpi)?;
            assert!(w <= width && h <= height && w >= 500 && h >= 350);
            let mut margins = RECT::default();
            unsafe {
                AdjustWindowRectExForDpi(&mut margins, FRAME, false, WINDOW_EX_STYLE(0), dpi)?;
            }
            let sx = (w - margins.right + margins.left) as f32 / WIDTH;
            let sy = (h - margins.bottom + margins.top) as f32 / HEIGHT;
            assert!((sx - sy).abs() < 0.003);
        }
        Ok(())
    }
    #[test]
    fn render_install_upgrade_and_remove_in_both_languages() -> Outcome<()> {
        let Some(path) = env::var_os("CLEVO_FLOW_SHOTS") else {
            return Ok(());
        };
        let path = PathBuf::from(path);
        fs::create_dir_all(&path)?;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        let mut p = Panel::demo(Operation::Install);
        let mut prefs = ui::Preferences {
            language: ui::Language::Chinese,
            ..Default::default()
        };
        let shot = |name: &str, p: &Panel, prefs: ui::Preferences, scale: f32| -> Outcome<()> {
            prefs.activate();
            let (w, h) = (
                (WIDTH * scale).round() as i32,
                (HEIGHT * scale).round() as i32,
            );
            let c = Canvas::bitmap(w, h)?;
            crate::paint::snapshot(
                &c,
                &path.join(format!("{name}.png")),
                w,
                h,
                96. * scale,
                presentation::background(),
                |c| p.draw(c),
            )?;
            Ok(())
        };
        p.demo = false;
        shot("setup-install", &p, prefs, 1.5)?;
        p.mode = Operation::Replace;
        shot("setup", &p, prefs, 1.5)?;
        p.set_state(State::Working(1));
        shot("setup-progress", &p, prefs, 1.5)?;
        p = Panel::demo(Operation::Upgrade);
        p.demo = false;
        p.choices.desktop = false;
        p.choices.startup = false;
        shot("setup-update", &p, prefs, 1.5)?;
        p = Panel::demo(Operation::Remove);
        p.demo = false;
        shot("setup-uninstall", &p, prefs, 1.5)?;
        p.choices.erase = true;
        p.activate(Control::Primary);
        shot("setup-erase", &p, prefs, 1.5)?;
        p.set_state(State::Done(Finish::default()));
        p.choices.erase = false;
        shot("setup-done", &p, prefs, 1.)?;
        p.set_state(State::Error(Problem::Worker));
        shot("setup-failed", &p, prefs, 1.)?;
        p.set_state(State::Ready);
        p.cache = Some(Cache::default());
        p.choices.cache = false;
        shot("setup-empty", &p, prefs, 1.)?;
        p = Panel::demo(Operation::Install);
        shot("setup-demo", &p, prefs, 1.)?;
        p.demo = false;
        p.driver = false;
        shot("setup-driver", &p, prefs, 1.)?;
        prefs.language = ui::Language::English;
        for (name, mode) in [
            ("install", Operation::Install),
            ("update", Operation::Upgrade),
            ("replace", Operation::Replace),
            ("remove", Operation::Remove),
        ] {
            let mut p = Panel::demo(mode);
            p.demo = false;
            shot(&format!("setup-en-{name}"), &p, prefs, 1.)?;
            if p.remove() {
                p.choices.erase = true;
                p.activate(Control::Primary);
                shot("setup-en-erase", &p, prefs, 1.)?;
            }
        }
        prefs.theme = ui::Theme::Light;
        let mut p = Panel::demo(Operation::Remove);
        p.demo = false;
        shot("setup-en-light", &p, prefs, 1.25)?;
        p.set_state(State::Working(1));
        shot("setup-en-progress", &p, prefs, 1.)?;
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
}
