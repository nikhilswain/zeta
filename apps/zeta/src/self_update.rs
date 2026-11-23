// SPDX-License-Identifier: GPL-3.0-or-later
//! Update check: reads one small file from the website, at most once a day,
//! and says when it names a newer version. Nothing is downloaded or installed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

const SOURCE: &str = "https://zeta.zerro.dev/version.json";
const SITE: &str = "https://zeta.zerro.dev/";
const DAY: u64 = 86_400;
const RETRY: u64 = 3_600;

/// What the last checks found, kept in `update.json` in the data root.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// When the file was last read (Unix seconds); 0 is never.
    pub checked_at: u64,
    /// When it was last tried, read or not.
    pub tried_at: u64,
    pub version: String,
    pub url: String,
}

/// What the General page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub title: String,
    pub detail: String,
    pub available: bool,
    pub checking: bool,
}

static CHECKING: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<State>> = Mutex::new(None);

fn file(root: &Path) -> PathBuf {
    root.join("update.json")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn state(root: &Path) -> State {
    let mut cached = STATE.lock().unwrap_or_else(|e| e.into_inner());
    cached
        .get_or_insert_with(|| {
            std::fs::read_to_string(file(root))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        })
        .clone()
}

fn store(root: &Path, state: &State) {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(state.clone());
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let beside = file(root).with_extension("json.tmp");
        if std::fs::write(&beside, text).is_ok() {
            let _ = std::fs::rename(&beside, file(root));
        }
    }
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let core = version.split(['-', '+']).next()?;
    let mut out = [0; 3];
    let mut parts = 0;
    for part in core.split('.') {
        *out.get_mut(parts)? = part.parse().ok()?;
        parts += 1;
    }
    (parts > 0).then_some(out)
}

pub fn newer(latest: &str, current: &str) -> bool {
    matches!((numbers(latest), numbers(current)), (Some(a), Some(b)) if a > b)
}

/// The version and download page named by the website's file. A link that
/// does not lead to the website is replaced by the website itself.
pub fn parse(body: &str) -> Option<(String, String)> {
    #[derive(Deserialize)]
    struct Published {
        version: String,
        #[serde(default)]
        url: String,
    }
    let published: Published = serde_json::from_str(body).ok()?;
    let version = published.version.trim().trim_start_matches('v');
    numbers(version)?;
    let plain = published.url.len() <= 200
        && published
            .url
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '\\'));
    let url = if plain && published.url.starts_with(SITE) {
        published.url
    } else {
        SITE.to_string()
    };
    Some((version.to_string(), url))
}

fn due(state: &State, now: u64) -> bool {
    now.saturating_sub(state.checked_at) >= DAY && now.saturating_sub(state.tried_at) >= RETRY
}

/// Called on the tray tick: checks when a day has passed since the last one.
pub fn tick(root: &Path, enabled: bool) {
    if enabled && !CHECKING.load(Ordering::Relaxed) && due(&state(root), now()) {
        check_now(root);
    }
}

pub fn check_now(root: &Path) {
    if CHECKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let root = root.to_path_buf();
    let mut next = state(&root);
    let spawned = std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            zeta_win::web::init_thread();
            next.tried_at = now();
            match zeta_win::web::get(SOURCE, 16 * 1024, Duration::from_secs(10)) {
                Ok(zeta_win::web::Fetched::Body(body)) => match parse(&body) {
                    Some((version, url)) => {
                        next.checked_at = next.tried_at;
                        next.version = version;
                        next.url = url;
                    }
                    None => elog!("update check: the version file could not be read"),
                },
                Ok(zeta_win::web::Fetched::NotFound) => {
                    elog!("update check: no version file on the website")
                }
                Err(err) => elog!("update check: {err:?}"),
            }
            store(&root, &next);
            CHECKING.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        CHECKING.store(false, Ordering::SeqCst);
    }
}

/// `zeta --update-check`: check now and print what was found.
pub fn probe() -> i32 {
    let store = zeta_settings::Store::resolve();
    check_now(store.root());
    while CHECKING.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let found = view(store.root(), |seconds| format!("{seconds} s ago"));
    out!("{}", found.title);
    if !found.detail.is_empty() {
        out!("{}", found.detail);
    }
    0
}

/// The download page, when a newer version is known.
pub fn link(root: &Path) -> Option<String> {
    let state = state(root);
    newer(&state.version, env!("CARGO_PKG_VERSION")).then_some(state.url)
}

