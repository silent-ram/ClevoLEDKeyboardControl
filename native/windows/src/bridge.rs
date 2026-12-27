//! A small optional Windows service. Only RGB crosses the session boundary.
//! One application, fixed six-byte messages, no paths, registry writes,
//! user-supplied command numbers, or serialized settings on this pipe.
use crate::device::{self, Driver};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Error, Result, PCWSTR, PWSTR},
    Win32::{
        Foundation::*,
        Security::{Authorization::*, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
        Storage::FileSystem::*,
        System::{
            Pipes::*,
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Services::*,
        },
    },
};

const NAME: PCWSTR = w!("ClevoLightingFlow");
const PIPE: PCWSTR = w!(r"\\.\pipe\ClevoLightingFlow.rgb.v1");
const HEARTBEAT: Duration = Duration::from_millis(450);
const EXPIRE: Duration = Duration::from_millis(1800);
const MAGIC: [u8; 3] = [b'C', b'L', 1];
static STOP: AtomicBool = AtomicBool::new(false);

fn packet(rgb: u32) -> [u8; 6] {
    let [b, g, r, _] = rgb.to_le_bytes();
    [MAGIC[0], MAGIC[1], MAGIC[2], r, g, b]
}
fn unpack(data: &[u8]) -> Option<u32> {
    if data.len() != 6 || data[..3] != MAGIC {
        return None;
    }
    Some(u32::from_le_bytes([data[5], data[4], data[3], 0]))
}
fn allowed(pid: u32) -> bool {
    let mut session = 0;
    unsafe {
        let console = WTSGetActiveConsoleSessionId();
        pid != 0
            && console != u32::MAX
            && console != 0
            && ProcessIdToSessionId(pid, &mut session).is_ok()
            && session == console
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Listener(Handle);
impl Listener {
    fn open(name: PCWSTR) -> Result<Self> {
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            // Administrators and SYSTEM own the server. Interactive users
            // get write-data, read/write attributes and synchronize, no pipe
            // instance creation. Reject remote connections independently.
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100182;;;IU)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
            let attr = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: FALSE,
            };
            let handle = CreateNamedPipeW(
                name,
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE
                    | PIPE_READMODE_MESSAGE
                    | PIPE_NOWAIT
                    | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                256,
                50,
                Some(&attr),
            );
            let err = Error::from_win32();
            let _ = LocalFree(HLOCAL(descriptor.0));
            if handle.is_invalid() {
                return Err(err);
            }
            Ok(Self(Handle(handle)))
        }
    }
    fn connect(&self) -> Result<Option<u32>> {
        unsafe {
            let h = self.0 .0;
            if let Err(e) = ConnectNamedPipe(h, None) {
                if e.code() == ERROR_PIPE_LISTENING.to_hresult() {
                    return Ok(None);
                }
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                    return Err(e);
                }
            }
            let mut pid = 0;
            GetNamedPipeClientProcessId(h, &mut pid)?;
            Ok(Some(pid))
        }
    }
    fn disconnect(&self) {
        unsafe {
            let _ = DisconnectNamedPipe(self.0 .0);
        }
    }
    fn latest(&self) -> Result<Option<u32>> {
        unsafe {
            let mut newest = None;
            // Never allow a busy writer to starve shutdown/session checks.
            for _ in 0..48 {
                let mut buf = [0u8; 6];
                let mut count = 0;
                match ReadFile(self.0 .0, Some(&mut buf), Some(&mut count), None) {
                    Ok(()) => {
                        newest =
                            Some(unpack(&buf[..count as usize]).ok_or(Error::from(E_INVALIDARG))?)
                    }
                    Err(e) if e.code() == ERROR_NO_DATA.to_hresult() => break,
                    Err(e) => return Err(e),
                }
            }
            Ok(newest)
        }
    }
}

