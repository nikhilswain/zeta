// SPDX-License-Identifier: GPL-3.0-or-later
//! Where state lives and how it is written.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::Settings;

/// Warnings are data, not errors: a settings file from a newer build must still
/// open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    CorruptFile(String),
    NewerSchema { found: u32, supported: u32 },
    DroppedUnknownAvailability(usize),
    DroppedUnknownSwitch(String),
    ClampedField { field: &'static str, max: u32 },
    ReadFailed(String),
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::CorruptFile(detail) => write!(f, "settings file unreadable: {detail}"),
            Warning::NewerSchema { found, supported } => {
                write!(f, "settings schema {found} is newer than {supported}")
            }
            Warning::DroppedUnknownAvailability(n) => {
                write!(f, "dropped {n} unknown availability id(s)")
            }
            Warning::DroppedUnknownSwitch(id) => write!(f, "dropped unknown switch {id}"),
            Warning::ClampedField { field, max } => {
                write!(f, "clamped {field} to at most {max}")
            }
            Warning::ReadFailed(detail) => write!(f, "settings read failed: {detail}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadSource {
    /// No file yet; defaults are in use.
    Missing,
    File,
    /// File existed but could not be parsed; defaults are in use and nothing
    /// has been overwritten.
    Recovered,
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub settings: Settings,
    pub source: LoadSource,
    pub warnings: Vec<Warning>,
}

/// A settings root. Every write stays inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    root: PathBuf,
}

static PREVIEW: std::sync::LazyLock<Option<PathBuf>> = std::sync::LazyLock::new(|| {
    std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(preview_root)
});

fn preview_root(exe: &Path) -> Option<PathBuf> {
    if exe.file_name()?.eq_ignore_ascii_case("zeta-preview.exe") {
        Some(exe.parent()?.join("PreviewData"))
    } else {
        None
    }
}

impl Store {
    pub fn is_preview() -> bool {
        PREVIEW.is_some()
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Preview always uses its own adjacent folder. Otherwise `ZETA_DATA_DIR` wins (tests and `cargo xtask`), then the deprecated
    /// `ZED_DATA_DIR`, then a `Data` folder beside the program (an install
    /// in a chosen folder), then `%LOCALAPPDATA%\Zeta`.
    ///
    /// No registry and no system directory is ever used.
    pub fn resolve() -> Self {
        Self::resolve_reporting().0
    }

    /// Like [`Store::resolve`], also returning the new root when the legacy
    /// `zed` folder was moved there by this call.
    pub fn resolve_reporting() -> (Self, Option<PathBuf>) {
        if let Some(root) = PREVIEW.as_ref() {
            return (Self::at(root), None);
        }
        if let Some(dir) =
            std::env::var_os("ZETA_DATA_DIR").or_else(|| std::env::var_os("ZED_DATA_DIR"))
        {
            return (Self::at(PathBuf::from(dir)), None);
        }
        // Installed somewhere of the owner's choosing: setup made a Data
        // folder beside the program, and everything is kept there.
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|folder| folder.join("Data")))
            .filter(|data| data.is_dir());
        if let Some(data) = beside {
            return (Self::at(data), None);
        }
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".zeta")))
            .unwrap_or_else(std::env::temp_dir);
        let result = migrate_legacy_root(&base);
        let root = root_after_migration(&base, &result);
        (Self::at(root), result.ok().flatten())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn load(&self) -> Loaded {
        let path = self.settings_path();
        let mut warnings = Vec::new();

        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Loaded {
                    settings: Settings::default(),
                    source: LoadSource::Missing,
                    warnings,
                };
            }
            Err(err) => {
                warnings.push(Warning::ReadFailed(err.to_string()));
                return Loaded {
                    settings: Settings::default(),
                    source: LoadSource::Recovered,
                    warnings,
                };
            }
        };

        match serde_json::from_str::<Settings>(&text) {
            Ok(mut settings) => {
                warnings.extend(settings.sanitize());
                Loaded {
                    settings,
                    source: LoadSource::File,
                    warnings,
                }
            }
            Err(err) => {
                warnings.push(Warning::CorruptFile(err.to_string()));
                Loaded {
                    settings: Settings::default(),
                    source: LoadSource::Recovered,
                    warnings,
                }
            }
        }
    }

    /// Atomic replace: write a sibling temp file, flush it, rename over.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.settings_path();
        let tmp = self.root.join("settings.json.tmp");

        let mut bytes = serde_json::to_vec_pretty(settings)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        bytes.push(b'\n');

        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }

        match fs::rename(&tmp, &path) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                Err(err)
            }
        }
    }
}

/// Moves `<base>\zed` to `<base>\Zeta` when only the legacy folder exists.
/// Returns the new path when it moved.
/// A failed move must not strand the user's data behind a fresh empty root.
fn root_after_migration(base: &Path, result: &io::Result<Option<PathBuf>>) -> PathBuf {
    match result {
        Err(_) => base.join("zed"),
        Ok(_) => base.join("Zeta"),
    }
}

