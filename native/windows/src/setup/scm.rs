//! Install the new RGB-only service under its own name. Never repoint or
//! delete an existing .NET service. Its start mode is preserved for rollback.
use crate::Outcome;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{Foundation::*, System::Services::*},
};

pub const LEGACY: PCWSTR = w!("ClevoLEDKeyboardControlService");
pub const FLOW: PCWSTR = w!("ClevoLightingFlow");
const ACCESS: u32 = SERVICE_QUERY_CONFIG
    | SERVICE_QUERY_STATUS
    | SERVICE_START
    | SERVICE_STOP
    | SERVICE_CHANGE_CONFIG;

pub struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

pub fn binary(exe: &Path) -> String {
    format!("\"{}\" --service", exe.display())
}
pub fn manager() -> Outcome<Handle> {
    Ok(Handle(unsafe {
        OpenSCManagerW(None, None, SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?
    }))
}

/// Exercise the same RPC calls used during migration without requesting
/// create, change or stop rights. Used by the packaged --check entry point.
pub fn check_installed() -> Outcome<()> {
    let manager = Handle(unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT)? });
    for name in [LEGACY, FLOW] {
        if let Some(service) = manager.open(name, SERVICE_QUERY_CONFIG)? {
            service.config()?;
        }
    }
    Ok(())
}

// QueryServiceConfigW accepts at most 8 KiB, measured in bytes rather than
// machine words. A larger buffer fails at the RPC boundary (0x800706F7).
const MAX_CONFIG_BYTES: u32 = 8192;
fn config_words(bytes: u32) -> Outcome<usize> {
    if !(std::mem::size_of::<QUERY_SERVICE_CONFIGW>() as u32..=MAX_CONFIG_BYTES).contains(&bytes) {
        return Err(format!("服务配置长度无效（{bytes} 字节）").into());
    }
    Ok((bytes as usize).div_ceil(std::mem::size_of::<usize>()))
}

