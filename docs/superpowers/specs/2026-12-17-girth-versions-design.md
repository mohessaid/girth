# `girth versions`: did the update make the same work cost more?

## The problem
After an update, people see their plan drain faster and can't tell why:
- claude-code#116934 (56 reactions): "tool results 3–7× larger since 2.1.346";
- codex#68137 (119 reactions).

They compare per-call averages from transcripts by hand, and per-call averages mislead. On the author's machine:
- Bash results grew 4× at 2.1.346, because Claude began packing three times as many steps into each command;
- requests per commit *fell* from 37 to 25;
- cost per commit rose 20%, less than the 40% swing between two earlier periods with no version change.

No tool attributes cost to a harness version while controlling for the work. The nearest is `codeburn compare`, which compares two date ranges (radar 2026-12-17). Girth already has per-turn cost (Claude Code's own price when known) and outcomes (commits) per turn.

## What it does
```
$ girth versions
girth versions (Claude Code; turns and subagents; per commit)
  2.1.337   12-04 → 12-07   $412   131 commits   $3.15/commit   36 req/commit   74K writes/commit
  2.1.339   12-07 → 12-10   ...
  2.1.346   12-12 → 12-14   ...
since 2.1.346 (6 days, 97 commits): $3.57/commit, against $2.97 in the 14 days before (402 commits): +20%
your week-to-week swing in $/commit is ±46% (2σ, 6 weeks): can't tell this apart from a normal week
```
- **Rows:** a version gets a row once it has 5 commits or more. Versions with fewer are folded into the next row with enough commits, which is then labelled `2.1.349–2.1.350`.
- **The comparison:** `--since <version>` (default: the newest version with at least 20 commits from it onward; picking the version with the biggest change would go looking for drama) compares the spans before and after it.
  - The before span is the same number of days back, capped at 14.
  - Each side needs 20 commits, else the line says there aren't enough commits to compare.
- **Verdict:** the swing is 2σ of the log ratio between consecutive weeks' $/commit, over weeks with 20 commits or more.
  - With fewer than 4 such weeks it says so instead of guessing.
  - Outside the swing, it reads `costs more` or `costs less`. Inside it, `can't tell this apart from a normal week`.
- **What's counted:** Claude Code turns from the main loop and subagents, plus side queries. Each turn is priced with `cost_micros` when present, else list prices, the same as `advise`. Imports from other harnesses are left out.
- **`--json`** prints the rows, the comparison and the swing.
- **Read-only:** it never changes the ledger.

## Where the version comes from
1. **The mod, from now on:** `$.session.version()` (mods API; `{ version, base, builtAt }`) is read once per process and sent as `harness_version` (`base`, else `version`) on each turn. The new field is `Turn::harness_version`.
2. **Backfill for older turns:** Claude Code writes `version` on every transcript line, in `<config>/projects/*/<session>.jsonl`. The config dir is `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
   - **What's read:** only the files of sessions that the ledger has turns for without a version. Only `timestamp` and `version` are taken; message text is never parsed into memory beyond the line being scanned.
   - **The cache:** a version change per session goes to `GIRTH_HOME/versions.json` (`{session: [[ts, version], ...]}`), so the answer survives Claude Code's 30-day transcript cleanup. Files already read are not read again unless their size changed.
   - **A turn's version** is the last change at or before its timestamp, else the session's first.
3. **No version known:** the turn is left out and counted in a footnote: `N turns without a version`.

## Privacy
- Only version strings, timestamps and session ids, which the ledger already holds, go into `versions.json`.
- Nothing leaves the machine.

## Tests
- **Unit:** version lookup (field first, then the session map, then the session's first change); merging versions with too few commits; picking `--since`; the swing and all three verdicts, plus the not-enough-weeks and not-enough-commits lines; transcript scan of lines with and without `version`, bad JSON and size-based skipping.
- **Mod:** a turn carries `harness_version` from `$.session.version()`, read once; without the API, the turn carries none and nothing breaks.
- **CLI:** a fixture ledger plus a fixture `CLAUDE_CONFIG_DIR` gives the expected rows and verdict; `--json` keys are pinned.
- **Acceptance:** on the author's real ledger, the 2.1.346 comparison matches the hand analysis in the radar to within rounding.

## Not now
- Attributing a change to a setting or plugin, rather than a version: the same machinery could later key on a ledger "settings changed" event.
- Other harnesses' versions: Codex rollouts carry `cli_version`, a follow-up.
- Posting results to the issue thread: that is the author's call.