pub struct Client {
    pipe: Handle,
    previous: Option<u32>,
    last: Instant,
}
pub fn running_pid() -> Result<Option<u32>> {
    unsafe {
        let manager = OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?;
        let service = OpenServiceW(manager, NAME, SERVICE_QUERY_STATUS);
        let _ = CloseServiceHandle(manager);
        let service = match service {
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => return Ok(None),
            other => other?,
        };
        let mut status = SERVICE_STATUS_PROCESS::default();
        let bytes = std::slice::from_raw_parts_mut(
            std::ptr::from_mut(&mut status).cast::<u8>(),
            std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
        );
        let result = QueryServiceStatusEx(service, SC_STATUS_PROCESS_INFO, Some(bytes), &mut 0);
        let _ = CloseServiceHandle(service);
        result?;
        match status.dwCurrentState {
            SERVICE_RUNNING if status.dwProcessId > 0 => Ok(Some(status.dwProcessId)),
            SERVICE_STOPPED => Ok(None),
            _ => Err(ERROR_SERVICE_CANNOT_ACCEPT_CTRL.to_hresult().into()),
        }
    }
}
impl Client {
    pub fn open(pid: u32) -> Result<Self> {
        Self::connect(PIPE, pid)
    }
    fn connect(name: PCWSTR, pid: u32) -> Result<Self> {
        unsafe {
            let pipe = Handle(
                CreateFileW(
                    name,
                    FILE_WRITE_DATA.0 | FILE_WRITE_ATTRIBUTES.0 | SYNCHRONIZE.0,
                    FILE_SHARE_MODE(0),
                    None,
                    OPEN_EXISTING,
                    SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    None,
                )
                .map_err(|e| Error::new(e.code(), "open RGB pipe"))?,
            );
            let mut server = 0;
            GetNamedPipeServerProcessId(pipe.0, &mut server)
                .map_err(|e| Error::new(e.code(), "query server"))?;
            if server != pid || pid == 0 {
                return Err(E_ACCESSDENIED.into());
            }
            SetNamedPipeHandleState(pipe.0, Some(&PIPE_NOWAIT), None, None)
                .map_err(|e| Error::new(e.code(), "non-blocking mode"))?;
            Ok(Self {
                pipe,
                previous: None,
                last: Instant::now(),
            })
        }
    }
    pub fn write(&mut self, rgb: u32) -> Result<()> {
        if self.previous == Some(rgb) && self.last.elapsed() < HEARTBEAT {
            return Ok(());
        }
        let bytes = packet(rgb);
        let mut written = 0;
        unsafe {
            WriteFile(self.pipe.0, Some(&bytes), Some(&mut written), None)?;
        }
        if written != bytes.len() as u32 {
            return Err(E_FAIL.into());
        }
        self.previous = Some(rgb);
        self.last = Instant::now();
        Ok(())
    }
}

fn serve(
    pipe: Listener,
    mut write: impl FnMut(u32),
    stop: &AtomicBool,
    exclusive: impl Fn() -> bool,
    permitted: impl Fn(u32) -> bool,
) {
    let mut owner = None;
    let mut last = Instant::now();
    let mut check = last;
    let mut lit = false;
    while !stop.load(Ordering::Acquire) {
        if check.elapsed() >= Duration::from_millis(500) {
            if !exclusive() {
                return;
            }
            check = Instant::now();
        }
        if owner.is_none() {
            match pipe.connect() {
                Ok(Some(pid)) if permitted(pid) => {
                    owner = Some(pid);
                    last = Instant::now();
                }
                Ok(None) => {}
                _ => pipe.disconnect(),
            }
        }
        if let Some(pid) = owner {
            let received = if permitted(pid) {
                pipe.latest()
            } else {
                Err(E_ACCESSDENIED.into())
            };
            match received {
                Ok(Some(rgb)) => {
                    write(rgb);
                    lit = rgb != 0;
                    last = Instant::now();
                }
                Ok(None) if last.elapsed() < EXPIRE => {}
                _ => {
                    if lit {
                        write(0);
                        lit = false;
                    }
                    pipe.disconnect();
                    owner = None;
                }
            }
        }
        let delay = if owner.is_none() {
            40
        } else if last.elapsed() > Duration::from_millis(120) {
            10
        } else {
            3
        };
        thread::sleep(Duration::from_millis(delay));
    }
    if lit && exclusive() {
        write(0);
    }
}

