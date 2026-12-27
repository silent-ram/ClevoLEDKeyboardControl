use clevo_engine::lighting::slot;
use std::{env, io};
use windows::{
    core::{s, w, Result, HSTRING},
    Win32::{
        Foundation::*,
        System::{LibraryLoader::*, Services::*, Threading::CreateMutexW},
    },
};

pub fn service_running() -> Result<bool> {
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?;
        let service = OpenServiceW(
            scm,
            w!("ClevoLEDKeyboardControlService"),
            SERVICE_QUERY_STATUS,
        );
        let _ = CloseServiceHandle(scm);
        let service = match service {
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => return Ok(false),
            other => other?,
        };
        let mut status = SERVICE_STATUS::default();
        let result = QueryServiceStatus(service, &mut status);
        let _ = CloseServiceHandle(service);
        result?;
        Ok(status.dwCurrentState != SERVICE_STOPPED)
    }
}

type SetColor = unsafe extern "system" fn(i32, *mut u8, i32) -> i32;
struct OutputLease(HANDLE);
impl OutputLease {
    fn claim(name: windows::core::PCWSTR) -> io::Result<Self> {
        unsafe {
            let handle = CreateMutexW(None, false, name).map_err(io::Error::other)?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    crate::interface::label(
                        "另一个会话正在控制键盘",
                        "Another session controls the keyboard",
                    ),
                ));
            }
            Ok(Self(handle))
        }
    }
}
impl Drop for OutputLease {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub(crate) struct Driver {
    _lease: OutputLease,
    module: HMODULE,
    set: SetColor,
    previous: Option<u32>,
}

impl Driver {
    pub(crate) fn open() -> io::Result<Self> {
        let lease = OutputLease::claim(w!(r"Global\ClevoLightingFlow.Device"))?;
        if service_running().map_err(io::Error::other)? {
            return Err(io::Error::other(crate::interface::label(
                "旧服务正在运行",
                "Classic service is running",
            )));
        }
        let local = env::current_exe()?.with_file_name("InsydeDCHU.dll");
        let path = if local.is_file() {
            local
        } else {
            crate::setup::driver().map_err(|e| io::Error::other(e.to_string()))?
        };
        unsafe {
            let module = LoadLibraryExW(
                &HSTRING::from(path.as_os_str()),
                None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .map_err(io::Error::other)?;
            let Some(entry) = GetProcAddress(module, s!("SetDCHU_Data")) else {
                let _ = FreeLibrary(module);
                return Err(io::Error::other(crate::interface::label(
                    "驱动缺少 SetDCHU_Data",
                    "Driver missing SetDCHU_Data",
                )));
            };
            // Vendor ABI matches DchuKeyboardDevice, four bytes per sequence slot.
            let set = std::mem::transmute::<unsafe extern "system" fn() -> isize, SetColor>(entry);
            Ok(Self {
                _lease: lease,
                module,
                set,
                previous: None,
            })
        }
    }

    pub(crate) fn write(&mut self, rgb: u32) {
        submit(&mut self.previous, rgb, |command, mut bytes| unsafe {
            (self.set)(command, bytes.as_mut_ptr(), bytes.len() as i32);
        });
    }
}

fn submit(previous: &mut Option<u32>, rgb: u32, mut send: impl FnMut(i32, [u8; 4])) {
    if *previous == Some(rgb) {
        return;
    }
    for i in 0..3 {
        send(103, slot(rgb, i).to_le_bytes())
    }
    *previous = Some(rgb);
}

impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.module);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_owner_at_a_time_and_a_failed_open_leaves_no_lease() {
        let name = HSTRING::from(format!(
            r"Local\ClevoLightingFlow.Test.{}",
            std::process::id()
        ));
        let name = windows::core::PCWSTR(name.as_ptr());
        let h = OutputLease::claim(name).unwrap();
        assert!(OutputLease::claim(name).is_err());
        drop(h);
        assert!(OutputLease::claim(name).is_ok());
    }
    #[test]
    fn sends_only_new_complete_three_slot_frames_in_vendor_order() {
        let mut previous = None;
        let mut transmitted = vec![];
        for rgb in [0x123456, 0x123456, 0xff0080, 0, 0] {
            submit(&mut previous, rgb, |cmd, bytes| {
                assert_eq!(cmd, 103);
                transmitted.push(bytes);
            });
        }
        assert_eq!(transmitted.len(), 9);
        for (i, &[g, r, b, tag]) in transmitted.iter().enumerate() {
            assert_eq!(tag, 0xf0 + (i % 3) as u8);
            assert_eq!(
                [r, g, b],
                [[0x12, 0x34, 0x56], [0xff, 0, 0x80], [0, 0, 0]][i / 3]
            );
        }
    }
}
