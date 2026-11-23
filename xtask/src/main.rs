// SPDX-License-Identifier: GPL-3.0-or-later
//! Repo automation in Rust. `cargo xtask <command>`.
//!
//! Every command that runs the app points `ZETA_DATA_DIR` at the repo-local
//! `.sandbox/` directory, so development never writes to the user's profile.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "\
cargo xtask <command>

  fmt          cargo fmt --all
  check        cargo check --workspace --all-targets
  test         cargo test --workspace (sandboxed data dir)
  clippy       cargo clippy --workspace --all-targets -- -D warnings
  selftest     run the binary's --selftest probes
  tray-smoke   create the tray for ~1.5s and remove it
  ui-smoke     photograph every settings page into .sandbox/ui-smoke (no focus taken)
  gen          regenerate the feature enum and the Windows scope listing
  audit        fail if source mentions an admin/system-level operation
  all          fmt, clippy, test, selftest, audit
  dist         release build, copied to dist\\Zeta-Setup.exe (the installer)
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("fmt") => cargo(&["fmt", "--all"], &[]),
        Some("check") => cargo(&["check", "--workspace", "--all-targets"], &[]),
        Some("test") => sandboxed_cargo(&["test", "--workspace"]),
        Some("clippy") => cargo(
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
            &[],
        ),
        Some("selftest") => {
            sandboxed_cargo(&["run", "--quiet", "--package", "zeta", "--", "--selftest"])
        }
        Some("tray-smoke") => sandboxed_cargo(&[
            "run",
            "--quiet",
            "--package",
            "zeta",
            "--",
            "--tray-smoke",
            "1500",
        ]),
        Some("ui-smoke") => {
            sandboxed_cargo(&["run", "--quiet", "--package", "zeta", "--", "--ui-smoke"])
        }
        Some("gen") => generators(),
        Some("audit") => audit(),
        Some("dist") => dist(),
        Some("all") => first_failure(&[
            ("fmt", || cargo(&["fmt", "--all", "--check"], &[])),
            ("clippy", || {
                cargo(
                    &[
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--",
                        "-D",
                        "warnings",
                    ],
                    &[],
                )
            }),
            ("test", || sandboxed_cargo(&["test", "--workspace"])),
            ("selftest", || {
                sandboxed_cargo(&["run", "--quiet", "--package", "zeta", "--", "--selftest"])
            }),
            ("audit", audit),
        ]),
        Some("help" | "--help" | "-h") | None => {
            print!("{USAGE}");
            0
        }
        Some(other) => {
            eprintln!("unknown command: {other}\n\n{USAGE}");
            2
        }
    };
    ExitCode::from(code as u8)
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the workspace root")
        .to_path_buf()
}

const BINUTILS_HINT: &str = r#"see README "Environment": unpack WinLibs MinGW-w64 to %USERPROFILE%\tools\winlibs-mingw64 and run tools\binutils-only.ps1"#;

fn binutils_dir_in(dir: &Path) -> Result<PathBuf, String> {
    for tool in ["dlltool.exe", "as.exe", "windres.exe"] {
        if !dir.join(tool).is_file() {
            return Err(format!(
                "{tool} not found in {} ({BINUTILS_HINT})",
                dir.display()
            ));
        }
    }
    Ok(dir.to_path_buf())
}

/// Slint's dependencies link through raw-dylib, which needs GNU dlltool + as.
fn binutils_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE").ok_or("USERPROFILE is not set")?;
    binutils_dir_in(&PathBuf::from(home).join(r"tools\winlibs-mingw64\binutils-only"))
}

fn cargo(args: &[&str], envs: &[(&str, String)]) -> i32 {
    let binutils = match binutils_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("{err}");
            return 1;
        }
    };
    let mut command = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![binutils];
    paths.extend(std::env::split_paths(&path));
    command
        .args(args)
        .current_dir(workspace_root())
        .env("PATH", std::env::join_paths(paths).unwrap_or(path));
    for (key, value) in envs {
        command.env(key, value);
    }
    println!("$ cargo {}", args.join(" "));
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("failed to run cargo: {err}");
            1
        }
    }
}

fn sandboxed_cargo(args: &[&str]) -> i32 {
    let sandbox = workspace_root().join(".sandbox");
    if let Err(err) = std::fs::create_dir_all(&sandbox) {
        eprintln!("cannot create {}: {err}", sandbox.display());
        return 1;
    }
    cargo(args, &[("ZETA_DATA_DIR", sandbox.display().to_string())])
}

