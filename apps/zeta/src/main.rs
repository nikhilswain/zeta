// SPDX-License-Identifier: GPL-3.0-or-later
//! The Windows binary. M0-W scope: a tray icon, one working switch (keep
//! awake), typed settings, and probes that prove the environment.

use std::time::Duration;

mod probe;

use zeta_clipboard::History;
use zeta_core::{Feature, FeatureGroup, catalog};
use zeta_layout::{LayoutAction, Rect};
use zeta_settings::{IMPLEMENTED_FEATURES, LoadSource, Settings, Store};
use zeta_win::{AwakeMode, KeepAwake, LayoutService, Tray, TrayEvent, Window, screen_info};

mod bindings;

// Output that survives a closed pipe: `zeta --rules | head` must not panic.
macro_rules! out {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}
macro_rules! elog {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

const USAGE: &str = "\
Zeta — Windows tray host (M0-W)

USAGE:
    zeta                      run the tray (message loop)
    zeta --selftest            print environment, catalog, settings and probe state
    zeta --keep-awake [SECS]   acquire/release an execution-state request (default 5)
    zeta --tray-smoke [MS]     create the tray, pump for MS, report events (default 1500)
    zeta --layout-smoke [MS]   place our own window through every action and verify
    zeta --hotkeys             print the layout shortcuts and exit
    zeta --hotkey-pump [ID]    post hotkey ID to our own queue and show what the pump saw
    zeta --clipboard [N]      show the newest N clipboard entries (default 10)
    zeta --clipboard-clear    drop every unpinned entry
    zeta --clipboard-smoke    copy a marker ourselves and prove the listener saw it
    zeta --scroll-probe [SECS]   log every wheel event the hook sees, then exit
    zeta --clean URL [--strip a,b]   strip tracking parameters from a link
    zeta --ui [0|1|2|3]     panel: clipboard, clean URL, layout, scrolling
    zeta --rules              list the cleaning rules (built-in and yours)
    zeta --rules-add TOKEN    add a name globally, or host|name for one site
    zeta --rules-disable TOKEN   switch a built-in name (or |utm_*) off
    zeta --rules-enable TOKEN    switch a disabled name back on
    zeta --rules-reset        drop every rule you added or changed
    zeta --clean-clipboard    clean the link currently on the clipboard, in place
    zeta --scroll-probe [SECS]   log every wheel event the hook sees, then exit
    zeta --clean URL [--strip a,b]   strip tracking parameters from a link
    zeta --ui [0|1|2|3]     panel: clipboard, clean URL, layout, scrolling
    zeta --rules              list the cleaning rules (built-in and yours)
    zeta --rules-add TOKEN    add a name globally, or host|name for one site
    zeta --rules-disable TOKEN   switch a built-in name (or |utm_*) off
    zeta --rules-enable TOKEN    switch a disabled name back on
    zeta --rules-reset        drop every rule you added or changed
    zeta --clean-clipboard    clean the link currently on the clipboard, in place
    zeta --settings            print the window-layout options in use
    zeta --features            list Windows features and their install state
    zeta --feature-install ID  install an implemented feature
    zeta --feature-remove ID   uninstall a feature without deleting its settings
    zeta --set KEY VALUE       windowGap|screenGap|marginPercent|sideCycle|autoClean|scroll|scrollV|scrollH|scrollLinear|scrollSmooth on/off, scrollFrames N, scrollMod key, scrollExclude list
    zeta --help

STATE:
    everything is written under %LOCALAPPDATA%\\Zeta, or under ZETA_DATA_DIR when set
";

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    // Per-monitor DPI before any window exists; otherwise coordinates drift.
    zeta_win::init_process();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => tray_main(),
        Some("--selftest") => selftest(),
        Some("--keep-awake") => keep_awake_demo(args.get(1)),
        Some("--tray-smoke") => tray_smoke(args.get(1)),
        Some("--layout-smoke") => layout_smoke(args.get(1)),
        Some("--hotkeys") => hotkey_list(),
        Some("--hotkey-pump") => hotkey_pump(args.get(1)),
        Some("--clipboard") => clipboard_list(args.get(1)),
        Some("--clipboard-clear") => clipboard_clear(),
        Some("--clipboard-smoke") => clipboard_smoke(args.get(1)),
        Some("--clean") => {
            let settings = Store::resolve().load().settings;
            clean_url(&url_rules(&settings), args.get(1), args.get(3), args.get(2))
        }
        Some("--scroll-probe") => scroll_probe(args.get(1)),
        Some("--ui") => ui_main(args.get(1)),
        Some("--ui-probe") => probe::ui_probe(),
        Some("--rules") => rules_list(),
        Some("--rules-add") => rules_edit(args.get(1), RuleAction::Add),
        Some("--rules-disable") => rules_edit(args.get(1), RuleAction::Disable),
        Some("--rules-enable") => rules_edit(args.get(1), RuleAction::Enable),
        Some("--rules-reset") => rules_edit(None, RuleAction::Reset),
        Some("--clean-clipboard") => {
            match clean_clipboard(&url_rules(&Store::resolve().load().settings)) {
                Some(removed) => {
                    out!("removed: {}", removed.join(", "));
                    0
                }
                None => {
                    out!("nothing to remove");
                    0
                }
            }
        }
        Some("--settings") => show_settings(),
        Some("--features") => feature_list(),
        Some("--feature-install") => feature_edit(args.get(1), true),
        Some("--feature-remove") => feature_edit(args.get(1), false),
        Some("--set") => set_setting(args.get(1), args.get(2)),
        Some("--help" | "-h") => {
            out!("{USAGE}");
            0
        }
        Some(other) => {
            elog!("unknown argument: {other}\n\n{USAGE}");
            2
        }
    }
}

fn selftest() -> i32 {
    let mut failures = 0;
    out!("zeta {}", env!("CARGO_PKG_VERSION"));
    out!(
        "target: {}-{} ({})",
        std::env::consts::ARCH,
        std::env::consts::OS,
        if cfg!(target_env = "gnu") {
            "gnu"
        } else {
            "msvc"
        },
    );

    out!(
        "features: {} in {} groups",
        zeta_core::COUNT,
        FeatureGroup::ALL.len()
    );
    out!(
        "windows build: {}",
        zeta_win::windows_build_number()
            .map(|build| build.to_string())
            .unwrap_or_else(|| "unknown".into())
    );
    for group in FeatureGroup::ALL {
        let count = catalog().filter(|info| info.group == group).count();
        out!("  {:16} {:>2}  {}", group.id(), count, group.title());
    }

    let store = Store::resolve();
    let loaded = store.load();
    let source = match loaded.source {
        LoadSource::Missing => "missing (defaults)",
        LoadSource::File => "file",
        LoadSource::Recovered => "recovered (defaults)",
    };
    out!("data root: {}", store.root().display());
    out!("settings: {source}, {} warning(s)", loaded.warnings.len());
    for warning in &loaded.warnings {
        out!("  ! {warning}");
    }

    match screen_info() {
        Ok(info) => {
            let (_, _, w, h) = info.work_area;
            out!(
                "screen: {} monitor(s), work area {}x{}, uptime {}s",
                info.monitors,
                w,
                h,
                info.uptime_ms / 1000
            );
        }
        Err(err) => {
            failures += 1;
            elog!("screen: FAILED ({err})");
        }
    }

    match KeepAwake::probe() {
        Ok(()) => out!("execution state: round-trip ok"),
        Err(err) => {
            failures += 1;
            elog!("execution state: FAILED ({err})");
        }
    }

    match zeta_win::touchpad_scroll_direction() {
        Some(0) => out!("touchpad direction: standard"),
        Some(1) => out!("touchpad direction: reversed"),
        Some(value) => out!("touchpad direction: unknown value {value}"),
        None => out!("precision touchpad: not detected"),
    }

    out!(
        "keep awake default: {:?} minutes, include display: {}",
        loaded.settings.keep_awake.duration_minutes,
        loaded.settings.keep_awake.include_display
    );

    if failures == 0 {
        out!("selftest: ok");
        0
    } else {
        elog!("selftest: {failures} failure(s)");
        1
    }
}

fn keep_awake_demo(seconds: Option<&String>) -> i32 {
    let seconds: u64 = match seconds {
        Some(raw) => match raw.parse() {
            Ok(value) if value > 0 => value,
            _ => {
                elog!("expected a positive number of seconds, got {raw:?}");
                return 2;
            }
        },
        None => 5,
    };

    let mut keep_awake = KeepAwake::new();
    match keep_awake.acquire(AwakeMode::SystemAndDisplay) {
        Ok(()) => out!("acquired system+display request for {seconds}s"),
        Err(err) => {
            elog!("acquire failed: {err}");
            return 1;
        }
    }

    // A second acquire on the same thread must be harmless.
    if let Err(err) = keep_awake.acquire(AwakeMode::SystemAndDisplay) {
        elog!("re-acquire failed: {err}");
    }

    std::thread::sleep(Duration::from_secs(seconds));

    match keep_awake.release() {
        Ok(()) => {
            out!("released; active={}", keep_awake.is_active());
            0
        }
        Err(err) => {
            elog!("release failed: {err}");
            1
        }
    }
}

