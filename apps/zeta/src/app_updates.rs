// SPDX-License-Identifier: GPL-3.0-or-later
//! App updates' work off the UI thread: asking the user's winget what can be
//! updated, and updating one app through it.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use zeta_ui::updates::{self, Upgrade};
use zeta_ui::window::UpdatesNews;

const NO_WINDOW: u32 = 0x0800_0000;
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// Run winget hidden; its exit status and output, or why it did not run.
fn winget(args: &[&str], timeout: Duration) -> Result<(bool, String), String> {
    let mut child = Command::new("winget")
        .args(args)
        .arg("--disable-interactivity")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                "winget is not installed. Get App Installer from the Microsoft Store.".to_string()
            }
            _ => format!("Could not run winget: {err}"),
        })?;
    let mut stdout = child.stdout.take().ok_or("winget gave no output")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("winget took too long and was stopped.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(err) => return Err(format!("winget: {err}")),
        }
    };
    let bytes = reader.join().unwrap_or_default();
    Ok((
        status.success(),
        String::from_utf8_lossy(&bytes).into_owned(),
    ))
}

/// The last line winget printed that says something.
fn last_line(output: &str) -> String {
    output
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(l).trim())
        .rfind(|l| l.chars().any(char::is_alphanumeric))
        .unwrap_or("it gave no reason")
        .to_string()
}

fn read() -> Result<Vec<Upgrade>, String> {
    let (ok, output) = winget(&["upgrade"], LIST_TIMEOUT)?;
    let rows = updates::parse(&output);
    if rows.is_empty() && !ok && !output.contains("No installed package") {
        return Err(format!(
            "winget could not list updates: {}",
            last_line(&output)
        ));
    }
    Ok(rows)
}

/// `zeta --app-updates`: print what winget can update. Changes nothing.
pub fn print() -> i32 {
    match read() {
        Ok(rows) => {
            for u in &rows {
                out!(
                    "{} ({}, {}): {} -> {}",
                    u.name,
                    u.id,
                    u.source,
                    u.version,
                    u.available
                );
            }
            out!("{} can be updated", rows.len());
            0
        }
        Err(why) => {
            elog!("{why}");
            1
        }
    }
}

pub fn list(send: impl Fn(UpdatesNews)) {
    let listed = read();
    match &listed {
        Ok(rows) => out!("app updates: {} available", rows.len()),
        Err(why) => elog!("app updates: {why}"),
    }
    send(UpdatesNews::Listed(listed));
}

pub fn update(item: Upgrade, send: impl Fn(UpdatesNews)) {
    let _update = crate::activity::Job::start("\u{E895}", "Updating…");
    let args = [
        "upgrade",
        "--id",
        item.id.as_str(),
        "--exact",
        "--source",
        item.source.as_str(),
    ];
    let notice = match winget(&args, UPDATE_TIMEOUT) {
        Ok((true, _)) => format!("Updated {} to {}.", item.name, item.available),
        Ok((false, output)) => {
            format!("{} was not updated: {}", item.name, last_line(&output))
        }
        Err(why) => why,
    };
    out!("app updates: {} ({}): {notice}", item.name, item.id);
    send(UpdatesNews::Listed(read()));
    send(UpdatesNews::Done(notice));
}
