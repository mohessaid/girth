# `girth versions` on the author's ledger (2026-12-17)

**The question:** claude-code#116934 reports that Bash results got 3–7× bigger after Claude Code 2.1.346. Did that make the same work cost more?

**What the transcripts show** (radar 2026-12-17): the author's mean Bash result grew from 1,142 to 4,540 characters at 2.1.346. But each command also packed 13.6 → 30.5 steps, and requests per commit fell from 37 to 25.

**What `girth versions --since 2.1.346` says:**

```
since 2.1.346 (6 days, 160 commits): $5.48/commit, against $4.72/commit in the 7 days before (410 commits): +16%
your week-to-week swing in $/commit is ±84% (2σ, 8 weeks): can't tell this apart from a normal week
2035 turns without a version left out (their transcripts are gone)
```

- **Cost per commit:** +16% (all Claude Code turns, subagents and side queries). The hand analysis, main-loop Opus turns priced by Claude Code only, gave +20%.
- **Week-to-week swing:** this author's cost per commit swings ±84% (2σ, 8 weeks), so a 16–20% change is not evidence either way.
- **What changed, in parts:**
  - Steps per command grew 2.2×, and characters per step 1.8×.
  - Single-step commands grew too (mean 1,332 → 4,554 characters, but only 194 of them since), so batching explains part of the growth, not all of it.
- **Cache writes per commit** rose in every version row since 2.1.346: 225K–690K, against 109K–164K the week before (2.1.340's outlier aside). That is the steadiest signal here.
- **Conclusion:** cost per commit moved within normal weekly variation, but writes per commit rose, so the change is real even though it doesn't stand out in dollars yet.
- **Limits of the verdict:** it judges $ per commit only. With a ±84% swing it detects only changes of about 1.8× or more. The default `--since` can pick a 1-day span judged against a weekly swing. Next: a multi-day minimum, comparisons within one project, and writes and requests per commit judged against their own swings.
- **The outlier:** 2.1.340 stands out at $20.42 per commit (259 requests per commit) over only 18 commits, so a single long session could explain it.

**Limits:**
- Commits are a coarse outcome, and the work mix changes week to week.
- 2,035 turns from before the transcripts expired (30-day cleanup) carry no version and are left out.
- From 0.31.0 the mod records the version on every turn, so later comparisons won't depend on transcripts.

**Update, 2026-12-24 (0.33.0):** Opus 5.6 replaced 5.5 as the default in Claude Code 2.1.354.

```
since 2.1.354 (3 days, 127 commits): $6.03/commit, against $5.24/commit in the 7 days before (262 commits): +15%
  requests/commit: -13%, within a normal week (±66%)
  cache writes/commit: +18%, within a normal week (±243%)
  same 6 projects on both sides: -33% per commit (101 commits)
  the main model changed too: claude-opus-5-5 (100%) → claude-opus-5-6 (100%), so this isn't the update alone
your week-to-week swing in $/commit is ±76% (2σ, 9 weeks): can't tell this apart from a normal week
```

- **The overall figure and the same-projects figure point in opposite directions** (+15% and −33%): the mix of projects changed. Neither is beyond a normal week, so this says nothing yet about whether 5.6 is cheaper for this author.
- **Cache writes per commit** looked like the steadiest signal last week. Set against its own swing it isn't: ±243%, because one October week wrote 437K per commit and the next 101K. The rise since 2.1.346 (237K and 277K a week, against 122–171K in the four weeks before) is well inside that.
- **Before the price fix** the same rows read $2.09 per commit for 2.1.354–2.1.355 instead of $4.66, because 5.6 work without Claude Code's own price counted as $0.

**Timing:** the first run read the needed transcripts in about 21 s. Later runs read only files that grew.