fn tray_smoke(millis: Option<&String>) -> i32 {
    let millis: u64 = match millis {
        Some(raw) => match raw.parse() {
            Ok(value) => value,
            _ => {
                elog!("expected milliseconds, got {raw:?}");
                return 2;
            }
        },
        None => 1500,
    };

    let mut tray = match Tray::new("Zeta — smoke test", false) {
        Ok(tray) => tray,
        Err(err) => {
            elog!("tray creation failed: {err}");
            return 1;
        }
    };

    out!("tray created; pumping for {millis}ms (no menu interaction expected)");
    let events = tray.run_for(Duration::from_millis(millis));
    out!("tray events: {events:?}");
    if tray.quit_requested() {
        out!("quit requested during smoke run");
    }
    out!("tray removed");
    0
}

/// Hotkey id for "clean the clipboard in place"; layout actions use 1..=14.
const CLEAN_CLIPBOARD_HOTKEY: u32 = 15;

/// Install the hook for a few seconds and print every wheel event it sees.
/// This is the diagnostic for "does my input reach the hook at all".
fn scroll_probe(seconds: Option<&String>) -> i32 {
    let seconds: u64 = seconds
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(12)
        .clamp(1, 120);

    let settings = Store::resolve().load().settings;
    let preferences = scroll_preferences(&settings);
    out!("preferences: {preferences:?}");
    let hook = match zeta_win::ScrollHook::start(preferences) {
        Ok(hook) => hook,
        Err(err) => {
            elog!("cannot install the hook: {err}");
            return 1;
        }
    };
    hook.set_debug(true);
    out!("hook installed; scroll now for {seconds}s (touchpad or wheel)");
    out!("  columns: app | axis | delta | decision");

    let baseline = hook.event_count();
    let deadline = std::time::Instant::now() + Duration::from_secs(seconds);
    while std::time::Instant::now() < deadline {
        // Keep this thread's queue moving; the hook has its own.
        std::thread::sleep(Duration::from_millis(50));
    }
    let seen = hook.event_count() - baseline;
    drop(hook);

    out!("probe finished: {seen} wheel event(s) seen");
    if seen == 0 {
        out!("  no wheel events reached the hook.");
        out!("  Precision touchpad scrolling is delivered by Windows to the target app,");
        out!("  not as mouse input, so a low-level hook cannot see or change it.");
        out!("  A physical mouse wheel is seen. For the touchpad, use the Windows setting:");
        out!("    Settings > Bluetooth & devices > Touchpad > Scroll direction");
    }
    0
}

fn open_touchpad_settings() -> String {
    match zeta_win::open_settings("ms-settings:devices-touchpad") {
        Ok(()) => "opened Windows touchpad settings".to_string(),
        Err(err) => format!("cannot open settings: {err}"),
    }
}

fn scroll_preferences(settings: &Settings) -> zeta_scroll::Preferences {
    let scroll = &settings.scroll;
    let horizontal_modifier = match scroll
        .horizontal_modifier
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "ctrl" => Some(zeta_scroll::ModifierKey::Ctrl),
        "alt" => Some(zeta_scroll::ModifierKey::Alt),
        "shift" => Some(zeta_scroll::ModifierKey::Shift),
        "win" => Some(zeta_scroll::ModifierKey::Win),
        _ => None,
    };
    zeta_scroll::Preferences {
        invert_vertical: settings.is_installed(Feature::ScrollInverter) && scroll.invert_vertical,
        invert_horizontal: settings.is_installed(Feature::ScrollInverter)
            && scroll.invert_horizontal,
        linear: settings.is_installed(Feature::LinearScroll) && scroll.linear,
        smooth: settings.is_installed(Feature::SmoothScroll) && scroll.smooth,
        frames_per_notch: scroll.frames_per_notch.clamp(1, zeta_scroll::MAX_FRAMES),
        horizontal_modifier: settings
            .is_installed(Feature::ScrollHorizontal)
            .then_some(horizontal_modifier)
            .flatten(),
        excluded: scroll
            .excluded
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect(),
    }
}

fn scroll_service_installed(settings: &Settings) -> bool {
    [
        Feature::ScrollInverter,
        Feature::ScrollHorizontal,
        Feature::SmoothScroll,
        Feature::LinearScroll,
    ]
    .into_iter()
    .any(|feature| settings.is_installed(feature))
}

fn scroll_service_requested(settings: &Settings) -> bool {
    settings.scroll.enabled && scroll_service_installed(settings)
}

fn url_rules(settings: &Settings) -> zeta_urlcleaner::Rules {
    let cleaner = &settings.url_cleaner;
    zeta_urlcleaner::Rules::from_settings(
        &cleaner.global_params,
        &cleaner.site_params,
        &cleaner.disabled_params,
    )
}

fn clean_url(
    rules: &zeta_urlcleaner::Rules,
    url: Option<&String>,
    strip: Option<&String>,
    strip_flag: Option<&String>,
) -> i32 {
    let Some(url) = url else {
        elog!("usage: zeta --clean <url> [--strip a,b]");
        return 2;
    };
    if strip_flag.is_some_and(|flag| flag != "--strip") {
        elog!("unknown option {strip_flag:?}; only --strip is accepted");
        return 2;
    }
    let mut rules = rules.clone();
    if let Some(names) = strip {
        for name in names.split(',') {
            if let Some(name) = zeta_urlcleaner::parameter_name(name) {
                rules.add(zeta_urlcleaner::ALL_SITES, &name);
            }
        }
    }
    match zeta_urlcleaner::clean_with(url, &rules) {
        None => {
            elog!("not an http(s) link");
            2
        }
        Some(cleaned) if cleaned.removed.is_empty() => {
            out!("unchanged");
            0
        }
        Some(cleaned) => {
            out!("{}", cleaned.url);
            elog!("removed: {}", cleaned.removed.join(", "));
            0
        }
    }
}

/// Store the picture on the clipboard beside the history file.
fn record_image(history: &mut History) -> Option<String> {
    let image = zeta_win::clipboard::read_image()?;
    let hash = History::content_hash(&image.dib);
    let directory = clipboard_path().parent()?.join("clipboard-images");
    std::fs::create_dir_all(&directory).ok()?;

    let file = format!("{hash:016x}.dib");
    std::fs::write(directory.join(&file), &image.dib).ok()?;
    let png = image.png.as_ref().and_then(|bytes| {
        let name = format!("{hash:016x}.png");
        std::fs::write(directory.join(&name), bytes)
            .ok()
            .map(|_| name)
    });

    let meta = zeta_clipboard::ImageMeta {
        file,
        png,
        width: image.width,
        height: image.height,
        bytes: image.dib.len(),
        hash,
    };
    if history.push_image(meta, now_secs()) {
        let path = clipboard_path();
        if let Err(err) = history.save(&path) {
            elog!("clipboard save failed: {err}");
        }
    }
    Some(format!("image {}x{}", image.width, image.height))
}

/// Clean whatever link is on the clipboard, in place. Returns the removed names
/// when it changed, `None` when there was nothing to do.
fn clean_clipboard(rules: &zeta_urlcleaner::Rules) -> Option<Vec<String>> {
    let text = zeta_win::clipboard::read_text()?;
    let cleaned = zeta_urlcleaner::clean_with(&text, rules)?;
    if cleaned.removed.is_empty() {
        return None;
    }
    zeta_win::clipboard::write_text(&cleaned.url).ok()?;
    Some(cleaned.removed)
}

#[derive(Clone, Copy)]
enum RuleAction {
    Add,
    Disable,
    Enable,
    Reset,
}

fn rules_list() -> i32 {
    let settings = Store::resolve().load().settings;
    let rules = url_rules(&settings);
    for group in rules.groups() {
        let site = if group.site.is_empty() {
            "everywhere".to_string()
        } else {
            group.site.clone()
        };
        let enabled = group.entries.iter().filter(|entry| entry.enabled).count();
        out!("{site}  ({enabled}/{} on)", group.entries.len());
        for entry in &group.entries {
            out!(
                "  {} {}{}",
                if entry.enabled { "+" } else { "-" },
                entry.name,
                if entry.built_in { "" } else { "  (yours)" }
            );
        }
    }
    0
}

fn rules_edit(token: Option<&String>, action: RuleAction) -> i32 {
    let store = Store::resolve();
    let mut settings = store.load().settings;
    let current = url_rules(&settings);
    let mut rules = current.clone();

    if !matches!(action, RuleAction::Reset) {
        let Some(token) = token else {
            elog!("usage: zeta --rules-add|--rules-disable|--rules-enable <name | host|name>");
            return 2;
        };
        let Some((site, name)) = parse_rule_token(token) else {
            elog!("not a usable rule: {token:?} (want `name` or `host|name`)");
            return 2;
        };
        let changed = match action {
            RuleAction::Add => rules.add(&site, &name),
            RuleAction::Disable => rules.disable(&site, &name),
            RuleAction::Enable => rules.enable(&site, &name),
            RuleAction::Reset => unreachable!(),
        };
        if !changed {
            out!("no change");
            return 0;
        }
    } else {
        rules = zeta_urlcleaner::Rules::default();
    }

    let (global, sites, disabled) = rules.to_settings();
    settings.url_cleaner.global_params = global;
    settings.url_cleaner.site_params = sites;
    settings.url_cleaner.disabled_params = disabled;
    match store.save(&settings) {
        Ok(()) => {
            out!("rules saved");
            0
        }
        Err(err) => {
            elog!("cannot save settings: {err}");
            1
        }
    }
}

