// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's Agents tab: coding agents' local logs read on a worker
//! thread while the feature is installed. Only new lines are read; what has
//! been read is cached in the data root and deleted when the feature goes.
//!
//! Claude's plan limits come from Claude Code itself: every few minutes it is
//! started with no tools, hooks, MCP servers or settings files and asked the
//! one question `/usage` answers. No message goes to a model.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;

use zeta_agents::account::{self, Failure};
use zeta_agents::{Book, Limit, Prices, Provider, Summary};

const EVERY: Duration = Duration::from_secs(5);
const SAVE_EVERY: Duration = Duration::from_secs(300);
const CACHE: &str = "agents-cache.json";
/// How often Claude Code is asked for the plan limits.
const CLAUDE_EVERY: Duration = Duration::from_secs(300);
/// After something only the person can fix (not installed, signed out, too
/// old), or after misses in a row.
const CLAUDE_SETTLED: Duration = Duration::from_secs(1800);
const CLAUDE_TIMEOUT: Duration = Duration::from_secs(25);

/// Claude's limits from its account, once a check has answered.
type Account = Arc<Mutex<Option<Vec<Limit>>>>;

/// (version, summary or `None` before the first read finishes).
type Latest = Arc<Mutex<(u64, Option<Summary>)>>;

/// Dropping it stops the thread and saves what was read.
pub struct Agents {
    latest: Latest,
    running: Arc<AtomicBool>,
    /// Set before stopping: the thread deletes the cache instead of saving.
    forgotten: Arc<AtomicBool>,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl Agents {
    pub fn start(data_root: PathBuf) -> Self {
        let cache = data_root.join(CACHE);
        let latest: Latest = Arc::new(Mutex::new((0, None)));
        let running = Arc::new(AtomicBool::new(true));
        let forgotten = Arc::new(AtomicBool::new(false));
        let account: Account = Arc::new(Mutex::new(None));
        watch_claude(account.clone(), running.clone());
        let (shared, alive, gone) = (latest.clone(), running.clone(), forgotten.clone());
        let path = cache;
        let spawned = std::thread::Builder::new()
            .name("zeta-agents".into())
            .spawn(move || {
                let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
                    elog!("agents: no home folder");
                    return;
                };
                let roots = zeta_agents::log_roots(&home);
                let prices = Prices::bundled();
                let mut book: Book = std::fs::read(&path)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default();
                let mut saved = Instant::now();
                let mut first = true;
                while alive.load(Ordering::SeqCst) {
                    let now = unix_now();
                    let read = book.refresh(&roots, now);
                    let mut summary = book.summary(now, i64::from(zeta_win::utc_offset()), &prices);
                    if let Some(limits) = account.lock().ok().and_then(|slot| slot.clone())
                        && let Some(claude) = summary
                            .providers
                            .iter_mut()
                            .find(|p| p.provider == Provider::Claude)
                    {
                        claude.limits = limits.into_iter().filter(|l| l.resets_at > now).collect();
                    }
                    if let Ok(mut slot) = shared.lock()
                        && slot.1.as_ref() != Some(&summary)
                    {
                        slot.1 = Some(summary);
                        slot.0 += 1;
                    }
                    if (first && read > 0) || saved.elapsed() >= SAVE_EVERY {
                        save(&path, &book);
                        saved = Instant::now();
                    }
                    first = false;
                    let until = Instant::now() + EVERY;
                    while alive.load(Ordering::SeqCst) && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
                if gone.load(Ordering::SeqCst) {
                    let _ = std::fs::remove_file(&path);
                } else {
                    save(&path, &book);
                }
            });
        if let Err(err) = spawned {
            elog!("agents: cannot start: {err}");
        }
        Self {
            latest,
            running,
            forgotten,
        }
    }

    /// Changes whenever the summary does.
    pub fn version(&self) -> u64 {
        self.latest.lock().map_or(0, |slot| slot.0)
    }

    pub fn summary(&self) -> Option<Summary> {
        self.latest.lock().ok().and_then(|slot| slot.1.clone())
    }

    /// Stop and delete the cache (the feature was removed).
    pub fn forget(self) {
        self.forgotten.store(true, Ordering::SeqCst);
    }
}

impl Drop for Agents {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

fn save(path: &std::path::Path, book: &Book) {
    let Ok(text) = serde_json::to_vec(book) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Ask Claude Code for the plan limits now and then, on a thread of its own:
/// a check can take seconds.
fn watch_claude(account: Account, alive: Arc<AtomicBool>) {
    let work = move || {
        let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
            return;
        };
        let mut misses = 0u32;
        while alive.load(Ordering::SeqCst) {
            let wait = match claude_exe(&home)
                .ok_or(Failure::Missing)
                .and_then(|exe| check_claude(&exe, &home))
            {
                Ok(limits) => {
                    misses = 0;
                    if let Ok(mut slot) = account.lock() {
                        *slot = Some(limits);
                    }
                    CLAUDE_EVERY
                }
                Err(Failure::Unreachable) => {
                    misses += 1;
                    elog!("agents: Claude Code did not answer the usage check");
                    (CLAUDE_EVERY * (1 << misses.min(3))).min(CLAUDE_SETTLED)
                }
                Err(failure) => {
                    out!("agents: no Claude plan limits ({failure:?})");
                    CLAUDE_SETTLED
                }
            };
            let until = Instant::now() + wait;
            while alive.load(Ordering::SeqCst) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-claude-limits".into())
        .spawn(work)
    {
        elog!("agents: cannot start the Claude check: {err}");
    }
}

/// `--claude-limits-probe`: one check, printed.
pub fn probe() -> i32 {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return 1;
    };
    let exe = claude_exe(&home);
    out!("claude: {exe:?}");
    let started = Instant::now();
    match exe
        .ok_or(Failure::Missing)
        .and_then(|exe| check_claude(&exe, &home))
    {
        Ok(limits) => {
            for l in limits {
                out!(
                    "{} {:.0}% used, resets in {} min ({})",
                    l.label,
                    l.used_percent,
                    (l.resets_at - unix_now()) / 60,
                    l.plan
                );
            }
            out!("took {:?}", started.elapsed());
            0
        }
        Err(failure) => {
            elog!("failed: {failure:?}");
            1
        }
    }
}

/// Claude Code where its installer or npm puts it, or along PATH. The
/// Claude desktop app's copy has no sign-in of its own and is left out.
fn claude_exe(home: &Path) -> Option<PathBuf> {
    let mut dirs = vec![home.join(".local").join("bin")];
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    dirs.into_iter().find_map(|dir| {
        [
            dir.join("claude.exe"),
            dir.join(r"node_modules\@anthropic-ai\claude-code\bin\claude.exe"),
        ]
        .into_iter()
        .find(|exe| exe.is_file())
    })
}

/// The settings a person may keep in Claude Code's own settings file that
/// a check must still follow: their opt-outs and their network's proxy.
const KEPT_SETTINGS: [&str; 7] = [
    "DISABLE_TELEMETRY",
    "DISABLE_ERROR_REPORTING",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "NODE_EXTRA_CA_CERTS",
];

fn check_claude(exe: &Path, home: &Path) -> Result<Vec<Limit>, Failure> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(exe);
    command
        .args(account::CLAUDE_ARGS)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .env("DISABLE_AUTOUPDATER", "1");
    // Zeta may itself run under an agent: its tokens and routing must not
    // stand in for the person's own sign-in.
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if (key.starts_with("CLAUDE") || key.starts_with("ANTHROPIC_"))
            && !KEPT_SETTINGS.contains(&key.as_ref())
        {
            command.env_remove(key.as_ref());
        }
    }
    let settings: serde_json::Value = std::fs::read(home.join(r".claude\settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for key in KEPT_SETTINGS {
        match &settings["env"][key] {
            serde_json::Value::String(text) => {
                command.env(key, text);
            }
            serde_json::Value::Bool(on) => {
                command.env(key, on.to_string());
            }
            serde_json::Value::Number(n) => {
                command.env(key, n.to_string());
            }
            _ => {}
        }
    }
    let mut child = command.spawn().map_err(|_| Failure::Missing)?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(Failure::Unreachable);
    };
    let (lines, read) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + CLAUDE_TIMEOUT;
    let mut ask = |request: &str, id: &str| -> Result<serde_json::Value, Failure> {
        writeln!(input, "{request}")
            .and_then(|()| input.flush())
            .map_err(|_| Failure::Unreachable)?;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = read.recv_timeout(left).map_err(|_| Failure::Unreachable)?;
            if let Some(answer) = account::answer(&line, id) {
                return answer;
            }
        }
    };
    let result = ask(account::INITIALIZE, "initialize")
        .and_then(|_| ask(account::GET_USAGE, "usage"))
        .and_then(|usage| account::limits(&usage, unix_now()));
    drop(input);
    let quit_by = Instant::now() + Duration::from_secs(3);
    while Instant::now() < quit_by && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    result
}
