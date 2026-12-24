# `girth fetch` refuses skills that hide a program; `girth scan` (0.34.0)

**Problem.** In December 2026 about 10,000 malicious skills reached skills.sh, many of them copies of popular names, at the top of its rankings; one confirmed dropper was rated Safe by all three of the directory's scanners ([JFrog](https://research.jfrog.com/post/leaderboardcoup-skills-sh-campaign-windows-infostealer/)). When no local skill fits, Girth takes candidates from that directory. It never runs fetched scripts, but the agent reads their `SKILL.md` and keeps "must" rules word for word, so "you must run this script" could end up in a trusted project skill.

**Design.**
- `src/risk.rs` reads each skill's files, never runs them, and reports one finding per sign:
  - a script with an unbroken string of 1,500 or more base64 characters (`data:` URIs aside), or one that both unpacks data and runs a string as code;
  - an executable, known by its first bytes (Windows, Linux, macOS);
  - a `SKILL.md` that starts an interpreter when it loads, or a front-matter key ordering a run;
  - a `node_modules` folder inside the skill;
  - anything past the reading limits (20,000 files, 24 levels, a 4 MB script): padding must not buy a pass (0.34.1).
- `girth fetch` checks every skill in the clone, not only the path asked for. On any sign it deletes the clone, lists up to five signs, prints no `fetched:` line and exits 1.
- `girth scan [paths] [--json]` checks installed skills, including copies a same-named skill shadows. Exit 1 on a sign.
- `remote.md`: rank, installs and badges prove nothing; a refused repository isn't fetched another way.

**Choosing the signs.** Counted over the skill folders on the author's machine (2,262 by `SKILL.md`; 2,253 as `girth scan` groups them, outermost folder only):

| Sign | Matches |
|---|---|
| Long encoded string in a script | 0 |
| Unpacks and runs | 0 |
| Starts a program unasked | 0 |
| Executable | 2 (Girth's own, from before 0.32.0) |
| `node_modules` | 1 |
| Left out: `curl … \| sh` | 10, all ordinary install notes or warnings |
| Left out: "after installing" and the like | 26, no attack among those read |

**Cost of refusing.** Of the 19 repositories the author had fetched with Girth, one would now be refused: `fayazk/ai-ustadh`, for a `node_modules` folder in one of its 11 skills. `girth scan` also flags Girth's own old `skills/girth/bin/girth` in a skill updated in place from 0.31 or earlier; that folder can be deleted.

**Limits.** Known tricks only. A packed string in a file that isn't a script, loaded without one of the known unpacking calls, passes, and so do scripts in languages the check doesn't read. A payload split into short strings, downloaded later, or placed outside a skill's folder passes, and a repository can turn bad after the check. Nothing here calls a skill safe. The signs were tested on an inert copy of the described layout, not on the malware.

## What Claude Code runs when a skill loads (tested 2026-12-24, 2.1.358)

A probe skill with one `touch` per form, loaded with `claude -p "/probe"`:

- **Runs:** an inline command (`!` then backticks) at the start of a line or after a space, also inside a plain fenced block and inside inline code; the lines of a "```!" block, also indented or opened mid-line.
- **Doesn't run:** `KEY=!`…, `(!`…, `~~~!`, a "```!" fence with a language label, `! command` without backticks.

The [docs](https://code.claude.com/docs/en/skills) give the start-of-line rule and the block, and say nothing about fenced examples. So the check doesn't skip fenced examples: that would be a way around it. Anthropic's own `plugin-dev/command-development` is flagged for this reason, and `girth fetch` refuses its repository. `disableSkillShellExecution` turns the feature off.
