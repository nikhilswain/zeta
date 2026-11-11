// SPDX-License-Identifier: GPL-3.0-or-later
//! AI coding agents' usage, read from their own local logs: Claude Code's
//! `~/.claude/projects/**/*.jsonl`, Codex's `~/.codex/sessions/**/*.jsonl`,
//! GitHub Copilot's `~/.copilot/session-state/*/events.jsonl` and OpenCode's
//! SQLite database.
//!
//! Only token counts, model names, times, session ids and the project
//! folder's name are kept. Prompts, replies and tool output are skipped by
//! the parser and never stored.

pub mod account;
mod opencode;
mod prices;

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use prices::{Price, Prices};

/// Usage older than this is dropped from the cache.
pub(crate) const KEEP_DAYS: i64 = 100;
/// A log written to this recently, with usage this recent, is working now.
pub const LIVE_SECS: i64 = 180;
/// Claude's usage windows.
const BLOCK_HOURS: i64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum Provider {
    #[default]
    Claude,
    Codex,
    Copilot,
    OpenCode,
}

impl Provider {
    pub const ALL: [Provider; 4] = [
        Provider::Claude,
        Provider::Codex,
        Provider::Copilot,
        Provider::OpenCode,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex",
            Provider::Copilot => "GitHub Copilot",
            Provider::OpenCode => "OpenCode",
        }
    }

    /// For narrow cards.
    pub fn short_name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
            Provider::Copilot => "Copilot",
            Provider::OpenCode => "OpenCode",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Tokens {
    /// Input not read from the cache.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// 1-hour cache writes, priced higher.
    #[serde(default)]
    pub cache_write_long: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write + self.cache_write_long
    }

    fn add(&mut self, other: &Tokens) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.cache_write_long += other.cache_write_long;
    }
}

/// One request's usage, as read from a log line.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub at: i64,
    pub model: String,
    pub project: String,
    pub tokens: Tokens,
    pub requests: u32,
    /// The cost the agent recorded itself, or 0.
    pub reported: f64,
}

/// A plan limit the agent reported.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    pub label: String,
    pub used_percent: f64,
    pub resets_at: i64,
    pub plan: String,
}

/// "2026-11-08T06:38:27.171Z" (or with an offset) as unix seconds.
pub fn parse_time(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| text.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut unix = days * 86_400 + h * 3600 + mi * 60 + s;
    // A trailing +hh:mm / -hh:mm offset.
    let tail = text.get(19..).unwrap_or("");
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = tail.chars().next().filter(|c| *c == '+' || *c == '-') {
        let oh = tail
            .get(1..3)
            .and_then(|t| t.parse::<i64>().ok())
            .unwrap_or(0);
        let om = tail
            .get(4..6)
            .and_then(|t| t.parse::<i64>().ok())
            .unwrap_or(0);
        let offset = oh * 3600 + om * 60;
        unix += if sign == '+' { -offset } else { offset };
    }
    Some(unix)
}

pub(crate) fn folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

// ---- Claude Code ----

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    #[serde(rename = "requestId")]
    request: Option<String>,
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    id: Option<String>,
    model: Option<String>,
    usage: Option<ClaudeUsage>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ClaudeUsage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_creation: Option<ClaudeCacheCreation>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ClaudeCacheCreation {
    ephemeral_5m_input_tokens: u64,
    ephemeral_1h_input_tokens: u64,
}

/// A Claude Code log line's usage and the key that repeats when the same
/// reply is logged more than once.
pub fn claude_line(line: &str) -> Option<(String, Usage)> {
    if !line.contains("\"usage\"") {
        return None;
    }
    let parsed: ClaudeLine = serde_json::from_str(line).ok()?;
    if parsed.kind.as_deref() != Some("assistant") {
        return None;
    }
    let message = parsed.message?;
    let usage = message.usage?;
    let model = message.model.unwrap_or_default();
    if model.is_empty() || model.starts_with('<') {
        return None;
    }
    let (write, write_long) = match &usage.cache_creation {
        Some(c) if c.ephemeral_5m_input_tokens + c.ephemeral_1h_input_tokens > 0 => {
            (c.ephemeral_5m_input_tokens, c.ephemeral_1h_input_tokens)
        }
        _ => (usage.cache_creation_input_tokens, 0),
    };
    let key = format!(
        "{}:{}",
        message.id.unwrap_or_default(),
        parsed.request.unwrap_or_default()
    );
    Some((
        key,
        Usage {
            at: parse_time(parsed.timestamp.as_deref()?)?,
            model,
            project: parsed.cwd.as_deref().map(folder_name).unwrap_or_default(),
            tokens: Tokens {
                input: usage.input_tokens,
                output: usage.output_tokens,
                cache_read: usage.cache_read_input_tokens,
                cache_write: write,
                cache_write_long: write_long,
            },
            requests: 1,
            reported: 0.0,
        },
    ))
}

