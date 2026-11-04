// SPDX-License-Identifier: GPL-3.0-or-later
//! The Windows binary. M0-W scope: a tray icon, one working switch (keep
//! awake), typed settings, and probes that prove the environment.

use std::time::Duration;

use zed_clipboard::History;
use zed_core::{Feature, FeatureGroup, catalog};
use zed_layout::{LayoutAction, Rect};
use zed_settings::{LoadSource, Settings, Store};
use zed_win::{AwakeMode, KeepAwake, LayoutService, Tray, TrayEvent, Window, screen_info};

mod bindings;

const USAGE: &str = "\
zed — Windows tray host (M0-W)

USAGE:
    zed                       run the tray (message loop)
    zed --selftest            print environment, catalog, settings and probe state
    zed --keep-awake [SECS]   acquire/release an execution-state request (default 5)
    zed --tray-smoke [MS]     create the tray, pump for MS, report events (default 1500)
    zed --layout-smoke [MS]   place our own window through every action and verify
    zed --hotkeys             print the layout shortcuts and exit
    zed --hotkey-pump [ID]    post hotkey ID to our own queue and show what the pump saw
    zed --clipboard [N]      show the newest N clipboard entries (default 10)
    zed --clipboard-clear    drop every unpinned entry
    zed --clipboard-smoke    copy a marker ourselves and prove the listener saw it
    zed --clean URL          strip tracking parameters from a link
    zed --clean-clipboard    clean the link currently on the clipboard, in place
    zed --clean URL          strip tracking parameters from a link
    zed --clean-clipboard    clean the link currently on the clipboard, in place
    zed --settings            print the window-layout options in use
    zed --set KEY VALUE       windowGap|screenGap|marginPercent|sideCycle|autoClean on/off
    zed --help

STATE:
    everything is written under %LOCALAPPDATA%\\zed, or under ZED_DATA_DIR when set
";

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    // Per-monitor DPI before any window exists; otherwise coordinates drift.
    zed_win::init_process();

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
        Some("--clean") => clean_url(args.get(1)),
        Some("--clean-clipboard") => match clean_clipboard() {
            Some(removed) => {
                println!("removed: {}", removed.join(", "));
                0
            }
            None => {
                println!("nothing to remove");
                0
            }
        },
        Some("--settings") => show_settings(),
        Some("--set") => set_setting(args.get(1), args.get(2)),
        Some("--help" | "-h") => {
            println!("{USAGE}");
            0
        }
        Some(other) => {
            eprintln!("unknown argument: {other}\n\n{USAGE}");
            2
        }
    }
}

fn selftest() -> i32 {
    let mut failures = 0;
    println!("zed {}", env!("CARGO_PKG_VERSION"));
    println!(
        "target: {}-{} ({})",
        std::env::consts::ARCH,
        std::env::consts::OS,
        if cfg!(target_env = "gnu") {
            "gnu"
        } else {
            "msvc"
        },
    );

    println!(
        "features: {} in {} groups",
        zed_core::COUNT,
        FeatureGroup::ALL.len()
    );
    for group in FeatureGroup::ALL {
        let count = catalog().filter(|info| info.group == group).count();
        println!("  {:16} {:>2}  {}", group.id(), count, group.title());
    }

    let store = Store::resolve();
    let loaded = store.load();
    let source = match loaded.source {
        LoadSource::Missing => "missing (defaults)",
        LoadSource::File => "file",
        LoadSource::Recovered => "recovered (defaults)",
    };
    println!("data root: {}", store.root().display());
    println!("settings: {source}, {} warning(s)", loaded.warnings.len());
    for warning in &loaded.warnings {
        println!("  ! {warning}");
    }

    match screen_info() {
        Ok(info) => {
            let (_, _, w, h) = info.work_area;
            println!(
                "screen: {} monitor(s), work area {}x{}, uptime {}s",
                info.monitors,
                w,
                h,
                info.uptime_ms / 1000
            );
        }
        Err(err) => {
            failures += 1;
            eprintln!("screen: FAILED ({err})");
        }
    }

    match KeepAwake::probe() {
        Ok(()) => println!("execution state: round-trip ok"),
        Err(err) => {
            failures += 1;
            eprintln!("execution state: FAILED ({err})");
        }
    }

    println!(
        "keep awake default: {:?} minutes, include display: {}",
        loaded.settings.keep_awake.duration_minutes, loaded.settings.keep_awake.include_display
    );

    if failures == 0 {
        println!("selftest: ok");
        0
    } else {
        eprintln!("selftest: {failures} failure(s)");
        1
    }
}

