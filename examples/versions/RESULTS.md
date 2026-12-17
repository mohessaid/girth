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
- **Conclusion:** on this machine, the bigger results came with fewer round trips, and cost per commit moved within normal weekly variation.
- **The outlier:** 2.1.340 stands out at $20.42 per commit (259 requests per commit) over only 18 commits, so a single long session could explain it.

**Limits:**
- Commits are a coarse outcome, and the work mix changes week to week.
- 2,035 turns from before the transcripts expired (30-day cleanup) carry no version and are left out.
- From 0.31.0 the mod records the version on every turn, so later comparisons won't depend on transcripts.

**Timing:** the first run read the needed transcripts in about 21 s. Later runs read only files that grew.