impl Handle {
    pub fn classic_for_upgrade(&self) -> Outcome<Option<Self>> {
        self.open(LEGACY, ACCESS | 0x10000)
    }
    pub fn get(&self, flow: bool) -> Outcome<Option<Self>> {
        let (name, access) = if flow {
            (FLOW, ACCESS | 0x10000)
        } else {
            (LEGACY, ACCESS)
        };
        self.open(name, access)
    }
    fn open(&self, name: PCWSTR, access: u32) -> Outcome<Option<Self>> {
        match unsafe { OpenServiceW(self.0, name, access) } {
            Ok(h) => Ok(Some(Self(h))),
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn recreate_classic(&self, path: &Path, mode: u32) -> Outcome<Self> {
        let cmd = HSTRING::from(format!("\"{}\"", path.display()));
        let start = Instant::now();
        loop {
            match unsafe {
                CreateServiceW(
                    self.0,
                    LEGACY,
                    w!("ClevoLEDKeyboardControl Service"),
                    ACCESS,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_START_TYPE(mode),
                    SERVICE_ERROR_NORMAL,
                    &cmd,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            } {
                Ok(handle) => return Ok(Self(handle)),
                Err(e)
                    if e.code() == ERROR_SERVICE_MARKED_FOR_DELETE.to_hresult()
                        && start.elapsed() < Duration::from_secs(5) =>
                {
                    thread::sleep(Duration::from_millis(100))
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    pub fn create(&self, path: &Path) -> Outcome<Self> {
        let command = HSTRING::from(binary(path));
        let handle = unsafe {
            CreateServiceW(
                self.0,
                FLOW,
                w!("Klyra · 键盘服务"),
                ACCESS | 0x10000,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                &command,
                None,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self(handle))
    }
    pub fn config(&self) -> Outcome<(u32, String)> {
        // QUERY_SERVICE_CONFIGW and every returned string share one aligned
        // buffer. Copy the string before its storage goes out of scope.
        let mut needed = 0;
        match unsafe { QueryServiceConfigW(self.0, None, 0, &mut needed) } {
            Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
            Err(e) => return Err(format!("查询服务配置长度失败。{e}").into()),
            Ok(()) => return Err("服务未返回所需配置长度".into()),
        }
        // The service can change between the size probe and the copy.
        for _ in 0..3 {
            let capacity = needed;
            let mut storage = vec![0usize; config_words(capacity)?];
            let cfg = storage.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
            match unsafe { QueryServiceConfigW(self.0, Some(cfg), capacity, &mut needed) } {
                Ok(()) => {
                    // The API returns pointers into storage. Copy before drop.
                    let config = unsafe { &*cfg };
                    if config.lpBinaryPathName.is_null() {
                        return Err("服务缺少可执行文件路径".into());
                    }
                    return Ok((config.dwStartType.0, unsafe {
                        config.lpBinaryPathName.to_string()?
                    }));
                }
                Err(e)
                    if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() && needed > capacity =>
                {
                    continue
                }
                Err(e) => return Err(format!("读取服务配置失败（{capacity} 字节）。{e}").into()),
            }
        }
        Err("服务配置正在变化，请稍后重试".into())
    }
    pub fn owns(&self, exe: &Path) -> Outcome<()> {
        let (_, value) = self.config()?;
        if !value.eq_ignore_ascii_case(&binary(exe)) {
            return Err("同名服务指向其他程序，已保留原服务".into());
        }
        Ok(())
    }
    fn status(&self) -> Outcome<SERVICE_STATUS_CURRENT_STATE> {
        let mut status = SERVICE_STATUS::default();
        unsafe {
            QueryServiceStatus(self.0, &mut status)?;
        }
        Ok(status.dwCurrentState)
    }
    pub fn running(&self) -> Outcome<bool> {
        Ok(self.status()? != SERVICE_STOPPED)
    }
    fn wait(&self, wanted: SERVICE_STATUS_CURRENT_STATE) -> Outcome<()> {
        let start = Instant::now();
        loop {
            let cur = self.status()?;
            if cur == wanted {
                return Ok(());
            }
            if wanted == SERVICE_RUNNING && cur == SERVICE_STOPPED {
                return Err("服务未能启动，请检查驱动及服务日志".into());
            }
            if start.elapsed() > Duration::from_secs(20) {
                return Err("等待键盘服务超时".into());
            }
            thread::sleep(Duration::from_millis(125));
        }
    }
    pub fn stop(&self) -> Outcome<()> {
        match self.status()? {
            SERVICE_STOPPED => return Ok(()),
            SERVICE_STOP_PENDING => {}
            _ => unsafe {
                ControlService(self.0, SERVICE_CONTROL_STOP, &mut SERVICE_STATUS::default())?;
            },
        }
        self.wait(SERVICE_STOPPED)
    }
    pub fn start(&self) -> Outcome<()> {
        if self.status()? == SERVICE_STOPPED {
            unsafe {
                StartServiceW(self.0, None)?;
            }
        }
        self.wait(SERVICE_RUNNING)
    }
    pub fn mode(&self, kind: u32) -> Outcome<()> {
        if !(2..=4).contains(&kind) {
            return Err("不支持的旧服务启动方式".into());
        }
        unsafe {
            ChangeServiceConfigW(
                self.0,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_START_TYPE(kind),
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )?;
        }
        Ok(())
    }
    pub fn update_display_name(&self) -> Outcome<()> {
        unsafe {
            ChangeServiceConfigW(
                self.0,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_START_TYPE(SERVICE_NO_CHANGE),
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                None,
                None,
                None,
                None,
                None,
                None,
                w!("Klyra · 键盘服务"),
            )?;
        }
        Ok(())
    }
    /// Only an instance verified against our fixed earlier binary may move.
    /// Keep the existing service identity, permissions and recovery policy.
    pub fn move_binary(&self, from: &Path, to: &Path) -> Outcome<()> {
        self.owns(from)?;
        let path = HSTRING::from(binary(to));
        unsafe {
            ChangeServiceConfigW(
                self.0,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_START_TYPE(SERVICE_NO_CHANGE),
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                &path,
                None,
                None,
                None,
                None,
                None,
                None,
            )?;
        }
        Ok(())
    }
    pub fn remove(&self) -> Outcome<()> {
        self.stop()?;
        unsafe {
            DeleteService(self.0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_size_is_aligned_but_never_passes_16k_to_scm() {
        for n in [416, 417, 8191, 8192] {
            let allocated = config_words(n).unwrap() * std::mem::size_of::<usize>();
            assert!((n as usize..=8192).contains(&allocated));
        }
        for n in [0, 1, 8193, 16384, u32::MAX] {
            assert!(config_words(n).is_err());
        }
    }
    #[test]
    fn read_real_windows_service_config_without_mutation() -> Outcome<()> {
        let manager = Handle(unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT)? });
        let service = manager
            .open(w!("EventLog"), SERVICE_QUERY_CONFIG)?
            .ok_or("Windows Event Log service missing")?;
        let (_, path) = service.config()?;
        assert!(!path.is_empty());
        check_installed()?;
        Ok(())
    }
}