pub fn migrate_legacy_root(local_app_data: &Path) -> io::Result<Option<PathBuf>> {
    let legacy = local_app_data.join("zed");
    let current = local_app_data.join("Zeta");
    if !legacy.is_dir() || current.exists() {
        return Ok(None);
    }
    fs::rename(&legacy, &current)?;
    Ok(Some(current))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use zeta_core::Feature;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("zeta-test-{tag}-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = TempDir::new("missing");
        let store = Store::at(dir.path());
        let loaded = store.load();
        assert_eq!(loaded.source, LoadSource::Missing);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warnings.is_empty());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = TempDir::new("roundtrip");
        let store = Store::at(dir.path());
        let mut settings = Settings::default();
        settings.set_enabled(Feature::ClipboardHistory, true);
        settings.keep_awake.duration_minutes = Some(45);

        store.save(&settings).expect("save");
        let loaded = store.load();
        assert_eq!(loaded.source, LoadSource::File);
        assert_eq!(loaded.settings, settings);
        assert!(!dir.path().join("settings.json.tmp").exists());
    }

    #[test]
    fn save_overwrites_an_existing_file_and_leaves_no_temp() {
        let dir = TempDir::new("overwrite");
        let store = Store::at(dir.path());
        store.save(&Settings::default()).expect("first save");

        let mut second = Settings::default();
        second.set_enabled(Feature::UrlCleaner, true);
        store.save(&second).expect("second save");

        let loaded = store.load();
        assert_eq!(loaded.settings, second);
        assert!(!dir.path().join("settings.json.tmp").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn corrupt_file_recovers_without_writing() {
        let dir = TempDir::new("corrupt");
        let store = Store::at(dir.path());
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(store.settings_path(), b"{ not json").unwrap();

        let loaded = store.load();
        assert_eq!(loaded.source, LoadSource::Recovered);
        assert_eq!(loaded.settings, Settings::default());
        assert!(matches!(loaded.warnings[0], Warning::CorruptFile(_)));
        // The bad file is still there: only an explicit save may replace it.
        assert_eq!(
            fs::read_to_string(store.settings_path()).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn unknown_ids_in_the_file_are_reported_not_fatal() {
        let dir = TempDir::new("unknown");
        let store = Store::at(dir.path());
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(
            store.settings_path(),
            r#"{"availability":["keepAwake","ghost"],"enabled":{"ghost":true}}"#,
        )
        .unwrap();

        let loaded = store.load();
        assert_eq!(loaded.source, LoadSource::File);
        assert!(
            loaded
                .settings
                .availability()
                .0
                .is_installed(Feature::KeepAwake)
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| matches!(w, Warning::DroppedUnknownAvailability(1)))
        );
        assert!(loaded.warnings.iter().any(|w| matches!(
            w,
            Warning::DroppedUnknownSwitch(id) if id == "ghost"
        )));
    }

    #[test]
    fn migrates_legacy_root_once() {
        let dir = TempDir::new("migrate");
        fs::create_dir_all(dir.path().join("zed")).unwrap();
        fs::write(dir.path().join("zed").join("settings.json"), b"{}").unwrap();

        let moved = migrate_legacy_root(dir.path()).expect("migrate");
        assert_eq!(moved, Some(dir.path().join("Zeta")));
        assert!(dir.path().join("Zeta").join("settings.json").exists());
        assert!(!dir.path().join("zed").exists());
    }

    #[test]
    fn preview_never_shares_the_installed_data_folder() {
        let folder = Path::new("build");
        assert_eq!(
            preview_root(&folder.join("Zeta-Preview.exe")),
            Some(folder.join("PreviewData"))
        );
        for name in ["zeta.exe", "Zeta-Setup.exe", "zeta-preview-old.exe"] {
            assert_eq!(preview_root(&folder.join(name)), None);
        }
    }

    #[test]
    fn migration_leaves_existing_new_root() {
        let dir = TempDir::new("migrate-both");
        fs::create_dir_all(dir.path().join("zed")).unwrap();
        fs::create_dir_all(dir.path().join("Zeta")).unwrap();

        assert_eq!(migrate_legacy_root(dir.path()).expect("migrate"), None);
        assert!(dir.path().join("zed").exists());
        assert!(dir.path().join("Zeta").exists());
    }

    #[test]
    fn migration_noop_without_legacy() {
        let dir = TempDir::new("migrate-none");
        assert_eq!(migrate_legacy_root(dir.path()).expect("migrate"), None);
        assert!(!dir.path().join("Zeta").exists());
    }

    #[test]
    fn failed_migration_keeps_using_legacy_root() {
        let base = Path::new("C:/base");
        let failed = Err(io::Error::other("locked"));
        assert_eq!(root_after_migration(base, &failed), base.join("zed"));
        assert_eq!(root_after_migration(base, &Ok(None)), base.join("Zeta"));
    }
}