fn parse_rule_token(token: &str) -> Option<(String, String)> {
    match token.split_once('|') {
        Some((host, name)) => {
            let name = zeta_urlcleaner::parameter_name(name)?;
            // An empty host (`|utm_*`) means "everywhere".
            let site = if host.trim().is_empty() {
                zeta_urlcleaner::ALL_SITES.to_string()
            } else {
                zeta_urlcleaner::site_key(host)?
            };
            Some((site, name))
        }
        None => Some((
            zeta_urlcleaner::ALL_SITES.to_string(),
            zeta_urlcleaner::parameter_name(token)?,
        )),
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn clipboard_path() -> std::path::PathBuf {
    Store::resolve().root().join("clipboard.json")
}

/// Read the clipboard, clean it in place when it is a link with trackers, then
/// record what the clipboard actually holds. Returns the text it settled on.
///
/// Our own write raises another `WM_CLIPBOARDUPDATE`; that second pass finds
/// nothing to remove and nothing new to record, so the loop stops by itself.
fn record_clipboard(
    history: &mut History,
    auto_clean: bool,
    rules: &zeta_urlcleaner::Rules,
) -> Option<String> {
    let Some(text) = zeta_win::clipboard::read_text() else {
        return record_image(history);
    };
    let mut text = text;

    if auto_clean
        && let Some(cleaned) = zeta_urlcleaner::clean_with(&text, rules)
        && !cleaned.removed.is_empty()
    {
        match zeta_win::clipboard::write_text(&cleaned.url) {
            Ok(()) => {
                out!("cleaned: removed {}", cleaned.removed.join(", "));
                text = cleaned.url;
            }
            Err(err) => elog!("cannot rewrite the clipboard: {err}"),
        }
    }

    if history.push(&text, now_secs()) {
        let path = clipboard_path();
        if let Err(err) = history.save(&path) {
            elog!("clipboard save failed: {err}");
        }
    }
    Some(text)
}

struct PanelUi {
    store: Store,
    settings: Settings,
    history: History,
    history_path: std::path::PathBuf,
    rules: zeta_urlcleaner::Rules,
    /// Clean URL rules, in display order.
    link_rows: Vec<LinkRow>,
    clipboard_query: String,
    scroll_exclusion: String,
    /// Indices into `history` that the current filter shows, newest first.
    clipboard_rows: Vec<usize>,
    /// The link currently on the clipboard, split for the Clean URL picker.
    link: Option<zeta_urlcleaner::LinkParts>,
    start_section: usize,
}

struct LinkRow {
    site: String,
    name: String,
    built_in: bool,
    enabled: bool,
}

const PANEL_SECTIONS: [&str; 4] = ["Clipboard", "Clean URL", "Layout", "Scrolling"];

// Window Layout rows, in display order.
const ROW_WINDOW_GAP: usize = 0;
const ROW_SCREEN_GAP: usize = 1;
const ROW_MARGIN: usize = 2;
const ROW_SIDE_CYCLE: usize = 3;
const LAYOUT_ROWS: usize = 4;

// Scrolling rows, in display order.
const ROW_SCROLL_HOOK: usize = 0;
const ROW_INVERT_V: usize = 1;
const ROW_INVERT_H: usize = 2;
const ROW_LINEAR: usize = 3;
const ROW_SMOOTH: usize = 4;
const ROW_H_MODIFIER: usize = 5;
const ROW_FRAMES: usize = 6;
const ROW_EXCLUDED: usize = 7;
const ROW_ZETA_RUNNING: usize = 8;
const ROW_TOUCHPAD: usize = 9;
const ROW_TOUCHPAD_LINK: usize = 10;
const SCROLL_ROWS: usize = 11;
const GAP_PRESETS: [f64; 6] = [0.0, 8.0, 16.0, 32.0, 64.0, 128.0];

impl PanelUi {
    fn load() -> Self {
        let store = Store::resolve();
        let settings = store.load().settings;
        let rules = url_rules(&settings);
        let history_path = clipboard_path();
        let history = History::load(&history_path);
        let mut panel = Self {
            store,
            settings,
            history,
            history_path,
            rules,
            link_rows: Vec::new(),
            clipboard_query: String::new(),
            scroll_exclusion: String::new(),
            clipboard_rows: Vec::new(),
            link: None,
            start_section: 0,
        };
        panel.rebuild_links();
        panel.rebuild_clipboard();
        panel
    }

    fn reload_link(&mut self) {
        self.link = zeta_win::clipboard::read_text()
            .and_then(|text| zeta_urlcleaner::LinkParts::parse(&text));
    }

    fn rebuild_clipboard(&mut self) {
        self.clipboard_rows = self.history.matching(&self.clipboard_query);
    }

    fn selected_entry(&self, selected: Option<usize>) -> Option<usize> {
        selected.and_then(|row| self.clipboard_rows.get(row).copied())
    }

    fn rebuild_links(&mut self) {
        self.link_rows.clear();
        for group in self.rules.groups() {
            for entry in group.entries {
                self.link_rows.push(LinkRow {
                    site: group.site.clone(),
                    name: entry.name,
                    built_in: entry.built_in,
                    enabled: entry.enabled,
                });
            }
        }
    }

    fn save_settings(&mut self) {
        let (global, sites, disabled) = self.rules.to_settings();
        self.settings.url_cleaner.global_params = global;
        self.settings.url_cleaner.site_params = sites;
        self.settings.url_cleaner.disabled_params = disabled;
        if let Err(err) = self.store.save(&self.settings) {
            elog!("cannot save settings: {err}");
        }
    }
}

impl zeta_win::PanelModel for PanelUi {
    fn title(&self) -> String {
        "Zeta".to_string()
    }

    fn sections(&self) -> Vec<&'static str> {
        PANEL_SECTIONS.to_vec()
    }

    fn initial_section(&self) -> usize {
        self.start_section
    }

    fn initial_position(&self) -> Option<(i32, i32)> {
        self.settings.panel.x.zip(self.settings.panel.y)
    }

    fn window_moved(&mut self, x: i32, y: i32) {
        self.settings.panel.x = Some(x);
        self.settings.panel.y = Some(y);
        if let Err(err) = self.store.save(&self.settings) {
            elog!("cannot save panel position: {err}");
        }
    }

    fn rows(&self, section: usize) -> Vec<String> {
        match section {
            0 => {
                let rows: Vec<_> = self
                    .clipboard_rows
                    .iter()
                    .take(200)
                    .enumerate()
                    .filter_map(|(row, index)| {
                        self.history.iter().nth(*index).map(|entry| {
                            format!(
                                "{}{}\tClipboard item {}{}",
                                if entry.pinned { "Pinned · " } else { "" },
                                entry.label(90),
                                row + 1,
                                if entry.image.is_some() {
                                    " · Image"
                                } else {
                                    ""
                                }
                            )
                        })
                    })
                    .collect();
                if rows.is_empty() {
                    vec![
                        "Clipboard history is empty\tCopied text and images will appear here"
                            .to_string(),
                    ]
                } else {
                    rows
                }
            }
            1 => {
                let mut rows = vec![format!(
                    "Automatic cleaning · {}\tClean tracking parameters as links reach the clipboard",
                    if self.settings.url_cleaner.auto_clean {
                        "On"
                    } else {
                        "Off"
                    }
                )];
                match &self.link {
                    None => rows.push(
                        "No link on the clipboard\tCopy a link to inspect and clean it here"
                            .to_string(),
                    ),
                    Some(parts) if parts.params.is_empty() => rows.push(format!(
                        "{}\tCurrent link has no query parameters",
                        parts.host
                    )),
                    Some(parts) => rows.extend(parts.params.iter().map(|param| {
                        let stripped = zeta_urlcleaner::is_tracking_with(
                            &param.name,
                            &parts.host,
                            &self.rules,
                        );
                        format!(
                            "{} = {}\tCurrent link · {}",
                            param.name,
                            param.value(),
                            if stripped { "will be stripped" } else { "kept" }
                        )
                    })),
                }
                rows.extend(self.link_rows.iter().map(|row| {
                    let site = if row.site.is_empty() {
                        "Everywhere"
                    } else {
                        row.site.as_str()
                    };
                    format!(
                        "{} · {}\t{} rule · {}",
                        row.name,
                        if row.enabled { "On" } else { "Off" },
                        if row.built_in { "Built-in" } else { "Your" },
                        site
                    )
                }));
                rows
            }
            2 => {
                let layout = &self.settings.window_layout;
                let rows = vec![
                    format!(
                        "Window gap · {:.0} px\tSpace between arranged windows",
                        layout.window_gap
                    ),
                    format!(
                        "Screen gap · {:.0} px\tSpace between windows and the work area",
                        layout.screen_gap
                    ),
                    format!(
                        "Margin · {:.0}%\tInset applied inside each layout zone",
                        layout.margin_percent
                    ),
                    format!(
                        "Side cycle · {}\tRepeat the shortcut to cycle halves and thirds",
                        if layout.side_repeat_cycles_thirds {
                            "On"
                        } else {
                            "Off"
                        }
                    ),
                ];
                debug_assert_eq!(rows.len(), LAYOUT_ROWS, "layout rows drifted");
                rows
            }
            _ => {
                let rows = vec![
                    format!(
                        "Scroll inversion · {}\tLow-level mouse wheel remapping",
                        if self.settings.scroll.enabled {
                            "On"
                        } else {
                            "Off"
                        }
                    ),
                    format!(
                        "Vertical direction · {}\tReverse vertical wheel movement",
                        if self.settings.scroll.invert_vertical {
                            "Reversed"
                        } else {
                            "Standard"
                        }
                    ),
                    format!(
                        "Horizontal direction · {}\tReverse horizontal wheel movement",
                        if self.settings.scroll.invert_horizontal {
                            "Reversed"
                        } else {
                            "Standard"
                        }
                    ),
                    format!(
                        "Linear scroll · {}\tNormalize wheel steps",
                        if self.settings.scroll.linear {
                            "On"
                        } else {
                            "Off"
                        }
                    ),
                    format!(
                        "Smooth scroll · {}{}\tAnimate wheel movement across frames",
                        if self.settings.scroll.smooth {
                            "On"
                        } else {
                            "Off"
                        },
                        if self.settings.scroll.smooth {
                            format!(" · {} frames", self.settings.scroll.frames_per_notch)
                        } else {
                            String::new()
                        }
                    ),
                    format!(
                        "Horizontal modifier · {}\tHold this key for horizontal scrolling",
                        if self.settings.scroll.horizontal_modifier.is_empty() {
                            "Off".to_string()
                        } else {
                            self.settings.scroll.horizontal_modifier.clone()
                        }
                    ),
                    format!(
                        "Animation frames · {}\tFrames generated for each wheel notch",
                        self.settings.scroll.frames_per_notch
                    ),
                    format!(
                        "Excluded apps\t{}",
                        if self.settings.scroll.excluded.is_empty() {
                            "No exclusions".to_string()
                        } else {
                            self.settings.scroll.excluded.clone()
                        }
                    ),
                    format!(
                        "Background service · {}\tApplies saved scrolling settings",
                        if zeta_win::tray_running() {
                            "Running"
                        } else {
                            "Stopped"
                        }
                    ),
                    format!(
                        "Windows touchpad · {}\tSystem touchpad scroll direction",
                        match zeta_win::touchpad_scroll_direction() {
                            Some(0) => "Standard",
                            Some(1) => "Reversed",
                            Some(_) => "Custom value",
                            None => "Unavailable",
                        }
                    ),
                    "Open touchpad settings\tOpen the Windows settings page".to_string(),
                ];
                debug_assert_eq!(rows.len(), SCROLL_ROWS, "scroll rows drifted");
                rows
            }
        }
    }

    fn buttons(&self, section: usize) -> Vec<&'static str> {
        match section {
            0 => vec!["Copy", "Pin", "Delete", "Clear"],
            1 => vec!["Clean link", "Always strip", "Add rule"],
            2 => vec!["Reset"],
            _ => vec!["Exclude", "Start Zeta", "Reset"],
        }
    }

    fn needs_text(&self, section: usize) -> bool {
        section != 2
    }

    fn section_changed(&mut self, section: usize) {
        if section == 1 {
            self.reload_link();
        }
    }

    fn text_hint(&self, section: usize) -> &'static str {
        match section {
            0 => "Search clipboard history",
            1 => "Rule name, or site|name",
            3 => "app.exe to exclude",
            _ => "",
        }
    }

    fn text_label(&self, section: usize) -> &'static str {
        match section {
            0 => "SEARCH CLIPBOARD HISTORY  ·  TYPE TO FILTER",
            1 => "ADD A CLEANING RULE  ·  NAME OR SITE|NAME",
            3 => "EXCLUDE AN APPLICATION  ·  EXAMPLE: APP.EXE",
            _ => "INPUT",
        }
    }

    fn button_enabled(&self, section: usize, button: usize, selected: Option<usize>) -> bool {
        match section {
            0 if button < 3 => self.selected_entry(selected).is_some(),
            0 => !self.history.is_empty(),
            1 if button == 0 => self.link.is_some(),
            1 if button == 1 => self.link.as_ref().is_some_and(|parts| {
                selected
                    .and_then(|row| row.checked_sub(1))
                    .is_some_and(|index| index < parts.params.len())
            }),
            1 if button == 3 => {
                if selected == Some(0) {
                    true
                } else {
                    let current_rows = self
                        .link
                        .as_ref()
                        .map_or(1, |parts| parts.params.len().max(1));
                    selected
                        .and_then(|row| row.checked_sub(1 + current_rows))
                        .is_some_and(|index| index < self.link_rows.len())
                }
            }
            3 if button == 0 => !self.scroll_exclusion.trim().is_empty(),
            3 if button == 1 => !zeta_win::tray_running(),
            _ => true,
        }
    }

    fn row_activated(&mut self, section: usize, index: usize, text: &str) -> String {
        if section == 2 || section == 3 {
            return self.activate(section, usize::MAX, Some(index), text);
        }
        if section != 1 {
            return self.activate(section, 0, Some(index), text);
        }
        if index == 0 {
            self.settings.url_cleaner.auto_clean = !self.settings.url_cleaner.auto_clean;
            if let Err(err) = self.store.save(&self.settings) {
                return format!("cannot save: {err}");
            }
            return format!(
                "automatic cleaning: {}",
                if self.settings.url_cleaner.auto_clean {
                    "on"
                } else {
                    "off"
                }
            );
        }
        if let Some(parts) = &self.link
            && let Some(param) = index
                .checked_sub(1)
                .and_then(|param_index| parts.params.get(param_index))
        {
            let name = param.name.clone();
            let stripped = parts.without(index - 1);
            return match zeta_win::clipboard::write_text(&stripped) {
                Ok(()) => {
                    self.reload_link();
                    format!("stripped {name} from the link")
                }
                Err(err) => format!("cannot rewrite the clipboard: {err}"),
            };
        }
        self.activate(section, 3, Some(index), text)
    }

    fn direct_activate(&self, section: usize, index: usize) -> bool {
        match section {
            1 if index == 0 => true,
            1 => {
                let current_rows = self
                    .link
                    .as_ref()
                    .map_or(1, |parts| parts.params.len().max(1));
                index > current_rows
            }
            2 => index < LAYOUT_ROWS,
            3 => index <= ROW_FRAMES || index == ROW_TOUCHPAD,
            _ => false,
        }
    }

    fn activate(
        &mut self,
        section: usize,
        button: usize,
        selected: Option<usize>,
        text: &str,
    ) -> String {
        match section {
            0 if button == 0 => {
                let Some(index) = self.selected_entry(selected) else {
                    return "select an entry first".to_string();
                };
                let Some(entry) = self.history.iter().nth(index).cloned() else {
                    return "select an entry first".to_string();
                };
                match &entry.image {
                    Some(image) => {
                        let directory = clipboard_path()
                            .parent()
                            .map(|parent| parent.join("clipboard-images"))
                            .unwrap_or_default();
                        let dib = match std::fs::read(directory.join(&image.file)) {
                            Ok(bytes) => bytes,
                            Err(err) => return format!("cannot read the picture: {err}"),
                        };
                        let png = image
                            .png
                            .as_ref()
                            .and_then(|name| std::fs::read(directory.join(name)).ok());
                        match zeta_win::clipboard::write_image(&dib, png.as_deref()) {
                            Ok(()) => "copied the picture".to_string(),
                            Err(err) => format!("cannot copy: {err}"),
                        }
                    }
                    None => match zeta_win::clipboard::write_text(&entry.text) {
                        Ok(()) => "copied".to_string(),
                        Err(err) => format!("cannot copy: {err}"),
                    },
                }
            }
            0 if button == 1 => {
                let Some(index) = self.selected_entry(selected) else {
                    return "select an entry first".to_string();
                };
                let pinned = self
                    .history
                    .iter()
                    .nth(index)
                    .is_some_and(|entry| entry.pinned);
                self.history.set_pinned(index, !pinned);
                let _ = self.history.save(&self.history_path);
                self.rebuild_clipboard();
                if pinned { "unpinned" } else { "pinned" }.to_string()
            }
            0 if button == 2 => {
                let Some(index) = self.selected_entry(selected) else {
                    return "select an entry first".to_string();
                };
                self.history.remove(index);
                let _ = self.history.save(&self.history_path);
                self.rebuild_clipboard();
                "deleted".to_string()
            }
            0 => {
                self.history.clear();
                let _ = self.history.save(&self.history_path);
                self.rebuild_clipboard();
                format!("{} kept", self.history.len())
            }
            1 if button == 0 => {
                let Some(text) = zeta_win::clipboard::read_text() else {
                    return "the clipboard holds no text".to_string();
                };
                let Some(cleaned) = zeta_urlcleaner::clean_with(&text, &self.rules) else {
                    return "the clipboard does not hold a valid link".to_string();
                };
                if cleaned.removed.is_empty() {
                    return "the link is already clean".to_string();
                }
                match zeta_win::clipboard::write_text(&cleaned.url) {
                    Ok(()) => {
                        self.reload_link();
                        format!("removed {}", cleaned.removed.join(", "))
                    }
                    Err(err) => format!("cannot rewrite the clipboard: {err}"),
                }
            }
            1 if button == 1 => {
                let Some(parts) = &self.link else {
                    return "copy a link first".to_string();
                };
                let Some(param_index) = selected.and_then(|row| row.checked_sub(1)) else {
                    return "select a current-link parameter first".to_string();
                };
                let Some(param) = parts.params.get(param_index) else {
                    return "select a current-link parameter first".to_string();
                };
                let (host, name) = (parts.host.clone(), param.name.clone());
                self.rules.add(&host, &name);
                self.rebuild_links();
                self.save_settings();
                self.reload_link();
                format!("will strip {name} on {host}")
            }
            1 if button == 2 => {
                let Some((site, name)) = parse_rule_token(text) else {
                    return "enter `name` or `site|name`".to_string();
                };
                self.rules.add(&site, &name);
                self.rebuild_links();
                self.save_settings();
                format!("added {name}")
            }
            1 => {
                if selected == Some(0) {
                    self.settings.url_cleaner.auto_clean = !self.settings.url_cleaner.auto_clean;
                    if let Err(err) = self.store.save(&self.settings) {
                        return format!("cannot save: {err}");
                    }
                    return format!(
                        "automatic cleaning: {}",
                        if self.settings.url_cleaner.auto_clean {
                            "on"
                        } else {
                            "off"
                        }
                    );
                }
                let current_rows = self
                    .link
                    .as_ref()
                    .map_or(1, |parts| parts.params.len().max(1));
                let Some(rule_index) = selected.and_then(|row| row.checked_sub(1 + current_rows))
                else {
                    return "select a saved rule first".to_string();
                };
                let Some(row) = self.link_rows.get(rule_index) else {
                    return "select a saved rule first".to_string();
                };
                let (site, name, built_in, enabled) = (
                    row.site.clone(),
                    row.name.clone(),
                    row.built_in,
                    row.enabled,
                );
                if built_in {
                    if enabled {
                        self.rules.disable(&site, &name);
                    } else {
                        self.rules.enable(&site, &name);
                    }
                } else {
                    self.rules
                        .added
                        .get_mut(&site)
                        .map(|names| names.remove(&name));
                }
                self.rebuild_links();
                self.save_settings();
                format!("{name}: {}", if enabled { "off" } else { "on" })
            }
            2 if button == 0 => {
                self.settings.window_layout = Default::default();
                if let Err(err) = self.store.save(&self.settings) {
                    return format!("cannot save: {err}");
                }
                "layout reset to defaults".to_string()
            }
            2 => {
                let Some(index) = selected else {
                    return "select a layout setting first".to_string();
                };
                let mut layout = self.settings.window_layout.clone();
                match index {
                    ROW_WINDOW_GAP => layout.window_gap = next_gap(layout.window_gap),
                    ROW_SCREEN_GAP => layout.screen_gap = next_gap(layout.screen_gap),
                    ROW_MARGIN => {
                        layout.margin_percent = if layout.margin_percent >= 20.0 {
                            0.0
                        } else {
                            layout.margin_percent + 5.0
                        }
                    }
                    ROW_SIDE_CYCLE => {
                        layout.side_repeat_cycles_thirds = !layout.side_repeat_cycles_thirds
                    }
                    _ => return "no action for this row".to_string(),
                }
                self.settings.window_layout = layout;
                if let Err(err) = self.store.save(&self.settings) {
                    return format!("cannot save: {err}");
                }
                "saved".to_string()
            }
            3 if button == 0 => {
                let name = text.trim();
                if name.is_empty() {
                    return "type an app name first".to_string();
                }
                let mut excluded: Vec<String> = self
                    .settings
                    .scroll
                    .excluded
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_string)
                    .collect();
                if excluded
                    .iter()
                    .any(|entry| entry.eq_ignore_ascii_case(name))
                {
                    return format!("{name} is already excluded");
                }
                excluded.push(name.to_string());
                self.settings.scroll.excluded = excluded.join(", ");
                if let Err(err) = self.store.save(&self.settings) {
                    return format!("cannot save: {err}");
                }
                format!("excluded {name}")
            }
            3 if button == 1 => {
                if zeta_win::tray_running() {
                    return "Zeta is already running".to_string();
                }
                match std::env::current_exe() {
                    Ok(exe) => {
                        use std::os::windows::process::CommandExt;
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                        match std::process::Command::new(exe)
                            .creation_flags(CREATE_NO_WINDOW)
                            .spawn()
                        {
                            Ok(_) => {
                                "Zeta started; the hook follows the saved settings".to_string()
                            }
                            Err(err) => format!("cannot start Zeta: {err}"),
                        }
                    }
                    Err(err) => format!("cannot find our executable: {err}"),
                }
            }
            3 if button == 2 => {
                self.settings.scroll = Default::default();
                if let Err(err) = self.store.save(&self.settings) {
                    return format!("cannot save: {err}");
                }
                "scrolling reset to defaults".to_string()
            }
            3 => {
                let Some(index) = selected else {
                    return "select a row first".to_string();
                };
                match index {
                    ROW_SCROLL_HOOK => self.settings.scroll.enabled = !self.settings.scroll.enabled,
                    ROW_INVERT_V => {
                        self.settings.scroll.invert_vertical = !self.settings.scroll.invert_vertical
                    }
                    ROW_INVERT_H => {
                        self.settings.scroll.invert_horizontal =
                            !self.settings.scroll.invert_horizontal
                    }
                    ROW_LINEAR => self.settings.scroll.linear = !self.settings.scroll.linear,
                    ROW_SMOOTH => self.settings.scroll.smooth = !self.settings.scroll.smooth,
                    ROW_H_MODIFIER => {
                        self.settings.scroll.horizontal_modifier =
                            match self.settings.scroll.horizontal_modifier.as_str() {
                                "" => "ctrl".to_string(),
                                "ctrl" => "alt".to_string(),
                                "alt" => "shift".to_string(),
                                "shift" => "win".to_string(),
                                _ => String::new(),
                            }
                    }
                    ROW_FRAMES => {
                        self.settings.scroll.frames_per_notch =
                            match self.settings.scroll.frames_per_notch {
                                2 => 4,
                                4 => 8,
                                8 => 12,
                                12 => 16,
                                16 => 24,
                                _ => 2,
                            }
                    }
                    ROW_TOUCHPAD => {
                        let Some(current) = zeta_win::touchpad_scroll_direction() else {
                            return "Windows has no touchpad setting to change".to_string();
                        };
                        let next = if current == 0 { 1 } else { 0 };
                        return match zeta_win::set_touchpad_scroll_direction(next) {
                            Ok(()) => format!(
                                "touchpad: {} (was {})",
                                if next == 1 { "reversed" } else { "standard" },
                                if current == 1 { "reversed" } else { "standard" }
                            ),
                            Err(err) => format!("cannot change the touchpad setting: {err}"),
                        };
                    }
                    ROW_TOUCHPAD_LINK => return open_touchpad_settings(),
                    ROW_ZETA_RUNNING => {
                        return if zeta_win::tray_running() {
                            "Zeta is running; its hook follows these settings".to_string()
                        } else {
                            "press Start Zeta".to_string()
                        };
                    }
                    ROW_EXCLUDED => {
                        return "type an app name, then Exclude".to_string();
                    }
                    _ => return "no action for this row".to_string(),
                }
                if let Err(err) = self.store.save(&self.settings) {
                    return format!("cannot save: {err}");
                }
                if index <= ROW_FRAMES && !zeta_win::tray_running() {
                    "saved - press Start Zeta to apply".to_string()
                } else {
                    "saved".to_string()
                }
            }
            _ => "unknown panel section".to_string(),
        }
    }

    fn selected(&mut self, _section: usize, _index: Option<usize>) {}

    fn text_changed(&mut self, section: usize, text: &str) {
        if section == 0 {
            self.clipboard_query = text.to_string();
            self.rebuild_clipboard();
        } else if section == 3 {
            self.scroll_exclusion = text.to_string();
        }
    }
}

