#!/usr/bin/env python3
"""Print the head of the largest source file per feature folder, plus declarations.

Used during the initial reverse-engineering pass to read 53 services without
opening 313k lines. Output goes to analysis/generated/service-heads.txt.
"""
from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "upstream" / "Sources" / "Vorssaint"
OUT = ROOT / "analysis" / "generated" / "service-heads.txt"

FUNC = re.compile(r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*(?:(?:public|private|fileprivate|internal|open|static|class|final|mutating|nonisolated|override)\s+)*func\s+(\w+)")
TYPE = re.compile(r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*(?:public|private|fileprivate|internal|final|open|indirect)?\s*(class|struct|enum|protocol|actor)\s+(\w+)")

chunks = []
for folder in sorted(p for p in SRC.rglob("*") if p.is_dir()):
    files = sorted(folder.glob("*.swift"), key=lambda p: -p.stat().st_size)
    if not files or folder == SRC:
        continue
    chunks.append(f"\n{'=' * 100}\n{folder.relative_to(SRC).as_posix()}\n{'=' * 100}")
    for f in files[:3]:
        lines = f.read_text(encoding="utf-8", errors="replace").splitlines()
        chunks.append(f"\n--- {f.name} ({len(lines)} lines) ---")
        # doc comment + first declarations
        head = []
        for i, line in enumerate(lines):
            if i > 60:
                break
            head.append(line)
        chunks.append("\n".join(head[:60]))
        decls = []
        for i, line in enumerate(lines):
            m = TYPE.match(line)
            if m:
                decls.append(f"  {i + 1}: {m.group(2)} ({m.group(1)})")
        if decls:
            chunks.append("  TYPES: " + ", ".join(d.strip() for d in decls[:20]))

OUT.parent.mkdir(parents=True, exist_ok=True)
OUT.write_text("\n".join(chunks), encoding="utf-8")
print(f"wrote {OUT} ({OUT.stat().st_size} bytes)")
