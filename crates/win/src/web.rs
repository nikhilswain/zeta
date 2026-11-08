// SPDX-License-Identifier: GPL-3.0-or-later
//! One small HTTPS GET with Windows' own web stack: no redirects (a reply
//! can only come from the host asked), no cookies, no sign-in prompts, a
//! size cap and a deadline. Blocking; call it from a worker thread.

use std::time::{Duration, Instant};

use windows::Foundation::{AsyncStatus, IAsyncOperationWithProgress, Uri};
use windows::Storage::Streams::DataReader;
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCookieUsageBehavior};
use windows::Web::Http::{HttpClient, HttpCompletionOption, HttpStatusCode};
use windows::core::{HSTRING, RuntimeType};

const USER_AGENT: &str = "Zeta/0.1 (Windows desktop utility; island lyrics)";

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
    if !url.starts_with("https://") {
        return Err(WebError::NotHttps);
    }
    let deadline = Instant::now() + timeout;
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
    let response = wait(
        &client.GetWithOptionAsync(&uri, HttpCompletionOption::ResponseHeadersRead)?,
        deadline,
    )?;
    let status = response.StatusCode()?;
    if status == HttpStatusCode::NotFound {
        return Ok(Fetched::NotFound);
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
    let buffer = wait(&content.ReadAsBufferAsync()?, deadline)?;
    let length = buffer.Length()?;
    if length > max_bytes {
        return Err(WebError::TooLarge);
    }
    let mut bytes = vec![0u8; length as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
    Ok(Fetched::Body(String::from_utf8_lossy(&bytes).into_owned()))
}

/// Wait for a WinRT operation until `deadline`, then cancel it.
fn wait<T, P>(op: &IAsyncOperationWithProgress<T, P>, deadline: Instant) -> Result<T, WebError>
where
    T: RuntimeType + 'static,
    P: RuntimeType + 'static,
{
    loop {
        if op.Status()? != AsyncStatus::Started {
            return Ok(op.GetResults()?);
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
