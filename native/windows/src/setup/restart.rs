//! Graceful upgrades and removal of this product only. Restart Manager
//! receives a verified (PID, creation time) in this interactive session, never
//! a file, service, wildcard or untrusted process name. No force flag is used.
use super::*;
use std::time::{Duration, Instant};
use windows::{
    core::PWSTR,
    Win32::System::{
        Diagnostics::ToolHelp::*, RemoteDesktop::ProcessIdToSessionId, RestartManager::*,
    },
};

struct NativeHandle(HANDLE);
impl Drop for NativeHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = RmEndSession(self.0);
        }
    }
}
fn identity(pid: u32, session: u32, exe: &Path) -> Option<(NativeHandle, RM_UNIQUE_PROCESS)> {
    if pid == std::process::id() || session == 0 {
        return None;
    }
    unsafe {
        let mut candidate = 0;
        ProcessIdToSessionId(pid, &mut candidate).ok()?;
        if candidate != session {
            return None;
        }
        let h = NativeHandle(
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
            .ok()?,
        );
        let mut buffer = vec![0u16; 32768];
        let mut size = buffer.len() as u32;
        QueryFullProcessImageNameW(
            h.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
        .ok()?;
        let actual = String::from_utf16(&buffer[..size as usize]).ok()?;
        if !actual.eq_ignore_ascii_case(&exe.to_string_lossy()) {
            return None;
        }
        let mut created = FILETIME::default();
        GetProcessTimes(
            h.0,
            &mut created,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
        )
        .ok()?;
        Some((
            h,
            RM_UNIQUE_PROCESS {
                dwProcessId: pid,
                ProcessStartTime: created,
            },
        ))
    }
}
fn running_desktop(exe: &Path) -> Outcome<Vec<(NativeHandle, RM_UNIQUE_PROCESS)>> {
    let mut result = vec![];
    unsafe {
        let mut session = 0;
        ProcessIdToSessionId(std::process::id(), &mut session)?;
        let processes = NativeHandle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Process32FirstW(processes.0, &mut entry)?;
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if exe.file_name().is_some_and(|name| {
                name.eq_ignore_ascii_case(std::ffi::OsStr::new(&*String::from_utf16_lossy(
                    &entry.szExeFile[..end],
                )))
            }) {
                if let Some(item) = identity(entry.th32ProcessID, session, exe) {
                    result.push(item);
                }
            }
            if Process32NextW(processes.0, &mut entry).is_err() {
                break;
            }
        }
    }
    Ok(result)
}
pub(super) fn close_installed(exe: &Path) -> Outcome<()> {
    let candidates = running_desktop(exe)?;
    if candidates.is_empty() {
        return Ok(());
    }
    if candidates.len() != 1 {
        return Err(crate::interface::label(
            "当前会话有多个 Klyra 实例，请先从托盘退出。",
            "Several instances are open. Quit from the tray first.",
        )
        .into());
    }
    let (process, app) = &candidates[0];
    unsafe {
        if WaitForSingleObject(process.0, 0) == WAIT_OBJECT_0 {
            return Ok(());
        }
        let mut id = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        RmStartSession(&mut id, 0, PWSTR(key.as_mut_ptr())).ok()?;
        let session = Session(id);
        RmRegisterResources(session.0, None, Some(std::slice::from_ref(app)), None).ok()?;
        let mut found = RM_PROCESS_INFO::default();
        let mut needed = 0;
        let mut count = 1;
        let mut reboot = 0;
        RmGetList(
            session.0,
            &mut needed,
            &mut count,
            Some(&mut found),
            &mut reboot,
        )
        .ok()?;
        if count == 0 && WaitForSingleObject(process.0, 0) == WAIT_OBJECT_0 {
            return Ok(());
        }
        if count != 1
            || found.Process.dwProcessId != app.dwProcessId
            || found.Process.ProcessStartTime != app.ProcessStartTime
            || found.strServiceShortName[0] != 0
            || reboot != 0
        {
            return Err(crate::interface::label(
                "无法安全识别正在运行的 Klyra 窗口，请先从托盘退出。",
                "Cannot verify the running app. Quit it from the tray.",
            )
            .into());
        }
        RmShutdown(session.0, 0, None).ok()?;
        if WaitForSingleObject(process.0, 5000) != WAIT_OBJECT_0 {
            return Err(crate::interface::label(
                "Klyra 尚未退出，未替换程序文件。",
                "Klyra is still running. No files were replaced.",
            )
            .into());
        }
    }
    Ok(())
}

