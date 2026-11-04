#!/usr/bin/env python3
"""One-screen summary per feature folder: purpose comments, types, lifecycle API."""
from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "upstream" / "Sources" / "Vorssaint"
OUT = ROOT / "analysis" / "generated" / "service-summary.txt"

FUNC = re.compile(r"^\s*(?:(?:@\w+(?:\([^)]*\))?)\s+)*(?:(?:public|private|fileprivate|internal|open|static|class|final|mutating|nonisolated|override)\s+)*func\s+(\w+)")
TYPE = re.compile(r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*(?:public|private|fileprivate|internal|final|open|indirect)?\s*(class|struct|enum|protocol|actor)\s+(\w+)")
KEY = re.compile(r"start|stop|sync|handle|perform|begin|end|show|hide|toggle|refresh|update|run|enable|disable|install|uninstall|present|dismiss|apply|load|save|pause|resume|cancel|prepare|open|close", re.I)


def doc_block(lines: list[str], max_lines: int = 26) -> list[str]:
    out, started = [], False
    for line in lines[:max_lines]:
        s = line.strip()
        if s.startswith("//"):
            t = s.lstrip("/").strip()
            if t.startswith("SPDX") or t.startswith("Copyright") or t.startswith("MARK"):
                continue
            if t:
                out.append(t)
                started = True
        elif started and s and not s.startswith("//"):
            break
    return out[:14]


chunks = []
for folder in sorted(p for p in SRC.rglob("*") if p.is_dir()):
    files = sorted(folder.glob("*.swift"), key=lambda p: -p.stat().st_size)
    if not files or folder == SRC:
        continue
    rel = folder.relative_to(SRC).as_posix()
    total = sum(len(p.read_text(encoding="utf-8", errors="replace").splitlines()) for p in files)
    chunks.append(f"\n## {rel}  [{len(files)} files, {total} L]")
    for f in files[:2]:
        lines = f.read_text(encoding="utf-8", errors="replace").splitlines()
        chunks.append(f"\n### {f.name} ({len(lines)} L)")
        for d in doc_block(lines):
            chunks.append(f"  {d}")
        types = [f"{m.group(2)}({m.group(1)})" for line in lines if (m := TYPE.match(line))]
        funcs = [m.group(1) for line in lines if (m := FUNC.match(line)) and KEY.search(m.group(1))]
        if types:
            chunks.append("  TYPES: " + ", ".join(dict.fromkeys(types)))
        if funcs:
            chunks.append("  API: " + ", ".join(dict.fromkeys(funcs))[:900])

OUT.write_text("\n".join(chunks), encoding="utf-8")
print(f"{OUT} {OUT.stat().st_size} bytes, {len(chunks)} chunks")
