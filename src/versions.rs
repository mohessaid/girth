//! `girth versions`: what each Claude Code version cost per commit, and whether the
//! latest change stands out from the user's own week-to-week swing.
//!
//! A turn's version is the mod's `harness_version`, else the version Claude Code wrote
//! on its transcript lines (cached in `GIRTH_HOME/versions.json`, since transcripts
//! expire after `cleanupPeriodDays`).

use crate::ledger::{Event, Record, Turn};
use crate::outcome::Outcome;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A version gets its own row from this many commits; fewer fold into the next one.
pub const ROW_COMMITS: u64 = 5;
/// Each side of a comparison needs this many commits.
pub const SIDE_COMMITS: u64 = 20;
/// A week counts towards the swing from this many commits.
pub const WEEK_COMMITS: u64 = 20;
/// The swing needs this many such weeks.
pub const MIN_WEEKS: usize = 4;
/// The span before a version is as long as the span after, within these bounds: a week
/// at least, like the swing it is judged against.
pub const MIN_BEFORE_DAYS: u64 = 7;
pub const MAX_BEFORE_DAYS: u64 = 14;
const DAY: u64 = 86_400;
const WEEK: u64 = 7 * DAY;

pub const CACHE_FILE: &str = "versions.json";

/// Per session, the times its Claude Code version changed, oldest first.
pub type Changes = BTreeMap<String, Vec<(u64, String)>>;

/// `GIRTH_HOME/versions.json`: version changes per session, and the transcript sizes
/// already read, so a file is read again only when it grew.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    #[serde(default)]
    pub sessions: Changes,
    #[serde(default)]
    pub files: BTreeMap<String, u64>,
}

/// The version changes in one transcript: `(unix seconds, version)` each time the
/// version differs from the line before. Lines without both fields are skipped.
pub fn scan(text: &str) -> Vec<(u64, String)> {
    #[derive(Deserialize)]
    struct Line {
        timestamp: Option<String>,
        version: Option<String>,
    }
    let mut out: Vec<(u64, String)> = Vec::new();
    for line in text.lines() {
        let Ok(Line {
            timestamp: Some(ts),
            version: Some(version),
        }) = serde_json::from_str::<Line>(line)
        else {
            continue;
        };
        let Some(ts) = crate::import::codex::unix_seconds(&ts) else {
            continue;
        };
        if out.last().is_none_or(|(_, v)| *v != version) {
            out.push((ts, version));
        }
    }
    out
}

/// The version a session ran at `ts`: the last change at or before it, else the first.
pub fn version_at(changes: &[(u64, String)], ts: u64) -> Option<&str> {
    changes
        .iter()
        .take_while(|(at, _)| *at <= ts)
        .last()
        .or(changes.first())
        .map(|(_, v)| v.as_str())
}

