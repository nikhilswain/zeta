#!/usr/bin/env python3
"""Static inventory of the upstream Swift sources.

Produces analysis/generated/*.json and *.md. Read-only: never edits upstream/.
"""
from __future__ import annotations

import json
import re
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "upstream" / "Sources"
OUT = ROOT / "analysis" / "generated"
OUT.mkdir(parents=True, exist_ok=True)

TYPE_RE = re.compile(
    r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*"
    r"(?:public\s+|private\s+|fileprivate\s+|internal\s+|final\s+|open\s+|indirect\s+)*"
    r"(class|struct|enum|protocol|actor)\s+(\w+)"
)
EXT_RE = re.compile(r"^\s*(?:@\w+\s+)*extension\s+([\w.]+)")
FUNC_RE = re.compile(
    r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*"
    r"(?:(?:public|private|fileprivate|internal|open|static|class|final|mutating|nonisolated|"
    r"@discardableResult|@objc|@MainActor|override|required|convenience)\s+)*"
    r"func\s+(\w+)"
)
IMPORT_RE = re.compile(r"^import\s+(\w+)")
SHELL_RE = re.compile(r'(?:Shell\.run|runProcess|BoundedProcessRunner\.run)\(\s*"([^"]+)"')
PATH_RE = re.compile(r'"(/(?:usr/)?(?:bin|sbin|opt|System|Library)/[^"\s]+)"')
OSASCRIPT_RE = re.compile(r'osascript|NSAppleScript|OSAScript')
SQL_RE = re.compile(r'sqlite3|SQLite3|import SQLite')
APIS = {
    "CGEvent tap / input synthesis": r"CGEventTap|CGEvent\(|CGEventPost|CGEventSource|eventTap",
    "Accessibility (AXUIElement)": r"AXUIElement|AXIsProcessTrusted|AXObserver|AXUIElementCopy",
    "ScreenCaptureKit": r"SCShareableContent|SCStream|SCScreenshotManager|SCContentFilter",
    "CoreGraphics window/display capture": r"CGWindowListCopyWindowInfo|CGDisplayCreateImage|CGWindowListCreateImage",
    "CoreAudio / AudioUnit": r"AudioObjectGetPropertyData|AudioObjectSetPropertyData|kAudioObject|AudioUnit|AudioDevice|AudioHardware",
    "AVFoundation capture/export": r"\bAVCapture|\bAVAsset|\bAVAssetWriter|\bAVAssetReader|\bAVAssetExportSession|\bAVAudioEngine",
    "Vision OCR": r"VNRecognizeTextRequest|\bVNImageRequestHandler|VNDetectBarcodesRequest",
    "ImageIO / CoreImage / Metal": r"CGImageDestination|CGImageSource|CIContext|MTLDevice|MTKView",
    "IOKit / SMC / HID": r"IOServiceOpen|IOConnectCall|IOHID|IOKit|IOPMAssertion|SMC",
    "Carbon hotkeys / TIS": r"RegisterEventHotKey|EventHotKey|TISCopyCurrent|Carbon\.HotKey",
    "Apple Events / Automation": r"NSAppleScript|OSAScript|AEDeterminePermissionToAutomateTarget|NSAppleEventDescriptor|AECreateDesc",
    "NSWorkspace / running apps": r"NSWorkspace|NSRunningApplication|NSApplication",
    "FSEvents / file watching": r"FSEventStream|DispatchSource\.makeFileSystemSource|DispatchSourceFileSystemObject|NSFilePresenter",
    "SQLite / persistence": r"sqlite3|SQLite3|import SQLite",
    "Keychain / Security": r"SecItem|SecKeychain|Security\.framework|import Security",
    "Network.framework / URLSession": r"URLSession|NWConnection|NWListener|import Network",
    "EventKit / notifications": r"EKEventStore|UNUserNotificationCenter|import EventKit",
    "Pasteboard": r"NSPasteboard",
    "Status bar / AppKit UI": r"NSStatusBar|NSStatusItem|NSPopover|NSPanel|NSWindow|NSMenu",
    "SwiftUI": r"import SwiftUI|SwiftUI\.",
    "ServiceManagement / launchd": r"SMAppService|SMJobBless|launchctl|NSXPC",
    "DiskArbitration / disks": r"DADisk|DiskArbitration|diskutil|hdiutil",
    "Bluetooth": r"IOBluetooth|CoreBluetooth|CBCentralManager",
    "Power / IOKit power sources": r"IOPSCopyPowerSourcesInfo|IOPSGetPowerSourceDescription|pmset|caffeinate",
    "libproc / sysctl": r"proc_pidinfo|proc_pidpath|sysctl|host_statistics",
    "SMC temperature/fan": r"SMCKit|SMCParamStruct|kSMC",
    "Shell / subprocess": r"Process\(\)|Process\(|Shell\.run|BoundedProcessRunner",
    "Privileged helper / XPC": r"NSXPCConnection|NSXPCListener|MachServices|SMAppService",
}


def doc_head(lines: list[str], limit: int = 18) -> str:
    out = []
    for line in lines[:limit]:
        s = line.strip()
        if s.startswith("//"):
            t = s.lstrip("/").strip()
            if t and not t.startswith("SPDX") and not t.startswith("Copyright"):
                out.append(t)
        elif s and not s.startswith("import") and not s.startswith("#"):
            break
    return " ".join(out)