fn keep_awake_demo(seconds: Option<&String>) -> i32 {
    let seconds: u64 = match seconds {
        Some(raw) => match raw.parse() {
            Ok(value) if value > 0 => value,
            _ => {
                eprintln!("expected a positive number of seconds, got {raw:?}");
                return 2;
            }
        },
        None => 5,
    };

    let mut keep_awake = KeepAwake::new();
    match keep_awake.acquire(AwakeMode::SystemAndDisplay) {
        Ok(()) => println!("acquired system+display request for {seconds}s"),
        Err(err) => {
            eprintln!("acquire failed: {err}");
            return 1;
        }
    }

    // A second acquire on the same thread must be harmless.
    if let Err(err) = keep_awake.acquire(AwakeMode::SystemAndDisplay) {
        eprintln!("re-acquire failed: {err}");
    }

    std::thread::sleep(Duration::from_secs(seconds));

    match keep_awake.release() {
        Ok(()) => {
            println!("released; active={}", keep_awake.is_active());
            0
        }
        Err(err) => {
            eprintln!("release failed: {err}");
            1
        }
    }
}

fn tray_smoke(millis: Option<&String>) -> i32 {
    let millis: u64 = match millis {
        Some(raw) => match raw.parse() {
            Ok(value) => value,
            _ => {
                eprintln!("expected milliseconds, got {raw:?}");
                return 2;
            }
        },
        None => 1500,
    };

    let mut tray = match Tray::new("zed — smoke test", false) {
        Ok(tray) => tray,
        Err(err) => {
            eprintln!("tray creation failed: {err}");
            return 1;
        }
    };

    println!("tray created; pumping for {millis}ms (no menu interaction expected)");
    let events = tray.run_for(Duration::from_millis(millis));
    println!("tray events: {events:?}");
    if tray.quit_requested() {
        println!("quit requested during smoke run");
    }
    println!("tray removed");
    0
}

/// Hotkey id for "clean the clipboard in place"; layout actions use 1..=14.
const CLEAN_CLIPBOARD_HOTKEY: u32 = 15;

fn clean_url(url: Option<&String>) -> i32 {
    let Some(url) = url else {
        eprintln!("usage: zed --clean <url>");
        return 2;
    };
    match zed_urlcleaner::clean(url) {
        None => {
            eprintln!("not an http(s) link");
            2
        }
        Some(cleaned) if cleaned.removed.is_empty() => {
            println!("unchanged");
            0
        }
        Some(cleaned) => {
            println!("{}", cleaned.url);
            eprintln!("removed: {}", cleaned.removed.join(", "));
            0
        }
    }
}

