// SPDX-License-Identifier: GPL-3.0-or-later
//! The Windows binary. M0-W scope: a tray icon, one working switch (keep
//! awake), typed settings, and probes that prove the environment.

// A release build has no console window of its own; `run` joins the
// terminal's when it is started from one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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
mod activity;
mod agents;
mod app_updates;
mod batteries;
mod calendar;
mod capture;
mod cleaner;
mod command_bar;
mod displays;
mod downloads;
mod island_clips;
mod island_host;
mod launcher;
mod lyrics;
mod mic;
mod mixer;
mod monitor;
mod monitor_focus;
mod picker;
mod recorder;
mod runtime;
mod screen_time;
mod self_update;
mod setup;
mod snap;
mod snippets;
#[allow(dead_code)]
mod status;
mod text_grab;
mod ui_host;
mod uninstaller;
mod workspace;

const USAGE: &str = "\
Zeta — Windows tray app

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
    zeta --ui [PAGE]           open settings: home, features, general, keep-awake,
                               window-layout, clipboard, clean-url, scrolling
                               or island
    zeta --ui-smoke            show every page for 400 ms without taking focus and
                               save a PNG of each under <data>\\ui-smoke
    zeta --island-smoke        draw the island in each pose off-screen and save
                               a PNG of each under <data>\\ui-smoke
    zeta --media-probe         print what is playing (title, app, art size)
    zeta --mixer-probe         list each app's volume on the default output
    zeta --picture-probe URL   fetch a picture as a browser-picture drop would
    zeta --claude-limits-probe ask Claude Code for the plan limits once
    zeta --stats-probe         print one reading of processor, memory, network...
    zeta --lyrics-probe TITLE ARTIST [ALBUM] [SECS]
                               look one song up on lrclib.net and print it
    zeta --rules             list the cleaning rules (built-in and yours)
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
    zeta --install [--quiet] [--dir FOLDER]
                               install or update Zeta for this Windows account
                               (what opening Zeta-Setup.exe does); --dir puts it,
                               and its data, in a Zeta folder inside FOLDER
    zeta --uninstall [--quiet] [--delete-data]
                               remove the installed Zeta
    zeta --quit                ask the running Zeta to quit, as its tray menu does
    zeta --update-check        read the website's version file now and say what it found
    zeta --help

STATE:
    everything is written under %LOCALAPPDATA%\\Zeta, or under ZETA_DATA_DIR when set
