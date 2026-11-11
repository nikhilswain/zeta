// SPDX-License-Identifier: GPL-3.0-or-later
//! Claude's plan limits as its account reports them: the answer Claude Code
//! gives to a `get_usage` control request, the same data as its `/usage`.

use serde_json::Value;

use crate::{Limit, parse_time};

/// The control requests a check sends, one JSON line each.
pub const INITIALIZE: &str =
    r#"{"type":"control_request","request_id":"initialize","request":{"subtype":"initialize"}}"#;
pub const GET_USAGE: &str = r#"{"type":"control_request","request_id":"usage","request":{"subtype":"get_usage","skip_behaviors":true}}"#;

/// The arguments that keep a check to the one request: no tools, MCP
/// servers, hooks, settings files or saved session.
pub const CLAUDE_ARGS: &[&str] = &[
    "--print",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--tools",
    "",
    "--strict-mcp-config",
    "--mcp-config",
    r#"{"mcpServers":{}}"#,
    "--setting-sources",
    "",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Claude Code is not installed where we look.
    Missing,
    NeedsSignIn,
    /// Too old to answer the request.
    Outdated,
    Unreachable,
}

/// What one output line says about request `id`: `None` for any other line.
pub fn answer(line: &str, id: &str) -> Option<Result<Value, Failure>> {
    let message: Value = serde_json::from_str(line).ok()?;
    if message["type"] != "control_response" {
        return None;
    }
    let response = &message["response"];
    if response["request_id"] != id {
        return None;
    }
    if response["subtype"] == "success" {
        return Some(Ok(response["response"].clone()));
    }
    let error = response["error"].as_str().unwrap_or("").to_lowercase();
    Some(Err(
        if error.contains("supported") || error.contains("unknown") {
            Failure::Outdated
        } else if ["auth", "login", "log in", "logged in", "sign in"]
            .iter()
            .any(|word| error.contains(word))
        {
            Failure::NeedsSignIn
        } else {
            Failure::Unreachable
        },
    ))
}

/// The limit windows in a `get_usage` answer still running at `now`.
pub fn limits(usage: &Value, now: i64) -> Result<Vec<Limit>, Failure> {
    if usage["rate_limits_available"] != true {
        return Err(Failure::NeedsSignIn);
    }
    let plan = match usage["subscription_type"].as_str().unwrap_or("") {
        "" => String::new(),
        name => {
            let mut chars = name.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    };
    let windows = [
        ("five_hour", "5-hour"),
        ("seven_day", "Weekly"),
        ("seven_day_opus", "Weekly Opus"),
        ("seven_day_sonnet", "Weekly Sonnet"),
    ];
    let out = windows
        .iter()
        .filter_map(|(key, label)| {
            let window = &usage["rate_limits"][key];
            let used = window["utilization"].as_f64().filter(|u| u.is_finite())?;
            let resets_at = window["resets_at"].as_str().and_then(parse_time)?;
            (resets_at > now).then(|| Limit {
                label: label.to_string(),
                used_percent: used.clamp(0.0, 100.0),
                resets_at,
                plan: plan.clone(),
            })
        })
        .collect();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usage_answer_gives_the_running_windows() {
        let line = r#"{"type":"control_response","response":{"subtype":"success","request_id":"usage","response":{"subscription_type":"max","rate_limits_available":true,"rate_limits":{"five_hour":null,"seven_day":{"utilization":44,"resets_at":"2026-11-11T23:00:00.295919+00:00"},"seven_day_opus":{"utilization":12.5,"resets_at":"2026-11-01T00:00:00Z"},"seven_day_sonnet":null}}}}"#;
        assert!(answer(line, "initialize").is_none());
        let usage = answer(line, "usage").unwrap().unwrap();
        let now = parse_time("2026-11-11T12:00:00Z").unwrap();
        let got = limits(&usage, now).unwrap();
        assert_eq!(got.len(), 1, "an ended window is left out");
        assert_eq!(got[0].label, "Weekly");
        assert_eq!(got[0].used_percent, 44.0);
        assert_eq!(got[0].plan, "Max");
        assert_eq!(
            got[0].resets_at,
            parse_time("2026-11-11T23:00:00Z").unwrap()
        );
    }

    #[test]
    fn refusals_say_why() {
        let refusal = |error: &str| {
            format!(
                r#"{{"type":"control_response","response":{{"subtype":"error","request_id":"usage","error":"{error}"}}}}"#
            )
        };
        assert_eq!(
            answer(&refusal("Unsupported control request subtype"), "usage"),
            Some(Err(Failure::Outdated))
        );
        assert_eq!(
            answer(&refusal("Not logged in"), "usage"),
            Some(Err(Failure::NeedsSignIn))
        );
        assert_eq!(
            limits(&serde_json::json!({"rate_limits_available": false}), 0),
            Err(Failure::NeedsSignIn)
        );
        assert!(answer("not json", "usage").is_none());
    }
}