fn generators() -> i32 {
    let root = workspace_root();
    for script in ["tools/gen_core_features.py", "tools/windows_scope.py"] {
        println!("$ python {script}");
        let status = Command::new("python")
            .arg(script)
            .current_dir(&root)
            .status();
        match status {
            Ok(status) if status.success() => {}
            Ok(status) => {
                eprintln!("{script} exited with {status}");
                return 1;
            }
            Err(err) => {
                eprintln!("cannot run python: {err}");
                return 1;
            }
        }
    }
    0
}

type Step = (&'static str, fn() -> i32);

fn first_failure(steps: &[Step]) -> i32 {
    for (name, step) in steps {
        println!("== {name} ==");
        let code = step();
        if code != 0 {
            eprintln!("== {name} failed ({code}) ==");
            return code;
        }
    }
    0
}

/// The installer: Zeta's release build under the name that makes it install
/// itself when opened.
fn dist() -> i32 {
    let code = cargo(&["build", "--release", "--package", "zeta"], &[]);
    if code != 0 {
        return code;
    }
    let root = workspace_root();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .map(|dir| {
            if dir.is_absolute() {
                dir
            } else {
                root.join(dir)
            }
        })
        .unwrap_or_else(|| root.join("target"));
    let built = target.join("release").join("zeta.exe");
    let out = root.join("dist");
    let setup = out.join("Zeta-Setup.exe");
    let copied = std::fs::create_dir_all(&out).and_then(|()| std::fs::copy(&built, &setup));
    match copied {
        Ok(bytes) => {
            println!("{} ({:.1} MB)", setup.display(), bytes as f64 / 1_048_576.0);
            0
        }
        Err(err) => {
            eprintln!(
                "cannot copy {} to {}: {err}",
                built.display(),
                setup.display()
            );
            1
        }
    }
}

/// The strict safety rule, enforced mechanically: source may not mention an
/// operation that needs admin rights or touches a system directory. A line that
/// must mention one carries `safety-allow: <reason>`.
fn audit() -> i32 {
    let root = workspace_root();
    let rules_path = root.join("xtask").join("audit-rules.txt");
    let rules: Vec<String> = match std::fs::read_to_string(&rules_path) {
        Ok(text) => text
            .lines()
            .map(|line| line.split('#').next().unwrap_or("").trim().to_lowercase())
            .filter(|line| !line.is_empty())
            .collect(),
        Err(err) => {
            eprintln!("cannot read {}: {err}", rules_path.display());
            return 1;
        }
    };

    let mut files = Vec::new();
    for dir in ["crates", "apps", "xtask", "tools"] {
        walk(&root.join(dir), &mut files);
    }

    let mut scanned = 0;
    let mut exempt = 0;
    let mut hits = 0;
    for path in files {
        let is_source = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "py" | "ps1" | "cmd" | "bat" | "toml")
        );
        if !is_source {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        scanned += 1;
        let header_exempt = text
            .lines()
            .take(5)
            .any(|line| line.to_lowercase().contains("safety-allow:"));
        if header_exempt {
            exempt += 1;
            continue;
        }
        for (index, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            if lower.contains("safety-allow:") {
                continue;
            }
            for rule in &rules {
                if contains_rule(&lower, rule) {
                    hits += 1;
                    println!(
                        "{}:{}: forbidden operation {rule:?}",
                        path.strip_prefix(&root).unwrap_or(&path).display(),
                        index + 1
                    );
                }
            }
        }
    }

    println!("audit: {scanned} file(s), {exempt} exempt, {hits} forbidden reference(s)");
    if hits == 0 {
        0
    } else {
        eprintln!("fix the references or annotate with `safety-allow: <reason>`");
        1
    }
}

/// Single words match on word boundaries (a four-letter command must not
/// match inside a longer English word); phrases and paths match as substrings.
fn contains_rule(haystack: &str, needle: &str) -> bool {
    if needle.chars().all(|c| c.is_ascii_alphanumeric()) {
        haystack.match_indices(needle).any(|(start, _)| {
            let before = haystack[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
            let after = haystack[start + needle.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
            before && after
        })
    } else {
        haystack.contains(needle)
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "target" || name == ".sandbox" || name == ".git" {
            continue;
        }
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binutils_dir_reports_missing_tools() {
        let empty = std::env::temp_dir().join(format!("zeta-xtask-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        let err = binutils_dir_in(&empty).unwrap_err();
        assert!(err.contains("dlltool.exe"), "{err}");
        std::fs::remove_dir_all(&empty).unwrap();
    }
}