fn next_gap(current: f64) -> f64 {
    GAP_PRESETS
        .iter()
        .copied()
        .find(|preset| *preset > current)
        .unwrap_or(0.0)
}

fn ui_main(section: Option<&String>) -> i32 {
    let mut panel = PanelUi::load();
    panel.start_section = section
        .and_then(|raw| raw.parse::<usize>().ok())
        .unwrap_or(0)
        .min(PANEL_SECTIONS.len() - 1);
    match zeta_win::run_panel(&mut panel) {
        Ok(()) => 0,
        Err(err) => {
            elog!("panel failed: {err}");
            1
        }
    }
}

fn clipboard_summary(history: &History) -> String {
    if history.is_empty() {
        return "Nothing copied yet.".to_string();
    }
    let mut body = String::new();
    for (index, entry) in history.iter().take(12).enumerate() {
        let preview: String = entry
            .text
            .chars()
            .take(120)
            .collect::<String>()
            .replace(['\r', '\n'], " ");
        body.push_str(&format!(
            "{}{}. {}\n",
            if entry.pinned { "* " } else { "" },
            index + 1,
            preview
        ));
    }
    if history.len() > 12 {
        body.push_str(&format!("\n... and {} more", history.len() - 12));
    }
    body.push_str("\n\nFull list: zeta --clipboard");
    body
}

