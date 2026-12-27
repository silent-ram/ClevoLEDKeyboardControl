//! A synchronous HTTPS transport for background workers only. Redirects are
//! disabled in WinHTTP. Only the installer GET may follow a GitHub asset URL.
use std::{
    ffi::c_void,
    io,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{
    core::{w, HSTRING},
    Win32::Networking::WinHttp::*,
};
const STAT_HOST: &str = "1417250850-29682anb03.ap-guangzhou.tencentscf.com";
const API: &str = "api.github.com";

struct Handle(*mut c_void);
impl Handle {
    fn new(ptr: *mut c_void) -> io::Result<Self> {
        if ptr.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(ptr))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
fn invalid() -> io::Error {
    io::Error::other("请求或响应无效")
}
fn asset_url(url: &str) -> io::Result<(&str, String)> {
    let (host, object) = url
        .strip_prefix("https://")
        .and_then(|v| v.split_once('/'))
        .ok_or_else(invalid)?;
    if !matches!(
        host,
        "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    ) || object.is_empty()
        || object.len() > 16384
        || !object
            .bytes()
            .all(|v| v.is_ascii_graphic() && !matches!(v, b'\\' | b'#'))
    {
        return Err(invalid());
    }
    Ok((host, format!("/{object}")))
}
enum Reply {
    Body(Vec<u8>),
    Location(String),
    Accepted,
}
fn transfer(
    host: &str,
    path: &str,
    payload: Option<&[u8]>,
    limit: usize,
    until: Instant,
    progress: &mut dyn FnMut(usize) -> bool,
) -> io::Result<Reply> {
    if cfg!(test) {
        return Err(io::Error::other("测试禁止访问外部服务"));
    }
    if !progress(0) {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    let result = (|| -> crate::Outcome<Reply> {
        // All handles are synchronous and scoped to this call. Keep the buffers
        // and header data alive until the response completes.
        unsafe {
            let agent = HSTRING::from(concat!("Klyra/", env!("CARGO_PKG_VERSION")));
            let session = Handle::new(WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                None,
                None,
                0,
            ))?;
            WinHttpSetTimeouts(
                session.0,
                5000,
                7000,
                10000,
                if payload.is_some() { 10000 } else { 18000 },
            )?;
            let conn = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
            let verb = if payload.is_some() {
                w!("POST")
            } else {
                w!("GET")
            };
            let req = Handle::new(WinHttpOpenRequest(
                conn.0,
                verb,
                &HSTRING::from(path),
                None,
                None,
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_BYPASS_PROXY_CACHE,
            ))?;
            let disabled = WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_AUTHENTICATION;
            WinHttpSetOption(
                Some(req.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disabled.to_ne_bytes()),
            )?;
            let headers = if payload.is_some() {
                "Content-Type: application/json\r\n"
            } else if host == "github.com" && path.ends_with("/releases.atom") {
                "Accept: application/atom+xml\r\n"
            } else if host == API {
                "Accept: application/vnd.github+json\r\n"
            } else {
                "Accept: application/octet-stream\r\n"
            };
            let headers: Vec<_> = headers.encode_utf16().collect();
            let len = payload.map_or(0, |p| p.len() as u32);
            WinHttpSendRequest(
                req.0,
                Some(&headers),
                payload.map(|p| p.as_ptr().cast()),
                len,
                len,
                0,
            )?;
            WinHttpReceiveResponse(req.0, null_mut())?;
            let mut code = 0u32;
            let mut size = 4;
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                None,
                Some(std::ptr::from_mut(&mut code).cast()),
                &mut size,
                null_mut(),
            )?;
            if payload.is_some() {
                return if code == 204 {
                    Ok(Reply::Accepted)
                } else {
                    Err(invalid().into())
                };
            }
            if (301..=303).contains(&code) || matches!(code, 307 | 308) {
                if host == API {
                    return Err(invalid().into());
                }
                let mut buf = vec![0u16; 16384];
                size = (buf.len() * 2) as u32;
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    None,
                    Some(buf.as_mut_ptr().cast()),
                    &mut size,
                    null_mut(),
                )?;
                let n = buf.iter().position(|&v| v == 0).ok_or_else(invalid)?;
                return Ok(Reply::Location(String::from_utf16(&buf[..n])?));
            }
            if code != 200 {
                return Err(invalid().into());
            }
            let mut data = Vec::with_capacity(limit.min(262144));
            let mut buf = vec![0u8; 65536];
            loop {
                if Instant::now() > until {
                    return Err(invalid().into());
                }
                let mut count = 0;
                WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count)?;
                if count == 0 {
                    break;
                }
                if data.len() + count as usize > limit {
                    return Err(invalid().into());
                }
                data.extend_from_slice(&buf[..count as usize]);
                if !progress(data.len()) {
                    return Err(io::Error::from(io::ErrorKind::Interrupted).into());
                }
            }
            Ok(Reply::Body(data))
        }
    })();
    result.map_err(|_| invalid())
}
pub fn atom(repo: super::update::Repository) -> io::Result<Vec<u8>> {
    match transfer(
        "github.com",
        &format!("/{}/releases.atom", repo.slug()),
        None,
        2 * 1024 * 1024,
        Instant::now() + Duration::from_secs(38),
        &mut |_| true,
    )? {
        Reply::Body(bytes) => Ok(bytes),
        _ => Err(invalid()),
    }
}
pub fn releases(repo: super::update::Repository) -> io::Result<Vec<u8>> {
    match transfer(
        API,
        &format!("/repos/{}/releases?per_page=100", repo.slug()),
        None,
        8 * 1024 * 1024,
        Instant::now() + Duration::from_secs(45),
        &mut |_| true,
    )? {
        Reply::Body(bytes) => Ok(bytes),
        _ => Err(invalid()),
    }
}
pub fn github_asset(
    path: &str,
    limit: usize,
    progress: &mut dyn FnMut(usize) -> bool,
) -> io::Result<Vec<u8>> {
    let until = Instant::now() + Duration::from_secs(180);
    let mut response = transfer("github.com", path, None, limit, until, progress)?;
    for _ in 0..3 {
        match response {
            Reply::Body(bytes) => return Ok(bytes),
            Reply::Location(url) => {
                let (host, path) = asset_url(&url)?;
                response = transfer(host, &path, None, limit, until, progress)?;
            }
            _ => return Err(invalid()),
        }
    }
    Err(invalid())
}
pub fn post_stats(data: &[u8]) -> bool {
    matches!(
        transfer(
            STAT_HOST,
            "/v1/telemetry",
            Some(data),
            0,
            Instant::now() + Duration::from_secs(15),
            &mut |_| true,
        ),
        Ok(Reply::Accepted)
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installer_redirect_is_exact_https_and_telemetry_cannot_connect_in_tests() {
        for bad in [
            "http://release-assets.githubusercontent.com/key",
            "https://release-assets.githubusercontent.com.evil.example/key",
            "https://objects.githubusercontent.com@evil.example/q",
            "https://github.com/key",
            "https://release-assets.githubusercontent.com/a\r\nb",
            "https://objects.githubusercontent.com/",
        ] {
            assert!(asset_url(bad).is_err());
        }
        assert_eq!(
            asset_url("https://release-assets.githubusercontent.com/key?a=1&b=2")
                .unwrap()
                .1,
            "/key?a=1&b=2"
        );
        assert!(!post_stats(b"{}"));
    }
}
