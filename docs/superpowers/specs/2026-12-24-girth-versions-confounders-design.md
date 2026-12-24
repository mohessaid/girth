# `girth versions`: what else changed (0.33.0)

**Problem.** Claude Code 2.1.354 (2026-12-21) made Opus 5.6 and Sonnet 5.6 the defaults and reset effort to medium ([changelog](https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md)). `girth versions` compared "before" and "since" without saying so. It also counted work on models missing from the price table as $0, so the newest version looked cheap: $2.09 per commit instead of $4.66 on the author's ledger. Its default could rest on a single day.

**Design.**
- **Prices:** 5.6 at the 5.5 rates ([pricing](https://platform.claude.com/docs/en/about-claude/pricing), read 2026-12-24). On the author's main-loop turns that Claude Code priced itself, the median ratio of its price to these rates is 1.0.
- **Unknown prices:** each side counts its unpriced turns and side queries. Over 5% of a side's tokens (`MAX_UNPRICED`) there is no verdict; the models are always named. No fallback to a model family's older price: Opus 5 to 5.5 changed price.
- **Mix:** the main loop's requests by model (suffix like `[1m]` dropped) and by effort. A change is named when more than 20% of the work moved (`MIN_MOVED`; one minus the overlap of the two mixes). Subagents pick their own models and don't count.
- **Same projects:** over projects with 5 or more commits on each side, the cost since divided by what the same commits cost at each project's own earlier rate. Shown without a verdict: it has no swing of its own.
- **Requests and cache writes per commit** use the same weekly-swing test as dollars.
- **Default version:** the newest with 20 commits over three days or more since it; else the longest span with 20 commits.
- **Effort** comes from `turn.step`'s `effort` (mod API), the last request's. Older turns have none, so an effort change shows only once at least half of the main loop's requests on both sides carry it.

**Not done.** No claim that 5.6 is cheaper per commit: three days against a ±76% swing can't support one.

**Tests.** `src/versions.rs`, `src/price.rs`, `src/meter.rs`, `hooks/tests/girth.test.ts`.