/// Reads the transcripts of `sessions` under `<config>/projects/*/`, skipping files
/// whose size is unchanged since the last read, and adds their changes to the cache.
pub fn refresh(cache: &mut Cache, config: &Path, sessions: &BTreeSet<String>) {
    let Ok(projects) = std::fs::read_dir(config.join("projects")) else {
        return;
    };
    for project in projects.flatten() {
        for session in sessions {
            let path = project.path().join(format!("{session}.jsonl"));
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let key = path.display().to_string();
            if cache.files.get(&key) == Some(&meta.len()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            cache.files.insert(key, meta.len());
            let known = cache.sessions.entry(session.clone()).or_default();
            known.extend(scan(&text));
            known.sort();
            known.dedup_by(|later, earlier| later.1 == earlier.1);
        }
    }
}

pub fn load(home: &Path) -> Cache {
    std::fs::read_to_string(home.join(CACHE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(home: &Path, cache: &Cache) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    let tmp = home.join(format!("{CACHE_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(cache)?)?;
    std::fs::rename(tmp, home.join(CACHE_FILE))
}

/// Sessions with Claude Code turns that carry no version of their own.
pub fn unversioned_sessions(records: &[Record]) -> BTreeSet<String> {
    records
        .iter()
        .filter_map(|r| match &r.event {
            Event::Turn(t) if t.harness.is_none() && t.harness_version.is_none() => {
                t.session.clone()
            }
            _ => None,
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub cost: f64,
    pub commits: u64,
    pub requests: u64,
    pub cache_write: u64,
    pub turns: u64,
}

impl Totals {
    pub fn per_commit(&self) -> Option<f64> {
        (self.commits > 0).then(|| self.cost / self.commits as f64)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    /// One version, or the first and last of those folded together (`2.1.349–2.1.350`).
    pub versions: String,
    pub first: u64,
    pub last: u64,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub since: String,
    pub days_after: u64,
    pub days_before: u64,
    pub after: Totals,
    pub before: Totals,
    /// After over before, in $ per commit; absent when a side has too few commits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Swing {
    pub weeks: usize,
    /// 2σ of the log ratio of consecutive weeks' $ per commit, as a fraction (0.46 = ±46%).
    pub fraction: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    CostsMore,
    CostsLess,
    CantTell,
    NotEnoughCommits,
    NotEnoughWeeks,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub rows: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swing: Option<Swing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    /// Claude Code turns whose version is unknown, left out.
    pub unversioned: u64,
}

/// Orders `2.1.346` before `2.1.352` and `2.1.99`, number by number.
pub fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parts(a).cmp(&parts(b)).then_with(|| a.cmp(b))
}

fn add(t: &mut Totals, cost: f64, turn: Option<&Turn>) {
    t.cost += cost;
    if let Some(turn) = turn {
        t.turns += 1;
        t.requests += turn.requests.unwrap_or(0);
        t.cache_write += turn.cache_write;
        t.commits += turn
            .outcomes
            .iter()
            .filter(|o| **o == Outcome::Commit)
            .count() as u64;
    }
}

fn sum<'a>(items: impl Iterator<Item = &'a Item<'a>>) -> Totals {
    let mut t = Totals::default();
    for i in items {
        add(&mut t, i.cost, i.turn);
    }
    t
}

/// One Claude Code turn or side query, priced, with its version when known.
struct Item<'a> {
    ts: u64,
    cost: f64,
    turn: Option<&'a Turn>,
    version: Option<&'a str>,
}

/// The transcript changes, plus the versions that turns recorded themselves: a side
/// query in a session on the new mod has no transcript read for it.
fn with_turn_versions(records: &[Record], changes: &Changes) -> Changes {
    let mut all = changes.clone();
    for r in records {
        // Nested, not a let chain: the crate's rust-version (1.85) predates them.
        let Event::Turn(t) = &r.event else { continue };
        if let (None, Some(session), Some(v)) = (&t.harness, &t.session, &t.harness_version) {
            all.entry(session.clone())
                .or_default()
                .push((r.ts, v.clone()));
        }
    }
    for list in all.values_mut() {
        list.sort();
        list.dedup_by(|later, earlier| later.1 == earlier.1);
    }
    all
}

fn items<'a>(records: &'a [Record], changes: &'a Changes) -> Vec<Item<'a>> {
    let lookup = |session: &Option<String>, ts: u64| {
        session
            .as_ref()
            .and_then(|s| changes.get(s))
            .and_then(|c| version_at(c, ts))
    };
    records
        .iter()
        .filter_map(|r| match &r.event {
            Event::Turn(t) if t.harness.is_none() => Some(Item {
                ts: r.ts,
                cost: crate::advise::turn_cost(r.ts, t),
                turn: Some(t),
                version: t
                    .harness_version
                    .as_deref()
                    .or_else(|| lookup(&t.session, r.ts)),
            }),
            Event::Side(s) if !s.is_main_loop() => Some(Item {
                ts: r.ts,
                cost: crate::meter::side_cost(s, r.ts),
                turn: None,
                version: lookup(&s.session, r.ts),
            }),
            _ => None,
        })
        .collect()
}

/// 2σ of the log ratio of consecutive weeks' $ per commit, over weeks before `until`.
fn swing(all: &[Item], until: u64) -> Option<Swing> {
    let mut by_week: BTreeMap<u64, Totals> = BTreeMap::new();
    for i in all.iter().filter(|i| i.ts / WEEK < until / WEEK) {
        add(by_week.entry(i.ts / WEEK).or_default(), i.cost, i.turn);
    }
    let per: Vec<f64> = by_week
        .values()
        .filter(|w| w.commits >= WEEK_COMMITS && w.cost > 0.0)
        .filter_map(Totals::per_commit)
        .collect();
    if per.len() < MIN_WEEKS {
        return None;
    }
    let logs: Vec<f64> = per.windows(2).map(|w| (w[1] / w[0]).ln()).collect();
    let mean = logs.iter().sum::<f64>() / logs.len() as f64;
    let var = logs.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / (logs.len() - 1) as f64;
    Some(Swing {
        weeks: per.len(),
        fraction: (2.0 * var.sqrt()).exp() - 1.0,
    })
}

pub fn report(records: &[Record], changes: &Changes, since: Option<&str>) -> Report {
    let changes = with_turn_versions(records, changes);
    let all = items(records, &changes);
    let unversioned = all
        .iter()
        .filter(|i| i.turn.is_some() && i.version.is_none())
        .count() as u64;
    let known: Vec<&Item> = all.iter().filter(|i| i.version.is_some()).collect();
    let mut versions: Vec<&str> = known
        .iter()
        .filter_map(|i| i.version)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    versions.sort_by(|a, b| cmp_versions(a, b));

    // Rows, oldest version first; one with too few commits folds into the next.
    let mut rows = Vec::new();
    let mut pending: Option<(String, Vec<&Item>)> = None;
    for (n, v) in versions.iter().enumerate() {
        let (start, mut list) = pending
            .take()
            .unwrap_or_else(|| (v.to_string(), Vec::new()));
        list.extend(known.iter().copied().filter(|i| i.version == Some(v)));
        let totals = sum(list.iter().copied());
        if totals.commits < ROW_COMMITS && n + 1 < versions.len() {
            pending = Some((start, list));
            continue;
        }
        rows.push(Row {
            versions: if start == *v {
                start
            } else {
                format!("{start}–{v}")
            },
            first: list.iter().map(|i| i.ts).min().unwrap_or(0),
            last: list.iter().map(|i| i.ts).max().unwrap_or(0),
            totals,
        });
    }

    // The version to compare from: asked for, else the newest with enough commits after.
    let since = since.map(str::to_string).or_else(|| {
        let mut after = 0;
        versions.iter().enumerate().rev().find_map(|(n, v)| {
            after += sum(known.iter().copied().filter(|i| i.version == Some(v))).commits;
            (after >= SIDE_COMMITS && n > 0).then(|| v.to_string())
        })
    });
    let mut report = Report {
        rows,
        comparison: None,
        swing: None,
        verdict: None,
        unversioned,
    };
    let Some(since) = since else {
        report.swing = swing(&all, u64::MAX);
        return report;
    };
    let newer = |i: &&Item| cmp_versions(i.version.unwrap_or(""), &since).is_ge();
    let after: Vec<&Item> = known.iter().copied().filter(newer).collect();
    let start = after.iter().map(|i| i.ts).min().unwrap_or(0);
    let end = after.iter().map(|i| i.ts).max().unwrap_or(0);
    let days_after = (end - start).div_ceil(DAY).max(1);
    let days_before = days_after.clamp(MIN_BEFORE_DAYS, MAX_BEFORE_DAYS);
    let from = start.saturating_sub(days_before * DAY);
    let before = sum(known
        .iter()
        .copied()
        .filter(|i| !newer(i) && i.ts >= from && i.ts < start));
    let after = sum(after.into_iter());
    let enough = after.commits >= SIDE_COMMITS && before.commits >= SIDE_COMMITS;
    let ratio = enough
        .then(|| Some(after.per_commit()? / before.per_commit()?))
        .flatten()
        .filter(|r| r.is_finite());
    report.swing = swing(&all, start);
    report.verdict = Some(match (ratio, &report.swing) {
        (None, _) => Verdict::NotEnoughCommits,
        (Some(_), None) => Verdict::NotEnoughWeeks,
        (Some(r), Some(s)) if r.ln().abs() <= (1.0 + s.fraction).ln() => Verdict::CantTell,
        (Some(r), Some(_)) if r > 1.0 => Verdict::CostsMore,
        _ => Verdict::CostsLess,
    });
    report.comparison = Some(Comparison {
        since,
        days_after,
        days_before,
        after,
        before,
        ratio,
    });
    report
}

/// `MM-DD` in UTC.
fn day(ts: u64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = (ts / DAY) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{m:02}-{d:02}")
}

fn per(t: &Totals) -> String {
    match t.per_commit() {
        Some(p) => format!(
            "${p:.2}/commit   {} req/commit   {}K writes/commit",
            t.requests / t.commits,
            t.cache_write / t.commits / 1000
        ),
        None => "no commits".to_string(),
    }
}

pub fn render(r: &Report) -> String {
    if r.rows.is_empty() {
        return "girth versions: no Claude Code turns with a known version yet".to_string();
    }
    let mut out = vec!["girth versions (Claude Code; turns and subagents; per commit)".to_string()];
    let width = r
        .rows
        .iter()
        .map(|row| row.versions.chars().count())
        .max()
        .unwrap_or(0);
    for row in &r.rows {
        out.push(format!(
            "  {:<width$}  {} → {}  ${:>8.2}  {:>4} commits  {}",
            row.versions,
            day(row.first),
            day(row.last),
            row.totals.cost,
            row.totals.commits,
            per(&row.totals)
        ));
    }
    if let Some(c) = &r.comparison {
        let fmt = |t: &Totals| {
            t.per_commit()
                .map_or("no commits".to_string(), |p| format!("${p:.2}/commit"))
        };
        let change = c
            .ratio
            .map(|x| format!(": {:+.0}%", (x - 1.0) * 100.0))
            .unwrap_or_default();
        out.push(format!(
            "since {} ({} days, {} commits): {}, against {} in the {} days before ({} commits){change}",
            c.since,
            c.days_after,
            c.after.commits,
            fmt(&c.after),
            fmt(&c.before),
            c.days_before,
            c.before.commits
        ));
    }
    let swing = r.swing.as_ref().map(|s| {
        format!(
            "your week-to-week swing in $/commit is ±{:.0}% (2σ, {} weeks)",
            s.fraction * 100.0,
            s.weeks
        )
    });
    match (r.verdict, swing) {
        (Some(Verdict::CostsMore), Some(s)) => {
            out.push(format!("{s}: this costs more than a normal week explains"))
        }
        (Some(Verdict::CostsLess), Some(s)) => {
            out.push(format!("{s}: this costs less than a normal week explains"))
        }
        (Some(Verdict::CantTell), Some(s)) => {
            out.push(format!("{s}: can't tell this apart from a normal week"))
        }
        (Some(Verdict::NotEnoughWeeks), _) => out.push(format!(
            "fewer than {MIN_WEEKS} weeks with {WEEK_COMMITS}+ commits before it: not enough history to tell a change from a normal week"
        )),
        (Some(Verdict::NotEnoughCommits), _) => {
            out.push(format!("each side needs {SIDE_COMMITS} commits to compare"))
        }
        _ => {}
    }
    if r.unversioned > 0 {
        out.push(format!(
            "{} turns without a version left out (their transcripts are gone)",
            r.unversioned
        ));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(session: &str, version: Option<&str>, micros: u64, commits: usize) -> Turn {
        Turn {
            project: "/p".into(),
            session: Some(session.into()),
            model: "claude-opus-5-5".into(),
            input: 1,
            output: 1,
            cache_read: 1,
            cache_write: 1_000,
            agent: false,
            aborted: false,
            lens_before: None,
            lens_after: None,
            requests: Some(10),
            mcp: vec![],
            breaks: vec![],
            outcomes: vec![Outcome::Commit; commits],
            harness: None,
            premium: None,
            cost_micros: Some(micros),
            context: None,
            tool_output: Default::default(),
            agent_id: None,
            agent_type: None,
            harness_version: version.map(Into::into),
        }
    }

    fn rec(ts: u64, t: Turn) -> Record {
        Record {
            v: 1,
            ts,
            event: Event::Turn(t),
        }
    }

    #[test]
    fn a_transcript_gives_the_times_its_version_changed() {
        let text = [
            r#"{"type":"user","timestamp":"2026-12-12T10:00:00.000Z","version":"2.1.341","sessionId":"s"}"#,
            r#"{"type":"assistant","timestamp":"2026-12-12T10:00:05.000Z","version":"2.1.341"}"#,
            r#"not json"#,
            r#"{"type":"summary","leafUuid":"x"}"#,
            r#"{"type":"user","timestamp":"2026-12-13T09:00:00Z","version":"2.1.346"}"#,
            r#"{"type":"user","timestamp":"2026-12-13T09:00:01Z"}"#,
            r#"{"type":"user","timestamp":"2026-12-13T09:00:02Z","version":"2.1.346"}"#,
        ]
        .join("\n");
        let at = |s: &str| crate::import::codex::unix_seconds(s).unwrap();
        assert_eq!(
            scan(&text),
            vec![
                (at("2026-12-12T10:00:00Z"), "2.1.341".to_string()),
                (at("2026-12-13T09:00:00Z"), "2.1.346".to_string()),
            ]
        );
        assert!(scan("").is_empty());
    }

    #[test]
    fn a_turn_takes_the_last_change_at_or_before_it_else_the_first() {
        let changes = vec![(100, "2.1.341".to_string()), (200, "2.1.346".to_string())];
        assert_eq!(version_at(&changes, 50), Some("2.1.341"));
        assert_eq!(version_at(&changes, 100), Some("2.1.341"));
        assert_eq!(version_at(&changes, 199), Some("2.1.341"));
        assert_eq!(version_at(&changes, 200), Some("2.1.346"));
        assert_eq!(version_at(&changes, 9_999), Some("2.1.346"));
        assert_eq!(version_at(&[], 9_999), None);
    }

    #[test]
    fn versions_order_number_by_number() {
        use std::cmp::Ordering::*;
        assert_eq!(cmp_versions("2.1.99", "2.1.346"), Less);
        assert_eq!(cmp_versions("2.1.346", "2.1.346"), Equal);
        assert_eq!(cmp_versions("2.1.352", "2.1.346"), Greater);
        assert_eq!(cmp_versions("2.2.0", "2.1.999"), Greater);
    }

    #[test]
    fn refresh_reads_only_the_sessions_asked_for_and_only_files_that_grew() {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects").join("-work-app");
        std::fs::create_dir_all(&projects).unwrap();
        let line = |ts: &str, v: &str| format!(r#"{{"timestamp":"{ts}","version":"{v}"}}"#);
        std::fs::write(
            projects.join("s1.jsonl"),
            line("2026-12-12T10:00:00Z", "2.1.341") + "\n",
        )
        .unwrap();
        std::fs::write(
            projects.join("s2.jsonl"),
            line("2026-12-12T10:00:00Z", "2.1.300"),
        )
        .unwrap();
        let mut cache = Cache::default();
        let want: BTreeSet<String> = ["s1".to_string(), "gone".to_string()].into();
        refresh(&mut cache, dir.path(), &want);
        assert_eq!(cache.sessions.keys().collect::<Vec<_>>(), vec!["s1"]);
        assert_eq!(cache.sessions["s1"].len(), 1);
        // The same size again: not read (a planted change would show if it were).
        let path = projects.join("s1.jsonl");
        let size = std::fs::metadata(&path).unwrap().len();
        let planted = line("2026-12-12T10:00:00Z", "9.9.999");
        assert_eq!(planted.len() as u64 + 1, size, "test needs equal sizes");
        std::fs::write(&path, planted + "\n").unwrap();
        refresh(&mut cache, dir.path(), &want);
        assert_eq!(cache.sessions["s1"][0].1, "2.1.341");
        // It grew: read again, and the new change is kept after the old ones.
        let grown = line("2026-12-12T10:00:00Z", "2.1.341")
            + "\n"
            + &line("2026-12-14T10:00:00Z", "2.1.346");
        std::fs::write(&path, grown).unwrap();
        refresh(&mut cache, dir.path(), &want);
        let versions: Vec<&str> = cache.sessions["s1"].iter().map(|c| c.1.as_str()).collect();
        assert_eq!(versions, vec!["2.1.341", "2.1.346"]);
        // A transcript that expired keeps what was read from it.
        std::fs::remove_file(&path).unwrap();
        refresh(&mut cache, dir.path(), &want);
        assert_eq!(cache.sessions["s1"].len(), 2);
        // The cache round-trips through GIRTH_HOME.
        save(dir.path(), &cache).unwrap();
        assert_eq!(load(dir.path()), cache);
        assert_eq!(load(&dir.path().join("none")), Cache::default());
    }

    /// Weeks 0..n of steady spend at `per` dollars per commit, 25 commits a week.
    fn weeks(n: u64, per: impl Fn(u64) -> f64, version: &str) -> Vec<Record> {
        (0..n)
            .map(|w| {
                rec(
                    w * WEEK + DAY,
                    turn("s", Some(version), (per(w) * 25.0 * 1e6) as u64, 25),
                )
            })
            .collect()
    }

    #[test]
    fn rows_per_version_fold_small_ones_into_the_next() {
        let records = vec![
            rec(10 * DAY, turn("a", Some("2.1.341"), 10_000_000, 5)),
            rec(11 * DAY, turn("b", Some("2.1.345"), 3_000_000, 1)),
            rec(12 * DAY, turn("c", Some("2.1.346"), 9_000_000, 4)),
            rec(13 * DAY, turn("d", Some("2.1.352"), 1_000_000, 0)),
            // A turn known only through its session's transcript.
            rec(10 * DAY + 5, turn("t", None, 2_000_000, 0)),
            // An unknown one is counted apart; another harness's turn is not counted.
            rec(10 * DAY + 6, turn("u", None, 7_000_000, 9)),
            rec(10 * DAY + 7, {
                let mut t = turn("x", Some("0.178.0"), 7_000_000, 9);
                t.harness = Some("codex".into());
                t
            }),
        ];
        let changes: Changes = [("t".to_string(), vec![(0, "2.1.341".to_string())])].into();
        let r = report(&records, &changes, None);
        let rows: Vec<(&str, u64, f64)> = r
            .rows
            .iter()
            .map(|row| (row.versions.as_str(), row.totals.commits, row.totals.cost))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("2.1.341", 5, 12.0),
                ("2.1.345–2.1.346", 5, 12.0),
                ("2.1.352", 0, 1.0)
            ]
        );
        assert_eq!(r.unversioned, 1);
        assert_eq!(r.rows[1].first, 11 * DAY);
        assert_eq!(r.rows[1].last, 12 * DAY);
        assert_eq!(r.rows[0].totals.requests, 20);
        assert_eq!(r.rows[0].totals.cache_write, 2_000);
    }

    #[test]
    fn a_change_inside_the_weekly_swing_cannot_be_told_apart() {
        // Weeks swing between $3 and $4 per commit; the new version costs $4.
        let mut records = weeks(8, |w| if w % 2 == 0 { 3.0 } else { 4.0 }, "2.1.341");
        records.push(rec(
            8 * WEEK + DAY,
            turn("n", Some("2.1.346"), 100_000_000, 25),
        ));
        let r = report(&records, &Changes::new(), None);
        let c = r.comparison.as_ref().unwrap();
        assert_eq!(c.since, "2.1.346");
        assert_eq!(c.after.commits, 25);
        assert!(c.before.commits >= SIDE_COMMITS);
        assert_eq!(
            c.days_before,
            c.days_after.clamp(MIN_BEFORE_DAYS, MAX_BEFORE_DAYS)
        );
        let swing = r.swing.as_ref().unwrap();
        assert_eq!(swing.weeks, 8);
        assert!(swing.fraction > 0.3, "{swing:?}");
        assert_eq!(r.verdict, Some(Verdict::CantTell));
    }

    #[test]
    fn a_change_beyond_the_swing_says_which_way() {
        let steady = |w: u64| 3.0 + (w % 2) as f64 * 0.1;
        let mut more = weeks(8, steady, "2.1.341");
        more.push(rec(
            8 * WEEK + DAY,
            turn("n", Some("2.1.346"), 200_000_000, 25),
        ));
        assert_eq!(
            report(&more, &Changes::new(), None).verdict,
            Some(Verdict::CostsMore)
        );
        let mut less = weeks(8, steady, "2.1.341");
        less.push(rec(
            8 * WEEK + DAY,
            turn("n", Some("2.1.346"), 25_000_000, 25),
        ));
        let r = report(&less, &Changes::new(), Some("2.1.346"));
        assert_eq!(r.verdict, Some(Verdict::CostsLess));
        assert!(r.comparison.unwrap().ratio.unwrap() < 0.5);
    }

    #[test]
    fn too_few_commits_or_weeks_say_so() {
        // Too few weeks of history to know the swing.
        let mut short = weeks(3, |_| 3.0, "2.1.341");
        short.push(rec(
            3 * WEEK + DAY,
            turn("n", Some("2.1.346"), 200_000_000, 25),
        ));
        let r = report(&short, &Changes::new(), None);
        assert_eq!(r.verdict, Some(Verdict::NotEnoughWeeks));
        assert!(r.swing.is_none());
        // Asked about a version with too few commits after it.
        let mut few = weeks(8, |_| 3.0, "2.1.341");
        few.push(rec(
            8 * WEEK + DAY,
            turn("n", Some("2.1.346"), 9_000_000, 3),
        ));
        let r = report(&few, &Changes::new(), Some("2.1.346"));
        assert_eq!(r.verdict, Some(Verdict::NotEnoughCommits));
        assert_eq!(r.comparison.unwrap().ratio, None);
        // Nothing to compare at all: a single version.
        let r = report(&weeks(8, |_| 3.0, "2.1.341"), &Changes::new(), None);
        assert_eq!((r.comparison, r.verdict), (None, None));
    }

    #[test]
    fn the_default_is_the_newest_version_with_enough_commits_from_it_on() {
        let mut records = weeks(8, |_| 3.0, "2.1.341");
        records.push(rec(8 * WEEK, turn("a", Some("2.1.346"), 30_000_000, 15)));
        records.push(rec(
            8 * WEEK + DAY,
            turn("b", Some("2.1.350"), 30_000_000, 10),
        ));
        records.push(rec(
            8 * WEEK + 2 * DAY,
            turn("c", Some("2.1.352"), 3_000_000, 1),
        ));
        let r = report(&records, &Changes::new(), None);
        // From 2.1.352 on: 1 commit; from 2.1.350: 11; from 2.1.346: 26.
        assert_eq!(r.comparison.unwrap().since, "2.1.346");
    }

    #[test]
    fn render_names_rows_comparison_and_verdict() {
        let mut records = weeks(8, |w| if w % 2 == 0 { 3.0 } else { 4.0 }, "2.1.341");
        records.push(rec(
            8 * WEEK + DAY,
            turn("n", Some("2.1.346"), 100_000_000, 25),
        ));
        let out = render(&report(&records, &Changes::new(), None));
        assert!(out.starts_with("girth versions"), "{out}");
        assert!(out.contains("2.1.341"), "{out}");
        assert!(out.contains("/commit"), "{out}");
        assert!(out.contains("since 2.1.346"), "{out}");
        assert!(
            out.contains("can't tell this apart from a normal week"),
            "{out}"
        );
        let empty = render(&report(&[], &Changes::new(), None));
        assert!(
            empty.contains("no Claude Code turns with a known version"),
            "{empty}"
        );
    }

    #[test]
    fn days_print_as_month_and_day_in_utc() {
        let at = |s: &str| crate::import::codex::unix_seconds(s).unwrap();
        for (iso, want) in [
            ("1970-01-01T00:00:00Z", "01-01"),
            ("2026-12-17T23:59:59Z", "12-17"),
            ("2026-01-31T12:00:00Z", "01-31"),
            ("2026-02-28T00:00:00Z", "02-28"),
            ("2028-02-29T00:00:00Z", "02-29"),
            ("2026-03-01T00:00:00Z", "03-01"),
            ("2026-10-09T08:00:00Z", "10-09"),
            ("2000-12-31T00:00:00Z", "12-31"),
            // The last day of a 400-year cycle.
            ("2000-02-29T00:00:00Z", "02-29"),
            ("2100-03-01T00:00:00Z", "03-01"),
        ] {
            assert_eq!(day(at(iso)), want, "{iso}");
        }
    }

    #[test]
    fn sessions_to_backfill_are_claude_code_turns_without_a_version() {
        let mut codex = turn("c", None, 1, 0);
        codex.harness = Some("codex".into());
        let records = vec![
            rec(1, turn("a", None, 1, 0)),
            rec(2, turn("b", Some("2.1.346"), 1, 0)),
            rec(3, codex),
            rec(4, {
                let mut t = turn("x", None, 1, 0);
                t.session = None;
                t
            }),
        ];
        let want: BTreeSet<String> = ["a".to_string()].into();
        assert_eq!(unversioned_sessions(&records), want);
    }

    #[test]
    fn totals_count_turns_requests_and_side_queries_but_not_the_main_loop_twice() {
        assert_eq!(Totals::default().per_commit(), None);
        let side = |source: &str, micros: u64| Record {
            v: 1,
            ts: 5,
            event: Event::Side(crate::ledger::Side {
                project: "/p".into(),
                session: Some("s".into()),
                source: source.into(),
                model: "claude-opus-5-5".into(),
                requests: 1,
                input: 1,
                output: 1,
                cache_read: 1,
                cache_write: 1,
                cost_micros: Some(micros),
            }),
        };
        let records = vec![
            rec(1, turn("s", Some("2.1.346"), 2_000_000, 1)),
            rec(2, turn("s", Some("2.1.346"), 3_000_000, 1)),
            side("compact", 500_000),
            side("repl_main_thread:outputStyle:Concise", 9_000_000),
        ];
        let changes: Changes = [("s".to_string(), vec![(0, "2.1.346".to_string())])].into();
        let r = report(&records, &changes, None);
        let t = &r.rows[0].totals;
        assert_eq!((t.turns, t.commits, t.requests), (2, 2, 20));
        assert!((t.cost - 5.5).abs() < 1e-9, "{}", t.cost);
    }

    #[test]
    fn the_swing_is_two_sigma_of_the_log_change_between_weeks() {
        // $3, $4, $3, $4: log changes +a, -a, +a with a = ln(4/3).
        let r = report(
            &weeks(4, |w| if w % 2 == 0 { 3.0 } else { 4.0 }, "2.1.341"),
            &Changes::new(),
            None,
        );
        let a = (4.0f64 / 3.0).ln();
        let mean = a / 3.0;
        let var = (2.0 * (a - mean).powi(2) + (-a - mean).powi(2)) / 2.0;
        let want = (2.0 * var.sqrt()).exp() - 1.0;
        let s = r.swing.unwrap();
        assert_eq!(s.weeks, 4);
        assert!((s.fraction - want).abs() < 1e-9, "{} vs {want}", s.fraction);
        // Commits on two days of one week add up to one week of 20.
        let mut split = Vec::new();
        for w in 0..4 {
            for d in [0, 5] {
                split.push(rec(
                    w * WEEK + d * DAY + 1,
                    turn("s", Some("2.1.341"), 30_000_000, 10),
                ));
            }
        }
        assert_eq!(
            report(&split, &Changes::new(), None).swing.unwrap().weeks,
            4
        );
        // A week under 20 commits, or with no cost, is not a week of the swing.
        let mut thin = weeks(4, |_| 3.0, "2.1.341");
        thin.push(rec(
            4 * WEEK + DAY,
            turn("s", Some("2.1.341"), 50_000_000, 19),
        ));
        thin.push(rec(5 * WEEK + DAY, turn("s", Some("2.1.341"), 0, 30)));
        assert_eq!(report(&thin, &Changes::new(), None).swing.unwrap().weeks, 4);
    }

    #[test]
    fn the_before_span_starts_exactly_its_days_before_the_first_newer_turn() {
        let start = 20 * WEEK;
        let mut records = vec![
            // After: 2.1.346 over 3 days and a bit, so 4 days after and 7 before.
            rec(start, turn("n", Some("2.1.346"), 40_000_000, 10)),
            rec(
                start + 3 * DAY + 1,
                turn("n", Some("2.1.346"), 40_000_000, 10),
            ),
            // Before: one at the very start of the span counts, one a second earlier doesn't.
            rec(start - 7 * DAY, turn("o", Some("2.1.341"), 20_000_000, 20)),
            rec(
                start - 7 * DAY - 1,
                turn("o", Some("2.1.341"), 99_000_000, 20),
            ),
            // An older session still on 2.1.341 after the update counts as before only
            // inside the before span, never after it.
            rec(start + DAY, turn("o", Some("2.1.341"), 99_000_000, 20)),
            rec(start, turn("o", Some("2.1.341"), 99_000_000, 20)),
        ];
        records.extend(weeks(6, |_| 3.0, "2.1.300"));
        let c = report(&records, &Changes::new(), Some("2.1.346"))
            .comparison
            .unwrap();
        assert_eq!((c.days_after, c.days_before), (4, 7));
        assert_eq!((c.after.commits, c.before.commits), (20, 20));
        assert!((c.ratio.unwrap() - 4.0).abs() < 1e-9, "{:?}", c.ratio);
        // A long after span looks back at most 14 days.
        let long = vec![
            rec(start, turn("n", Some("2.1.346"), 1, 1)),
            rec(start + 30 * DAY, turn("n", Some("2.1.346"), 1, 1)),
        ];
        let c = report(&long, &Changes::new(), Some("2.1.346"))
            .comparison
            .unwrap();
        assert_eq!((c.days_after, c.days_before), (30, MAX_BEFORE_DAYS));
    }

    #[test]
    fn every_verdict_has_its_line() {
        let base = |verdict| Report {
            rows: vec![Row {
                versions: "2.1.346".into(),
                first: 0,
                last: DAY,
                totals: Totals {
                    cost: 10.0,
                    commits: 4,
                    requests: 40,
                    cache_write: 8_000,
                    turns: 2,
                },
            }],
            comparison: None,
            swing: Some(Swing {
                weeks: 6,
                fraction: 0.46,
            }),
            verdict: Some(verdict),
            unversioned: 0,
        };
        let line = |v| render(&base(v));
        assert!(
            line(Verdict::CostsMore)
                .contains("±46% (2σ, 6 weeks): this costs more than a normal week explains")
        );
        assert!(line(Verdict::CostsLess).contains("this costs less than a normal week explains"));
        assert!(line(Verdict::CantTell).contains("can't tell this apart from a normal week"));
        assert!(line(Verdict::NotEnoughWeeks).contains("fewer than 4 weeks with 20+ commits"));
        assert!(line(Verdict::NotEnoughCommits).contains("each side needs 20 commits"));
        let out = line(Verdict::CantTell);
        assert!(out.contains("01-01 → 01-02"), "{out}");
        assert!(
            out.contains("$2.50/commit   10 req/commit   2K writes/commit"),
            "{out}"
        );
        assert!(!out.contains("without a version"), "{out}");
        let mut none = base(Verdict::CantTell);
        none.verdict = None;
        none.rows[0].totals.commits = 0;
        none.unversioned = 1;
        let out = render(&none);
        assert!(
            out.contains("no commits") && out.contains("1 turns without a version"),
            "{out}"
        );
        assert!(!out.contains("swing"), "{out}");
    }

    #[test]
    fn a_side_query_takes_the_version_of_its_sessions_own_turns() {
        // A session on the new mod: its turns carry a version, so no transcript is read,
        // and its compaction must still count.
        let records = vec![
            rec(10, turn("s", Some("2.1.352"), 1_000_000, 1)),
            Record {
                v: 1,
                ts: 20,
                event: Event::Side(crate::ledger::Side {
                    project: "/p".into(),
                    session: Some("s".into()),
                    source: "compact".into(),
                    model: "claude-opus-5-5".into(),
                    requests: 1,
                    input: 1,
                    output: 1,
                    cache_read: 1,
                    cache_write: 1,
                    cost_micros: Some(500_000),
                }),
            },
        ];
        let r = report(&records, &Changes::new(), None);
        assert!((r.rows[0].totals.cost - 1.5).abs() < 1e-9, "{:?}", r.rows);
    }
}
