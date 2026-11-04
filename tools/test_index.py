#!/usr/bin/env python3
"""Index the Swift test suite as a behavioural specification."""
from __future__ import annotations

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TESTS = ROOT / "upstream" / "Tests"
OUT = ROOT / "analysis" / "generated"
OUT.mkdir(parents=True, exist_ok=True)

FUNC = re.compile(r"\bfunc\s+(test\w+)\s*\(")
ENUM = re.compile(r"\benum\s+(\w*Tests?)\b")
STRUCT = re.compile(r"\bstruct\s+(\w*Tests?)\b")
CLASS = re.compile(r"\bfinal class\s+(\w*Tests?)\b")
EXPECT = re.compile(r"\.expect(?:Close)?\(")

rows = []
for p in sorted(TESTS.glob("*.swift")):
    text = p.read_text(encoding="utf-8", errors="replace")
    rows.append({
        "file": p.name,
        "lines": len(text.splitlines()),
        "bytes": p.stat().st_size,
        "tests": FUNC.findall(text),
        "suites": (ENUM.findall(text) + STRUCT.findall(text) + CLASS.findall(text)),
        "expect_calls": len(EXPECT.findall(text)),
    })

rows.sort(key=lambda r: -r["lines"])
tot_lines = sum(r["lines"] for r in rows)
tot_tests = sum(len(r["tests"]) for r in rows)
tot_expect = sum(r["expect_calls"] for r in rows)
(OUT / "test-index.json").write_text(json.dumps(rows, indent=1), encoding="utf-8")

md = ["# Test suite index", "",
      f"{len(rows)} Swift test files, {tot_lines:,} lines, {tot_tests:,} `test*` functions, "
      f"{tot_expect:,} assertion calls.", "",
      "| File | Lines | Tests | Suites |", "|---|---:|---:|---|"]
for r in rows:
    md.append(f"| `{r['file']}` | {r['lines']:,} | {len(r['tests'])} | {', '.join(r['suites'][:4])} |")
(OUT / "test-index.md").write_text("\n".join(md), encoding="utf-8")
print(f"files={len(rows)} lines={tot_lines} tests={tot_tests} expects={tot_expect}")