";

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    // Per-monitor DPI before any window exists; otherwise coordinates drift.
    zeta_win::install::attach_console();
    zeta_win::init_process();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    match args.first().map(String::as_str) {
        None if setup::is_setup_file() => setup::install(false, None),
        None => tray_main(None, false),
        Some("--install" | "--uninstall" | "--update-check") if Store::is_preview() => {
            elog!("Use the installed Zeta or its setup file for this command.");
            1
        }
        Some("--install") => {
            let dir = args
                .iter()
                .position(|arg| arg == "--dir")
                .and_then(|at| args.get(at + 1))
                .map(std::path::PathBuf::from);
            setup::install(has("--quiet"), dir)
        }
        Some("--uninstall") => setup::uninstall(has("--quiet"), has("--delete-data")),
        Some("--quit") => {
            if zeta_win::request_quit() {
                out!("asked the running Zeta to quit");
                0
            } else {
                out!("no Zeta is running");
                1
            }
        }
        Some("--update-check") => self_update::probe(),
        Some("--screen-time") => screen_time::probe(),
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
        Some("--ui") => open_settings(args.get(1).map(String::as_str)),
        Some("--ui-smoke") => ui_smoke(),
        Some("--island-smoke") => island_host::smoke(Store::resolve().root()),
        Some("--picker-smoke") => picker::smoke(Store::resolve().root()),
        Some("--app-updates") => app_updates::print(),
        Some("--displays") => displays::print(),
        Some("--devices") => {
            for d in zeta_win::devices::present() {
                out!(
                    "{:?}  {}  ({}{})",
                    d.bus,
                    d.name,
                    d.kind,
                    if d.maker.is_empty() {
                        String::new()
                    } else {
                        format!(", {}", d.maker)
                    }
                );
            }
            0
        }
        Some("--command-bar-smoke") => command_bar::smoke(Store::resolve().root()),
        Some("--text-grab-smoke") => text_grab::smoke(Store::resolve().root()),
        Some("--snap-smoke") => snap::smoke(Store::resolve().root()),
        Some("--recorder-smoke") => recorder::smoke(Store::resolve().root(), false),
        Some("--pill-smoke") => recorder::smoke(Store::resolve().root(), true),
        Some("--snippets-probe") => match snippets::Snippets::start(Vec::new()) {
            Ok(running) => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                drop(running);
                out!("snippets-probe: keyboard hook installed and removed");
                0
            }
            Err(err) => {
                elog!("snippets-probe: {err}");
                1
            }
        },
        Some("--lyrics-probe") => lyrics::probe(&args),
        Some("--claude-limits-probe") => agents::probe(),
        Some("--stats-probe") => {
            let mut sampler = zeta_win::stats::Sampler::new();
            let _ = sampler.read();
            std::thread::sleep(std::time::Duration::from_secs(1));
            let r = sampler.read();
            out!(
                "cpu {:.0}% {:?}C  gpu {:?}  memory {} of {} MB  down {} B/s  up {} B/s  disk {:?} B/s  free {} of {} GB  battery {:?}",
                r.cpu * 100.0,
                r.cpu_temp,
                r.gpu.map(|g| (g * 100.0).round()),
                r.memory_used >> 20,
                r.memory_total >> 20,
                r.down_per_s,
                r.up_per_s,
                r.disk_per_s,
                r.disk_free / 1_000_000_000,
                r.disk_total / 1_000_000_000,
                r.battery
            );
            for gpu in &r.gpus {
                out!("  {gpu:?}");
            }
            for drive in &r.drives {
                out!("  {drive:?}");
            }
            0
        }
        Some("--picture-probe") => {
            zeta_win::web::init_thread();
            let src = args.get(1).cloned().unwrap_or_default();
            match zeta_win::web::get_bytes(&src, 50 << 20, std::time::Duration::from_secs(20)) {
                Ok(Some(bytes)) => match zeta_shelf::picture::sniff(&bytes) {
                    Some(extension) => {
                        out!(
                            "picture: {} ({} bytes)",
                            zeta_shelf::picture::file_name(&src, extension),
                            bytes.len()
                        );
                        0
                    }
                    None => {
                        out!(
                            "not a picture ({} bytes); the link would be kept",
                            bytes.len()
                        );
                        1
                    }
                },
                Ok(None) => {
                    out!("not found; the link would be kept");
                    1
                }
                Err(err) => {
                    out!("fetch failed: {err}; the link would be kept");
                    1
                }
            }
        }
        Some("--mixer-probe") => {
            zeta_win::web::init_thread();
            match zeta_win::mixer::list() {
                Ok(apps) => {
                    for app in &apps {
                        out!(
                            "{:<28} {:>4.0}%{} {}{}",
                            app.name,
                            app.volume * 100.0,
                            if app.muted { " muted" } else { "" },
                            if app.active { "playing" } else { "idle" },
                            if app.peak > 0.0 {
                                format!(" peak {:.2}", app.peak)
                            } else {
                                String::new()
                            }
                        );
                    }
                    out!("{} app(s)", apps.len());
                    0
                }
                Err(err) => {
                    elog!("mixer: {err}");
                    1
                }
            }
        }
        Some("--media-probe") => match zeta_win::media::probe() {
            Some(now) => {
                out!(
                    "{} - {} ({}) playing={} {}/{} ms art={} seek={} shuffle={:?} repeat={:?} volume={:?} apps={}",
                    now.title,
                    now.artist,
                    now.app,
                    now.playing,
                    now.position_ms,
                    now.duration_ms,
                    now.art
                        .map_or("none".into(), |a| format!("{}x{}", a.width, a.height)),
                    now.can_seek,
                    now.shuffle,
                    now.repeat,
                    now.volume,
                    now.sources,
                );
                0
            }
            None => {
                out!("nothing is playing");
                0
            }
        },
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

    if zeta_win::app_icon::embedded() {
        out!("icons: app and tray icons are in the exe");
    } else {
        failures += 1;
        elog!("icons: FAILED (not in the exe)");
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

    let mut tray = match Tray::new("Zeta — smoke test") {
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
const MIC_MUTE_HOTKEY: u32 = 16;
const PASTE_PLAIN_HOTKEY: u32 = 17;
pub(crate) const SCRATCHPAD_HOTKEY: u32 = 18;
pub(crate) const CAPTURE_HOTKEY: u32 = 19;
const COLOR_PICKER_HOTKEY: u32 = 20;
/// Ctrl+Alt+O, the old Quick launcher's key, also opens the command bar.
const COMMAND_BAR_O_HOTKEY: u32 = 21;
pub(crate) const COMMAND_BAR_HOTKEY: u32 = 22;
const TEXT_GRAB_HOTKEY: u32 = 23;
pub(crate) const SNAP_HOTKEY: u32 = 24;
pub(crate) const RECORD_HOTKEY: u32 = 25;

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
        let Some((site, name)) = zeta_urlcleaner::parse_rule_token(token) else {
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

    let mut tray = match Tray::new("Zeta - clipboard smoke") {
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

    let mut tray = match Tray::new("Zeta — hotkey pump") {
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
    out!(
        "{:<4} {:<24} mute or unmute every mic",
        MIC_MUTE_HOTKEY,
        "Ctrl+Alt+Shift+M"
    );
    out!(
        "{:<4} {:<24} paste as plain text",
        PASTE_PLAIN_HOTKEY,
        "Ctrl+Alt+V"
    );
    out!(
        "{:<4} {:<24} show or hide the scratchpad",
        SCRATCHPAD_HOTKEY,
        "Ctrl+Alt+N"
    );
    out!(
        "{:<4} {:<24} capture a task or a note line",
        CAPTURE_HOTKEY,
        "Ctrl+Alt+Space (settable)"
    );
    out!(
        "{:<4} {:<24} pick a color on screen",
        COLOR_PICKER_HOTKEY,
        "Ctrl+Alt+P"
    );
    out!(
        "{:<4} {:<24} open the command bar too",
        COMMAND_BAR_O_HOTKEY,
        "Ctrl+Alt+O"
    );
    out!(
        "{:<4} {:<24} open the command bar",
        COMMAND_BAR_HOTKEY,
        "Alt+Space (settable)"
    );
    out!(
        "{:<4} {:<24} copy text or a QR code from the screen",
        TEXT_GRAB_HOTKEY,
        "Ctrl+Alt+T"
    );
    out!(
        "{:<4} {:<24} take a screenshot to mark up",
        SNAP_HOTKEY,
        "Ctrl+Alt+S (settable)"
    );
    out!(
        "{:<4} {:<24} start or stop a screen recording",
        RECORD_HOTKEY,
        "Ctrl+Alt+Shift+R (settable)"
    );
    out!("{} shortcut(s)", bindings::BINDINGS.len() + 11);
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

/// Open the color picker; a picked color is copied and remembered.
fn pick_color(runtime: &std::rc::Rc<std::cell::RefCell<runtime::Runtime>>) {
    let settings = runtime.borrow().settings().clone();
    if !settings.is_installed(Feature::ColorPicker) {
        return;
    }
    let format = {
        let runtime = runtime.clone();
        move || zeta_ui::color::Format::from_index(runtime.borrow().settings().color_picker.format)
    };
    let (r1, r2) = (runtime.clone(), runtime.clone());
    let picked_format = format.clone();
    picker::start(std::rc::Rc::new(picker::Hooks {
        picked: Box::new(move |color| {
            copy_text(&color.text(picked_format()));
            r1.borrow_mut().update(|s| {
                let picker = &mut s.color_picker;
                picker.history = zeta_ui::color::remember(&picker.history, &color.hex());
            });
        }),
        copy: Box::new(copy_text),
        history: Box::new(move || r2.borrow().settings().color_picker.history.clone()),
        format: Box::new(format),
        dark: ui_host::is_dark(settings.appearance),
    }));
}

fn copy_text(text: &str) {
    match zeta_win::clipboard::write_text(text) {
        Ok(()) => out!("color picker: copied {text}"),
        Err(err) => elog!("color picker: cannot copy: {err}"),
    }
}

/// Returns the ids that could not be registered (another app owns the keys).
fn configure_hotkeys(hotkeys: &mut zeta_win::hotkeys::Hotkeys, settings: &Settings) -> Vec<u32> {
    let mut unavailable = Vec::new();
    hotkeys.unregister_all();
    if settings.is_installed(Feature::WindowLayout) {
        for binding in bindings::BINDINGS {
            if let Err(err) = hotkeys.register(binding.id, binding.modifiers, binding.key) {
                elog!("hotkey {} unavailable: {err}", binding.name);
                unavailable.push(binding.id);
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
        unavailable.push(CLEAN_CLIPBOARD_HOTKEY);
    }
    if settings.is_installed(Feature::MicMute)
        && let Err(err) = hotkeys.register(
            MIC_MUTE_HOTKEY,
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT | zeta_win::hotkeys::SHIFT,
            zeta_win::hotkeys::KEY_M,
        )
    {
        elog!("hotkey Ctrl+Alt+Shift+M unavailable: {err}");
        unavailable.push(MIC_MUTE_HOTKEY);
    }
    if settings.is_installed(Feature::PastePlain)
        && let Err(err) = hotkeys.register(
            PASTE_PLAIN_HOTKEY,
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT,
            zeta_win::hotkeys::KEY_V,
        )
    {
        elog!("hotkey Ctrl+Alt+V unavailable: {err}");
        unavailable.push(PASTE_PLAIN_HOTKEY);
    }
    if settings.is_installed(Feature::Scratchpad)
        && let Err(err) = hotkeys.register(
            SCRATCHPAD_HOTKEY,
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT,
            zeta_win::hotkeys::KEY_N,
        )
    {
        elog!("hotkey Ctrl+Alt+N unavailable: {err}");
        unavailable.push(SCRATCHPAD_HOTKEY);
    }
    let workspace = &settings.workspace;
    if settings.is_installed(Feature::Scratchpad) && workspace.capture {
        match zeta_win::hotkeys::parse_chord(&workspace.capture_key) {
            Some((modifiers, key)) => {
                if let Err(err) = hotkeys.register(CAPTURE_HOTKEY, modifiers, key) {
                    elog!("hotkey {} unavailable: {err}", workspace.capture_key);
                    unavailable.push(CAPTURE_HOTKEY);
                }
            }
            None => {
                elog!("capture key {:?} not understood", workspace.capture_key);
                unavailable.push(CAPTURE_HOTKEY);
            }
        }
    }
    if settings.is_installed(Feature::ColorPicker)
        && let Err(err) = hotkeys.register(
            COLOR_PICKER_HOTKEY,
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT,
            zeta_win::hotkeys::KEY_P,
        )
    {
        elog!("hotkey Ctrl+Alt+P unavailable: {err}");
        unavailable.push(COLOR_PICKER_HOTKEY);
    }
    if settings.is_installed(Feature::ScreenOCR)
        && let Err(err) = hotkeys.register(
            TEXT_GRAB_HOTKEY,
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT,
            zeta_win::hotkeys::KEY_T,
        )
    {
        elog!("hotkey Ctrl+Alt+T unavailable: {err}");
        unavailable.push(TEXT_GRAB_HOTKEY);
    }
    if command_bar::available(settings) {
        let key = &settings.command_bar.key;
        register_chord(
            hotkeys,
            COMMAND_BAR_HOTKEY,
            key,
            "command bar",
            &mut unavailable,
        );
        let o = (
            zeta_win::hotkeys::CTRL | zeta_win::hotkeys::ALT,
            zeta_win::hotkeys::KEY_O,
        );
        if zeta_win::hotkeys::parse_chord(key) != Some(o)
            && let Err(err) = hotkeys.register(COMMAND_BAR_O_HOTKEY, o.0, o.1)
        {
            elog!("hotkey Ctrl+Alt+O unavailable: {err}");
            unavailable.push(COMMAND_BAR_O_HOTKEY);
        }
    }
    if settings.is_installed(Feature::Screenshot) {
        let key = &settings.screenshot.key;
        register_chord(hotkeys, SNAP_HOTKEY, key, "screenshot", &mut unavailable);
    }
    if settings.is_installed(Feature::ScreenRecorder) {
        let key = &settings.recorder.key;
        register_chord(hotkeys, RECORD_HOTKEY, key, "recorder", &mut unavailable);
    }
    monitor_focus::register(hotkeys, settings, &mut unavailable);
    unavailable
}

/// Register a shortcut the person typed; one that is taken or not
/// understood goes on `unavailable`.
fn register_chord(
    hotkeys: &mut zeta_win::hotkeys::Hotkeys,
    id: u32,
    key: &str,
    what: &str,
    unavailable: &mut Vec<u32>,
) {
    match zeta_win::hotkeys::parse_chord(key) {
        Some((modifiers, code)) => {
            if let Err(err) = hotkeys.register(id, modifiers, code) {
                elog!("hotkey {key} unavailable: {err}");
                unavailable.push(id);
            }
        }
        None => {
            elog!("{what} key {key:?} not understood");
            unavailable.push(id);
        }
    }
}

/// `zeta --ui [page]`: hand the request to the running tray, or start it.
/// The old panel's section numbers still work.
fn open_settings(page: Option<&str>) -> i32 {
    let page = match page {
        Some("0") => Some("clipboard"),
        Some("1") => Some("clean-url"),
        Some("2") => Some("window-layout"),
        Some("3") => Some("scrolling"),
        other => other,
    };
    if zeta_win::request_ui(page) {
        return 0;
    }
    tray_main(Some(page.unwrap_or("home")), false)
}

/// Pages `--ui-smoke` photographs, in order.
const SMOKE_PAGES: [&str; 35] = [
    "home",
    "windowsDock",
    "mouseKeyboard",
    "clipboardFiles",
    "energyDisplay",
    "features",
    "general",
    "keep-awake",
    "window-layout",
    "monitor-focus",
    "clipboard",
    "clean-url",
    "scrolling",
    "dynamicIsland",
    "island",
    "island-sections",
    "monitor",
    "sound",
    "tools",
    "ports",
    "developer",
    "processes",
    "cleaner",
    "uninstaller",
    "command-bar",
    "screen-text",
    "screenshot",
    "recorder",
    "app-updates",
    "displays",
    "screen-time",
    "scratchpad",
    "scratchpad-calendars",
    "color-picker",
    "snippets",
];

/// `zeta --ui-smoke`: every settings page, shown without focus, saved as PNG.
fn ui_smoke() -> i32 {
    use zeta_ui::slint;
    // Unattended: windows must never take focus from whatever is in front.
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("ui-smoke: no winit backend: {err}");
        return 1;
    }
    tray_main(None, true)
}

fn smoke_step(
    host: std::rc::Rc<std::cell::RefCell<ui_host::UiHost>>,
    dir: std::rc::Rc<std::path::PathBuf>,
    index: usize,
    failed: std::rc::Rc<std::cell::Cell<bool>>,
) {
    use zeta_ui::slint;
    let Some(page) = SMOKE_PAGES.get(index) else {
        smoke_flyout(host, dir, failed);
        return;
    };
    if *page == "island-sections" {
        // Two pictures, so the preview's island is seen to come back.
        host.borrow_mut().show_quietly("island");
        host.borrow().smoke_island_sections(3);
        let again = host.clone();
        slint::Timer::single_shot(Duration::from_millis(450), move || {
            again.borrow().smoke_island_sections(5);
        });
    } else if *page == "scratchpad-calendars" {
        host.borrow_mut().show_quietly("scratchpad");
        host.borrow().smoke_calendars();
    } else {
        host.borrow_mut().show_quietly(page);
        if *page == "processes" {
            host.borrow().smoke_processes();
        }
        if *page == "cleaner" {
            host.borrow().smoke_cleaner();
        }
        if *page == "uninstaller" {
            host.borrow().smoke_apps();
        }
        if *page == "app-updates" {
            host.borrow().smoke_updates();
        }
        if *page == "displays" {
            host.borrow().smoke_displays();
        }
        if *page == "screen-time" {
            host.borrow().smoke_screen_time();
        }
    }
    let wait = if *page == "island-sections" {
        1100
    } else {
        400
    };
    slint::Timer::single_shot(Duration::from_millis(wait), move || {
        let path = dir.join(format!("{:02}-{page}.png", index + 1));
        let saved = host
            .borrow()
            .snapshot()
            .and_then(|shot| save_png(&path, &shot));
        match saved {
            Ok(()) => out!("ui-smoke: {}", path.display()),
            Err(err) => {
                elog!("ui-smoke {page}: {err}");
                failed.set(true);
            }
        }
        smoke_step(host, dir, index + 1, failed);
    });
}

/// The last step: a picture of the tray flyout, and a click on its button.
fn smoke_flyout(
    host: std::rc::Rc<std::cell::RefCell<ui_host::UiHost>>,
    dir: std::rc::Rc<std::path::PathBuf>,
    failed: std::rc::Rc<std::cell::Cell<bool>>,
) {
    use zeta_ui::slint;
    use zeta_ui::slint::platform::{PointerEventButton, WindowEvent};
    let Some(flyout) = host.borrow_mut().smoke_flyout() else {
        elog!("ui-smoke flyout: cannot open");
        failed.set(true);
        let _ = slint::quit_event_loop();
        return;
    };
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        let path = dir.join("flyout.png");
        let saved = flyout
            .window()
            .take_snapshot()
            .map_err(|err| err.to_string())
            .and_then(|shot| save_png(&path, &shot));
        match saved {
            Ok(()) => out!("ui-smoke: {}", path.display()),
            Err(err) => {
                elog!("ui-smoke flyout: {err}");
                failed.set(true);
            }
        }
        // The gear in the header opens settings and puts the panel away.
        let position = slint::LogicalPosition::new(329.0, 27.0);
        let button = PointerEventButton::Left;
        let window = flyout.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        if window.is_visible() {
            elog!("ui-smoke flyout: Open settings did not answer a click");
            failed.set(true);
        }
        let _ = slint::quit_event_loop();
    });
}

pub(crate) fn save_png(
    path: &std::path::Path,
    shot: &zeta_ui::slint::SharedPixelBuffer<zeta_ui::slint::Rgba8Pixel>,
) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|err| err.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), shot.width(), shot.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|err| err.to_string())?;
    writer
        .write_image_data(shot.as_bytes())
        .map_err(|err| err.to_string())
}

fn tray_main(open_page: Option<&str>, smoke: bool) -> i32 {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use zeta_ui::slint;

    if zeta_win::already_running() {
        elog!("another Zeta instance is already running; it holds the global hotkeys.");
        elog!("quit that one (tray menu → Quit, or Ctrl+C its console) and start again.");
        return 3;
    }

    let (store, moved) = Store::resolve_reporting();
    if let Some(root) = moved {
        out!("moved the old zed data folder to {}", root.display());
    }
    out!("settings root: {}", store.root().display());

    if !smoke {
        // The island's windows must never take focus when they appear.
        let selected = slint::BackendSelector::new()
            .backend_name("winit".into())
            .with_winit_window_attributes_hook(|attributes| {
                use zeta_ui::slint::winit_030::winit::{
                    platform::windows::{IconExtWindows, WindowAttributesExtWindows},
                    window::Icon,
                };
                // Supply the icon before the first native frame, including secondary windows.
                let icon = Icon::from_resource(1, None).ok();
                let attributes = attributes
                    .with_window_icon(icon.clone())
                    .with_taskbar_icon(icon);
                if island_host::CREATING_OVERLAY.load(std::sync::atomic::Ordering::Relaxed) {
                    attributes.with_active(false)
                } else {
                    attributes
                }
            })
            .select();
        if let Err(err) = selected {
            elog!("no winit backend: {err}");
            return 1;
        }
    }

    let initial = store.load().settings;
    if !smoke {
        setup::sync_login(initial.start_at_login);
    }
    let mut tray = match Tray::with_clipboard(
        if Store::is_preview() {
            "Zeta Preview"
        } else {
            "Zeta"
        },
        initial.is_installed(Feature::ClipboardHistory)
            || (initial.is_installed(Feature::UrlCleaner) && initial.url_cleaner.auto_clean),
    ) {
        Ok(tray) => tray,
        Err(err) => {
            elog!("tray creation failed: {err}");
            return 1;
        }
    };
    // Slint's loop drops window-less thread messages, so chords bind to the tray window.
    let hotkeys = zeta_win::hotkeys::Hotkeys::for_window(tray.hwnd());
    let runtime = Rc::new(RefCell::new(runtime::Runtime::start(store, hotkeys)));
    // Settings changed from the command line reach this process within two seconds.
    tray.set_timer(2000);

    let tray = Rc::new(RefCell::new(tray));
    let host = Rc::new(RefCell::new(ui_host::UiHost::new(
        runtime.clone(),
        tray.clone(),
    )));
    // Not in --ui-smoke: it would appear on the real screen.
    let island = (!smoke).then(|| Rc::new(island_host::IslandHost::new(runtime.clone())));
    if let Some(island) = &island {
        let opener = tray.clone();
        island.on_settings(move |page| {
            opener
                .borrow_mut()
                .queue(TrayEvent::ShowSettings(Some(page.to_string())));
        });
        // Subscribers run inside a runtime borrow, so the sync waits a turn.
        let weak = Rc::downgrade(island);
        runtime.borrow_mut().subscribe(Box::new(move || {
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(island) = weak.upgrade() {
                    island.sync();
                }
            });
        }));
    }
    let launch: Rc<dyn Fn(launcher::Target)> = {
        let (runtime, host, island) = (runtime.clone(), host.clone(), island.clone());
        Rc::new(move |target| match target {
            launcher::Target::Open(target) => launcher::open(&target),
            launcher::Target::Tool(tool) => match tool {
                launcher::Tool::ColorPicker => pick_color(&runtime),
                launcher::Tool::NewNote => {
                    if let Some(island) = &island {
                        island.open_note();
                    }
                }
                launcher::Tool::Capture => {
                    if let Some(island) = &island {
                        island.capture();
                    }
                }
                launcher::Tool::Settings(page) => host.borrow_mut().show(Some(page)),
            },
        })
    };
    let drain: Rc<dyn Fn()> = {
        let focus_history = RefCell::new(zeta_win::monitor_focus::FocusHistory::default());
        let (tray, runtime, host) = (tray.clone(), runtime.clone(), host.clone());
        let island = island.clone();
        let launch = launch.clone();
        Rc::new(move || {
            let events = tray.borrow_mut().take_events();
            for event in events {
                match event {
                    TrayEvent::ShowSettings(page) => host.borrow_mut().show(page.as_deref()),
                    TrayEvent::LeftClick => host.borrow_mut().toggle_flyout(),
                    TrayEvent::Hotkey(id) if monitor_focus::handles(id) => {
                        monitor_focus::switch(
                            &mut focus_history.borrow_mut(),
                            runtime.borrow().settings(),
                            id,
                        );
                    }
                    TrayEvent::Hotkey(id) if id == CAPTURE_HOTKEY => {
                        if let Some(island) = &island {
                            island.capture();
                        }
                    }
                    TrayEvent::Hotkey(id) if id == COLOR_PICKER_HOTKEY => pick_color(&runtime),
                    TrayEvent::Hotkey(id) if id == TEXT_GRAB_HOTKEY => {
                        let settings = runtime.borrow().settings().clone();
                        if settings.is_installed(Feature::ScreenOCR) {
                            text_grab::start(ui_host::is_dark(settings.appearance));
                        }
                    }
                    TrayEvent::Hotkey(id) if id == RECORD_HOTKEY => {
                        let settings = runtime.borrow().settings().clone();
                        if settings.is_installed(Feature::ScreenRecorder) {
                            recorder::toggle(&settings, ui_host::is_dark(settings.appearance));
                        }
                    }
                    TrayEvent::Hotkey(id) if id == SNAP_HOTKEY => {
                        let settings = runtime.borrow().settings().clone();
                        if settings.is_installed(Feature::Screenshot) {
                            snap::start(&settings, ui_host::is_dark(settings.appearance), false);
                        }
                    }
                    TrayEvent::Hotkey(id)
                        if id == COMMAND_BAR_HOTKEY || id == COMMAND_BAR_O_HOTKEY =>
                    {
                        let settings = runtime.borrow().settings().clone();
                        if command_bar::available(&settings) {
                            let dark = ui_host::is_dark(settings.appearance);
                            command_bar::toggle(&settings, dark, launch.clone());
                        }
                    }
                    TrayEvent::Hotkey(id) if id == SCRATCHPAD_HOTKEY => {
                        if let Some(island) = &island {
                            island.open_note();
                        }
                    }
                    TrayEvent::Quit => {
                        workspace::flush();
                        runtime
                            .borrow_mut()
                            .handle_tray(event, &mut tray.borrow_mut());
                        let _ = slint::quit_event_loop();
                    }
                    TrayEvent::Tick => {
                        runtime
                            .borrow_mut()
                            .handle_tray(event, &mut tray.borrow_mut());
                        host.borrow_mut().tick();
                        {
                            let runtime = runtime.borrow();
                            let settings = runtime.settings();
                            if !smoke {
                                batteries::tick(settings);
                            }
                            monitor_focus::observe(&mut focus_history.borrow_mut(), settings);
                            self_update::tick(
                                runtime.data_root(),
                                settings.check_for_updates && !smoke && !Store::is_preview(),
                            );
                            screen_time::sync(runtime.data_root(), settings, !smoke);
                            calendar::sync(
                                runtime.data_root(),
                                settings.is_installed(Feature::Scratchpad),
                                settings
                                    .workspace
                                    .calendars
                                    .iter()
                                    .map(|f| calendar::Feed {
                                        name: f.name.clone(),
                                        url: f.url.clone(),
                                        color: f.color,
                                    })
                                    .collect(),
                            );
                        }
                        if let Some(island) = &island {
                            island.sync();
                        }
                    }
                    event => runtime
                        .borrow_mut()
                        .handle_tray(event, &mut tray.borrow_mut()),
                }
            }
        })
    };
    // The waker fires inside the tray's window proc; draining waits for the
    // next loop turn so the tray is not re-entered mid-dispatch.
    tray.borrow_mut().set_waker(Box::new(move || {
        let drain = drain.clone();
        slint::Timer::single_shot(Duration::ZERO, move || drain());
    }));

    out!("tray ready.");
    out!("  icon:     notification area, bottom-right of the taskbar (under ^ if hidden)");
    out!("  click:    left-click for quick toggles; right-click for Open settings / Quit");
    out!("  test it:  focus any normal window, press Ctrl+Alt+Left, watch this console");

    let failed = Rc::new(Cell::new(false));
    if smoke {
        let dir = runtime.borrow().data_root().join("ui-smoke");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            elog!("ui-smoke: cannot create {}: {err}", dir.display());
            return 1;
        }
        smoke_step(host.clone(), Rc::new(dir), 0, failed.clone());
    } else if let Some(page) = open_page {
        host.borrow_mut().show(Some(page));
    }
    let result = slint::run_event_loop_until_quit();
    // The waker and the drain closure hold each other, so the tray would never
    // drop on its own: take the icon away explicitly and break the cycle.
    tray.borrow_mut().remove_icon();
    tray.borrow_mut().set_waker(Box::new(|| {}));
    screen_time::stop();
    runtime.borrow_mut().shutdown();
    if let Err(err) = result {
        elog!("event loop failed: {err}");
        return 1;
    }
    out!("bye");
    i32::from(failed.get())
}

#[cfg(test)]
mod tests {
    use zeta_core::Availability;

    /// The Change handler addresses rows by constant; if a row moves, the wrong
    /// control is pressed. This pins label to index.
    use super::*;

    #[test]
    fn rule_tokens_accept_a_name_or_a_host() {
        assert_eq!(
            zeta_urlcleaner::parse_rule_token("utm"),
            Some((zeta_urlcleaner::ALL_SITES.to_string(), "utm".to_string()))
        );
        assert_eq!(
            zeta_urlcleaner::parse_rule_token("YouTube.com|v"),
            Some(("youtube.com".to_string(), "v".to_string()))
        );
        assert_eq!(
            zeta_urlcleaner::parse_rule_token("|utm_*"),
            Some((String::new(), "utm_*".to_string()))
        );
        assert_eq!(zeta_urlcleaner::parse_rule_token("bad|name|x"), None);
        assert_eq!(zeta_urlcleaner::parse_rule_token(""), None);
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
}