fn clipboard_list(limit: Option<&String>) -> i32 {
    let limit = limit
        .and_then(|raw| raw.parse::<usize>().ok())
        .unwrap_or(10)
        .max(1);
    let history = History::load(&clipboard_path());
    out!(
        "{} entr(ies) in {}",
        history.len(),
        clipboard_path().display()
    );
    for (index, entry) in history.iter().take(limit).enumerate() {
        let preview = entry.label(72);
        out!(
            "{:>3} {}{}",
            index + 1,
            if entry.pinned { "* " } else { "" },
            preview
        );
    }
    0
}

fn clipboard_clear() -> i32 {
    let path = clipboard_path();
    let mut history = History::load(&path);
    let before = history.len();
    history.clear();
    match history.save(&path) {
        Ok(()) => {
            out!(
                "cleared {} entr(ies), {} pinned kept",
                before - history.len(),
                history.len()
            );
            0
        }
        Err(err) => {
            elog!("cannot save clipboard history: {err}");
            1
        }
    }
}

fn clipboard_smoke(wait_ms: Option<&String>) -> i32 {
    let millis = wait_ms
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(600);

    let mut tray = match Tray::new("Zeta - clipboard smoke", false) {
        Ok(tray) => tray,
        Err(err) => {
            elog!("tray creation failed: {err}");
            return 1;
        }
    };

    let marker = format!("Zeta clipboard smoke {}", std::process::id());
    if let Err(err) = zeta_win::clipboard::write_text(&marker) {
        elog!("cannot write the clipboard: {err}");
        return 1;
    }

    let events = tray.run_for(Duration::from_millis(millis));
    let saw_update = events
        .iter()
        .any(|event| matches!(event, TrayEvent::Clipboard));
    let mut history = History::load(&clipboard_path());
    let rules = url_rules(&Store::resolve().load().settings);
    let captured = record_clipboard(&mut history, false, &rules);

    // Second half: a link with trackers must arrive clean when auto-clean is on.
    let tracked = "https://www.youtube.com/watch?v=abc&si=share&utm_source=test";
    let expected = "https://www.youtube.com/watch?v=abc";
    let auto_cleaned = zeta_win::clipboard::write_text(tracked).is_ok()
        && tray
            .run_for(Duration::from_millis(200))
            .iter()
            .any(|event| matches!(event, TrayEvent::Clipboard))
        && record_clipboard(&mut history, true, &zeta_urlcleaner::Rules::default()).as_deref()
            == Some(expected)
        && zeta_win::clipboard::read_text().as_deref() == Some(expected);

    // Third: a picture is captured and stored beside the history.
    let image_ok = zeta_win::clipboard::write_image(&smoke_dib(), None).is_ok()
        && tray
            .run_for(Duration::from_millis(200))
            .iter()
            .any(|event| matches!(event, TrayEvent::Clipboard))
        && record_clipboard(&mut history, false, &rules).is_some()
        && history
            .iter()
            .next()
            .is_some_and(|entry| entry.image.is_some());

    out!("listener event: {saw_update}");
    out!("history captured: {}", captured.is_some());
    out!("auto-clean: {auto_cleaned}");
    out!("image captured: {image_ok}");
    out!(
        "newest entry: {:?}",
        history.iter().next().map(|e| e.text.as_str())
    );
    if saw_update && captured.is_some() && auto_cleaned && image_ok {
        out!("clipboard smoke: ok");
        0
    } else {
        elog!("clipboard smoke: failed");
        1
    }
}

