//! 在线图片下载：WinHTTP 同步 GET，由调用方放到后台线程。

use std::ffi::c_void;

use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTP_PORT, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

/// 下载上限，与 [`crate::loader`] 的本地文件上限一致。
const MAX_BYTES: usize = 128 * 1024 * 1024;

/// 下载一个 http(s) 地址的原始字节。
pub(crate) fn download(url: &str) -> Result<Vec<u8>, String> {
    let parsed = Url::parse(url)?;
    download_inner(&parsed)
}

struct Url {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

impl Url {
    fn parse(url: &str) -> Result<Self, String> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err("只支持 http:// 或 https:// 地址".to_owned());
        };
        let split = rest.find(['/', '?']).unwrap_or(rest.len());
        let authority = &rest[..split];
        if authority.is_empty() {
            return Err("URL 缺少主机名".to_owned());
        }
        let mut path = rest[split..].to_owned();
        if path.is_empty() {
            path.push('/');
        } else if path.starts_with('?') {
            path.insert(0, '/');
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => (
                host.to_owned(),
                port.parse::<u16>()
                    .map_err(|_| format!("端口不合法：{port}"))?,
            ),
            _ => (
                authority.to_owned(),
                if secure {
                    INTERNET_DEFAULT_HTTPS_PORT
                } else {
                    INTERNET_DEFAULT_HTTP_PORT
                },
            ),
        };
        if host.is_empty() {
            return Err("URL 缺少主机名".to_owned());
        }
        Ok(Self {
            secure,
            host,
            port,
            path,
        })
    }
}

fn download_inner(url: &Url) -> Result<Vec<u8>, String> {
    unsafe {
        let agent = wide("CloudUI-picture-box/0.1");
        let session = Handle::new(
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "WinHttpOpen",
        )?;
        let _ = WinHttpSetTimeouts(session.0, 5_000, 5_000, 10_000, 30_000);

        let host = wide(&url.host);
        let connect = Handle::new(
            WinHttpConnect(session.0, PCWSTR(host.as_ptr()), url.port, 0),
            "WinHttpConnect",
        )?;

        let object = wide(&url.path);
        let flags = if url.secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = Handle::new(
            WinHttpOpenRequest(
                connect.0,
                w!("GET"),
                PCWSTR(object.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            ),
            "WinHttpOpenRequest",
        )?;

        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|error| api_error("WinHttpSendRequest", error))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|error| api_error("WinHttpReceiveResponse", error))?;
        if let Some(status) = status_code(request.0)
            && status != 200
        {
            return Err(format!("HTTP {status}"));
        }

        let mut data = Vec::new();
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
            .map_err(|error| api_error("WinHttpReadData", error))?;
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read as usize]);
            if data.len() > MAX_BYTES {
                return Err("图片超过 128 MB 上限".to_owned());
            }
        }
        Ok(data)
    }
}

fn status_code(request: *mut c_void) -> Option<u32> {
    let mut status = 0u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    let mut index = 0u32;
    unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut length,
            &mut index,
        )
        .ok()?;
    }
    Some(status)
}

/// WinHTTP 句柄；离开作用域时关闭。
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void, api: &str) -> Result<Self, String> {
        if handle.is_null() {
            Err(last_error(api))
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error(api: &str) -> String {
    let code = unsafe { GetLastError() };
    format!("{api} 失败（Win32 错误 {}）", code.0)
}

fn api_error(api: &str, error: windows::core::Error) -> String {
    format!("{api} 失败：{error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_and_https() {
        let url = Url::parse("https://example.com/a/b.png?x=1").unwrap();
        assert!(url.secure);
        assert_eq!(url.host, "example.com");
        assert_eq!(url.port, 443);
        assert_eq!(url.path, "/a/b.png?x=1");

        let url = Url::parse("http://example.com:8080").unwrap();
        assert!(!url.secure);
        assert_eq!(url.port, 8080);
        assert_eq!(url.path, "/");
    }

    #[test]
    fn rejects_other_schemes() {
        assert!(Url::parse("ftp://example.com/a.png").is_err());
        assert!(Url::parse("https:///a.png").is_err());
    }
}
