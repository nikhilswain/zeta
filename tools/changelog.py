#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""One changelog file per day, append-only.

    python tools/changelog.py add "text" [--section Added] [--date YYYY-MM-DD]
    python tools/changelog.py show
    python tools/changelog.py list

Rules enforced here:
  * a new day gets a new file: changelog/changelog-YYYY-MM-DD.md
  * the same day appends to the existing file, one bullet per entry
  * earlier days are never rewritten
"""

from __future__ import annotations

import argparse
import datetime as dt
import os
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

# Canonical section order. A section is only created when it is used, so a file
# never carries empty headings.
SECTIONS = ["Added", "Changed", "Decided", "Verified", "Open"]


def changelog_dir() -> pathlib.Path:
    override = os.environ.get("CHANGELOG_DIR")
    return pathlib.Path(override) if override else ROOT / "changelog"


def path_for(day: dt.date) -> pathlib.Path:
    return changelog_dir() / f"changelog-{day.isoformat()}.md"


def parse_day(text: str | None) -> dt.date:
    if not text:
        return dt.datetime.now().astimezone().date()
    return dt.date.fromisoformat(text)


def new_file(day: dt.date) -> str:
    return (
        f"# Changelog — {day.isoformat()}\n\n"
        "<!-- One file per day. Append only; never rewrite an earlier day. "
        "Written by tools/changelog.py. -->\n\n"
    )


def insert_entry(text: str, section: str, day: dt.date) -> pathlib.Path:
    if section not in SECTIONS:
        raise SystemExit(f"unknown section {section!r}; pick one of {', '.join(SECTIONS)}")

    path = path_for(day)
    body = path.read_text(encoding="utf-8") if path.exists() else new_file(day)
    lines = body.splitlines()
    bullet = f"- {dt.datetime.now().astimezone().strftime('%H:%M')} — {text.strip()}"

    heading = f"## {section}"
    if heading in lines:
        start = lines.index(heading) + 1
        end = start
        while end < len(lines) and not lines[end].startswith("## "):
            end += 1
        # Put the bullet after the last entry, keeping one blank line before the
        # next heading.
        target = end
        while target > start and not lines[target - 1].strip():
            target -= 1
        lines.insert(target, bullet)
        if target + 1 < len(lines) and lines[target + 1].startswith("## "):
            lines.insert(target + 1, "")
    else:
        block = [heading, "", bullet, ""]
        later = [f"## {name}" for name in SECTIONS[SECTIONS.index(section) + 1:]]
        index = next(
            (lines.index(name) for name in later if name in lines),
            len(lines),
        )
        if index > 0 and lines[index - 1].strip():
            block.insert(0, "")
        lines[index:index] = block

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines).rstrip("\n") + "\n", encoding="utf-8")
    return path


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    add = sub.add_parser("add", help="append an entry to a day's file")
    add.add_argument("text")
    add.add_argument("--section", default="Added", choices=SECTIONS)
    add.add_argument("--date", default=None, help="YYYY-MM-DD (default: today)")

    show = sub.add_parser("show", help="print a day's file")
    show.add_argument("--date", default=None)

    listing = sub.add_parser("list", help="list changelog files")
    listing.add_argument("--date", default=None)  # accepted for symmetry

    args = parser.parse_args(argv)
    day = parse_day(getattr(args, "date", None))

    if args.command == "add":
        path = insert_entry(args.text, args.section, day)
        print(path.relative_to(ROOT) if path.is_relative_to(ROOT) else path)
        return 0

    if args.command == "show":
        path = path_for(day)
        if not path.exists():
            print(f"no changelog for {day.isoformat()}", file=sys.stderr)
            return 1
        print(path.read_text(encoding="utf-8"), end="")
        return 0

    files = sorted(changelog_dir().glob("changelog-*.md"))
    for path in files:
        print(path.name)
    print(f"{len(files)} day(s)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