/// A 2x2 24-bit `CF_DIB`, enough to prove the image path without a picture.
fn smoke_dib() -> Vec<u8> {
    let mut dib = Vec::new();
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&2i32.to_le_bytes());
    dib.extend_from_slice(&2i32.to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&24u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&16u32.to_le_bytes());
    dib.resize(40 + 16, 0);
    dib
}

fn layout_options(settings: &Settings) -> zeta_layout::Options {
    let layout = &settings.window_layout;
    zeta_layout::Options {
        window_gap: layout.window_gap,
        screen_gap: layout.screen_gap,
        margin_percent: layout.margin_percent,
    }
}

fn show_settings() -> i32 {
    let store = Store::resolve();
    let loaded = store.load();
    let layout = &loaded.settings.window_layout;
    out!("settings: {}", store.settings_path().display());
    out!("windowGap      {:.0}", layout.window_gap);
    out!("screenGap      {:.0}", layout.screen_gap);
    out!("marginPercent  {:.1}", layout.margin_percent);
    out!("sideCycle      {}", layout.side_repeat_cycles_thirds);
    out!("autoClean      {}", loaded.settings.url_cleaner.auto_clean);
    let scroll = &loaded.settings.scroll;
    out!(
        "scroll         {}",
        if scroll.enabled { "on" } else { "off" }
    );
    out!(
        "  invert       v={} h={}",
        scroll.invert_vertical,
        scroll.invert_horizontal
    );
    out!("  linear       {}", scroll.linear);
    out!(
        "  smooth       {} ({} frames)",
        scroll.smooth,
        scroll.frames_per_notch
    );
    out!(
        "  h modifier   {:?}",
        if scroll.horizontal_modifier.is_empty() {
            "off".to_string()
        } else {
            scroll.horizontal_modifier.clone()
        }
    );
    out!("  excluded     {:?}", scroll.excluded);
    0
}

fn feature_list() -> i32 {
    let settings = Store::resolve().load().settings;
    for feature in IMPLEMENTED_FEATURES {
        out!(
            "{:<20} {}",
            feature.id(),
            if settings.is_installed(feature) {
                "installed"
            } else {
                "not installed"
            }
        );
    }
    0
}

fn feature_edit(id: Option<&String>, install: bool) -> i32 {
    let Some(id) = id else {
        elog!(
            "usage: zeta {} ID",
            if install {
                "--feature-install"
            } else {
                "--feature-remove"
            }
        );
        return 2;
    };
    let Some(feature) = Feature::from_id(id) else {
        elog!("unknown feature id: {id}");
        return 2;
    };
    if !IMPLEMENTED_FEATURES.contains(&feature) {
        elog!("{id} has no Windows runtime in this build");
        return 2;
    }

    let store = Store::resolve();
    let mut settings = store.load().settings;
    let (mut availability, _) = settings.availability();
    let changed = if install {
        availability.install(feature)
    } else {
        availability.uninstall(feature)
    };
    settings.set_availability(&availability);
    if let Err(err) = store.save(&settings) {
        elog!("cannot save settings: {err}");
        return 1;
    }
    out!(
        "{id}: {}{}",
        if install {
            "installed"
        } else {
            "not installed"
        },
        if changed { "" } else { " (unchanged)" }
    );
    0
}

fn set_setting(key: Option<&String>, value: Option<&String>) -> i32 {
    let (Some(key), Some(value)) = (key, value) else {
        elog!("usage: zeta --set windowGap|screenGap|marginPercent|sideCycle|autoClean <value>");
        return 2;
    };

    let store = Store::resolve();
    let mut settings = store.load().settings;
    let layout = &mut settings.window_layout;

    let result = match key.as_str() {
        "windowGap" => parse_number(value).map(|n| {
            layout.window_gap = n;
        }),
        "screenGap" => parse_number(value).map(|n| {
            layout.screen_gap = n;
        }),
        "marginPercent" => parse_number(value).map(|n| {
            layout.margin_percent = n;
        }),
        "scroll" => match value.as_str() {
            "on" | "true" | "1" => {
                settings.scroll.enabled = true;
                Ok(())
            }
            "off" | "false" | "0" => {
                settings.scroll.enabled = false;
                Ok(())
            }
            _ => Err("scroll takes on or off"),
        },
        "scrollV" | "scrollH" | "scrollLinear" => {
            let on = match value.as_str() {
                "on" | "true" | "1" => true,
                "off" | "false" | "0" => false,
                _ => return 2,
            };
            match key.as_str() {
                "scrollV" => settings.scroll.invert_vertical = on,
                "scrollH" => settings.scroll.invert_horizontal = on,
                _ => settings.scroll.linear = on,
            }
            Ok(())
        }
        "scrollExclude" => {
            settings.scroll.excluded = value.clone();
            Ok(())
        }
        "scrollSmooth" => match value.as_str() {
            "on" | "true" | "1" => {
                settings.scroll.smooth = true;
                Ok(())
            }
            "off" | "false" | "0" => {
                settings.scroll.smooth = false;
                Ok(())
            }
            _ => Err("scrollSmooth takes on or off"),
        },
        "scrollFrames" => value
            .parse::<u32>()
            .map(|frames| {
                settings.scroll.frames_per_notch = frames.clamp(1, zeta_scroll::MAX_FRAMES)
            })
            .map_err(|_| "scrollFrames takes a number"),
        "scrollMod" => match value.as_str() {
            "off" | "" => {
                settings.scroll.horizontal_modifier.clear();
                Ok(())
            }
            "ctrl" | "alt" | "shift" | "win" => {
                settings.scroll.horizontal_modifier = value.clone();
                Ok(())
            }
            _ => Err("scrollMod takes ctrl, alt, shift, win or off"),
        },
        "autoClean" => match value.as_str() {
            "on" | "true" | "1" => {
                settings.url_cleaner.auto_clean = true;
                Ok(())
            }
            "off" | "false" | "0" => {
                settings.url_cleaner.auto_clean = false;
                Ok(())
            }
            _ => Err("autoClean takes on or off"),
        },
        "sideCycle" => match value.as_str() {
            "on" | "true" | "1" => {
                layout.side_repeat_cycles_thirds = true;
                Ok(())
            }
            "off" | "false" | "0" => {
                layout.side_repeat_cycles_thirds = false;
                Ok(())
            }
            _ => Err("sideCycle takes on or off"),
        },
        _ => Err("unknown key"),
    };

    match result {
        Ok(()) => match store.save(&settings) {
            Ok(()) => {
                out!("{} = {}", key, value);
                0
            }
            Err(err) => {
                elog!("cannot save settings: {err}");
                1
            }
        },
        Err(err) => {
            elog!("{err}");
            2
        }
    }
}

fn parse_number(value: &str) -> std::result::Result<f64, &'static str> {
    value.parse::<f64>().map_err(|_| "expected a number")
}

fn fmt_rect(rect: Rect) -> String {
    format!("({:.0},{:.0} {:.0}x{:.0})", rect.x, rect.y, rect.w, rect.h)
}

fn hotkey_pump(id: Option<&String>) -> i32 {
    let id: u32 = match id {
        Some(raw) => match raw.parse() {
            Ok(value) => value,
            _ => {
                elog!("expected a hotkey id, got {raw:?}");
                return 2;
            }
        },
        None => 1,
    };

    let mut tray = match Tray::new("Zeta — hotkey pump", false) {
        Ok(tray) => tray,
        Err(err) => {
            elog!("tray creation failed: {err}");
            return 1;
        }
    };

    if let Err(err) = zeta_win::hotkeys::post_hotkey(id) {
        elog!("cannot post the hotkey message: {err}");
        return 1;
    }

    let mut seen = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_millis(400);
    while std::time::Instant::now() < deadline && seen.is_empty() {
        seen.extend(tray.run_for(Duration::from_millis(50)));
    }

    out!("pump saw: {seen:?}");
    let ok = seen
        .iter()
        .any(|event| matches!(event, TrayEvent::Hotkey(got) if *got == id));
    if ok {
        out!("hotkey path: ok (id {id})");
        0
    } else {
        elog!("hotkey path: no event for id {id}");
        1
    }
}

