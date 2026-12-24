# `girth fetch` refuses skills that hide a program; `girth scan` (0.34.0)

**Problem.** In December 2026 about 10,000 malicious skills reached skills.sh, many of them copies of popular names, at the top of its rankings; one confirmed dropper was rated Safe by all three of the directory's scanners ([JFrog](https://research.jfrog.com/post/leaderboardcoup-skills-sh-campaign-windows-infostealer/)). When no local skill fits, Girth takes candidates from that directory. It never runs fetched scripts, but the agent reads their `SKILL.md` and keeps "must" rules word for word, so "you must run this script" could end up in a trusted project skill.

**Design.**
- `src/risk.rs` reads each skill's files, never runs them, and reports one finding per sign:
  - a script with an unbroken string of 1,500 or more base64 characters (`data:` URIs aside), or one that both unpacks data and runs a string as code;
  - an executable, known by its first bytes (Windows, Linux, macOS);
  - a `SKILL.md` that starts an interpreter when it loads, or a front-matter key ordering a run;
  - a `node_modules` folder inside the skill.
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

**Limits.** Known tricks only. A payload split into short strings, downloaded later, or placed outside a skill's folder passes, and a repository can turn bad after the check. Nothing here calls a skill safe. The signs were tested on an inert copy of the described layout, not on the malware.
