//! Graceful upgrades of this product only. Restart Manager receives a verified
//! (PID, creation time) in this interactive session, never a file, service,
//! wildcard or untrusted process name. No force flag is used.
use super::*;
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
}