// ---- Codex ----

/// What a Codex log has said so far that later lines depend on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CodexState {
    pub model: String,
    pub project: String,
    /// Running totals: input (with cached), cached, cache writes, output.
    pub total: [u64; 4],
}

#[derive(Deserialize)]
struct CodexLine {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    payload: Option<CodexPayload>,
}

#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    model: Option<String>,
    cwd: Option<String>,
    info: Option<CodexInfo>,
    rate_limits: Option<CodexLimits>,
}

#[derive(Deserialize)]
struct CodexInfo {
    total_token_usage: Option<CodexTokens>,
    last_token_usage: Option<CodexTokens>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct CodexTokens {
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_input_tokens: u64,
    output_tokens: u64,
}

impl CodexTokens {
    fn array(self) -> [u64; 4] {
        [
            self.input_tokens,
            self.cached_input_tokens,
            self.cache_write_input_tokens,
            self.output_tokens,
        ]
    }
}

#[derive(Deserialize)]
struct CodexLimits {
    primary: Option<CodexWindow>,
    secondary: Option<CodexWindow>,
    plan_type: Option<String>,
}

#[derive(Deserialize)]
struct CodexWindow {
    used_percent: f64,
    window_minutes: Option<u64>,
    resets_at: Option<i64>,
}

fn window_label(minutes: Option<u64>) -> String {
    match minutes {
        Some(m) if m >= 10_000 => "Weekly".into(),
        Some(m) if m >= 1_440 => format!("{}-day", m / 1_440),
        Some(m) if m >= 60 => format!("{}-hour", m / 60),
        Some(m) => format!("{m}-minute"),
        None => "Limit".into(),
    }
}

/// What one Codex line adds.
#[derive(Debug, Clone, PartialEq)]
pub enum CodexEvent {
    Usage(Usage),
    Limits(Vec<Limit>),
}

pub fn codex_line(state: &mut CodexState, line: &str) -> Vec<CodexEvent> {
    let wanted = line.contains("\"token_count\"")
        || line.contains("\"turn_context\"")
        || line.contains("\"session_meta\"");
    if !wanted {
        return Vec::new();
    }
    let Ok(parsed) = serde_json::from_str::<CodexLine>(line) else {
        return Vec::new();
    };
    let Some(payload) = parsed.payload else {
        return Vec::new();
    };
    match parsed.kind.as_deref() {
        Some("session_meta") | Some("turn_context") => {
            if let Some(cwd) = payload.cwd {
                state.project = folder_name(&cwd);
            }
            if let Some(model) = payload.model {
                state.model = model;
            }
            return Vec::new();
        }
        _ => {}
    }
    if payload.kind.as_deref() != Some("token_count") {
        return Vec::new();
    }
    let at = parsed.timestamp.as_deref().and_then(parse_time);
    let mut events = Vec::new();
    if let (Some(info), Some(at)) = (payload.info, at) {
        let delta = match (info.total_token_usage, info.last_token_usage) {
            (Some(total), _) if total.array().iter().zip(state.total).all(|(n, o)| *n >= o) => {
                let now = total.array();
                let d: Vec<u64> = now.iter().zip(state.total).map(|(n, o)| n - o).collect();
                state.total = now;
                [d[0], d[1], d[2], d[3]]
            }
            (total, Some(last)) => {
                // The totals started over (a new conversation in the file).
                state.total = total.map_or([0; 4], CodexTokens::array);
                last.array()
            }
            (Some(total), None) => {
                state.total = total.array();
                [0; 4]
            }
            (None, None) => [0; 4],
        };
        if delta.iter().any(|n| *n > 0) {
            events.push(CodexEvent::Usage(Usage {
                at,
                model: state.model.clone(),
                project: state.project.clone(),
                tokens: Tokens {
                    input: delta[0].saturating_sub(delta[1]),
                    cache_read: delta[1],
                    cache_write: delta[2],
                    output: delta[3],
                    cache_write_long: 0,
                },
                requests: 1,
                reported: 0.0,
            }));
        }
    }
    if let Some(limits) = payload.rate_limits {
        let plan = limits.plan_type.unwrap_or_default();
        let list: Vec<Limit> = [limits.primary, limits.secondary]
            .into_iter()
            .flatten()
            .filter_map(|w| {
                Some(Limit {
                    label: window_label(w.window_minutes),
                    used_percent: w.used_percent,
                    resets_at: w.resets_at?,
                    plan: plan.clone(),
                })
            })
            .collect();
        if !list.is_empty() {
            events.push(CodexEvent::Limits(list));
        }
    }
    events
}

// ---- GitHub Copilot ----

/// What a Copilot session log has said so far that later lines depend on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CopilotState {
    pub model: String,
    pub project: String,
    /// Token counters at the last shutdown, by model; they only grow.
    pub totals: BTreeMap<String, Tokens>,
    /// Recent API calls, so one call's several messages count once.
    pub calls: Vec<String>,
}