/// Clean whatever link is on the clipboard, in place. Returns the removed names
/// when it changed, `None` when there was nothing to do.
fn clean_clipboard() -> Option<Vec<String>> {
    let text = zed_win::clipboard::read_text()?;
    let cleaned = zed_urlcleaner::clean(&text)?;
    if cleaned.removed.is_empty() {
        return None;
    }
    zed_win::clipboard::write_text(&cleaned.url).ok()?;
    Some(cleaned.removed)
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
fn record_clipboard(history: &mut History, auto_clean: bool) -> Option<String> {
    let mut text = zed_win::clipboard::read_text()?;

    if auto_clean
        && let Some(cleaned) = zed_urlcleaner::clean(&text)
        && !cleaned.removed.is_empty()
    {
        match zed_win::clipboard::write_text(&cleaned.url) {
            Ok(()) => {
                println!("cleaned: removed {}", cleaned.removed.join(", "));
                text = cleaned.url;
            }
            Err(err) => eprintln!("cannot rewrite the clipboard: {err}"),
        }
    }

    if history.push(&text, now_secs()) {
        let path = clipboard_path();
        if let Err(err) = history.save(&path) {
            eprintln!("clipboard save failed: {err}");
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
    println!(
        "{} entr(ies) in {}",
        history.len(),
        clipboard_path().display()
    );
    for (index, entry) in history.iter().take(limit).enumerate() {
        let preview: String = entry.text.chars().take(72).collect();
        let preview = preview.replace('\n', " ");
        println!(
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
            println!(
                "cleared {} entr(ies), {} pinned kept",
                before - history.len(),
                history.len()
            );
            0
        }
        Err(err) => {
            eprintln!("cannot save clipboard history: {err}");
            1
        }
    }
}

fn clipboard_smoke(wait_ms: Option<&String>) -> i32 {
    let millis = wait_ms
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(600);

    let mut tray = match Tray::new("zed - clipboard smoke", false) {
        Ok(tray) => tray,
        Err(err) => {
            eprintln!("tray creation failed: {err}");
            return 1;
        }
    };

    let marker = format!("zed clipboard smoke {}", std::process::id());
    if let Err(err) = zed_win::clipboard::write_text(&marker) {
        eprintln!("cannot write the clipboard: {err}");
        return 1;
    }

    let events = tray.run_for(Duration::from_millis(millis));
    let saw_update = events
        .iter()
        .any(|event| matches!(event, TrayEvent::Clipboard));
    let mut history = History::load(&clipboard_path());
    let captured = record_clipboard(&mut history, false);

    // Second half: a link with trackers must arrive clean when auto-clean is on.
    let tracked = "https://www.youtube.com/watch?v=abc&si=share&utm_source=test";
    let expected = "https://www.youtube.com/watch?v=abc";
    let auto_cleaned = zed_win::clipboard::write_text(tracked).is_ok()
        && tray
            .run_for(Duration::from_millis(200))
            .iter()
            .any(|event| matches!(event, TrayEvent::Clipboard))
        && record_clipboard(&mut history, true).as_deref() == Some(expected)
        && zed_win::clipboard::read_text().as_deref() == Some(expected);

    println!("listener event: {saw_update}");
    println!("history captured: {}", captured.is_some());
    println!("auto-clean: {auto_cleaned}");
    println!(
        "newest entry: {:?}",
        history.iter().next().map(|e| e.text.as_str())
    );
    if saw_update && captured.is_some() && auto_cleaned {
        println!("clipboard smoke: ok");
        0
    } else {
        eprintln!("clipboard smoke: failed");
        1
    }
}

fn layout_options(settings: &Settings) -> zed_layout::Options {
    let layout = &settings.window_layout;
    zed_layout::Options {
        window_gap: layout.window_gap,
        screen_gap: layout.screen_gap,
        margin_percent: layout.margin_percent,
    }
}

fn show_settings() -> i32 {
    let store = Store::resolve();
    let loaded = store.load();
    let layout = &loaded.settings.window_layout;
    println!("settings: {}", store.settings_path().display());
    println!("windowGap      {:.0}", layout.window_gap);
    println!("screenGap      {:.0}", layout.screen_gap);
    println!("marginPercent  {:.1}", layout.margin_percent);
    println!("sideCycle      {}", layout.side_repeat_cycles_thirds);
    println!("autoClean      {}", loaded.settings.url_cleaner.auto_clean);
    0
}

fn set_setting(key: Option<&String>, value: Option<&String>) -> i32 {
    let (Some(key), Some(value)) = (key, value) else {
        eprintln!("usage: zed --set windowGap|screenGap|marginPercent|sideCycle|autoClean <value>");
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
                println!("{} = {}", key, value);
                0
            }
            Err(err) => {
                eprintln!("cannot save settings: {err}");
                1
            }
        },
        Err(err) => {
            eprintln!("{err}");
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
                eprintln!("expected a hotkey id, got {raw:?}");
                return 2;
            }
        },
        None => 1,
    };

    let mut tray = match Tray::new("zed — hotkey pump", false) {
        Ok(tray) => tray,
        Err(err) => {
            eprintln!("tray creation failed: {err}");
            return 1;
        }
    };

    if let Err(err) = zed_win::hotkeys::post_hotkey(id) {
        eprintln!("cannot post the hotkey message: {err}");
        return 1;
    }

    let mut seen = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_millis(400);
    while std::time::Instant::now() < deadline && seen.is_empty() {
        seen.extend(tray.run_for(Duration::from_millis(50)));
    }

    println!("pump saw: {seen:?}");
    let ok = seen
        .iter()
        .any(|event| matches!(event, TrayEvent::Hotkey(got) if *got == id));
    if ok {
        println!("hotkey path: ok (id {id})");
        0
    } else {
        eprintln!("hotkey path: no event for id {id}");
        1
    }
}

