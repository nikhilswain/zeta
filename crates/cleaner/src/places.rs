// SPDX-License-Identifier: GPL-3.0-or-later
//! Where developer tools and package managers keep what they can download
//! again.

use std::path::{Path, PathBuf};

use crate::Group;

/// The folders the places hang off, from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Env {
    pub home: PathBuf,
    /// %LOCALAPPDATA%
    pub local: PathBuf,
    /// %APPDATA%
    pub roaming: PathBuf,
    pub temp: PathBuf,
    /// %ProgramData% (safety-allow: only Chocolatey's lib-bad leftovers here, as approved for the Cleaner)
    pub program_data: PathBuf,
    pub cargo_home: PathBuf,
    pub scoop: PathBuf,
    pub gopath: PathBuf,
    /// Where `npm install -g` puts packages: %APPDATA%\npm, and beside the
    /// node.exe on PATH (nvm and the official installer put them there).
    pub npm_roots: Vec<PathBuf>,
}

impl Env {
    pub fn from_system() -> Option<Env> {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = var("USERPROFILE")?;
        let roaming = var("APPDATA").unwrap_or_else(|| home.join("AppData\\Roaming"));
        Some(Env {
            local: var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData\\Local")),
            roaming: roaming.clone(),
            temp: var("TEMP").unwrap_or_else(|| home.join("AppData\\Local\\Temp")),
            program_data: var("ProgramData").unwrap_or_else(|| PathBuf::from("C:\\ProgramData")), // safety-allow: where Chocolatey keeps lib-bad; nothing else here is touched
            cargo_home: var("CARGO_HOME").unwrap_or_else(|| home.join(".cargo")),
            scoop: var("SCOOP").unwrap_or_else(|| home.join("scoop")),
            gopath: var("GOPATH").unwrap_or_else(|| home.join("go")),
            npm_roots: npm_roots(&roaming),
            home,
        })
    }
}

fn npm_roots(roaming: &Path) -> Vec<PathBuf> {
    let mut roots = vec![roaming.join("npm\\node_modules")];
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Some(dir) = std::env::split_paths(&path).find(|d| d.join("node.exe").is_file()) {
        let beside = dir.join("node_modules");
        if !roots.contains(&beside) {
            roots.push(beside);
        }
    }
    roots
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub group: Group,
    pub label: &'static str,
    pub path: PathBuf,
}

