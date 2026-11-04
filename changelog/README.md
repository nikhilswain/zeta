# Changelog — one file per day

Every working day gets exactly one file, named after the local date:

```
changelog/changelog-2026-11-04.md
changelog/changelog-2026-11-05.md
```

Rules:

1. **New day → new file.** Never edit an earlier day's file.
2. **Same day → append.** More work on the same date goes into the same file, one
   bullet per entry, with the local time it was recorded.
3. **Write as you go**, not at the end of the day; the file is the audit trail
   behind the code.
4. Sections are created on demand, in this order: `Added`, `Changed`, `Decided`,
   `Verified`, `Open`. A file never carries an empty heading.

## Commands

```sh
python tools/changelog.py add "what changed"                 # today, Added
python tools/changelog.py add "what was proven" --section Verified
python tools/changelog.py add "why we chose X" --section Decided
python tools/changelog.py show                               # today's file
python tools/changelog.py list                               # all days
python tools/changelog.py add "backfilled" --date 2026-11-03 # explicit day
```

## What belongs in each section

| Section | Contents |
|---|---|
| `Added` | New files, docs, scripts, features, dependencies |
| `Changed` | Behaviour or structure that already existed and moved |
| `Decided` | A call that constrains later work (stack, format, scope, identity) |
| `Verified` | What was actually run and what it printed — no claims without this |
| `Open` | Blockers and questions that need an answer, not a task someone can start |

## Relationship to other docs

- `analysis/` holds the durable research; `changelog/` holds the dated trail of
  what was done against it.
- This directory is not the release changelog. User-facing release notes are
  written separately when the first build ships.