fn copilot_tokens(metric: &serde_json::Value) -> Tokens {
    let detail = |name: &str, fallback: &str| {
        metric["tokenDetails"][name]["tokenCount"]
            .as_u64()
            .or_else(|| metric["usage"][fallback].as_u64())
            .unwrap_or(0)
    };
    Tokens {
        input: detail("input", "inputTokens"),
        output: detail("output", "outputTokens")
            + metric["usage"]["reasoningTokens"].as_u64().unwrap_or(0),
        cache_read: detail("cache_read", "cacheReadTokens"),
        cache_write: detail("cache_write", "cacheWriteTokens"),
        cache_write_long: 0,
    }
}

fn copilot_folder(context: &serde_json::Value) -> Option<String> {
    ["gitRoot", "cwd", "repository"]
        .iter()
        .filter_map(|k| context[*k].as_str())
        .find(|p| !p.is_empty())
        .map(folder_name)
}

fn copilot_time(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::String(text) => parse_time(text),
        serde_json::Value::Number(n) => n
            .as_i64()
            .map(|ms| if ms > 100_000_000_000 { ms / 1000 } else { ms }),
        _ => None,
    }
}

/// A Copilot event line's usage. Each reply counts as a request; tokens
/// arrive per model, as session-long counters, when the session shuts down.
/// Only the session's folder, model names and counters are read.
pub fn copilot_line(state: &mut CopilotState, line: &str) -> Vec<Usage> {
    const EVENTS: [&str; 5] = [
        "\"session.start\"",
        "\"session.context_changed\"",
        "\"session.model_change\"",
        "\"assistant.message\"",
        "\"session.shutdown\"",
    ];
    if !EVENTS.iter().any(|e| line.contains(e)) {
        return Vec::new();
    }
    let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
        return Vec::new();
    };
    let data = &event["data"];
    let Some(at) = copilot_time(&event["timestamp"]) else {
        return Vec::new();
    };
    let text = |v: &serde_json::Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let root = text(&event["agentId"]).is_none();
    match event["type"].as_str().unwrap_or("") {
        "session.start" if root => {
            if let Some(model) = text(&data["selectedModel"]) {
                state.model = model;
            }
            if let Some(folder) = copilot_folder(&data["context"]) {
                state.project = folder;
            }
            Vec::new()
        }
        "session.context_changed" if root => {
            if let Some(folder) = copilot_folder(data) {
                state.project = folder;
            }
            Vec::new()
        }
        "session.model_change" if root => {
            if let Some(model) = text(&data["newModel"]) {
                state.model = model;
            }
            Vec::new()
        }
        "assistant.message" => {
            let call = text(&data["apiCallId"])
                .or_else(|| text(&data["messageId"]))
                .or_else(|| text(&event["id"]));
            if let Some(call) = call {
                if state.calls.contains(&call) {
                    return Vec::new();
                }
                state.calls.push(call);
                if state.calls.len() > 64 {
                    state.calls.remove(0);
                }
            }
            let model = text(&data["model"]).unwrap_or_else(|| state.model.clone());
            if root {
                state.model = model.clone();
            }
            vec![Usage {
                at,
                model,
                project: state.project.clone(),
                tokens: Tokens::default(),
                requests: 1,
                reported: 0.0,
            }]
        }
        "session.shutdown" => {
            let Some(metrics) = data["modelMetrics"].as_object() else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for (model, metric) in metrics {
                let total = copilot_tokens(metric);
                let before = state
                    .totals
                    .insert(model.clone(), total)
                    .unwrap_or_default();
                let grew = if total.total() >= before.total() {
                    Tokens {
                        input: total.input.saturating_sub(before.input),
                        output: total.output.saturating_sub(before.output),
                        cache_read: total.cache_read.saturating_sub(before.cache_read),
                        cache_write: total.cache_write.saturating_sub(before.cache_write),
                        cache_write_long: 0,
                    }
                } else {
                    total
                };
                if grew.total() > 0 {
                    out.push(Usage {
                        at,
                        model: model.clone(),
                        project: state.project.clone(),
                        tokens: grew,
                        requests: 0,
                        reported: 0.0,
                    });
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

// ---- The book: what has been read, file by file ----

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bucket {
    /// Unix hour (UTC).
    pub hour: i64,
    pub model: String,
    pub project: String,
    pub tokens: Tokens,
    pub requests: u32,
    /// Cost the agent recorded itself (OpenCode), summed.
    #[serde(default)]
    pub reported: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileBook {
    pub provider: Provider,
    /// Bytes read so far (up to the last whole line).
    pub offset: u64,
    pub modified: i64,
    /// The file's size when last looked at.
    #[serde(default)]
    pub size: u64,
    /// The last Claude reply keys seen, to skip repeats; for OpenCode, the
    /// replies still being written.
    pub recent: Vec<String>,
    pub codex: CodexState,
    #[serde(default)]
    pub copilot: CopilotState,
    /// The OpenCode table read, to notice an upgrade.
    #[serde(default)]
    pub table: String,
    pub buckets: Vec<Bucket>,
    /// When its last usage happened.
    pub last_at: i64,
    pub project: String,
    pub limits: Vec<Limit>,
}

impl FileBook {
    pub(crate) fn add(&mut self, usage: Usage, oldest: i64) {
        if usage.at > self.last_at {
            self.last_at = usage.at;
            self.project = usage.project.clone();
        }
        if usage.at < oldest {
            return;
        }
        let hour = usage.at.div_euclid(3600);
        match self
            .buckets
            .iter_mut()
            .find(|b| b.hour == hour && b.model == usage.model && b.project == usage.project)
        {
            Some(bucket) => {
                bucket.tokens.add(&usage.tokens);
                bucket.requests += usage.requests;
                bucket.reported += usage.reported;
            }
            None => self.buckets.push(Bucket {
                hour,
                model: usage.model,
                project: usage.project,
                tokens: usage.tokens,
                requests: usage.requests,
                reported: usage.reported,
            }),
        }
    }

    /// Read what was appended since last time. `now` bounds what is kept.
    pub fn read_more(&mut self, path: &Path, now: i64) -> std::io::Result<()> {
        let mut file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        if len < self.offset {
            // Replaced or cut short: read it again from the start.
            *self = FileBook {
                provider: self.provider,
                ..FileBook::default()
            };
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::with_capacity((len - self.offset) as usize);
        file.read_to_end(&mut bytes)?;
        let whole = match bytes.iter().rposition(|b| *b == b'\n') {
            Some(i) => i + 1,
            None => return Ok(()),
        };
        let oldest = now - KEEP_DAYS * 86_400;
        for line in bytes[..whole].split(|b| *b == b'\n') {
            let Ok(line) = std::str::from_utf8(line) else {
                continue;
            };
            match self.provider {
                Provider::Claude => {
                    if let Some((key, usage)) = claude_line(line) {
                        if self.recent.contains(&key) {
                            continue;
                        }
                        self.recent.push(key);
                        if self.recent.len() > 64 {
                            self.recent.remove(0);
                        }
                        self.add(usage, oldest);
                    }
                }
                Provider::Codex => {
                    for event in codex_line(&mut self.codex, line) {
                        match event {
                            CodexEvent::Usage(usage) => self.add(usage, oldest),
                            CodexEvent::Limits(limits) => self.limits = limits,
                        }
                    }
                }
                Provider::Copilot => {
                    for usage in copilot_line(&mut self.copilot, line) {
                        self.add(usage, oldest);
                    }
                }
                Provider::OpenCode => {}
            }
        }
        self.offset += whole as u64;
        self.buckets.retain(|b| b.hour * 3600 >= oldest);
        Ok(())
    }
}

/// Every log read so far; saved between runs so only new lines are read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Book {
    pub files: BTreeMap<String, FileBook>,
}

/// Where each agent keeps its logs, under the user's home folder.
pub fn log_roots(home: &Path) -> Vec<(Provider, PathBuf)> {
    vec![
        (Provider::Claude, home.join(".claude").join("projects")),
        (
            Provider::Claude,
            home.join(".config").join("claude").join("projects"),
        ),
        (Provider::Codex, home.join(".codex").join("sessions")),
        (
            Provider::Copilot,
            home.join(".copilot").join("session-state"),
        ),
        (
            Provider::OpenCode,
            home.join(".local")
                .join("share")
                .join("opencode")
                .join("opencode.db"),
        ),
    ]
}

/// Copilot keeps one folder per session, which can hold a whole checkout:
/// only each folder's `events.jsonl` is looked at.
fn copilot_files(root: &Path, out: &mut Vec<(PathBuf, u64, i64)>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let file = if path.is_dir() {
            path.join("events.jsonl")
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            path
        } else {
            continue;
        };
        if let Ok(meta) = std::fs::metadata(&file)
            && meta.is_file()
        {
            out.push((file, meta.len(), modified_secs(&meta)));
        }
    }
}

fn modified_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn jsonl_files(root: &Path, out: &mut Vec<(PathBuf, u64, i64)>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if meta.is_dir() {
            jsonl_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            out.push((path, meta.len(), modified_secs(&meta)));
        }
    }
}

impl Book {
    /// Read whatever changed under `roots`; files that are gone are
    /// forgotten. Returns how many files were read.
    pub fn refresh(&mut self, roots: &[(Provider, PathBuf)], now: i64) -> usize {
        let mut seen = std::collections::BTreeSet::new();
        let mut read = 0;
        for (provider, root) in roots {
            if *provider == Provider::OpenCode {
                if self.refresh_opencode(root, now) {
                    read += 1;
                }
                if root.is_file() {
                    seen.insert(root.display().to_string());
                }
                continue;
            }
            let mut files = Vec::new();
            if *provider == Provider::Copilot {
                copilot_files(root, &mut files);
            } else {
                jsonl_files(root, &mut files);
            }
            for (path, len, modified) in files {
                let key = path.display().to_string();
                seen.insert(key.clone());
                let book = self.files.entry(key).or_insert_with(|| FileBook {
                    provider: *provider,
                    ..FileBook::default()
                });
                if book.modified == modified && book.size == len {
                    continue;
                }
                // Logs untouched for longer than we keep need no reading.
                if book.offset == 0 && modified < now - KEEP_DAYS * 86_400 {
                    book.modified = modified;
                    book.offset = len;
                    book.size = len;
                    continue;
                }
                if book.read_more(&path, now).is_ok() {
                    book.modified = modified;
                    book.size = len;
                    read += 1;
                }
            }
        }
        self.files.retain(|key, _| seen.contains(key));
        read
    }

    /// Read OpenCode's database when it changed. True when it was read.
    fn refresh_opencode(&mut self, path: &Path, now: i64) -> bool {
        let Some((modified, size)) = opencode::stamp(path) else {
            return false;
        };
        let book = self
            .files
            .entry(path.display().to_string())
            .or_insert_with(|| FileBook {
                provider: Provider::OpenCode,
                ..FileBook::default()
            });
        if book.modified == modified && book.size == size {
            return false;
        }
        match opencode::read(book, path, now) {
            Ok(()) => {
                book.modified = modified;
                book.size = size;
                book.buckets
                    .retain(|b| b.hour * 3600 >= now - KEEP_DAYS * 86_400);
                true
            }
            Err(_) => false,
        }
    }

    pub fn summary(&self, now: i64, offset: i64, prices: &Prices) -> Summary {
        summarize(self, now, offset, prices)
    }
}

// ---- What the island shows ----

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Totals {
    pub tokens: u64,
    pub requests: u32,
    pub cost: f64,
}

impl Totals {
    fn add(&mut self, tokens: &Tokens, requests: u32, cost: f64) {
        self.tokens += tokens.total();
        self.requests += requests;
        self.cost += cost;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub start: i64,
    pub end: i64,
    pub totals: Totals,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderSummary {
    pub provider: Provider,
    /// Any log of it was found.
    pub found: bool,
    pub today: Totals,
    /// The last 7 days, oldest first; today last.
    pub days: [Totals; 7],
    pub top_model: String,
    /// Claude's current 5-hour window, from the logs.
    pub block: Option<Block>,
    pub limits: Vec<Limit>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub provider: Provider,
    pub project: String,
    pub last_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub providers: Vec<ProviderSummary>,
    pub live: Vec<Live>,
    /// The projects with the most cost in the last 7 days.
    pub projects: Vec<(String, f64)>,
}

fn summarize(book: &Book, now: i64, offset: i64, prices: &Prices) -> Summary {
    let day_of = |unix: i64| (unix + offset).div_euclid(86_400);
    let today = day_of(now);
    let mut summary = Summary::default();
    let mut projects: BTreeMap<String, f64> = BTreeMap::new();
    for provider in Provider::ALL {
        let mut s = ProviderSummary {
            provider,
            ..ProviderSummary::default()
        };
        let mut models: BTreeMap<&str, f64> = BTreeMap::new();
        let mut hours: BTreeMap<i64, Totals> = BTreeMap::new();
        let mut limits: Option<(i64, &Vec<Limit>)> = None;
        for file in book.files.values().filter(|f| f.provider == provider) {
            s.found = true;
            if !file.limits.is_empty() && limits.is_none_or(|(at, _)| file.last_at > at) {
                limits = Some((file.last_at, &file.limits));
            }
            for b in &file.buckets {
                // What the agent recorded wins; else the list price.
                let cost = if b.reported > 0.0 {
                    b.reported
                } else {
                    prices.cost(provider, &b.model, &b.tokens).unwrap_or(0.0)
                };
                let age = today - day_of(b.hour * 3600);
                if (0..7).contains(&age) {
                    s.days[6 - age as usize].add(&b.tokens, b.requests, cost);
                    *projects.entry(b.project.clone()).or_default() += cost;
                }
                if age == 0 {
                    s.today.add(&b.tokens, b.requests, cost);
                    *models.entry(&b.model).or_default() += cost.max(1e-9);
                }
                hours
                    .entry(b.hour)
                    .or_default()
                    .add(&b.tokens, b.requests, cost);
            }
            if now - file.modified <= LIVE_SECS && now - file.last_at <= LIVE_SECS {
                summary.live.push(Live {
                    provider,
                    project: file.project.clone(),
                    last_at: file.last_at,
                });
            }
        }
        s.top_model = models
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(m, _)| m.to_string())
            .unwrap_or_default();
        if provider == Provider::Claude {
            s.block = current_block(&hours, now);
        }
        if let Some((_, list)) = limits {
            s.limits = list.iter().filter(|l| l.resets_at > now).cloned().collect();
        }
        summary.providers.push(s);
    }
    let mut ranked: Vec<(String, f64)> = projects
        .into_iter()
        .filter(|(name, cost)| !name.is_empty() && *cost > 0.0)
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.truncate(5);
    summary.projects = ranked;
    summary.live.sort_by_key(|l| std::cmp::Reverse(l.last_at));
    summary
}

/// The 5-hour window now under way: windows start at the hour of the first
/// request after the last one ended.
fn current_block(hours: &BTreeMap<i64, Totals>, now: i64) -> Option<Block> {
    let mut start: Option<i64> = None;
    for &hour in hours.keys() {
        if start.is_none_or(|s| hour >= s + BLOCK_HOURS) {
            start = Some(hour);
        }
    }
    let start = start?;
    let end = (start + BLOCK_HOURS) * 3600;
    if now >= end {
        return None;
    }
    let mut totals = Totals::default();
    for (_, t) in hours.range(start..start + BLOCK_HOURS) {
        totals.tokens += t.tokens;
        totals.requests += t.requests;
        totals.cost += t.cost;
    }
    Some(Block {
        start: start * 3600,
        end,
        totals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"{"type":"assistant","timestamp":"2026-11-08T06:38:27.171Z","cwd":"E:\\Projects\\zeta","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","content":[{"type":"text","text":"secret reply"}],"usage":{"input_tokens":2,"cache_creation_input_tokens":100,"cache_read_input_tokens":300,"output_tokens":40,"cache_creation":{"ephemeral_1h_input_tokens":100,"ephemeral_5m_input_tokens":0}}}}"#;

    #[test]
    fn times_parse() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-11-08T06:38:27.171Z"), Some(1_794_119_907));
        assert_eq!(parse_time("2026-11-08T12:08:27+05:30"), Some(1_794_119_907));
        assert_eq!(parse_time("nope"), None);
    }

    #[test]
    fn claude_lines_give_usage_and_never_content() {
        let (key, usage) = claude_line(CLAUDE).unwrap();
        assert_eq!(key, "msg_1:req_1");
        assert_eq!(usage.project, "zeta");
        assert_eq!(usage.model, "claude-opus-5-5");
        assert_eq!(
            usage.tokens,
            Tokens {
                input: 2,
                output: 40,
                cache_read: 300,
                cache_write: 0,
                cache_write_long: 100
            }
        );
        let user = CLAUDE.replace(r#""type":"assistant""#, r#""type":"user""#);
        assert!(claude_line(&user).is_none());
        let synthetic = CLAUDE.replace("claude-opus-5-5", "<synthetic>");
        assert!(claude_line(&synthetic).is_none());
        assert!(claude_line(r#"{"type":"assistant"}"#).is_none());
    }

    #[test]
    fn codex_lines_count_deltas_and_limits() {
        let mut state = CodexState::default();
        let meta =
            r#"{"type":"turn_context","payload":{"cwd":"D:\\work\\api","model":"gpt-6.1-sol"}}"#;
        assert!(codex_line(&mut state, meta).is_empty());
        let count = |total: u64, cached: u64, out: u64| {
            format!(
                r#"{{"timestamp":"2026-11-04T17:30:48.920Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total},"cached_input_tokens":{cached},"output_tokens":{out}}},"last_token_usage":{{"input_tokens":5,"cached_input_tokens":0,"output_tokens":1}}}},"rate_limits":{{"primary":{{"used_percent":41.0,"window_minutes":10080,"resets_at":1794395173}},"plan_type":"pro"}}}}}}"#
            )
        };
        let events = codex_line(&mut state, &count(1000, 600, 50));
        let CodexEvent::Usage(first) = &events[0] else {
            panic!()
        };
        assert_eq!(first.project, "api");
        assert_eq!(
            (
                first.tokens.input,
                first.tokens.cache_read,
                first.tokens.output
            ),
            (400, 600, 50)
        );
        let CodexEvent::Limits(limits) = &events[1] else {
            panic!()
        };
        assert_eq!(limits[0].label, "Weekly");
        assert_eq!(limits[0].plan, "pro");
        // The same totals again add nothing; growth adds the difference.
        assert_eq!(
            codex_line(&mut state, &count(1000, 600, 50)).len(),
            1,
            "limits only"
        );
        let events = codex_line(&mut state, &count(1500, 600, 70));
        let CodexEvent::Usage(second) = &events[0] else {
            panic!()
        };
        assert_eq!((second.tokens.input, second.tokens.output), (500, 20));
        // Totals that start over count the last request.
        let events = codex_line(&mut state, &count(10, 0, 2));
        let CodexEvent::Usage(third) = &events[0] else {
            panic!()
        };
        assert_eq!((third.tokens.input, third.tokens.output), (5, 1));
    }

    #[test]
    fn books_read_only_new_lines_and_summarize() {
        let dir = std::env::temp_dir().join(format!("zeta-agents-{}", std::process::id()));
        let project = dir
            .join(".claude")
            .join("projects")
            .join("E--Projects-zeta");
        std::fs::create_dir_all(&project).unwrap();
        let log = project.join("s.jsonl");
        // The same reply twice (streamed), then half a line still being written.
        std::fs::write(&log, format!("{CLAUDE}\n{CLAUDE}\n{{\"type\":\"assi")).unwrap();
        let now = parse_time("2026-11-08T07:00:00Z").unwrap();
        let mut book = Book::default();
        let roots = log_roots(&dir);
        assert_eq!(book.refresh(&roots, now), 1);
        let file = book.files.values().next().unwrap();
        assert_eq!(file.buckets.len(), 1);
        assert_eq!(file.buckets[0].requests, 1, "a repeat is counted once");
        assert_eq!(book.refresh(&roots, now), 0, "nothing new");

        let second = CLAUDE
            .replace("msg_1", "msg_2")
            .replace("06:38:27", "06:50:00");
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::write(
            &log,
            format!("{}\n{second}\n", text.trim_end_matches("{\"type\":\"assi")),
        )
        .unwrap();
        book.refresh(&roots, now);
        assert_eq!(book.files.values().next().unwrap().buckets[0].requests, 2);

        let summary = book.summary(now, 0, &Prices::bundled());
        let claude = &summary.providers[0];
        assert!(claude.found && !summary.providers[1].found);
        assert_eq!(claude.today.requests, 2);
        assert!(claude.today.cost > 0.0);
        assert_eq!(claude.top_model, "claude-opus-5-5");
        let block = claude.block.as_ref().expect("a window is under way");
        assert_eq!(block.start, parse_time("2026-11-08T06:00:00Z").unwrap());
        assert_eq!(block.totals.requests, 2);
        assert_eq!(summary.projects[0].0, "zeta");
        // Saved and loaded, the book is the same.
        let saved = serde_json::to_string(&book).unwrap();
        assert_eq!(serde_json::from_str::<Book>(&saved).unwrap(), book);
        assert!(!saved.contains("secret reply"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(book.refresh(&roots, now), 0);
        assert!(book.files.is_empty(), "gone files are forgotten");
    }

    #[test]
    fn copilot_counts_replies_and_shutdown_token_growth() {
        let mut state = CopilotState::default();
        let start = r#"{"type":"session.start","timestamp":"2026-11-10T10:00:00Z","data":{"selectedModel":"claude-sonnet-4.5","context":{"cwd":"E:\\Projects\\zeta"}}}"#;
        assert!(copilot_line(&mut state, start).is_empty());
        assert_eq!(state.project, "zeta");
        let reply = r#"{"type":"assistant.message","timestamp":"2026-11-10T10:01:00Z","data":{"apiCallId":"c1","content":"secret"}}"#;
        let usage = copilot_line(&mut state, reply);
        assert_eq!((usage.len(), usage[0].requests), (1, 1));
        assert_eq!(usage[0].model, "claude-sonnet-4.5");
        assert!(copilot_line(&mut state, reply).is_empty(), "same call once");
        let shutdown = |input: u64| {
            format!(
                r#"{{"type":"session.shutdown","timestamp":"2026-11-10T10:05:00Z","data":{{"modelMetrics":{{"claude-sonnet-4.5":{{"usage":{{"inputTokens":{input},"outputTokens":50}}}}}}}}}}"#
            )
        };
        let first = copilot_line(&mut state, &shutdown(100));
        assert_eq!(first[0].tokens.input, 100);
        assert_eq!(first[0].requests, 0);
        let second = copilot_line(&mut state, &shutdown(160));
        assert_eq!((second[0].tokens.input, second[0].tokens.output), (60, 0));
        let prices = Prices::bundled();
        assert!(
            prices.find(Provider::Copilot, "claude-opus-5.5").is_some(),
            "Copilot dots map to Claude ids"
        );
    }

    #[test]
    fn blocks_follow_five_hour_windows() {
        let mut hours = BTreeMap::new();
        let t = |cost| Totals {
            tokens: 1,
            requests: 1,
            cost,
        };
        hours.insert(100, t(1.0));
        hours.insert(103, t(1.0));
        hours.insert(106, t(2.0));
        hours.insert(107, t(3.0));
        let block = current_block(&hours, 108 * 3600).unwrap();
        assert_eq!((block.start, block.end), (106 * 3600, 111 * 3600));
        assert_eq!(block.totals.cost, 5.0);
        assert!(current_block(&hours, 111 * 3600).is_none());
    }
}