struct Targets {
    class: PCWSTR,
    windows: Vec<HWND>,
}
unsafe extern "system" fn collect(hwnd: HWND, l: LPARAM) -> BOOL {
    let targets = &mut *(l.0 as *mut Targets);
    let mut name = [0u16; 96];
    let length = GetClassNameW(hwnd, &mut name) as usize;
    if length > 0 && name[..length] == *targets.class.as_wide() {
        targets.windows.push(hwnd);
    }
    TRUE
}
// One window class whose owner's full image path matches, in this session
// only. The calling process and other executables are never included.
fn imaged_windows(class: PCWSTR, exe: &Path) -> Outcome<Vec<(NativeHandle, HWND)>> {
    let mut targets = Targets {
        class,
        windows: vec![],
    };
    let mut session = 0;
    unsafe {
        EnumWindows(
            Some(collect),
            LPARAM(&mut targets as *mut Targets as isize),
        )?;
        ProcessIdToSessionId(std::process::id(), &mut session)?;
    }
    let (mut found, mut seen) = (vec![], vec![]);
    for hwnd in targets.windows {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 || seen.contains(&pid) {
            continue;
        }
        seen.push(pid);
        if let Some((process, _)) = identity(pid, session, exe) {
            found.push((process, hwnd));
        }
    }
    Ok(found)
}
// Closing normally may only hide this app to its tray. Setup posts EXIT,
// which saves and quits, then waits for each verified process. Nothing is
// forced. The count of windows asked is returned for diagnostics.
pub(crate) fn exit_windows(class: PCWSTR, exe: &Path) -> Outcome<usize> {
    let found = imaged_windows(class, exe)?;
    let mut asked = 0;
    for (_, hwnd) in &found {
        if unsafe { PostMessageW(*hwnd, crate::desktop::EXIT, WPARAM(0), LPARAM(0)) }.is_ok() {
            asked += 1;
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    for (process, _) in &found {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero()
            || unsafe { WaitForSingleObject(process.0, left.as_millis() as u32) } != WAIT_OBJECT_0
        {
            return Err(crate::interface::label(
                "Klyra 窗口未能退出，未做任何更改。请从托盘菜单选择「退出 Klyra」后重试。",
                "The Klyra window did not close. Nothing was changed. Choose Quit Klyra in the tray menu, then retry.",
            )
            .into());
        }
    }
    Ok(asked)
}
pub(super) fn exit_installed(exe: &Path) -> Outcome<()> {
    exit_windows(crate::desktop::CLASS, exe).map(|_| ())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_updater_never_selects_a_service_or_a_different_executable() -> Outcome<()> {
        let other = std::env::temp_dir().join("not-a-clevo-app.exe");
        assert!(running_desktop(&other)?.is_empty());
        assert!(identity(std::process::id(), 0, &std::env::current_exe()?).is_none());
        if let Some(pid) = bridge::running_pid()? {
            let mut session = 0;
            unsafe { ProcessIdToSessionId(std::process::id(), &mut session)? };
            assert!(identity(pid, session, &installed()?).is_none());
        }
        Ok(())
    }
    struct Guard(std::process::Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    // Spawns this test binary with a fixed test name, as an argument list and
    // without a shell. The child owns a hidden preview window until setup
    // asks it to exit.
    #[test]
    fn the_exit_request_reaches_only_a_verified_window_and_waits_for_it() -> Outcome<()> {
        use std::process::{Command, Stdio};
        const CHILD: &str = "desktop::tests::child_window_exits_when_setup_asks";
        let exe = env::current_exe()?;
        // No process of this image owns the installed window class.
        assert_eq!(exit_windows(crate::desktop::CLASS, &exe)?, 0);
        assert!(imaged_windows(
            crate::desktop::PREVIEW_CLASS,
            &env::temp_dir().join("not-a-clevo-app.exe")
        )?
        .is_empty());
        let mut command = Command::new(&exe);
        command
            .arg("--exact")
            .arg(CHILD)
            .env("KLYRA_SETUP_EXIT_CHILD", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = Guard(command.spawn()?);
        let started = Instant::now();
        while imaged_windows(crate::desktop::PREVIEW_CLASS, &exe)?.len() != 1 {
            if let Some(status) = child.0.try_wait()? {
                return Err(format!("子进程提前退出：{status}").into());
            }
            if started.elapsed() > Duration::from_secs(30) {
                return Err("子进程没有创建窗口".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let began = Instant::now();
        assert_eq!(exit_windows(crate::desktop::PREVIEW_CLASS, &exe)?, 1);
        loop {
            match child.0.try_wait()? {
                Some(status) => {
                    assert!(status.success(), "{status}");
                    break;
                }
                None if began.elapsed() < Duration::from_secs(10) => {
                    std::thread::sleep(Duration::from_millis(40))
                }
                None => panic!("收到退出请求的窗口没有退出"),
            }
        }
        assert!(imaged_windows(crate::desktop::PREVIEW_CLASS, &exe)?.is_empty());
        Ok(())
    }
}