def analyze_file(path: Path) -> dict:
    text = path.read_text(encoding="utf-8", errors="replace")
    lines = text.splitlines()
    rel = path.relative_to(ROOT).as_posix()
    types, extensions, funcs, imports = [], [], [], []
    for i, line in enumerate(lines):
        if m := IMPORT_RE.match(line):
            imports.append(m.group(1))
        if m := TYPE_RE.match(line):
            types.append({"kind": m.group(1), "name": m.group(2), "line": i + 1})
        if m := EXT_RE.match(line):
            extensions.append({"name": m.group(1), "line": i + 1})
        if m := FUNC_RE.match(line):
            fn = m.group(1)
            if fn not in ("body",):
                funcs.append(fn)
    shell = sorted(set(SHELL_RE.findall(text)))
    paths = sorted(set(PATH_RE.findall(text)))
    apis = [name for name, pat in APIS.items() if re.search(pat, text)]
    return {
        "path": rel,
        "lines": len(lines),
        "bytes": path.stat().st_size,
        "module": (rel.split("Sources/", 1)[1].split("/")[0] if "Sources/" in rel else ""),
        "submodule": (rel.split("Sources/Vorssaint/", 1)[1].split("/")[0]
                      if "Sources/Vorssaint/" in rel and rel.count("/") > 3 else ""),
        "doc": doc_head(lines),
        "imports": sorted(set(imports)),
        "types": types,
        "extensions": extensions,
        "funcs": funcs,
        "shell": shell,
        "paths": paths,
        "uses_osascript": bool(OSASCRIPT_RE.search(text)),
        "uses_sqlite": bool(SQL_RE.search(text)),
        "apis": apis,
    }


def main() -> None:
    files = sorted(SRC.rglob("*.swift"))
    data = [analyze_file(p) for p in files]

    (OUT / "symbol-index.json").write_text(json.dumps(data, indent=1), encoding="utf-8")

    # API usage by module / file
    api_files = defaultdict(list)
    for d in data:
        for a in d["apis"]:
            api_files[a].append(d["path"])
    (OUT / "api-usage.json").write_text(
        json.dumps({k: sorted(v) for k, v in sorted(api_files.items())}, indent=1), encoding="utf-8"
    )

    # Markdown digest, grouped by directory
    groups = defaultdict(list)
    for d in data:
        groups[Path(d["path"]).parent.as_posix()].append(d)

    md = ["# Generated module digest", "",
          "Auto-generated by `tools/analyze.py`. One block per directory; line counts and",
          "declaration names only. Use it to navigate, not as documentation.", ""]
    for folder in sorted(groups):
        entries = groups[folder]
        total = sum(e["lines"] for e in entries)
        md += [f"## {folder}  ({len(entries)} files, {total} lines)", ""]
        for e in sorted(entries, key=lambda x: -x["lines"]):
            md.append(f"### `{Path(e['path']).name}`  {e['lines']} L")
            if e["doc"]:
                md.append(f"> {e['doc'][:400]}")
            if e["types"]:
                md.append("- types: " + ", ".join(f"{t['kind']} {t['name']}" for t in e["types"][:12]))
            if e["extensions"]:
                md.append("- extensions: " + ", ".join(x["name"] for x in e["extensions"][:10]))
            if e["funcs"]:
                uniq = list(dict.fromkeys(e["funcs"]))
                md.append("- funcs: " + ", ".join(uniq[:24]) + (" ..." if len(uniq) > 24 else ""))
            if e["imports"]:
                md.append("- imports: " + ", ".join(e["imports"]))
            if e["shell"] or e["paths"]:
                md.append("- subprocess: " + ", ".join(sorted(set(e["shell"] + e["paths"]))[:12]))
            md.append("")
    (OUT / "module-digest.md").write_text("\n".join(md), encoding="utf-8")

    # Aggregate stats
    summary = {
        "swift_files": len(data),
        "swift_lines": sum(d["lines"] for d in data),
        "swift_bytes": sum(d["bytes"] for d in data),
        "by_module": dict(Counter(d["module"] for d in data)),
        "lines_by_module": {
            m: sum(d["lines"] for d in data if d["module"] == m)
            for m in sorted({d["module"] for d in data})
        },
        "imports": dict(Counter(i for d in data for i in d["imports"]).most_common()),
        "api_file_counts": {k: len(v) for k, v in sorted(api_files.items())},
        "subprocess_commands": sorted({c for d in data for c in d["shell"]}),
        "referenced_paths": sorted({c for d in data for c in d["paths"]}),
        "osascript_files": [d["path"] for d in data if d["uses_osascript"]],
        "sqlite_files": [d["path"] for d in data if d["uses_sqlite"]],
    }
    (OUT / "summary.json").write_text(json.dumps(summary, indent=1), encoding="utf-8")

    # Human API table
    md = ["# OS API usage index", "",
          "| API area | Files | Sample files |", "|---|---:|---|"]
    for api, paths in sorted(api_files.items(), key=lambda kv: -len(kv[1])):
        sample = "<br>".join(f"`{Path(p).name}`" for p in paths[:6])
        md.append(f"| {api} | {len(paths)} | {sample} |")
    md += ["", "## Subprocess commands seen", "",
           "```", *summary["subprocess_commands"], "```"]
    (OUT / "api-usage.md").write_text("\n".join(md), encoding="utf-8")

    print(json.dumps({k: summary[k] for k in ("swift_files", "swift_lines", "by_module", "lines_by_module")}, indent=2))
    print("\nTop imports:", list(summary["imports"].items())[:20])
    print("\nAPI counts:", summary["api_file_counts"])


if __name__ == "__main__":
    main()