/// Every known place, once each; most will not exist on a given PC.
pub fn places(env: &Env) -> Vec<Place> {
    let (h, l, r) = (&env.home, &env.local, &env.roaming);
    let cache = |label, path: PathBuf| Place {
        group: Group::Cache,
        label,
        path,
    };
    let installer = |label, path: PathBuf| Place {
        group: Group::Installer,
        label,
        path,
    };
    let mut all = vec![
        cache("npm cache", l.join("npm-cache")),
        cache("pnpm store", l.join("pnpm\\store")),
        cache("pnpm cache", l.join("pnpm-cache")),
        cache("Yarn cache", l.join("Yarn\\Cache")),
        cache("Yarn Berry cache", l.join("Yarn\\Berry\\cache")),
        cache("Bun cache", h.join(".bun\\install\\cache")),
        cache("node-gyp headers", l.join("node-gyp\\Cache")),
        cache("Electron downloads", l.join("electron\\Cache")),
        cache(
            "electron-builder downloads",
            l.join("electron-builder\\Cache"),
        ),
        cache("Playwright browsers", l.join("ms-playwright")),
        cache("Puppeteer browsers", h.join(".cache\\puppeteer")),
        cache("TypeScript types cache", l.join("Microsoft\\TypeScript")),
        cache("Deno cache", l.join("deno")),
        cache("pip cache", l.join("pip\\cache")),
        cache("uv cache", l.join("uv\\cache")),
        cache("Poetry cache", l.join("pypoetry\\Cache")),
        cache("Hugging Face downloads", h.join(".cache\\huggingface")),
        cache("pre-commit environments", h.join(".cache\\pre-commit")),
        cache("Cargo downloads", env.cargo_home.join("registry\\cache")),
        cache(
            "Cargo unpacked sources",
            env.cargo_home.join("registry\\src"),
        ),
        cache("Cargo git checkouts", env.cargo_home.join("git\\checkouts")),
        cache("Cargo git downloads", env.cargo_home.join("git\\db")),
        cache("NuGet packages", h.join(".nuget\\packages")),
        cache("NuGet HTTP cache", l.join("NuGet\\v3-cache")),
        cache("Gradle caches", h.join(".gradle\\caches")),
        cache(
            "Gradle wrapper downloads",
            h.join(".gradle\\wrapper\\dists"),
        ),
        cache("Maven repository", h.join(".m2\\repository")),
        cache("Go build cache", l.join("go-build")),
        cache("Go modules", env.gopath.join("pkg\\mod")),
        cache("Composer cache", l.join("Composer")),
        installer("winget downloads", env.temp.join("WinGet")),
        installer("winget downloads", l.join("Temp\\WinGet")),
        installer(
            "winget logs",
            l.join(
                "Packages\\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\\LocalState\\DiagOutputDir",
            ),
        ),
        installer("Chocolatey downloads", env.temp.join("chocolatey")),
        installer(
            "Chocolatey failed installs",
            env.program_data.join("chocolatey\\lib-bad"),
        ),
        installer(
            "Chocolatey backups",
            env.program_data.join("chocolatey\\lib-bkp"),
        ),
        installer("Scoop downloads", env.scoop.join("cache")),
        installer(
            "VS Code extension downloads",
            r.join("Code\\CachedExtensionVSIXs"),
        ),
    ];
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| seen.insert(p.path.to_string_lossy().to_lowercase()));
    all
}

/// Where to look for projects when the person has not chosen: their user
/// folder and every other fixed drive (the Windows drive holds no projects
/// outside the user folder).
pub fn default_roots(home: &Path, fixed: &[PathBuf], system_drive: &str) -> Vec<PathBuf> {
    let system = system_drive.trim_end_matches('\\').to_lowercase();
    let mut roots = vec![home.to_path_buf()];
    roots.extend(
        fixed
            .iter()
            .filter(|d| d.to_string_lossy().trim_end_matches('\\').to_lowercase() != system)
            .cloned(),
    );
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        let home = PathBuf::from("C:\\Users\\me");
        Env {
            local: home.join("AppData\\Local"),
            roaming: home.join("AppData\\Roaming"),
            temp: home.join("AppData\\Local\\Temp"),
            program_data: PathBuf::from("C:\\ProgramData"), // safety-allow: test data
            cargo_home: home.join(".cargo"),
            scoop: home.join("scoop"),
            gopath: home.join("go"),
            npm_roots: Vec::new(),
            home,
        }
    }

    #[test]
    fn places_cover_caches_and_installers_once_each() {
        let all = places(&env());
        let at = |label: &str| {
            all.iter()
                .filter(|p| p.label == label)
                .map(|p| p.path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            at("npm cache"),
            ["C:\\Users\\me\\AppData\\Local\\npm-cache"]
        );
        // %TEMP% is usually Local\Temp: the second winget path is the same one.
        assert_eq!(at("winget downloads").len(), 1);
        assert_eq!(
            at("Chocolatey failed installs"),
            ["C:\\ProgramData\\chocolatey\\lib-bad"] // safety-allow: test data
        );
        assert!(all.iter().any(|p| p.group == Group::Installer));
    }

    #[test]
    fn default_roots_skip_the_windows_drive() {
        let fixed = [PathBuf::from("C:\\"), PathBuf::from("E:\\")];
        let roots = default_roots(Path::new("C:\\Users\\me"), &fixed, "C:");
        assert_eq!(
            roots,
            [PathBuf::from("C:\\Users\\me"), PathBuf::from("E:\\")]
        );
    }
}