fn hotkey_list() -> i32 {
    println!("{:<4} {:<24} action", "id", "chord");
    for binding in bindings::BINDINGS {
        println!(
            "{:<4} {:<24} {}",
            binding.id,
            binding.name,
            binding.action.id()
        );
    }
    println!(
        "{:<4} {:<24} clean clipboard link",
        CLEAN_CLIPBOARD_HOTKEY, "Ctrl+Alt+L"
    );
    println!("{} shortcut(s)", bindings::BINDINGS.len() + 1);
    0
}

fn layout_smoke(pause_ms: Option<&String>) -> i32 {
    let pause = pause_ms
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(120);

    let start = Rect::new(120.0, 150.0, 800.0, 500.0);
    let window = match Window::create_own("zed layout smoke", start, true) {
        Ok(window) => window,
        Err(err) => {
            eprintln!("cannot create the test window: {err}");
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
                eprintln!("{:<18} failed: {err}", action.id());
                failures += 1;
                continue;
            }
        };
        let exact = outcome.actual == outcome.requested;
        if !exact {
            failures += 1;
        }
        println!(
            "{:<18} {:<22} {}",
            action.id(),
            fmt_rect(outcome.actual),
            if exact { "ok" } else { "MISMATCH" }
        );
        zed_win::pump_once();
        std::thread::sleep(Duration::from_millis(pause));
    }

    match service.apply_to(window, LayoutAction::Restore) {
        Ok(outcome) if outcome.actual == start => {
            println!("restore            {}", fmt_rect(outcome.actual))
        }
        Ok(outcome) => {
            failures += 1;
            println!("restore            {} MISMATCH", fmt_rect(outcome.actual));
        }
        Err(err) => {
            failures += 1;
            eprintln!("restore failed: {err}");
        }
    }

    let _ = window.destroy_own();
    if failures == 0 {
        println!("layout smoke: ok");
        0
    } else {
        eprintln!("layout smoke: {failures} failure(s)");
        1
    }
}