fn hotkey_list() -> i32 {
    out!("{:<4} {:<24} action", "id", "chord");
    for binding in bindings::BINDINGS {
        out!(
            "{:<4} {:<24} {}",
            binding.id,
            binding.name,
            binding.action.id()
        );
    }
    out!(
        "{:<4} {:<24} clean clipboard link",
        CLEAN_CLIPBOARD_HOTKEY,
        "Ctrl+Alt+L"
    );
    out!("{} shortcut(s)", bindings::BINDINGS.len() + 1);
    0
}

fn layout_smoke(pause_ms: Option<&String>) -> i32 {
    let pause = pause_ms
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(120);

    let start = Rect::new(120.0, 150.0, 800.0, 500.0);
    let window = match Window::create_own("Zeta layout smoke", start, true) {
        Ok(window) => window,
        Err(err) => {
            elog!("cannot create the test window: {err}");
            return 1;
        }
    };

    let actions = [
        LayoutAction::LeftHalf,
        LayoutAction::RightHalf,
        LayoutAction::TopHalf,
        LayoutAction::BottomHalf,
        LayoutAction::CenterHalf,
        LayoutAction::LeftThird,
        LayoutAction::CenterThird,
        LayoutAction::RightThird,
        LayoutAction::LeftTwoThirds,
        LayoutAction::RightTwoThirds,
        LayoutAction::CenterTwoThirds,
        LayoutAction::TopThird,
        LayoutAction::MiddleThird,
        LayoutAction::BottomThird,
        LayoutAction::TopTwoThirds,
        LayoutAction::BottomTwoThirds,
        LayoutAction::TopQuarter,
        LayoutAction::UpperMiddleQuarter,
        LayoutAction::LowerMiddleQuarter,
        LayoutAction::BottomQuarter,
        LayoutAction::LeftQuarter,
        LayoutAction::LeftMiddleQuarter,
        LayoutAction::RightMiddleQuarter,
        LayoutAction::RightQuarter,
        LayoutAction::TopLeftSixth,
        LayoutAction::TopCenterSixth,
        LayoutAction::TopRightSixth,
        LayoutAction::BottomLeftSixth,
        LayoutAction::BottomCenterSixth,
        LayoutAction::BottomRightSixth,
        LayoutAction::TopLeft,
        LayoutAction::TopRight,
        LayoutAction::BottomLeft,
        LayoutAction::BottomRight,
        LayoutAction::Maximize,
        LayoutAction::MarginMaximize,
        LayoutAction::Center,
    ];

    let settings = Store::resolve().load().settings;
    let mut service = LayoutService::with_options(layout_options(&settings));
    let mut failures = 0;

    for action in actions {
        let outcome = match service.apply_to(window, action) {
            Ok(outcome) => outcome,
            Err(err) => {
                elog!("{:<18} failed: {err}", action.id());
                failures += 1;
                continue;
            }
        };
        let exact = outcome.actual == outcome.requested;
        if !exact {
            failures += 1;
        }
        out!(
            "{:<18} {:<22} {}",
            action.id(),
            fmt_rect(outcome.actual),
            if exact { "ok" } else { "MISMATCH" }
        );
        zeta_win::pump_once();
        std::thread::sleep(Duration::from_millis(pause));
    }

    match service.apply_to(window, LayoutAction::Restore) {
        Ok(outcome) if outcome.actual == start => {
            out!("restore            {}", fmt_rect(outcome.actual))
        }
        Ok(outcome) => {
            failures += 1;
            out!("restore            {} MISMATCH", fmt_rect(outcome.actual));
        }
        Err(err) => {
            failures += 1;
            elog!("restore failed: {err}");
        }
    }

    let _ = window.destroy_own();
    if failures == 0 {
        out!("layout smoke: ok");
        0
    } else {
        elog!("layout smoke: {failures} failure(s)");
        1
    }
}

fn layout_service(settings: &Settings) -> Option<LayoutService> {
    if !settings.is_installed(Feature::WindowLayout) {
        return None;
    }
    let mut layout = LayoutService::with_options(layout_options(settings));
    layout.set_side_repeat_cycles_thirds(settings.window_layout.side_repeat_cycles_thirds);
    Some(layout)
}

fn configure_hotkeys(hotkeys: &mut zeta_win::hotkeys::Hotkeys, settings: &Settings) {
    hotkeys.unregister_all();
    if settings.is_installed(Feature::WindowLayout) {
        for binding in bindings::BINDINGS {
            if let Err(err) = hotkeys.register(binding.id, binding.modifiers, binding.key) {
                elog!("hotkey {} unavailable: {err}", binding.name);
            }
        }
    }
    if settings.is_installed(Feature::UrlCleaner)
        && let Err(err) = hotkeys.register(
            CLEAN_CLIPBOARD_HOTKEY,
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT,
            zeta_win::hotkeys::KEY_L,
        )
    {
        elog!("hotkey Ctrl+Alt+L unavailable: {err}");
    }
}

