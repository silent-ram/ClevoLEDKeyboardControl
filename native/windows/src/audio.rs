//! Shared COM endpoint and executable identity helpers.
use windows::{
    core::{Result, PWSTR},
    Win32::{
        Foundation::CloseHandle,
        Media::Audio::*,
        System::{Com::*, Threading::*},
    },
};

pub(crate) fn endpoint() -> Result<(IMMDevice, String)> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let id = device.GetId()?;
        let name = id.to_string();
        CoTaskMemFree(Some(id.0.cast()));
        Ok((device, name?))
    }
}

pub(crate) fn path(pid: u32) -> Result<String> {
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result?;
    }
    Ok(String::from_utf16_lossy(&buffer[..len as usize]).to_lowercase())
}
