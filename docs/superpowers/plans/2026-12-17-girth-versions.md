# Plan: `girth versions`

Spec: `docs/superpowers/specs/2026-12-17-girth-versions-design.md`. Test-first at every step.

1. **Ledger:** add `Turn::harness_version` (optional, skipped when absent). Test: round trip, and an old line without it still parses.
2. **Mod:** `harness_version` on every turn, from `$.session.version()`, read once and fail-open. Test it in `hooks/tests/girth.test.ts`.
3. **`src/versions.rs`, unit-tested:**
   - transcript scan into a per-session change list;
   - the `versions.json` cache (merge, and skip by size);
   - version lookup;
   - rows with merging;
   - the default `--since`;
   - the before/after comparison;
   - the weekly swing and the verdict.
4. **CLI:** add `girth versions [--since V] [--json]`. Test in `tests/cli.rs` with a fixture ledger and a fixture `CLAUDE_CONFIG_DIR`.
5. **Acceptance:** run on the real ledger and compare with radar 2026-12-17's hand figures. Record the result in `examples/versions/RESULTS.md`.
6. **Docs:** README section, CHANGELOG, and a SKILL.md mention of when to suggest it.
7. **Gates:** `make check`, mutants on `versions.rs`, then the release.
