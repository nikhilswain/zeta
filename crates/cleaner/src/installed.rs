// SPDX-License-Identifier: GPL-3.0-or-later
//! What is installed and how each is removed: Windows apps (with their own
//! uninstallers) and packages from Chocolatey, Scoop, npm, Cargo, pipx and uv
//! (with their package manager's own command).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use crate::places::Env;
use crate::walk::measure;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Windows,
    Chocolatey,
    Scoop,
    Npm,
    Cargo,
    Pipx,
    Uv,
}

impl Source {
    pub const ALL: [Source; 7] = [
        Source::Windows,
        Source::Chocolatey,
        Source::Scoop,
        Source::Npm,
        Source::Cargo,
        Source::Pipx,
        Source::Uv,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Windows => "Windows app",
            Source::Chocolatey => "Chocolatey",
            Source::Scoop => "Scoop",
            Source::Npm => "npm global",
            Source::Cargo => "cargo install",
            Source::Pipx => "pipx",
            Source::Uv => "uv tool",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remove {
    /// The app's own uninstaller, shown: program and arguments.
    Uninstaller { program: String, args: String },
    /// The package manager's own command, run without a window.
    Command { program: String, args: Vec<String> },
    /// Needs administrator rights, which Zeta never takes: the command to
    /// run in an administrator terminal.
    Admin(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub source: Source,
    /// The package's id, or the Uninstall key's name.
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub bytes: Option<u64>,
    pub installed: Option<SystemTime>,
    pub location: Option<PathBuf>,
    pub remove: Remove,
}

/// One Uninstall key, as read from the registry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WinEntry {
    pub key: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// `YYYYMMDD`.
    pub date: String,
    pub size_kb: Option<u32>,
    pub location: String,
    pub uninstall: String,
    pub system: bool,
    pub child: bool,
}

/// The app Settings > Apps would list for this key, if any.
pub fn windows_app(e: &WinEntry) -> Option<Installed> {
    if e.name.is_empty() || e.uninstall.is_empty() || e.system || e.child {
        return None;
    }
    let (program, args) = split_uninstall(&e.uninstall);
    Some(Installed {
        source: Source::Windows,
        id: e.key.clone(),
        name: e.name.clone(),
        version: e.version.clone(),
        publisher: e.publisher.clone(),
        bytes: e
            .size_kb
            .filter(|&kb| kb > 0)
            .map(|kb| u64::from(kb) * 1024),
        installed: date(&e.date),
        location: (!e.location.is_empty()).then(|| PathBuf::from(e.location.trim_matches('"'))),
        remove: Remove::Uninstaller { program, args },
    })
}

/// An UninstallString as program and arguments. `msiexec /I` (which opens
/// the change dialog) becomes `/X`, which removes.
pub fn split_uninstall(command: &str) -> (String, String) {
    let command = command.trim();
    let (program, args) = if let Some(rest) = command.strip_prefix('"') {
        match rest.find('"') {
            Some(end) => (rest[..end].to_string(), rest[end + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        }
    } else {
        let lower = command.to_lowercase();
        match lower.find(".exe") {
            Some(at) => (
                command[..at + 4].to_string(),
                command[at + 4..].trim().to_string(),
            ),
            None => match command.split_once(' ') {
                Some((p, a)) => (p.to_string(), a.trim().to_string()),
                None => (command.to_string(), String::new()),
            },
        }
    };
    let name = Path::new(&program)
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().to_lowercase());
    if name == "msiexec.exe" || name == "msiexec" {
        let args = args
            .split(' ')
            .map(|part| match part.get(..2) {
                Some("/I") | Some("/i") => format!("/X{}", &part[2..]),
                _ => part.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" ");
        return (program, args);
    }
    (program, args)
}

/// `YYYYMMDD` as a time, at midnight UTC.
fn date(text: &str) -> Option<SystemTime> {
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (
        text[..4].parse().ok()?,
        text[4..6].parse().ok()?,
        text[6..].parse().ok()?,
    );
    if !(1990..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from 1970-01-01 to the civil date (Howard Hinnant's method).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(days).ok()? * 86_400))
}

/// Only names a package manager would accept, so a folder's name can never
/// be read as more than one argument.
fn safe(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-@/+".contains(c))
}

fn dirs(path: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.'))
        .collect();
    out.sort();
    out
}

fn json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn text_of(value: &Option<serde_json::Value>, key: &str) -> String {
    value
        .as_ref()
        .and_then(|v| v.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// What `<tag>` holds in an XML file, for a .nuspec.
fn tag(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    xml.find(&open)
        .and_then(|at| {
            let rest = &xml[at + open.len()..];
            rest.find("</").map(|end| rest[..end].trim().to_string())
        })
        .unwrap_or_default()
}

fn made(path: &Path) -> Option<SystemTime> {
    let meta = fs::metadata(path).ok()?;
    meta.created().or_else(|_| meta.modified()).ok()
}

fn command(program: &str, args: &[&str]) -> Remove {
    Remove::Command {
        program: program.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
    }
}

/// Packages installed through package managers, read from their folders.
pub fn packages(env: &Env, cancel: &AtomicBool) -> Vec<Installed> {
    let size = |p: &Path| Some(measure(p, cancel).bytes);
    let mut out = Vec::new();
    let package =
        |source, id: &str, name: String, version: String, path: &Path, remove| Installed {
            source,
            id: id.to_string(),
            name,
            version,
            publisher: String::new(),
            bytes: size(path),
            installed: made(path),
            location: Some(path.to_path_buf()),
            remove,
        };
    for (id, path) in dirs(&env.program_data.join("chocolatey\\lib")) {
        let spec = fs::read_to_string(path.join(format!("{id}.nuspec"))).unwrap_or_default();
        let title = tag(&spec, "title");
        let name = if title.is_empty() { id.clone() } else { title };
        if safe(&id) {
            let remove = Remove::Admin(format!("choco uninstall {id} -y"));
            out.push(package(
                Source::Chocolatey,
                &id,
                name,
                tag(&spec, "version"),
                &path,
                remove,
            ));
        }
    }
    for (id, path) in dirs(&env.scoop.join("apps")) {
        if id == "scoop" || !safe(&id) {
            continue;
        }
        let manifest = json(&path.join("current\\manifest.json"));
        let remove = command("cmd", &["/C", "scoop", "uninstall", &id]);
        out.push(package(
            Source::Scoop,
            &id,
            id.clone(),
            text_of(&manifest, "version"),
            &path,
            remove,
        ));
    }
    let mut globals = Vec::new();
    for (name, path) in env.npm_roots.iter().flat_map(|root| dirs(root)) {
        if let Some(scope) = name.strip_prefix('@') {
            for (inner, path) in dirs(&path) {
                globals.push((format!("@{scope}/{inner}"), path));
            }
        } else {
            globals.push((name, path));
        }
    }
    for (id, path) in globals {
        // npm itself and corepack come with Node; removing them breaks it.
        if id == "npm" || id == "corepack" || !safe(&id) {
            continue;
        }
        let manifest = json(&path.join("package.json"));
        let remove = command("cmd", &["/C", "npm", "uninstall", "-g", &id]);
        out.push(package(
            Source::Npm,
            &id,
            id.clone(),
            text_of(&manifest, "version"),
            &path,
            remove,
        ));
    }
    let crates = json(&env.cargo_home.join(".crates2.json"));
    let installs = crates
        .as_ref()
        .and_then(|c| c.get("installs"))
        .and_then(|i| i.as_object());
    for (key, info) in installs.into_iter().flatten() {
        let mut words = key.split(' ');
        let (Some(id), version) = (words.next(), words.next().unwrap_or_default()) else {
            continue;
        };
        if !safe(id) {
            continue;
        }
        let bins: Vec<PathBuf> = info
            .get("bins")
            .and_then(|b| b.as_array())
            .into_iter()
            .flatten()
            .filter_map(|b| b.as_str())
            .map(|b| env.cargo_home.join("bin").join(b))
            .collect();
        let bytes: u64 = bins
            .iter()
            .filter_map(|b| fs::metadata(b).ok())
            .map(|m| m.len())
            .sum();
        out.push(Installed {
            source: Source::Cargo,
            id: id.to_string(),
            name: id.to_string(),
            version: version.to_string(),
            publisher: String::new(),
            bytes: Some(bytes),
            installed: bins
                .first()
                .and_then(|b| fs::metadata(b).ok()?.modified().ok()),
            location: Some(env.cargo_home.join("bin")),
            remove: command("cargo", &["uninstall", id]),
        });
    }
    for root in [
        env.home.join("pipx\\venvs"),
        env.home.join(".local\\pipx\\venvs"),
    ] {
        for (id, path) in dirs(&root) {
            if !safe(&id) {
                continue;
            }
            let meta = json(&path.join("pipx_metadata.json"));
            let version = meta
                .as_ref()
                .and_then(|m| m.pointer("/main_package/package_version"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let remove = command("pipx", &["uninstall", &id]);
            out.push(package(
                Source::Pipx,
                &id,
                id.clone(),
                version,
                &path,
                remove,
            ));
        }
    }
    for (id, path) in dirs(&env.roaming.join("uv\\tools")) {
        if safe(&id) {
            let remove = command("uv", &["tool", "uninstall", &id]);
            out.push(package(
                Source::Uv,
                &id,
                id.clone(),
                String::new(),
                &path,
                remove,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_strings_split_into_program_and_arguments() {
        assert_eq!(
            split_uninstall(r#""C:\Program Files\App\unins000.exe" /SILENT"#), // safety-allow: test data, an uninstall entry as Windows stores it
            (
                r"C:\Program Files\App\unins000.exe".into(), // safety-allow: test data, an uninstall entry as Windows stores it
                "/SILENT".into()
            )
        );
        assert_eq!(
            split_uninstall(r"C:\Program Files\Tool\uninstall.exe --remove"), // safety-allow: test data, an uninstall entry as Windows stores it
            (
                r"C:\Program Files\Tool\uninstall.exe".into(), // safety-allow: test data, an uninstall entry as Windows stores it
                "--remove".into()
            )
        );
        assert_eq!(
            split_uninstall("MsiExec.exe /I{1234-ABCD}"),
            ("MsiExec.exe".into(), "/X{1234-ABCD}".into())
        );
        assert_eq!(
            split_uninstall(r#""C:\Windows\System32\msiexec.exe" /x{GUID} /qb"#).1, // safety-allow: test data, an uninstall entry as Windows stores it
            "/x{GUID} /qb"
        );
    }

    #[test]
    fn settings_hides_parts_and_updates_and_so_do_we() {
        let app = WinEntry {
            key: "Git_is1".into(),
            name: "Git".into(),
            version: "2.47.0".into(),
            date: "20250102".into(),
            size_kb: Some(2048),
            uninstall: r#""C:\Program Files\Git\unins000.exe""#.into(), // safety-allow: test data, an uninstall entry as Windows stores it
            ..Default::default()
        };
        let found = windows_app(&app).unwrap();
        assert_eq!(found.bytes, Some(2 << 20));
        assert_eq!(
            found.installed,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(20_090 * 86_400))
        );
        assert!(
            windows_app(&WinEntry {
                system: true,
                ..app.clone()
            })
            .is_none()
        );
        assert!(
            windows_app(&WinEntry {
                child: true,
                ..app.clone()
            })
            .is_none()
        );
        assert!(
            windows_app(&WinEntry {
                uninstall: String::new(),
                ..app
            })
            .is_none()
        );
        assert_eq!(date("2025-01-02"), None);
    }

    #[test]
    fn packages_are_read_from_each_managers_folders() {
        let root = std::env::temp_dir().join(format!("zeta-installed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        write(
            "pd/chocolatey/lib/git/git.nuspec",
            "<package><metadata><version>2.47.0</version><title>Git</title></metadata></package>",
        );
        write("scoop/apps/ripgrep/14.1.0/rg.exe", "12345");
        write(
            "scoop/apps/ripgrep/current/manifest.json",
            r#"{"version":"14.1.0"}"#,
        );
        write("scoop/apps/scoop/current/x", "");
        write(
            "roam/npm/node_modules/typescript/package.json",
            r#"{"version":"5.6.2"}"#,
        );
        write(
            "roam/npm/node_modules/@biomejs/biome/package.json",
            r#"{"version":"1.9.0"}"#,
        );
        write(
            "roam/npm/node_modules/npm/package.json",
            r#"{"version":"10.0.0"}"#,
        );
        write(
            "cargo/.crates2.json",
            r#"{"installs":{"just 1.36.0 (registry+https://github.com/rust-lang/crates.io-index)":{"bins":["just.exe"]}}}"#,
        );
        write("cargo/bin/just.exe", "1234567");
        let env = Env {
            home: root.join("home"),
            local: root.join("local"),
            roaming: root.join("roam"),
            temp: root.join("temp"),
            program_data: root.join("pd"),
            cargo_home: root.join("cargo"),
            scoop: root.join("scoop"),
            gopath: root.join("go"),
            npm_roots: vec![root.join("roam/npm/node_modules")],
        };
        let found = packages(&env, &AtomicBool::new(false));
        let _ = fs::remove_dir_all(&root);
        let names: Vec<(Source, &str, &str)> = found
            .iter()
            .map(|p| (p.source, p.name.as_str(), p.version.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                (Source::Chocolatey, "Git", "2.47.0"),
                (Source::Scoop, "ripgrep", "14.1.0"),
                (Source::Npm, "@biomejs/biome", "1.9.0"),
                (Source::Npm, "typescript", "5.6.2"),
                (Source::Cargo, "just", "1.36.0"),
            ]
        );
        assert_eq!(
            found[0].remove,
            Remove::Admin("choco uninstall git -y".into())
        );
        assert_eq!(found[1].bytes, Some(5 + 20));
        assert_eq!(
            found[2].remove,
            command("cmd", &["/C", "npm", "uninstall", "-g", "@biomejs/biome"])
        );
        assert_eq!(found[4].bytes, Some(7));
        assert!(!safe("evil & del"));
    }

    /// Read-only: prints the packages on this PC.
    #[test]
    #[ignore = "reads this PC's package folders; run with --ignored --nocapture"]
    fn live_packages_on_this_pc() {
        let env = Env::from_system().unwrap();
        for p in packages(&env, &AtomicBool::new(false)) {
            println!(
                "{:<14} {:<36} {:<12} {:?} {:?}",
                p.source.label(),
                p.name,
                p.version,
                p.bytes.map(|b| b >> 20),
                p.remove
            );
        }
    }
}
