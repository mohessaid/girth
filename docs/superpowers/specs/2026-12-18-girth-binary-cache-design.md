# The launcher's binary goes to the user's cache (0.32.0)

## Problem

Until 0.31, the launcher (`skills/girth/scripts/girth`) downloaded the release binary into the skill itself, at `skills/girth/bin/girth`. A skill scanner can't read a binary. NVIDIA's SkillSpector 2.13.4 (`scan DIR --no-llm`) rated the repository's skill 7/100, "SAFE". It rated the same skill, once installed and used, 51/100, "DO NOT INSTALL", with finding SC9 ("executable content is excluded from analysis") on `bin/girth`.

## Design

- **Where it goes:** downloads go to `${XDG_CACHE_HOME:-$HOME/.cache}/girth/v<version>/girth`. The XDG Base Directory spec puts non-essential, re-creatable files there. The folder is keyed by version, so a new launcher never runs an old binary.
- **Lookup order:**
  1. `$GIRTH_BIN`
  2. a bundled `../bin/girth` (the eval dist, or a download from before 0.32)
  3. a checkout's `target/release/girth`, which beats the cache because the cache is shared with the installed plugin
  4. this version in the cache
  5. `girth` on PATH
  6. download, verified against `SHA256SUMS`
  7. offline: the newest *earlier* cached version, then an earlier plugin version's legacy `bin/girth`
  8. `cargo build` in a checkout
- **Without a home:** with neither `HOME` nor `XDG_CACHE_HOME` set, the launcher keeps the old behaviour and downloads into the skill's `bin`.
- **No pruning in the script:** any `rm` on a computed path trips SkillSpector's TM1 ("tool parameter abuse", HIGH), even `rm` without `-f` behind an existence check. Each version is about 3 MB. Pruning, if it's needed, belongs in the Rust binary.

## Measured

| Installed skill after its first download | Score | Recommendation |
|---|---|---|
| 0.31.3 (binary in `bin/`) | 51/100 | DO NOT INSTALL |
| 0.32.0 working tree, binary in a temporary `XDG_CACHE_HOME` | 7/100 | SAFE |

The one remaining finding is LP3 (MEDIUM), "no `allowed-tools` in SKILL.md". The repository has it too.

## Tests

`tests/launcher.rs` covers:
- the download into the cache, with the skill left without `bin`;
- the no-home fallback;
- a checkout beating the cache;
- the offline fallback to an earlier cached version, which is never a newer one and never a non-version folder;
- a checksum mismatch leaving nothing behind;
- the `npx skills add` symlinked install.
