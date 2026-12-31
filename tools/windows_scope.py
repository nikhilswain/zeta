#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate the Windows port scope listing.

safety-allow: this file only writes documentation; registry paths it names are
quoted from upstream behaviour, never executed.

Reads the upstream feature catalog (the single source of truth for feature
identity) and joins it with a hand-curated Windows verdict table, producing:

  analysis/generated/windows-scope.md    human listing, grouped like the hub
  analysis/generated/windows-scope.json  machine listing for planning tools

The script fails loudly when upstream adds or renames a feature, so the listing
cannot silently drift from the catalog.

Verdict vocabulary
  native  Win32/WinRT gives the same behaviour with a public API
  adapt   the feature ships, but with a different mechanism or reduced scope
  drop    no meaningful Windows analogue (macOS-only surface)

Tier vocabulary (risk-sorted, not a schedule promise)
  now      no low-level hook, no screen capture: buildable in the first days
  week1    one hook/audio/window subsystem, still small
  later    large subsystem (capture, media, search, capture editors)
  drop     not ported
"""

from __future__ import annotations

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CATALOG = ROOT / "upstream" / "Sources" / "Vorssaint" / "Core" / "FeatureCatalog.swift"
OUT_MD = ROOT / "analysis" / "generated" / "windows-scope.md"
OUT_JSON = ROOT / "analysis" / "generated" / "windows-scope.json"
OUT_RS = ROOT / "crates" / "core" / "src" / "windows_generated.rs"

# Comment in FeatureCatalog.swift -> (group key, group title)
GROUPS = [
    ("// Windows and Dock", "windowsDock", "Windows and Dock"),
    ("// Mouse and keyboard", "mouseKeyboard", "Mouse and keyboard"),
    ("// Clipboard and files", "clipboardFiles", "Clipboard, files and links"),
    ("// Sound", "sound", "Sound"),
    ("// Energy and display", "energyDisplay", "Energy and display"),
    ("// Tools", "tools", "Everyday tools"),
    ("// Dynamic Island", "dynamicIsland", "Dynamic Island"),
    ("// System monitor", "monitor", "Monitor"),
]

# feature: (verdict, tier, effort, windows api, rust crate, note)
# effort: S <= 1 day, M 2-5 days, L 1-3 weeks, XL multi-week/月
VERDICTS = {
    # --- Windows and Dock ---------------------------------------------------
    "switcher": (
        "adapt", "week1", "L",
        "EnumWindows + GetWindowTextW + DwmGetWindowAttribute + SetForegroundWindow; "
        "WH_KEYBOARD_LL for the chord; Windows.Graphics.Capture for thumbnails",
        "windows, image",
        "Explorer owns Alt+Tab; ship as an explicit hotkey (or opt-in rebind) instead of "
        "a native takeover. List mode first, thumbnails later.",
    ),
    "dockPreview": (
        "drop", "drop", "-",
        "-", "-",
        "No Dock. Taskbar thumbnail hover is already system-provided and Explorer-owned.",
    ),
    "dockClick": (
        "drop", "drop", "-",
        "-", "-",
        "Taskbar clicks belong to Explorer; hooking them is unsupported and fragile.",
    ),
    "windowMaximizer": (
        "adapt", "week1", "S",
        "MonitorFromWindow + GetMonitorInfoW work area + SetWindowPos + a frame journal",
        "windows",
        "Windows already has Win+Up; keep only 'fill the work area, remember and restore "
        "the previous frame' as the distinct behaviour.",
    ),
    "windowLayout": (
        "native", "week1", "L",
        "RegisterHotKey/WM_HOTKEY + SET_WINDOW_POS + per-monitor work areas + "
        "GetDpiForWindow",
        "windows",
        "Best port target in the repo: WindowLayoutSupport's 41 actions are pure frame "
        "math. Per-monitor DPI replaces the AppKit/CG origin flip.",
    ),
    "autoQuit": (
        "adapt", "week1", "M",
        "EnumWindows + SetWinEventHook(EVENT_OBJECT_DESTROY/SHOW/HIDE) + WM_CLOSE",
        "windows",
        "No AX. 'Zero visible top-level windows' is computable; quitting uses WM_CLOSE "
        "so unsaved-changes prompts still appear.",
    ),
    "spacesOrder": (
        "drop", "drop", "-",
        "-", "-",
        "Virtual desktop order and the MRU setting are private shell state; "
        "IVirtualDesktopManager only reports membership.",
    ),
    # --- Mouse and keyboard -------------------------------------------------
    "scrollInverter": (
        "native", "week1", "S",
        "SetWindowsHookExW(WH_MOUSE_LL) + MouseData/orientation rewrite",
        "windows",
        "Same shape as upstream: rewrite the event, suppress our own synthetic events "
        "with the extra-info tag.",
    ),
    "scrollHorizontal": (
        "native", "week1", "S",
        "WH_MOUSE_LL + GetAsyncKeyState for the modifier",
        "windows",
        "Share the inverter's hook thread; one hook, many rules.",
    ),
    "scrollZoom": (
        "adapt", "week1", "M",
        "WH_MOUSE_LL + SendInput(Ctrl+wheel)",
        "windows",
        "No native pinch target: inject Ctrl+wheel, which apps already treat as zoom.",
    ),
    "smoothScroll": (
        "adapt", "week1", "M",
        "WH_MOUSE_LL + timer-driven SendInput frames (MOUSEEVENTF_WHEEL/HWHEEL)",
        "windows",
        "Feasible, but injection granularity is coarser than CGEvent; cap the frame rate "
        "and tag synthetics or the hook re-enters.",
    ),
    "linearScroll": (
        "native", "week1", "S",
        "WH_MOUSE_LL + SystemParametersInfoW(SPI_GETWHEELSCROLLLINES)",
        "windows",
        "Normalise each notch to a fixed delta; same hook as the inverter.",
    ),
    "mouseAcceleration": (
        "adapt", "week1", "S",
        "SystemParametersInfoW(SPI_GET/SETMOUSESPEED) + registry MouseThreshold1/2, "
        "MouseSpeed",
        "windows, winreg",
        "Global, not per-device: Windows has no supported per-device pointer path. "
        "Keep the restore journal.",
    ),
    "mouseNavigation": (
        "native", "week1", "S",
        "WH_MOUSE_LL (XBUTTON1/2) + SendInput(Alt+Left/Alt+Right)",
        "windows",
        "Most Windows apps honour Alt+Left/Right; keep the per-app override list.",
    ),
    "mouseButtonShortcuts": (
        "native", "week1", "M",
        "WH_MOUSE_LL + SendInput keyboard events; per-app rules by executable path",
        "windows",
        "Same model as upstream minus Spaces/Mission Control triggers.",
    ),
    "middleClick": (
        "adapt", "week1", "M",
        "Precision touchpad: OS settings only; WH_MOUSE_LL for real middle-button and "
        "raw HID for extra devices",
        "windows",
        "Three-finger tap is owned by the touchpad driver; a tap-to-middle tool cannot "
        "see it. Keep for mouse hardware only.",
    ),
    "mouseClickDebounce": (
        "native", "week1", "S",
        "WH_MOUSE_LL with a bounded state machine",
        "windows",
        "Pure decision logic ports directly from MouseClickDebounceSupport.",
    ),
    "keyboardDebounce": (
        "native", "week1", "S",
        "WH_KEYBOARD_LL + scan-code comparison, autorepeat untouched",
        "windows",
        "Filter on scan code + timestamp; never delay the first key.",
    ),
    "textSnippets": (
        "native", "week1", "M",
        "WH_KEYBOARD_LL trigger buffer + SendInput(KEYEVENTF_UNICODE) or clipboard paste",
        "windows",
        "Main hazard is IME composition; suspend expansion while an IME is open "
        "(ImmGetContext).",
    ),
    "superKey": (
        "adapt", "later", "M",
        "Caps Lock -> scancode map in HKLM registry (needs reboot) or hook-level remap",
        "winreg, windows",
        "Upstream uses hidutil; the registry path is a system mutation with a reboot. "
        "Hook-only remap avoids the reboot but loses login-screen behaviour.",
    ),
    "quitWindowProtection": (
        "drop", "drop", "-",
        "-", "-",
        "⌘Q/⌘W do not exist; Alt+F4 is the shell's. Per-app confirm-on-close would mean "
        "injecting into other processes.",
    ),
    "focusFollowsMouse": (
        "adapt", "week1", "M",
        "WH_MOUSE_LL + WindowFromPoint + SetForegroundWindow with a dwell timer",
        "windows",
        "Windows blocks foreground steals unless the caller owns the foreground or got "
        "input; the dwell timer normally satisfies this, but expect refusals.",
    ),
    # --- Clipboard, files and links -----------------------------------------
    "clipboardHistory": (
        "native", "week1", "M",
        "AddClipboardFormatListener + WM_CLIPBOARDUPDATE + CF_UNICODETEXT/CF_DIB",
        "windows, arboard, image",
        "Win+V exists (25 items, no search/pins/per-app rules). Compete on search, pins, "
        "images and snippet integration, not on raw capture.",
    ),
    "pastePlain": (
        "native", "week1", "S",
        "OpenClipboard strip to CF_UNICODETEXT + SendInput(Ctrl+V) + restore",
        "windows, arboard",
        "Ctrl+Shift+V is already common; keep as a universal shortcut with restore.",
    ),
    "finderCutPaste": (
        "drop", "drop", "-",
        "-", "-",
        "Explorer already does Ctrl+X/Ctrl+V including move semantics.",
    ),
    "finderRename": (
        "drop", "drop", "-",
        "-", "-",
        "Explorer F2 exists; no hook needed.",
    ),
    "shelf": (
        "native", "week1", "M",
        "Topmost borderless window + IDropTarget/WM_DROPFILES + private file store",
        "windows, winreg",
        "Payload model and limits (200 leaves, depth 4) port as pure code.",
    ),
    "urlCleaner": (
        "native", "now", "S",
        "Clipboard listener only; cleaning rules are pure",
        "windows",
        "Cheapest real feature in the whole catalog: ~1 file of rules + one poll/listener.",
    ),
    "diskImageInstaller": (
        "drop", "drop", "-",
        "-", "-",
        "No DMG. ISO mounting is already Explorer's.",
    ),
    # --- Sound ---------------------------------------------------------------
    "mixer": (
        "adapt", "week1", "L",
        "WASAPI: IMMDeviceEnumerator + IAudioSessionManager2 + IAudioSessionControl2 + "
        "ISimpleAudioVolume",
        "windows",
        "Per-app volume and mute come free; the >100% boost needs a DSP/APO or a virtual "
        "device, which is a separate project. Ship 0-100% first.",
    ),
    "soundOutputSwitcher": (
        "adapt", "week1", "M",
        "IMMDeviceEnumerator + IPolicyConfig(undocumented) or the newer audio policy API",
        "windows",
        "Changing the default endpoint has no public API; every tool uses the private "
        "IPolicyConfig. Probe and degrade.",
    ),
    "audioPriority": (
        "adapt", "later", "M",
        "IMMNotificationClient + the same default-endpoint path",
        "windows",
        "Pure priority-list rules port; the switch itself inherits the private-API risk.",
    ),
    "micMute": (
        "native", "week1", "S",
        "IAudioEndpointVolume on the capture endpoint + IAudioEndpointVolumeCallback",
        "windows",
        "Small and reliable; the OS mute is real, unlike the upstream caveat.",
    ),
    "musicBlock": (
        "drop", "drop", "-",
        "-", "-",
        "Blocks a macOS Music launch quirk; nothing equivalent.",
    ),
    # --- Energy and display --------------------------------------------------
    "keepAwake": (
        "native", "now", "S",
        "SetThreadExecutionState(ES_CONTINUOUS|ES_SYSTEM_REQUIRED|ES_DISPLAY_REQUIRED)",
        "windows",
        "First feature to ship: ~150 lines, no permissions, immediately demoable, and the "
        "release on drop is the acceptance test. Lid policy needs powercfg + admin.",
    ),
    "brightness": (
        "adapt", "week1", "L",
        "WmiMonitorBrightnessMethods (internal panels) + dxva2 Get/SetMonitorBrightness "
        "(DDC/CI external)",
        "windows",
        "Two paths, both flaky per monitor; keep the restore journal and software-dim "
        "fallback exactly as upstream.",
    ),
    "extraBrightness": (
        "drop", "drop", "-",
        "-", "-",
        "XDR headroom is Apple display hardware.",
    ),
    "bluetoothSleep": (
        "drop", "drop", "-",
        "-", "-",
        "Windows radio management is driver-owned; no supported toggle-on-sleep path.",
    ),
    # --- Everyday tools ------------------------------------------------------
    "quickLauncher": (
        "native", "week1", "M",
        "Borderless topmost window + RegisterHotKey + Win32 app index",
        "windows",
        "Panel is simple; the work is the app/file index and fuzzy ranking (pure).",
    ),
    "quickToggles": (
        "adapt", "week1", "M",
        "registry AppsUseLightTheme, SHEmptyRecycleBinW, LockWorkStation, "
        "Volume mount/eject, ShowWindow(SW_HIDE) on the shell desktop",
        "windows, winreg",
        "Appearance, empty recycle bin, lock, eject are clean. 'Hide desktop icons' needs "
        "the shell's view handle - fragile, gate it.",
    ),
    "quitApps": (
        "native", "now", "S",
        "EnumWindows -> pid set; WM_CLOSE, then TerminateProcess on confirm",
        "windows",
        "Reads like Task Manager's Processes tab; ~1 screen of code.",
    ),
    "colorPicker": (
        "adapt", "week1", "S",
        "Magnifier window + GetPixel or Windows.Graphics.Capture + DwmGetWindowAttribute",
        "windows",
        "PowerToys ships this; only port if bundled with the rest of the suite.",
    ),
    "screenOCR": (
        "adapt", "week1", "M",
        "Windows.Media.Ocr (offline, WinRT) + selection overlay",
        "windows",
        "Good WinRT path, no model download. Overlay is the real work.",
    ),
    "cleaningMode": (
        "adapt", "week1", "S",
        "WH_KEYBOARD_LL that swallows all keys except the unlock chord",
        "windows",
        "Trivial with the hook thread already present.",
    ),
    "mediaTools": (
        "adapt", "later", "L",
        "Bundled ffmpeg sidecar + image crate; no AVFoundation",
        "ffmpeg sidecar, image",
        "Behaviour ports, engine does not. Ship ffmpeg as a pinned, checksummed binary.",
    ),
    "cleaner": (
        "adapt", "later", "M",
        "%TEMP%, %LOCALAPPDATA% caches, Recycle Bin, browser caches; review-every-path "
        "UI preserved",
        "windows",
        "The review-before-delete model is the differentiator (BleachBit is the bar).",
    ),
    "uninstaller": (
        "adapt", "later", "M",
        "HKLM/HKCU Uninstall keys + IFileOperation/Recycle Bin + leftover matching in "
        "%APPDATA%/%LOCALAPPDATA%/%PROGRAMDATA%",
        "winreg, windows",
        "High value on Windows; the leftover matcher is portable pure logic.",
    ),
    "homebrew": (
        "adapt", "week1", "M",
        "winget CLI (--output json) + package manager detection; also scoop/choco",
        "windows",
        "Same product slot, different backend. Streaming JSON is easier than brew's.",
    ),
    "appUpdates": (
        "adapt", "later", "M",
        "winget upgrade list + Store app update APIs + own feed",
        "windows",
        "Drop App Store lookups; keep the unified list and per-source update rules.",
    ),
    "screenshot": (
        "adapt", "later", "L",
        "Windows.Graphics.Capture or BitBlt + selection overlay + own editor",
        "windows, image",
        "Capture is easy, the editor (annotation/crop/redact/pin) is the 20k-line part. "
        "Ship area capture + copy/save first.",
    ),
    "cameraPreview": (
        "adapt", "later", "M",
        "Windows.Media.Capture MediaCapture + D3D interop",
        "windows",
        "Floating mirror only; no island host on Windows.",
    ),
    "radialMenu": (
        "native", "later", "M",
        "Layered topmost window + WH_MOUSE_LL trigger + SendInput actions",
        "windows",
        "Pure geometry/hit-testing ports; rendering is custom either way.",
    ),
    "scratchpad": (
        "native", "now", "S",
        "Borderless window + %APPDATA% JSON store; Markdown render is pure Rust",
        "windows, pulldown-cmark",
        "No OS dependency at all: it can be built and tested before the tray exists.",
    ),
    "commandBar": (
        "adapt", "later", "L",
        "Start Menu .lnk index + EnumWindows + Windows Search/Everything SDK + pure "
        "math/units",
        "windows, everything-sdk (optional)",
        "The 20-file macOS version is mostly AX menu extraction; on Windows the menu path "
        "is UIAutomation and the file path needs an index provider.",
    ),
    "screenRecorder": (
        "adapt", "later", "XL",
        "Windows.Graphics.Capture + Media Foundation sink writer + WASAPI loopback + "
        "own editor",
        "windows",
        "Monthly-scale. WASAPI loopback is actually easier than macOS process taps; the "
        "editor and export pipeline are not.",
    ),
    "wallpaper": (
        "native", "now", "S",
        "IDesktopWallpaper (Windows 8+) per-monitor set + thumbnail cache",
        "windows, image",
        "Clean API, no elevation. Local image library only; no Apple stills.",
    ),
    "killProcess": (
        "native", "now", "S",
        "CreateToolhelp32Snapshot/EnumProcesses + OpenProcess + TerminateProcess + tree "
        "walk by parent pid",
        "windows",
        "Beta-flag like upstream. Task Manager parity plus kill-tree is easy.",
    ),
    "portManager": (
        "native", "now", "S",
        "GetExtendedTcpTable/GetExtendedUdpTable + pid map + kill",
        "windows",
        "iphlpapi gives more than lsof did; the table UI is the only work.",
    ),
    # --- Dynamic Island ------------------------------------------------------
    "notch": (
        "adapt", "later", "L",
        "Layered topmost window, no notch: a top-centre pill with monitor-aware geometry",
        "windows",
        "No hardware notch and no Mission Control. Keep only if a floating widget is part "
        "of the Windows product; it is not a parity item.",
    ),
    "notchCalendar": (
        "adapt", "later", "M",
        "Windows.ApplicationModel.Appointments or ICS/CalDAV",
        "windows",
        "WinRT calendar store exists but is awkward; ICS import is the boring option.",
    ),
    "notchNotifications": (
        "adapt", "later", "M",
        "Windows.UI.Notifications.UserNotificationListener (user consent) + toast "
        "activation",
        "windows",
        "Works, but requires an explicit user grant in Settings; mirroring a banner is "
        "allowed, acting on it is limited.",
    ),
    "notchGestures": (
        "native", "later", "S",
        "Pointer messages on the widget window",
        "windows",
        "Pure state machine; ships whenever the widget ships.",
    ),
    "notchTimer": (
        "native", "now", "S",
        "Pure timer state + toast/notification",
        "windows",
        "Standalone tool candidate: useful without the island.",
    ),
    "notchAccessories": (
        "adapt", "later", "M",
        "Windows.Devices.Enumeration + GATT battery service",
        "windows",
        "Bluetooth battery is per-device and inconsistent; degrade quietly.",
    ),
    "notchLyrics": (
        "adapt", "later", "M",
        "LRCLIB/MusicBrainz over HTTPS + SMTC for position",
        "reqwest, windows",
        "Service is OS-neutral; the player bridge is Windows.Media.Control (SMTC), which "
        "is cleaner than MediaRemote.",
    ),
    "notchQueue": (
        "adapt", "later", "M",
        "Windows.Media.Control GlobalSystemMediaTransportControlsSession",
        "windows",
        "Metadata and position are public; the queue usually is not.",
    ),
    "notchLiveEqualizer": (
        "adapt", "later", "M",
        "WASAPI loopback capture + own FFT",
        "windows, rustfft",
        "Loopback removes the macOS process-tap permission problem entirely.",
    ),
    "notchDownloads": (
        "native", "later", "S",
        "ReadDirectoryChangesW or notify crate on the Downloads known folder",
        "windows, notify",
        "No security-scoped bookmarks needed; simpler than upstream.",
    ),
    "notchAgents": (
        "native", "week1", "M",
        "Pure parsers over %USERPROFILE%\\.claude, \\.codex, \\.copilot, opencode db",
        "serde, rusqlite",
        "Runs identically on Windows and is independent of every macOS API. Strong "
        "early slice: real user value, zero platform risk.",
    ),
    "notchWatch": (
        "adapt", "later", "M",
        "Periodic region capture + perceptual diff + toast",
        "windows, image",
        "Cheap once capture exists; skip before then.",
    ),
    "notchMascot": (
        "drop", "drop", "-",
        "-", "-",
        "Cosmetic island companion; no host, no point.",
    ),
    # --- Monitor -------------------------------------------------------------
    "monitorCPU": (
        "native", "now", "S",
        "GetSystemTimes per core via NtQuerySystemInformation, or PDH counters",
        "windows, sysinfo",
        "Temperature has no public source; drop it or read vendor WMI behind a probe.",
    ),
    "monitorGPU": (
        "adapt", "week1", "M",
        "PDH '\\GPU Engine(*)\\Utilization Percentage' + DXGI adapter memory",
        "windows",
        "No IOKit analogue; PDH aggregates per-engine, which needs its own sampler.",
    ),
    "monitorMemory": (
        "native", "now", "S",
        "GlobalMemoryStatusEx + PDH memory counters",
        "windows, sysinfo",
        "No 'memory pressure' metric; show commit charge and page file instead.",
    ),
    "monitorNetwork": (
        "native", "now", "S",
        "GetIfTable2 + GetIpStatisticsEx + GetAdaptersAddresses (local IP)",
        "windows",
        "Session totals and rate math are pure and port unchanged.",
    ),
    "monitorDisk": (
        "native", "now", "S",
        "GetDiskFreeSpaceExW + PDH PhysicalDisk counters + GetVolumeInformationW",
        "windows",
        "Health needs WMI/MSFT_PhysicalDisk; keep it behind a probe.",
    ),
    "monitorPower": (
        "native", "now", "S",
        "GetSystemPowerStatus + Win32_Battery/BatteryStatus WMI for health",
        "windows",
        "Adapters and time-remaining are covered; battery temperature is vendor WMI.",
    ),
    "connectedDevices": (
        "adapt", "later", "M",
        "SetupAPI/CfgMgr32 enumeration + Windows.Devices for Bluetooth",
        "windows",
        "USB tree is easy, battery levels are per-device vendor data.",
    ),
    "fanControl": (
        "drop", "drop", "-",
        "-", "-",
        "Needs per-vendor embedded-controller access and a signed kernel driver on modern "
        "Windows. Out of scope for a user-mode app.",
    ),
    # --- Zeta's own ----------------------------------------------------------
    "monitorFocus": (
        "native", "week1", "M",
        "MonitorFromWindow, SetForegroundWindow and optional UI Automation",
        "windows",
        "Switch keyboard focus between displays without moving the pointer.",
    ),
    "batteryTracker": (
        "native", "week1", "M",
        "GetSystemPowerStatus and device battery properties",
        "windows",
        "Show supported battery levels and charge alerts on the Island.",
    ),
    "windowPicker": (
        "native", "week1", "M",
        "EnumWindows, MonitorFromWindow and SetForegroundWindow",
        "windows",
        "Find open windows by title, program or display and switch to one.",
    ),
    "screenTime": (
        "native", "week1", "M",
        "GetForegroundWindow + QueryFullProcessImageNameW + GetLastInputInfo, sampled",
        "windows",
        "Not in upstream. Which app was in front for how long, kept per day on this PC.",
    ),
}

# Features upstream does not have: (feature, group key). They come after the
# upstream ones, so the upstream order never shifts.
OWN = [
    ("screenTime", "tools"),
    ("monitorFocus", "windowsDock"),
    ("batteryTracker", "monitor"),
    ("windowPicker", "tools"),
]


def parse_catalog() -> list[tuple[str, str, str]]:
    """Return [(feature, group_key, group_title)] in declaration order."""
    text = CATALOG.read_text(encoding="utf-8")
    body = text.split("enum AppFeature: String, CaseIterable {", 1)[1].split("\n}", 1)[0]

    order: list[tuple[str, str]] = []
    current: tuple[str, str] | None = None
    lines = body.splitlines()
    i = 0
    while i < len(lines):
        raw = lines[i].strip()
        for marker, key, title in GROUPS:
            if raw.startswith(marker):
                current = (key, title)
                break

        code = lines[i].split("//", 1)[0].strip()
        i += 1
        if not code.startswith("case "):
            continue
        if current is None:
            raise SystemExit(f"case outside a known group: {code}")

        # A case list may wrap over several lines; keep reading while it ends
        # with a comma and the next line is not a new declaration.
        chunk = code[len("case "):].rstrip()
        while chunk.endswith(",") and i < len(lines):
            nxt = lines[i].split("//", 1)[0].strip()
            i += 1
            if not nxt:
                continue
            chunk = f"{chunk} {nxt}".strip()
        for name in chunk.rstrip(",").split(","):
            name = name.strip()
            if name:
                order.append((name, *current))
    titles = {key: title for _, key, title in GROUPS}
    for name, key in OWN:
        order.append((name, key, titles[key]))
    return order


def main() -> int:
    catalog = parse_catalog()

    missing = [f for f, _, _ in catalog if f not in VERDICTS]
    stale = [f for f in VERDICTS if f not in {c[0] for c in catalog}]
    if missing or stale:
        print("verdict table out of sync with FeatureCatalog.swift", file=sys.stderr)
        for f in missing:
            print(f"  missing verdict: {f}", file=sys.stderr)
        for f in stale:
            print(f"  unknown feature: {f}", file=sys.stderr)
        return 1

    rows = []
    for feature, group_key, group_title in catalog:
        verdict, tier, effort, api, crate, note = VERDICTS[feature]
        rows.append({
            "feature": feature,
            "group": group_key,
            "groupTitle": group_title,
            "verdict": verdict,
            "tier": tier,
            "effort": effort,
            "windowsApi": api,
            "crate": crate,
            "note": note,
        })

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(
        json.dumps(
            {
                "source": "upstream/Sources/Vorssaint/Core/FeatureCatalog.swift",
                "counts": {
                    "total": len(rows),
                    "verdict": _count(rows, "verdict"),
                    "tier": _count(rows, "tier"),
                    "effort": _count(rows, "effort"),
                },
                "features": rows,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    lines = [
        "# Windows port scope (generated)",
        "",
        "Generated by `python tools/windows_scope.py` from",
        "`upstream/Sources/Vorssaint/Core/FeatureCatalog.swift`. Edit verdicts in the",
        "script, never here.",
        "",
        f"- features: **{len(rows)}**",
        f"- verdicts: {_fmt(_count(rows, 'verdict'))}",
        f"- tiers: {_fmt(_count(rows, 'tier'))}",
        "",
    ]
    for _, key, title in GROUPS:
        group_rows = [r for r in rows if r["group"] == key]
        now = [r["feature"] for r in group_rows if r["tier"] == "now"]
        lines += [
            f"## {title} ({len(group_rows)})",
            "",
            "| Feature | Verdict | Tier | Effort | Windows API | Notes |",
            "|---|---|---|---|---|---|",
        ]
        for r in group_rows:
            lines.append(
                f"| `{r['feature']}` | {r['verdict']} | {r['tier']} | {r['effort']} | "
                f"{_cell(r['windowsApi'])} | {_cell(r['note'])} |"
            )
        lines.append("")
        if now:
            lines.append(f"Buildable now: {', '.join('`' + f + '`' for f in now)}")
            lines.append("")

    OUT_MD.write_text("\n".join(lines), encoding="utf-8")
    write_rust(rows)
    print(f"{len(rows)} features -> {OUT_MD.relative_to(ROOT)}")
    print(f"verdicts: {_fmt(_count(rows, 'verdict'))}")
    print(f"tiers:    {_fmt(_count(rows, 'tier'))}")
    return 0


def write_rust(rows: list[dict]) -> None:
    """Emit the verdicts as a Rust table; the output is already rustfmt-clean."""
    variant = {"native": "Native", "adapt": "Adapt", "drop": "Drop"}
    out = [
        "// @generated by tools/windows_scope.py — do not edit\n",
        "\n",
        "use crate::Feature;\n",
        "\n",
        "/// How well a feature maps onto Windows.\n",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n",
        "pub enum WindowsSupport {\n",
        "    Native,\n",
        "    Adapt,\n",
        "    Drop,\n",
        "}\n",
        "\n",
        "pub fn windows_support(feature: Feature) -> WindowsSupport {\n",
        "    match feature {\n",
    ]
    for r in rows:
        name = r["feature"][:1].upper() + r["feature"][1:]
        out.append(f"        Feature::{name} => WindowsSupport::{variant[r['verdict']]},\n")
    out += ["    }\n", "}\n"]
    OUT_RS.write_text("".join(out), encoding="utf-8", newline="\n")


def _cell(text: str) -> str:
    """Keep table cells on one row even when the API name contains a pipe."""
    return text.replace("|", "\\|").replace("\n", " ")


def _count(rows: list[dict], field: str) -> dict[str, int]:
    counts: dict[str, int] = {}
    for r in rows:
        counts[r[field]] = counts.get(r[field], 0) + 1
    return dict(sorted(counts.items()))


def _fmt(counts: dict[str, int]) -> str:
    return ", ".join(f"{k} {v}" for k, v in counts.items())


if __name__ == "__main__":
    raise SystemExit(main())
