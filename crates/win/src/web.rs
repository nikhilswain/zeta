// SPDX-License-Identifier: GPL-3.0-or-later
//! One small HTTPS GET with Windows' own web stack: no redirects (a reply
//! can only come from the host asked), no cookies, no sign-in prompts, a
//! size cap and a deadline. Blocking; call it from a worker thread.

use std::time::{Duration, Instant};

use windows::Foundation::{AsyncStatus, IAsyncInfo, Uri};
use windows::Storage::Streams::{DataReader, InputStreamOptions};
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCookieUsageBehavior};
use windows::Web::Http::{HttpClient, HttpCompletionOption, HttpStatusCode};
use windows::core::{HSTRING, Interface};

/// Read the body this much at a time, so the size cap stops it early.
const CHUNK: u32 = 64 * 1024;

const USER_AGENT: &str = "Zeta/0.1 (Windows desktop utility)";
/// Redirects a picture fetch follows, each to https only.
const PICTURE_HOPS: u8 = 3;

#[derive(Debug, PartialEq, Eq)]
pub enum Fetched {
    Body(String),
    /// The server has nothing at that address (404).
    NotFound,
}

#[derive(Debug)]
pub enum WebError {
    /// Only https addresses are fetched.
    NotHttps,
    TimedOut,
    /// The caller stopped wanting it.
    Cancelled,
    TooLarge,
    /// Any status but success or 404, including a refused redirect.
    Status(i32),
    Windows(windows::core::Error),
}

impl std::fmt::Display for WebError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WebError::NotHttps => write!(f, "not an https address"),
            WebError::TimedOut => write!(f, "timed out"),
            WebError::Cancelled => write!(f, "cancelled"),
            WebError::TooLarge => write!(f, "reply too large"),
            WebError::Status(code) => write!(f, "HTTP {code}"),
            WebError::Windows(err) => write!(f, "{err}"),
        }
    }
}

impl From<windows::core::Error> for WebError {
    fn from(err: windows::core::Error) -> Self {
        WebError::Windows(err)
    }
}

/// Ready the calling worker thread for `get`; once, before the first.
pub fn init_thread() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // SAFETY: the calling thread's own apartment.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// GET `url` as text, at most `max_bytes`, within `timeout`.
pub fn get(url: &str, max_bytes: u32, timeout: Duration) -> Result<Fetched, WebError> {
    get_while(url, max_bytes, timeout, &|| true)
}

/// `get`, given up as soon as `wanted` says no.
pub fn get_while(
    url: &str,
    max_bytes: u32,
    timeout: Duration,
    wanted: &dyn Fn() -> bool,
) -> Result<Fetched, WebError> {
    // A redirect is an answer here: lyrics come from the host asked or not
    // at all.
    match fetch(url, max_bytes, Instant::now() + timeout, wanted)? {
        Reply::Body(bytes) => Ok(Fetched::Body(String::from_utf8_lossy(&bytes).into_owned())),
        Reply::NotFound => Ok(Fetched::NotFound),
        Reply::Moved(_) => Err(WebError::Status(302)),
    }
}

/// GET `url` as bytes, as `get` does; None for a 404.
pub fn get_bytes(
    url: &str,
    max_bytes: u32,
    timeout: Duration,
) -> Result<Option<Vec<u8>>, WebError> {
    let deadline = Instant::now() + timeout;
    let mut url = url.to_string();
    for _ in 0..=PICTURE_HOPS {
        match fetch(&url, max_bytes, deadline, &|| true)? {
            Reply::Body(bytes) => return Ok(Some(bytes)),
            Reply::NotFound => return Ok(None),
            Reply::Moved(to) => url = to,
        }
    }
    Err(WebError::Status(310))
}

enum Reply {
    Body(Vec<u8>),
    NotFound,
    /// A redirect, to this https address.
    Moved(String),
}

/// One request; redirects are reported, never followed here.
fn fetch(
    url: &str,
    max_bytes: u32,
    deadline: Instant,
    wanted: &dyn Fn() -> bool,
) -> Result<Reply, WebError> {
    if !url.starts_with("https://") {
        return Err(WebError::NotHttps);
    }
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowAutoRedirect(false)?;
    filter.SetAllowUI(false)?;
    filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
    let client = HttpClient::Create(&filter)?;
    client
        .DefaultRequestHeaders()?
        .UserAgent()?
        .TryParseAdd(&HSTRING::from(USER_AGENT))?;
    let uri = Uri::CreateUri(&HSTRING::from(url))?;
    let asked = client.GetWithOptionAsync(&uri, HttpCompletionOption::ResponseHeadersRead)?;
    wait(&asked.cast()?, deadline, wanted)?;
    let response = asked.GetResults()?;
    let status = response.StatusCode()?;
    if status == HttpStatusCode::NotFound {
        return Ok(Reply::NotFound);
    }
    if (300..400).contains(&status.0) {
        let to = response
            .Headers()?
            .Location()
            .and_then(|location| {
                // A relative address is read against the one asked.
                uri.CombineUri(&location.RawUri()?).or(Ok(location))
            })
            .and_then(|absolute| absolute.AbsoluteUri())
            .map(|text| text.to_string());
        return match to {
            Ok(to) if to.starts_with("https://") => Ok(Reply::Moved(to)),
            _ => Err(WebError::Status(status.0)),
        };
    }
    if !response.IsSuccessStatusCode()? {
        return Err(WebError::Status(status.0));
    }
    let content = response.Content()?;
    if let Ok(length) = content.Headers()?.ContentLength().and_then(|l| l.Value())
        && length > u64::from(max_bytes)
    {
        return Err(WebError::TooLarge);
    }
    // In chunks, counted after Windows unpacks any compression.
    let opened = content.ReadAsInputStreamAsync()?;
    wait(&opened.cast()?, deadline, wanted)?;
    let reader = DataReader::CreateDataReader(&opened.GetResults()?)?;
    reader.SetInputStreamOptions(InputStreamOptions::Partial)?;
    let mut bytes = Vec::new();
    loop {
        let load = reader.LoadAsync(CHUNK)?;
        wait(&load.cast()?, deadline, wanted)?;
        let got = load.GetResults()?;
        if got == 0 {
            break;
        }
        if bytes.len() + got as usize > max_bytes as usize {
            return Err(WebError::TooLarge);
        }
        let start = bytes.len();
        bytes.resize(start + got as usize, 0);
        reader.ReadBytes(&mut bytes[start..])?;
    }
    Ok(Reply::Body(bytes))
}

/// Wait for a WinRT operation to settle; cancel it at `deadline` or when
/// no longer wanted.
fn wait(op: &IAsyncInfo, deadline: Instant, wanted: &dyn Fn() -> bool) -> Result<(), WebError> {
    loop {
        if op.Status()? != AsyncStatus::Started {
            return Ok(());
        }
        if !wanted() {
            let _ = op.Cancel();
            return Err(WebError::Cancelled);
        }
        if Instant::now() >= deadline {
            let _ = op.Cancel();
            return Err(WebError::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_is_fetched() {
        assert!(matches!(
            get("http://example.com/", 1024, Duration::from_secs(1)),
            Err(WebError::NotHttps)
        ));
        assert!(matches!(
            get("file:///C:/x.txt", 1024, Duration::from_secs(1)),
            Err(WebError::NotHttps)
        ));
    }
}