unsafe extern "system" fn control(
    code: u32,
    _event: u32,
    _data: *mut std::ffi::c_void,
    _ctx: *mut std::ffi::c_void,
) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => STOP.store(true, Ordering::Release),
        SERVICE_CONTROL_INTERROGATE => {}
        _ => return ERROR_CALL_NOT_IMPLEMENTED.0,
    }
    0
}
unsafe extern "system" fn service_main(_count: u32, _args: *mut PWSTR) {
    let Ok(handle) = RegisterServiceCtrlHandlerExW(NAME, Some(control), None) else {
        return;
    };
    let report = |state, code| {
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: if state == SERVICE_RUNNING {
                SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
            } else {
                0
            },
            dwWin32ExitCode: code,
            dwWaitHint: if state == SERVICE_START_PENDING {
                5000
            } else {
                0
            },
            ..Default::default()
        };
        let _ = SetServiceStatus(handle, &status);
    };
    report(SERVICE_START_PENDING, 0);
    if !matches!(device::service_running(), Ok(false)) {
        report(SERVICE_STOPPED, ERROR_SERVICE_ALREADY_RUNNING.0);
        return;
    }
    let Ok(pipe) = Listener::open(PIPE) else {
        report(SERVICE_STOPPED, ERROR_PIPE_BUSY.0);
        return;
    };
    let Ok(mut driver) = Driver::open() else {
        report(SERVICE_STOPPED, ERROR_MOD_NOT_FOUND.0);
        return;
    };
    report(SERVICE_RUNNING, 0);
    serve(
        pipe,
        |rgb| driver.write(rgb),
        &STOP,
        || matches!(device::service_running(), Ok(false)),
        allowed,
    );
    drop(driver);
    report(SERVICE_STOPPED, 0);
}
pub fn dispatch() -> Result<()> {
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(NAME.0.cast_mut()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_fully_formed_rgb_command_is_accepted() {
        for rgb in [0, 0x123456, 0xf0f1f2, 0xffffff] {
            assert_eq!(unpack(&packet(rgb)), Some(rgb));
        }
        assert_eq!(unpack(b"CL\x01\x00\x00"), None);
        assert_eq!(unpack(b"CL\x02\x00\x00\x00"), None);
        assert_eq!(unpack(b"CL\x01\x00\x00\x00\x01"), None);
        assert!(!allowed(0));
    }
    #[test]
    fn private_pipe_checks_server_identity_and_coalesces_frames() -> Result<()> {
        let name = windows::core::HSTRING::from(format!(
            r"\\.\pipe\ClevoLightingFlow.test.{}",
            std::process::id()
        ));
        let name = PCWSTR(name.as_ptr());
        let listener = Listener::open(name).expect("create test listener");
        assert!(Listener::open(name).is_err());
        assert!(Client::connect(name, 1).is_err());
        listener.disconnect();
        assert_eq!(listener.connect()?, None);
        let mut client = Client::connect(name, std::process::id()).expect("connect limited client");
        assert_eq!(listener.connect()?, Some(std::process::id()));
        assert_eq!(listener.latest()?, None);
        client.write(0x010203)?;
        client.write(0xabcdef)?;
        assert_eq!(listener.latest()?, Some(0xabcdef));
        client.write(0xabcdef)?;
        assert_eq!(listener.latest()?, None);
        listener.disconnect();
        assert!(client.write(0).is_err());
        Ok(())
    }

    #[test]
    fn virtual_device_receives_fresh_frames_and_goes_dark_on_disconnect() -> crate::Outcome<()> {
        use std::sync::{mpsc, Arc};
        let pid = std::process::id();
        let name =
            windows::core::HSTRING::from(format!(r"\\.\pipe\ClevoLightingFlow.timing.{pid}"));
        let (seen, rx) = mpsc::channel();
        let (ready, wait) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = stop.clone();
        let server = name.clone();
        let task = thread::spawn(move || {
            let pipe = Listener::open(PCWSTR(server.as_ptr())).unwrap();
            ready.send(()).unwrap();
            serve(
                pipe,
                |rgb| {
                    let _ = seen.send((rgb, Instant::now()));
                },
                &shutdown,
                || true,
                |owner| owner == pid,
            );
        });
        wait.recv_timeout(Duration::from_secs(2))?;
        let name = PCWSTR(name.as_ptr());
        let mut client = Client::connect(name, pid)?;
        let mut latencies = vec![];
        for rgb in 1..=51 {
            let sent = Instant::now();
            client.write(rgb)?;
            let (received, when) = rx.recv_timeout(Duration::from_secs(2))?;
            assert_eq!(received, rgb);
            if rgb > 1 {
                latencies.push((when - sent).as_micros());
            }
            thread::sleep(Duration::from_millis(17));
        }
        latencies.sort();
        println!(
            "50 RGB messages to virtual driver, median {} us, P95 {} us, maximum {} us",
            latencies[24], latencies[47], latencies[49]
        );
        drop(client);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2))?.0, 0);
        // A client that keeps its handle but stops sending heartbeats must
        // also go dark. Wait for the listener to become available again.
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut stale = loop {
            match Client::connect(name, pid) {
                Ok(value) => break value,
                Err(err)
                    if err.code() == ERROR_PIPE_BUSY.to_hresult() && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => return Err(err.into()),
            }
        };
        stale.write(0x120099)?;
        let (value, since) = rx.recv_timeout(Duration::from_secs(2))?;
        assert_eq!(value, 0x120099);
        let (value, timeout) = rx.recv_timeout(EXPIRE + Duration::from_secs(2))?;
        assert_eq!(value, 0);
        assert!(timeout.duration_since(since) >= EXPIRE);
        drop(stale);
        stop.store(true, Ordering::Release);
        task.join().unwrap();
        Ok(())
    }
}