fn tray_main() -> i32 {
    if zed_win::already_running() {
        eprintln!("another zed instance is already running; it holds the global hotkeys.");
        eprintln!("quit that one (tray menu → Quit, or Ctrl+C its console) and start again.");
        return 3;
    }

    let store = Store::resolve();
    let loaded = store.load();
    let mut settings: Settings = loaded.settings;
    for warning in &loaded.warnings {
        eprintln!("settings: {warning}");
    }
    println!("settings root: {}", store.root().display());
    if loaded.source == LoadSource::Recovered {
        eprintln!("settings were unreadable; running on defaults (file left untouched)");
    }

    let mut keep_awake = KeepAwake::new();
    let start_on = settings.is_enabled(Feature::KeepAwake);
    let mut tray = match Tray::new("zed - Ctrl+Alt+arrows place windows", start_on) {
        Ok(tray) => tray,
        Err(err) => {
            eprintln!("tray creation failed: {err}");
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
            eprintln!("keep awake failed: {err}");
        }
    }

    let mut clipboard = History::load(&clipboard_path());
    let mut layout = LayoutService::with_options(layout_options(&settings));
    layout.set_side_repeat_cycles_thirds(settings.window_layout.side_repeat_cycles_thirds);
    let mut hotkeys = zed_win::hotkeys::Hotkeys::new();
    for binding in bindings::BINDINGS {
        if let Err(err) = hotkeys.register(binding.id, binding.modifiers, binding.key) {
            eprintln!("hotkey {} unavailable: {err}", binding.name);
        }
    }
    if let Err(err) = hotkeys.register(
        CLEAN_CLIPBOARD_HOTKEY,
        zed_win::hotkeys::CTRL | zed_win::hotkeys::ALT,
        zed_win::hotkeys::KEY_L,
    ) {
        eprintln!("hotkey Ctrl+Alt+L unavailable: {err}");
    }
    println!(
        "hotkeys: {} of {} registered",
        hotkeys.len(),
        bindings::BINDINGS.len() + 1
    );
    if hotkeys.len() < bindings::BINDINGS.len() {
        println!(
            "  {} chord(s) are owned by another program; the rest work normally.",
            bindings::BINDINGS.len() - hotkeys.len()
        );
    }
    println!("tray ready.");
    println!("  icon:     notification area, bottom-right of the taskbar (under ^ if hidden)");
    println!("  menu:     right-click it for Keep awake / Clean clipboard link / Quit");
    println!("  test it:  focus any normal window, press Ctrl+Alt+Left, watch this console");

    tray.run_with(|event| match event {
        TrayEvent::Hotkey(id) if id == CLEAN_CLIPBOARD_HOTKEY => match clean_clipboard() {
            Some(removed) => println!("clipboard clean: removed {}", removed.join(", ")),
            None => println!("clipboard clean: nothing to remove"),
        },
        TrayEvent::Hotkey(id) => {
            let Some(action) = bindings::action_for(id) else {
                return;
            };
            match layout.apply_foreground(action) {
                Ok(Some(outcome)) => {
                    println!("{:<18} -> {}", action.id(), fmt_rect(outcome.actual))
                }
                Ok(None) => println!(
                    "{:<18} -> no eligible window (foreground must be visible, resizable, not zed)",
                    action.id()
                ),
                Err(err) => eprintln!("{:<18} failed: {err}", action.id()),
            }
        }
        TrayEvent::ToggleKeepAwake => {
            let on = !keep_awake.is_active();
            if on {
                let mode = if settings.keep_awake.include_display {
                    AwakeMode::SystemAndDisplay
                } else {
                    AwakeMode::System
                };
                if let Err(err) = keep_awake.acquire(mode) {
                    eprintln!("keep awake failed: {err}");
                }
            } else if let Err(err) = keep_awake.release() {
                eprintln!("keep awake release failed: {err}");
            }
            settings.set_enabled(Feature::KeepAwake, keep_awake.is_active());
            if let Err(err) = store.save(&settings) {
                eprintln!("settings save failed: {err}");
            }
            println!(
                "keep awake: {}",
                if keep_awake.is_active() { "on" } else { "off" }
            );
        }
        TrayEvent::Clipboard => {
            if record_clipboard(&mut clipboard, settings.url_cleaner.auto_clean).is_some() {
                println!("clipboard: {} entr(ies)", clipboard.len());
            }
        }
        TrayEvent::CleanClipboard => match clean_clipboard() {
            Some(removed) => println!("clipboard clean: removed {}", removed.join(", ")),
            None => println!("clipboard clean: nothing to remove"),
        },
        TrayEvent::Quit => {}
    });

    let _ = keep_awake.release();
    println!("bye");
    0
}