fn tray_main() -> i32 {
    if zeta_win::already_running() {
        elog!("another Zeta instance is already running; it holds the global hotkeys.");
        elog!("quit that one (tray menu → Quit, or Ctrl+C its console) and start again.");
        return 3;
    }

    let (store, moved) = Store::resolve_reporting();
    if let Some(root) = moved {
        out!("moved the old zed data folder to {}", root.display());
    }
    let loaded = store.load();
    let mut settings: Settings = loaded.settings;
    for warning in &loaded.warnings {
        elog!("settings: {warning}");
    }
    out!("settings root: {}", store.root().display());
    if loaded.source == LoadSource::Recovered {
        elog!("settings were unreadable; running on defaults (file left untouched)");
    }

    let mut keep_awake = KeepAwake::new();
    let keep_awake_installed = settings.is_installed(Feature::KeepAwake);
    let clipboard_installed = settings.is_installed(Feature::ClipboardHistory);
    let cleaner_installed = settings.is_installed(Feature::UrlCleaner);
    let start_on = keep_awake_installed && settings.is_enabled(Feature::KeepAwake);
    let mut tray = match Tray::new_with_features(
        "Zeta - Ctrl+Alt+arrows place windows",
        start_on,
        keep_awake_installed,
        clipboard_installed,
        cleaner_installed,
        cleaner_installed && settings.url_cleaner.auto_clean,
    ) {
        Ok(tray) => tray,
        Err(err) => {
            elog!("tray creation failed: {err}");
            return 1;
        }
    };
    if start_on {
        let mode = if settings.keep_awake.include_display {
            AwakeMode::SystemAndDisplay
        } else {
            AwakeMode::System
        };
        if let Err(err) = keep_awake.acquire(mode) {
            elog!("keep awake failed: {err}");
        }
    }

    let mut clipboard = clipboard_installed.then(|| History::load(&clipboard_path()));
    let mut layout = layout_service(&settings);
    let mut hotkeys = zeta_win::hotkeys::Hotkeys::new();
    configure_hotkeys(&mut hotkeys, &settings);
    out!(
        "hotkeys: {} of {} registered",
        hotkeys.len(),
        usize::from(settings.is_installed(Feature::WindowLayout)) * bindings::BINDINGS.len()
            + usize::from(settings.is_installed(Feature::UrlCleaner))
    );

    let mut scroll: Option<zeta_win::ScrollHook> = None;
    if scroll_service_requested(&settings) {
        match zeta_win::ScrollHook::start(scroll_preferences(&settings)) {
            Ok(hook) => {
                out!("scroll hook: installed");
                scroll = Some(hook);
            }
            Err(err) => elog!("scroll hook failed: {err}"),
        }
    }
    // Settings changed in the panel reach this process within two seconds.
    tray.set_timer(2000);
    if settings.is_installed(Feature::WindowLayout) && hotkeys.len() < bindings::BINDINGS.len() {
        out!(
            "  {} chord(s) are owned by another program; the rest work normally.",
            bindings::BINDINGS.len() - hotkeys.len()
        );
    }
    out!("tray ready.");
    out!("  icon:     notification area, bottom-right of the taskbar (under ^ if hidden)");
    out!("  menu:     right-click it for Keep awake / Clean clipboard link / Quit");
    out!("  test it:  focus any normal window, press Ctrl+Alt+Left, watch this console");

    tray.run_with(|tray, event| match event {
        TrayEvent::Hotkey(id) if id == CLEAN_CLIPBOARD_HOTKEY => {
            if !settings.is_installed(Feature::UrlCleaner) {
                return;
            }
            match clean_clipboard(&url_rules(&settings)) {
                Some(removed) => out!("clipboard clean: removed {}", removed.join(", ")),
                None => out!("clipboard clean: nothing to remove"),
            }
        }
        TrayEvent::Hotkey(id) => {
            let Some(layout) = layout.as_mut() else {
                return;
            };
            let Some(action) = bindings::action_for(id) else {
                return;
            };
            match layout.apply_foreground(action) {
                Ok(Some(outcome)) => {
                    out!("{:<18} -> {}", action.id(), fmt_rect(outcome.actual))
                }
                Ok(None) => out!(
                    "{:<18} -> no eligible window (foreground must be visible, resizable, not Zeta)",
                    action.id()
                ),
                Err(err) => elog!("{:<18} failed: {err}", action.id()),
            }
        }
        TrayEvent::ToggleKeepAwake => {
            if !settings.is_installed(Feature::KeepAwake) {
                return;
            }
            let on = !keep_awake.is_active();
            if on {
                let mode = if settings.keep_awake.include_display {
                    AwakeMode::SystemAndDisplay
                } else {
                    AwakeMode::System
                };
                if let Err(err) = keep_awake.acquire(mode) {
                    elog!("keep awake failed: {err}");
                }
            } else if let Err(err) = keep_awake.release() {
                elog!("keep awake release failed: {err}");
            }
            settings.set_enabled(Feature::KeepAwake, keep_awake.is_active());
            tray.set_keep_awake(keep_awake.is_active());
            if let Err(err) = store.save(&settings) {
                elog!("settings save failed: {err}");
            }
            out!(
                "keep awake: {}",
                if keep_awake.is_active() { "on" } else { "off" }
            );
        }
        TrayEvent::Clipboard => {
            let cleaner_on =
                settings.is_installed(Feature::UrlCleaner) && settings.url_cleaner.auto_clean;
            if let Some(history) = clipboard.as_mut() {
                let rules = url_rules(&settings);
                if record_clipboard(history, cleaner_on, &rules).is_some() {
                    out!("clipboard: {} entr(ies)", history.len());
                }
            } else if cleaner_on {
                let _ = clean_clipboard(&url_rules(&settings));
            }
        }
        TrayEvent::Tick => {
            let fresh = store.load().settings;
            if fresh == settings {
                return;
            }

            let keep_awake_wanted =
                fresh.is_installed(Feature::KeepAwake) && fresh.is_enabled(Feature::KeepAwake);
            if keep_awake_wanted {
                let mode = if fresh.keep_awake.include_display {
                    AwakeMode::SystemAndDisplay
                } else {
                    AwakeMode::System
                };
                if let Err(err) = keep_awake.acquire(mode) {
                    elog!("keep awake failed: {err}");
                }
            } else if let Err(err) = keep_awake.release() {
                elog!("keep awake release failed: {err}");
            }
            tray.set_keep_awake(keep_awake.is_active());
            tray.set_features(
                fresh.is_installed(Feature::KeepAwake),
                fresh.is_installed(Feature::ClipboardHistory),
                fresh.is_installed(Feature::UrlCleaner),
                fresh.is_installed(Feature::UrlCleaner) && fresh.url_cleaner.auto_clean,
            );

            match (
                fresh.is_installed(Feature::ClipboardHistory),
                clipboard.is_some(),
            ) {
                (true, false) => clipboard = Some(History::load(&clipboard_path())),
                (false, true) => clipboard = None,
                _ => {}
            }
            layout = layout_service(&fresh);
            configure_hotkeys(&mut hotkeys, &fresh);

            let preferences = scroll_preferences(&fresh);
            match (scroll_service_requested(&fresh), scroll.is_some()) {
                (true, false) => match zeta_win::ScrollHook::start(preferences) {
                    Ok(hook) => {
                        scroll = Some(hook);
                        out!("scroll hook: installed");
                    }
                    Err(err) => elog!("scroll hook failed: {err}"),
                },
                (false, true) => {
                    scroll = None;
                    out!("scroll hook: removed");
                }
                (true, true) => {
                    if let Some(hook) = &scroll {
                        hook.update(preferences);
                    }
                    out!("scroll settings updated");
                }
                (false, false) => {}
            }
            settings = fresh;
        }
        TrayEvent::OpenPanel | TrayEvent::ShowSettings(_) | TrayEvent::LeftClick => {
            if zeta_win::focus_panel() {
                return;
            }
            match std::env::current_exe() {
                Ok(exe) => {
                    use std::os::windows::process::CommandExt;
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    match std::process::Command::new(exe)
                        .arg("--ui")
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn()
                    {
                        Ok(_) => out!("panel opened"),
                        Err(err) => elog!("cannot open the panel: {err}"),
                    }
                }
                Err(err) => elog!("cannot find our own executable: {err}"),
            }
        }
        TrayEvent::ShowClipboard => {
            if let Some(history) = &clipboard {
                let body = clipboard_summary(history);
                zeta_win::show_text("Zeta — clipboard history", &body);
            }
        }
        TrayEvent::CleanClipboard => {
            if settings.is_installed(Feature::UrlCleaner) {
                match clean_clipboard(&url_rules(&settings)) {
                    Some(removed) => out!("clipboard clean: removed {}", removed.join(", ")),
                    None => out!("clipboard clean: nothing to remove"),
                }
            }
        }
        TrayEvent::Quit | TrayEvent::RightClick => {}
    });

    let _ = keep_awake.release();
    out!("bye");
    0
}

#[cfg(test)]
mod tests {
    use zeta_core::Availability;

    /// The Change handler addresses rows by constant; if a row moves, the wrong
    /// control is pressed. This pins label to index.
    #[test]
    fn layout_rows_match_their_constants() {
        use zeta_win::PanelModel as _;
        let panel = PanelUi::load();
        let rows = panel.rows(2);
        assert_eq!(rows.len(), LAYOUT_ROWS);
        let expected = [
            (ROW_WINDOW_GAP, "Window gap"),
            (ROW_SCREEN_GAP, "Screen gap"),
            (ROW_MARGIN, "Margin"),
            (ROW_SIDE_CYCLE, "Side cycle"),
        ];
        for (index, label) in expected {
            assert!(
                rows[index].starts_with(label),
                "row {index} is {:?}, expected it to start with {label:?}",
                rows[index]
            );
        }
    }

    #[test]
    fn scrolling_rows_match_their_constants() {
        use zeta_win::PanelModel as _;
        let panel = PanelUi::load();
        let rows = panel.rows(3);
        assert_eq!(rows.len(), SCROLL_ROWS);
        let expected = [
            (ROW_SCROLL_HOOK, "Scroll inversion"),
            (ROW_INVERT_V, "Vertical direction"),
            (ROW_INVERT_H, "Horizontal direction"),
            (ROW_LINEAR, "Linear scroll"),
            (ROW_SMOOTH, "Smooth scroll"),
            (ROW_H_MODIFIER, "Horizontal modifier"),
            (ROW_FRAMES, "Animation frames"),
            (ROW_EXCLUDED, "Excluded apps"),
            (ROW_ZETA_RUNNING, "Background service"),
            (ROW_TOUCHPAD, "Windows touchpad"),
            (ROW_TOUCHPAD_LINK, "Open touchpad settings"),
        ];
        for (index, label) in expected {
            assert!(rows[index].starts_with(label));
        }
    }

    use super::*;

    #[test]
    fn rule_tokens_accept_a_name_or_a_host() {
        assert_eq!(
            parse_rule_token("utm"),
            Some((zeta_urlcleaner::ALL_SITES.to_string(), "utm".to_string()))
        );
        assert_eq!(
            parse_rule_token("YouTube.com|v"),
            Some(("youtube.com".to_string(), "v".to_string()))
        );
        assert_eq!(
            parse_rule_token("|utm_*"),
            Some((String::new(), "utm_*".to_string()))
        );
        assert_eq!(parse_rule_token("bad|name|x"), None);
        assert_eq!(parse_rule_token(""), None);
    }

    #[test]
    fn gap_presets_cycle_and_wrap() {
        assert_eq!(next_gap(0.0), 8.0);
        assert_eq!(next_gap(8.0), 16.0);
        assert_eq!(next_gap(128.0), 0.0);
        assert_eq!(next_gap(7.0), 8.0);
    }

    #[test]
    fn uninstalled_scroll_features_cannot_change_events() {
        let mut settings = Settings::default();
        settings.scroll.enabled = true;
        settings.scroll.invert_vertical = true;
        settings.scroll.invert_horizontal = true;
        settings.scroll.linear = true;
        settings.scroll.smooth = true;
        settings.scroll.horizontal_modifier = "ctrl".into();
        settings.set_availability(&Availability::new());

        let preferences = scroll_preferences(&settings);
        assert!(!scroll_service_requested(&settings));
        assert!(!preferences.invert_vertical);
        assert!(!preferences.invert_horizontal);
        assert!(!preferences.linear);
        assert!(!preferences.smooth);
        assert_eq!(preferences.horizontal_modifier, None);
    }

    #[test]
    fn each_installed_scroll_feature_owns_only_its_preference() {
        let mut settings = Settings::default();
        settings.scroll.enabled = true;
        settings.scroll.invert_vertical = true;
        settings.scroll.linear = true;
        settings.scroll.smooth = true;
        settings.scroll.horizontal_modifier = "shift".into();
        let mut availability = Availability::new();
        availability.install(Feature::SmoothScroll);
        settings.set_availability(&availability);

        let preferences = scroll_preferences(&settings);
        assert!(scroll_service_requested(&settings));
        assert!(preferences.smooth);
        assert!(!preferences.invert_vertical);
        assert!(!preferences.linear);
        assert_eq!(preferences.horizontal_modifier, None);
    }

    #[test]
    fn clipboard_summary_marks_pins_and_limits_rows() {
        let mut history = History::default();
        history.push("first", 1);
        history.push("second", 2);
        history.entries[1].pinned = true;
        let text = clipboard_summary(&history);
        assert!(text.contains("1. second"));
        assert!(text.contains("* 2. first"));
        assert!(text.contains("zeta --clipboard"));
        assert_eq!(
            clipboard_summary(&History::default()),
            "Nothing copied yet."
        );
    }
}