pub fn view(root: &Path, ago: impl Fn(i64) -> String) -> View {
    describe(
        &state(root),
        CHECKING.load(Ordering::Relaxed),
        env!("CARGO_PKG_VERSION"),
        now(),
        ago,
    )
}

fn describe(
    state: &State,
    checking: bool,
    current: &str,
    now: u64,
    ago: impl Fn(i64) -> String,
) -> View {
    let since = |at: u64| ago(now.saturating_sub(at) as i64);
    let available = newer(&state.version, current);
    let (title, detail) = if available {
        (
            format!("Zeta {} is available", state.version),
            format!("You have {current}"),
        )
    } else if checking {
        ("Checking for updates".into(), String::new())
    } else if state.tried_at > state.checked_at {
        (
            "Could not check for updates".into(),
            format!(
                "Tried {}; zeta.zerro.dev could not be read",
                since(state.tried_at)
            ),
        )
    } else if state.checked_at == 0 {
        ("Updates".into(), "Not checked yet".into())
    } else {
        (
            "Zeta is up to date".into(),
            format!("Checked {}", since(state.checked_at)),
        )
    };
    View {
        title,
        detail,
        available,
        checking,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ago(seconds: i64) -> String {
        format!("{seconds}s ago")
    }

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("0.2.0", "0.1.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(!newer("0.2.0-beta", "0.2.0"));
        assert!(!newer("soon", "0.1.0"));
        assert!(!newer("", "0.1.0"));
        assert!(!newer("1.2.3.4", "0.1.0"));
    }

    #[test]
    fn reads_the_published_file() {
        let body = r#"{"version":"v0.2.0","url":"https://zeta.zerro.dev/download"}"#;
        assert_eq!(
            parse(body),
            Some(("0.2.0".into(), "https://zeta.zerro.dev/download".into()))
        );
        assert_eq!(
            parse(r#"{"version":"0.2.0"}"#),
            Some(("0.2.0".into(), SITE.into()))
        );
        assert_eq!(parse(r#"{"version":"latest"}"#), None);
        assert_eq!(parse("<html>"), None);
    }

    #[test]
    fn a_link_elsewhere_becomes_the_website() {
        for url in [
            "https://example.com/zeta.exe",
            "http://zeta.zerro.dev/download",
            "https://zeta.zerro.dev.example.com/",
            "https://zeta.zerro.dev/a b",
            "file:///C:/x.exe",
        ] {
            let body = format!(r#"{{"version":"0.2.0","url":"{url}"}}"#);
            assert_eq!(parse(&body).unwrap().1, SITE, "{url}");
        }
    }

    #[test]
    fn checks_once_a_day_and_retries_after_an_hour() {
        let checked = State {
            checked_at: 1_000_000,
            tried_at: 1_000_000,
            ..State::default()
        };
        assert!(due(&State::default(), 1_000_000));
        assert!(!due(&checked, 1_000_000 + DAY - 1));
        assert!(due(&checked, 1_000_000 + DAY));
        let failed = State {
            tried_at: 1_000_000 + DAY,
            ..checked.clone()
        };
        assert!(!due(&failed, 1_000_000 + DAY + RETRY - 1));
        assert!(due(&failed, 1_000_000 + DAY + RETRY));
    }

    #[test]
    fn says_what_was_found() {
        let found = State {
            checked_at: 100,
            tried_at: 100,
            version: "0.2.0".into(),
            url: SITE.into(),
        };
        let view = describe(&found, false, "0.1.0", 160, ago);
        assert_eq!(view.title, "Zeta 0.2.0 is available");
        assert!(view.available);

        let same = describe(&found, false, "0.2.0", 160, ago);
        assert_eq!(
            (same.title.as_str(), same.detail.as_str(), same.available),
            ("Zeta is up to date", "Checked 60s ago", false)
        );

        let failed = State {
            tried_at: 150,
            ..found.clone()
        };
        let view = describe(&failed, false, "0.2.0", 160, ago);
        assert_eq!(view.title, "Could not check for updates");

        let never = describe(&State::default(), false, "0.1.0", 160, ago);
        assert_eq!(never.detail, "Not checked yet");
        assert!(describe(&State::default(), true, "0.1.0", 160, ago).checking);
    }
}
