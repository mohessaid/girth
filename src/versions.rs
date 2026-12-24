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
/// The default comparison spans at least this many days since the update, when one does:
/// a single day says little about a week.
pub const MIN_AFTER_DAYS: u64 = 3;
/// Work on models without a known price counts as $0, so from this share of a side's
/// tokens it hides the verdict.
pub const MAX_UNPRICED: f64 = 0.05;
/// A model or effort change is named once more than this share of the work moved.
pub const MIN_MOVED: f64 = 0.20;
/// A project joins the same-projects ratio from this many commits on each side.
pub const PROJECT_COMMITS: u64 = 5;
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
    /// Turns and side queries on models without a known price, counted as $0.
    pub unpriced: u64,
    #[serde(skip)]
    tokens: u64,
    #[serde(skip)]
    unpriced_tokens: u64,
}

impl Totals {
    fn requests_per_commit(&self) -> Option<f64> {
        (self.commits > 0).then(|| self.requests as f64 / self.commits as f64)
    }

    fn writes_per_commit(&self) -> Option<f64> {
        (self.commits > 0).then(|| self.cache_write as f64 / self.commits as f64)
    }

    fn too_much_unpriced(&self) -> bool {
        self.unpriced_tokens as f64 > MAX_UNPRICED * self.tokens as f64
    }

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

/// A model or effort level and its share of the main loop's requests.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Share {
    pub name: String,
    pub share: f64,
}

/// Requests or cache writes per commit, after over before, next to their own weekly swing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Metric {
    pub ratio: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swing: Option<f64>,
    /// The change is bigger than that swing.
    pub stands_out: bool,
}

/// $ per commit after, over what the same commits cost at each project's own rate before.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SameProjects {
    pub projects: usize,
    /// Commits after the update in those projects.
    pub commits: u64,
    pub ratio: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Comparison {
    pub since: String,
    pub days_after: u64,
    pub days_before: u64,
    pub after: Totals,
    pub before: Totals,
    /// After over before, in $ per commit; absent when a side has too few commits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requests: Option<Metric>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub writes: Option<Metric>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub same_projects: Option<SameProjects>,
    /// The main loop's models and effort levels, largest share first. Effort is known
    /// only for turns recorded by mods 0.33 on.
    pub models_after: Vec<Share>,
    pub models_before: Vec<Share>,
    pub efforts_after: Vec<Share>,
    pub efforts_before: Vec<Share>,
    /// Models on either side without a known price.
    pub unpriced_models: BTreeSet<String>,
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
    /// Too much of a side ran on models without a known price.
    UnpricedModel,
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

fn add(t: &mut Totals, i: &Item) {
    t.cost += i.cost;
    t.tokens += i.tokens;
    if !i.priced {
        t.unpriced += 1;
        t.unpriced_tokens += i.tokens;
    }
    if let Some(turn) = i.turn {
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
        add(&mut t, i);
    }
    t
}

/// One Claude Code turn or side query, priced, with its version when known.
struct Item<'a> {
    ts: u64,
    cost: f64,
    /// Its model has a known price, or Claude Code gave one.
    priced: bool,
    tokens: u64,
    project: &'a str,
    model: &'a str,
    turn: Option<&'a Turn>,
    version: Option<&'a str>,
}

/// Main-loop requests by `name`, as shares, largest first. Empty when fewer than half
/// of the requests have a name: a handful of turns doesn't speak for a side.
fn shares<'a>(items: &[&Item<'a>], name: impl Fn(&'a Turn) -> Option<&'a str>) -> Vec<Share> {
    let mut by: BTreeMap<&str, u64> = BTreeMap::new();
    let mut all = 0;
    for t in items.iter().filter_map(|i| i.turn).filter(|t| !t.agent) {
        let requests = t.requests.unwrap_or(1).max(1);
        all += requests;
        if let Some(n) = name(t) {
            *by.entry(n).or_default() += requests;
        }
    }
    let total: u64 = by.values().sum();
    if total * 2 < all {
        return Vec::new();
    }
    let mut list: Vec<Share> = by
        .into_iter()
        .map(|(n, count)| Share {
            name: n.to_string(),
            share: count as f64 / total as f64,
        })
        .collect();
    list.sort_by(|a, b| b.share.total_cmp(&a.share));
    list
}

/// The model id without a bracketed suffix: `claude-opus-5-5[1m]` is `claude-opus-5-5`.
fn model_id(model: &str) -> &str {
    model.split('[').next().unwrap_or(model)
}

fn same_projects(after: &[&Item], before: &[&Item]) -> Option<SameProjects> {
    let by_project = |items: &[&Item]| {
        let mut by: BTreeMap<String, Totals> = BTreeMap::new();
        for i in items {
            add(by.entry(i.project.to_string()).or_default(), i);
        }
        by.retain(|_, t| t.commits >= PROJECT_COMMITS);
        by
    };
    let before = by_project(before);
    let (mut projects, mut commits, mut cost, mut expected) = (0, 0, 0.0, 0.0);
    for (project, t) in by_project(after) {
        let Some(rate) = before.get(&project).and_then(Totals::per_commit) else {
            continue;
        };
        projects += 1;
        commits += t.commits;
        cost += t.cost;
        expected += rate * t.commits as f64;
    }
    (expected > 0.0).then(|| SameProjects {
        projects,
        commits,
        ratio: cost / expected,
    })
}

/// The part of the work that moved between two mixes: 0 for the same mix, 1 for no overlap.
fn moved(before: &[Share], after: &[Share]) -> f64 {
    let kept: f64 = before
        .iter()
        .filter_map(|b| {
            let a = after.iter().find(|a| a.name == b.name)?;
            Some(a.share.min(b.share))
        })
        .sum();
    1.0 - kept
}

/// `claude-opus-5-5 (60%), claude-opus-5-6 (40%)`: the shares of 5% or more.
fn mix(shares: &[Share]) -> String {
    let parts: Vec<String> = shares
        .iter()
        .filter(|s| s.share >= 0.05)
        .map(|s| format!("{} ({:.0}%)", s.name, s.share * 100.0))
        .collect();
    parts.join(", ")
}

/// The change is bigger than the weekly swing `fraction`, in either direction.
fn beyond(ratio: f64, fraction: f64) -> bool {
    ratio.ln().abs() > (1.0 + fraction).ln()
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
                priced: t.cost_micros.is_some() || crate::price::rates(&t.model).is_some(),
                tokens: t.input + t.output + t.cache_read + t.cache_write,
                project: &t.project,
                model: &t.model,
                cost: crate::advise::turn_cost(r.ts, t),
                turn: Some(t),
                version: t
                    .harness_version
                    .as_deref()
                    .or_else(|| lookup(&t.session, r.ts)),
            }),
            Event::Side(s) if !s.is_main_loop() => Some(Item {
                ts: r.ts,
                priced: s.cost_micros.is_some() || crate::price::rates(&s.model).is_some(),
                tokens: s.input + s.output + s.cache_read + s.cache_write,
                project: &s.project,
                model: &s.model,
                cost: crate::meter::side_cost(s, r.ts),
                turn: None,
                version: lookup(&s.session, r.ts),
            }),
            _ => None,
        })
        .collect()
}

/// 2σ of the log ratio of consecutive weeks' `metric`, over weeks before `until`.
fn swing(all: &[Item], until: u64, metric: fn(&Totals) -> Option<f64>) -> Option<Swing> {
    let mut by_week: BTreeMap<u64, Totals> = BTreeMap::new();
    for i in all.iter().filter(|i| i.ts / WEEK < until / WEEK) {
        add(by_week.entry(i.ts / WEEK).or_default(), i);
    }
    let per: Vec<f64> = by_week
        .values()
        .filter(|w| w.commits >= WEEK_COMMITS)
        .filter_map(metric)
        .filter(|v| *v > 0.0)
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

    // The version to compare from: asked for, else the newest with enough commits over
    // enough days since, else the longest span there is.
    let since = since.map(str::to_string).or_else(|| {
        let (mut after, mut start, mut end) = (0, u64::MAX, 0);
        let mut widest = None;
        for v in versions.iter().skip(1).rev() {
            for i in known.iter().filter(|i| i.version == Some(v)) {
                (start, end) = (start.min(i.ts), end.max(i.ts));
            }
            after += sum(known.iter().copied().filter(|i| i.version == Some(v))).commits;
            if after >= SIDE_COMMITS {
                widest = Some(v.to_string());
                if end - start >= MIN_AFTER_DAYS * DAY {
                    break;
                }
            }
        }
        widest
    });
    let mut report = Report {
        rows,
        comparison: None,
        swing: None,
        verdict: None,
        unversioned,
    };
    let Some(since) = since else {
        report.swing = swing(&all, u64::MAX, Totals::per_commit);
        return report;
    };
    let newer = |i: &&Item| cmp_versions(i.version.unwrap_or(""), &since).is_ge();
    let after: Vec<&Item> = known.iter().copied().filter(newer).collect();
    let start = after.iter().map(|i| i.ts).min().unwrap_or(0);
    let end = after.iter().map(|i| i.ts).max().unwrap_or(0);
    let days_after = (end - start).div_ceil(DAY).max(1);
    let days_before = days_after.clamp(MIN_BEFORE_DAYS, MAX_BEFORE_DAYS);
    let from = start.saturating_sub(days_before * DAY);
    let before: Vec<&Item> = known
        .iter()
        .copied()
        .filter(|i| !newer(i) && i.ts >= from && i.ts < start)
        .collect();
    fn model(t: &Turn) -> Option<&str> {
        Some(model_id(&t.model))
    }
    let mut comparison = Comparison {
        since,
        days_after,
        days_before,
        same_projects: same_projects(&after, &before),
        models_after: shares(&after, model),
        models_before: shares(&before, model),
        efforts_after: shares(&after, |t| t.effort.as_deref()),
        efforts_before: shares(&before, |t| t.effort.as_deref()),
        unpriced_models: after
            .iter()
            .chain(&before)
            .filter(|i| !i.priced)
            .map(|i| model_id(i.model).to_string())
            .collect(),
        after: sum(after.into_iter()),
        before: sum(before.into_iter()),
        ..Comparison::default()
    };
    let (after, before) = (&comparison.after, &comparison.before);
    let enough = after.commits >= SIDE_COMMITS && before.commits >= SIDE_COMMITS;
    let ratio = |metric: fn(&Totals) -> Option<f64>| {
        enough
            .then(|| Some(metric(after)? / metric(before)?))
            .flatten()
            .filter(|r| r.is_finite())
    };
    let metric = |per: fn(&Totals) -> Option<f64>| {
        ratio(per).filter(|r| *r > 0.0).map(|ratio| {
            let swing = swing(&all, start, per).map(|s| s.fraction);
            Metric {
                ratio,
                swing,
                stands_out: swing.is_some_and(|s| beyond(ratio, s)),
            }
        })
    };
    let cost = ratio(Totals::per_commit);
    let requests = metric(Totals::requests_per_commit);
    let writes = metric(Totals::writes_per_commit);
    report.swing = swing(&all, start, Totals::per_commit);
    report.verdict = Some(match (cost, &report.swing) {
        (None, _) => Verdict::NotEnoughCommits,
        _ if after.too_much_unpriced() || before.too_much_unpriced() => Verdict::UnpricedModel,
        (Some(_), None) => Verdict::NotEnoughWeeks,
        (Some(r), Some(s)) if !beyond(r, s.fraction) => Verdict::CantTell,
        (Some(r), Some(_)) if r > 1.0 => Verdict::CostsMore,
        _ => Verdict::CostsLess,
    });
    (comparison.ratio, comparison.requests, comparison.writes) = (cost, requests, writes);
    report.comparison = Some(comparison);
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
        for (name, m) in [
            ("requests/commit", &c.requests),
            ("cache writes/commit", &c.writes),
        ] {
            let Some(Metric {
                ratio,
                swing: Some(swing),
                stands_out,
            }) = m
            else {
                continue;
            };
            out.push(format!(
                "  {name}: {:+.0}%, {} (±{:.0}%)",
                (ratio - 1.0) * 100.0,
                if *stands_out {
                    "beyond a normal week"
                } else {
                    "within a normal week"
                },
                swing * 100.0
            ));
        }
        if let Some(s) = &c.same_projects {
            out.push(format!(
                "  same {} project{} on both sides: {:+.0}% per commit ({} commits)",
                s.projects,
                if s.projects == 1 { "" } else { "s" },
                (s.ratio - 1.0) * 100.0,
                s.commits
            ));
        }
        for (what, before, after) in [
            ("the main model", &c.models_before, &c.models_after),
            ("effort", &c.efforts_before, &c.efforts_after),
        ] {
            if before.is_empty() || after.is_empty() || moved(before, after) <= MIN_MOVED + 1e-9 {
                continue;
            }
            out.push(format!(
                "  {what} changed too: {} → {}, so this isn't the update alone",
                mix(before),
                mix(after)
            ));
        }
        if !c.unpriced_models.is_empty() {
            let names: Vec<&str> = c.unpriced_models.iter().map(String::as_str).collect();
            out.push(format!(
                "  no price for {}: {} turns and side queries counted as $0; update Girth",
                names.join(", "),
                c.after.unpriced + c.before.unpriced
            ));
        }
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
        (Some(Verdict::UnpricedModel), _) => {
            out.push("too much of this ran on models without a known price: no verdict".to_string())
        }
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
            effort: None,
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
                    ..Totals::default()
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
        assert!(line(Verdict::UnpricedModel).contains("no verdict"));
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

    fn with(mut r: Record, f: impl Fn(&mut Turn)) -> Record {
        if let Event::Turn(t) = &mut r.event {
            f(t);
        }
        r
    }

    #[test]
    fn the_default_span_is_three_days_or_more_when_there_is_one() {
        let mut records = weeks(8, |_| 3.0, "2.1.341");
        let at = 8 * WEEK;
        records.push(rec(at, turn("a", Some("2.1.346"), 90_000_000, 30)));
        records.push(rec(at + DAY, turn("b", Some("2.1.350"), 90_000_000, 30)));
        records.push(rec(
            at + 4 * DAY,
            turn("c", Some("2.1.352"), 90_000_000, 30),
        ));
        let since = |r: &[Record]| report(r, &Changes::new(), None).comparison.unwrap().since;
        // 2.1.352 has the commits but a single day; 2.1.350 spans exactly three.
        assert_eq!(since(&records), "2.1.350");
        // A second short of three days is not three days.
        records.pop();
        records.push(rec(
            at + 4 * DAY - 1,
            turn("c", Some("2.1.352"), 90_000_000, 30),
        ));
        assert_eq!(since(&records), "2.1.346");
        // Many days but one commit: still not enough to go by.
        let mut thin = records.clone();
        for days in [10, 20] {
            thin.push(rec(
                at + days * DAY,
                turn("d", Some("2.1.355"), 1, (days / 20) as usize),
            ));
        }
        assert_eq!(since(&thin), "2.1.352");
        // None spans three days: the longest there is.
        records.truncate(10);
        assert_eq!(since(&records), "2.1.346");
    }

    #[test]
    fn a_change_of_main_model_or_effort_is_named() {
        let model = |r, m: &'static str, e: &'static str| {
            with(r, move |t| {
                t.model = m.into();
                t.effort = Some(e.into());
            })
        };
        let mut records: Vec<Record> = weeks(8, |_| 3.0, "2.1.352")
            .into_iter()
            .map(|r| model(r, "claude-opus-5-5[1m]", "high"))
            .collect();
        let new = |ts| rec(ts, turn("n", Some("2.1.354"), 75_000_000, 25));
        records.push(model(new(8 * WEEK), "claude-opus-5-6", "medium"));
        // Subagents have their own models; they don't make the main one.
        for _ in 0..5 {
            records.push(with(new(8 * WEEK + 1), |t| {
                t.agent = true;
                t.model = "claude-haiku-5-5".into();
            }));
        }
        let r = report(&records, &Changes::new(), None);
        let c = r.comparison.as_ref().unwrap();
        assert_eq!(
            c.models_before,
            vec![Share {
                name: "claude-opus-5-5".into(),
                share: 1.0
            }]
        );
        assert_eq!(
            c.models_after,
            vec![Share {
                name: "claude-opus-5-6".into(),
                share: 1.0
            }]
        );
        let out = render(&r);
        assert!(
            out.contains(
                "the main model changed too: claude-opus-5-5 (100%) → claude-opus-5-6 (100%)"
            ),
            "{out}"
        );
        assert!(
            out.contains("effort changed too: high (100%) → medium (100%)"),
            "{out}"
        );
        // The same model on both sides: nothing to say.
        let same = weeks(8, |_| 3.0, "2.1.352")
            .into_iter()
            .chain([new(8 * WEEK)])
            .collect::<Vec<_>>();
        let out = render(&report(&same, &Changes::new(), None));
        assert!(!out.contains("changed too"), "{out}");
    }

    #[test]
    fn a_model_that_took_over_part_of_the_work_is_named_too() {
        let mix = |new_requests| {
            let mut records = weeks(8, |_| 3.0, "2.1.352");
            for (m, n) in [("claude-opus-5-5", 100), ("claude-opus-5-6", new_requests)] {
                records.push(with(
                    rec(8 * WEEK, turn("n", Some("2.1.354"), 1, 20)),
                    |t| {
                        t.model = m.into();
                        t.requests = Some(n);
                    },
                ));
            }
            render(&report(&records, &Changes::new(), None))
        };
        // 40% of the work moved, though 5.5 still leads.
        let out = mix(67);
        assert!(
            out.contains("claude-opus-5-5 (100%) → claude-opus-5-5 (60%), claude-opus-5-6 (40%)"),
            "{out}"
        );
        // A fifth of it or less is ordinary mixing: exactly 20%, then a little over.
        assert!(!mix(25).contains("changed too"), "{}", mix(25));
        assert!(mix(26).contains("changed too"), "{}", mix(26));
    }

    #[test]
    fn totals_give_requests_and_writes_per_commit_and_the_unpriced_share() {
        let t = Totals {
            commits: 4,
            requests: 40,
            cache_write: 8_000,
            tokens: 100,
            unpriced_tokens: 5,
            ..Totals::default()
        };
        assert_eq!(t.requests_per_commit(), Some(10.0));
        assert_eq!(t.writes_per_commit(), Some(2_000.0));
        // Exactly 5% is still allowed.
        assert!(!t.too_much_unpriced());
        let more = Totals {
            unpriced_tokens: 6,
            ..t
        };
        assert!(more.too_much_unpriced());
        let none = Totals::default();
        assert_eq!(none.requests_per_commit(), None);
        assert_eq!(none.writes_per_commit(), None);
        assert!(!none.too_much_unpriced());
    }

    #[test]
    fn items_count_every_kind_of_token_and_trust_a_logged_price() {
        let mut t = turn("s", Some("2.1.354"), 1, 0);
        (t.input, t.output, t.cache_read, t.cache_write) = (1, 20, 300, 4_000);
        t.model = "claude-new".into();
        let side = |cost_micros, model: &str| Record {
            v: 1,
            ts: 2,
            event: Event::Side(crate::ledger::Side {
                project: "/p".into(),
                session: Some("s".into()),
                source: "compact".into(),
                model: model.into(),
                requests: 1,
                input: 5,
                output: 60,
                cache_read: 700,
                cache_write: 8_000,
                cost_micros,
            }),
        };
        let records = [
            rec(1, t.clone()),
            side(Some(1), "claude-new"),
            side(None, "claude-opus-5-6"),
            side(None, "claude-new"),
        ];
        let changes = Changes::new();
        let got: Vec<(u64, bool)> = items(&records, &changes)
            .iter()
            .map(|i| (i.tokens, i.priced))
            .collect();
        assert_eq!(
            got,
            [(4_321, true), (8_765, true), (8_765, true), (8_765, false)]
        );
        // Without a logged price, a turn needs a listed model.
        t.cost_micros = None;
        assert!(!items(&[rec(1, t.clone())], &changes)[0].priced);
        t.model = "claude-opus-5-6".into();
        assert!(items(&[rec(1, t)], &changes)[0].priced);
    }

    #[test]
    fn a_change_as_big_as_the_swing_is_not_beyond_it() {
        assert!(!beyond(1.5, 0.5));
        assert!(beyond(1.51, 0.5));
        assert!(!beyond(0.67, 0.5));
        assert!(beyond(0.66, 0.5));
    }

    #[test]
    fn effort_known_on_one_side_only_is_no_change() {
        let mut records = weeks(8, |_| 3.0, "2.1.352");
        records.push(with(
            rec(8 * WEEK, turn("n", Some("2.1.354"), 75_000_000, 25)),
            |t| t.effort = Some("medium".into()),
        ));
        let r = report(&records, &Changes::new(), None);
        assert_eq!(r.comparison.as_ref().unwrap().efforts_after.len(), 1);
        assert!(!render(&r).contains("changed too"), "{}", render(&r));
    }

    #[test]
    fn effort_is_compared_only_when_most_requests_on_a_side_recorded_it() {
        let effort = |known_requests| {
            let part = |requests, effort: Option<&str>| {
                with(rec(8 * WEEK, turn("n", Some("2.1.354"), 1, 20)), |t| {
                    t.requests = Some(requests);
                    t.effort = effort.map(Into::into);
                })
            };
            let mut records = weeks(8, |_| 3.0, "2.1.352");
            records.push(part(100 - known_requests, None));
            records.push(part(known_requests, Some("medium")));
            report(&records, &Changes::new(), None)
                .comparison
                .unwrap()
                .efforts_after
        };
        assert!(effort(49).is_empty());
        assert_eq!(
            effort(50),
            vec![Share {
                name: "medium".into(),
                share: 1.0
            }]
        );
    }

    #[test]
    fn shares_are_of_main_loop_requests_largest_first() {
        let mut records = weeks(8, |_| 3.0, "2.1.352");
        for (m, n) in [("b", 10), ("a", 30)] {
            records.push(with(
                rec(8 * WEEK, turn("n", Some("2.1.354"), 1, 20)),
                |t| {
                    t.model = m.into();
                    t.requests = Some(n);
                },
            ));
        }
        let c = report(&records, &Changes::new(), None).comparison.unwrap();
        assert_eq!(
            c.models_after,
            vec![
                Share {
                    name: "a".into(),
                    share: 0.75
                },
                Share {
                    name: "b".into(),
                    share: 0.25
                }
            ]
        );
        assert!(c.efforts_after.is_empty());
    }

    #[test]
    fn a_side_with_unpriced_work_gets_no_verdict() {
        let unpriced = |cache_read| {
            with(
                rec(8 * WEEK + 1, turn("n", Some("2.1.354"), 0, 0)),
                move |t| {
                    t.model = "claude-new".into();
                    t.cost_micros = None;
                    t.cache_read = cache_read;
                },
            )
        };
        let big = |cache_read| {
            with(
                rec(8 * WEEK, turn("n", Some("2.1.354"), 20_000_000, 25)),
                move |t| {
                    t.cache_read = cache_read;
                },
            )
        };
        let mut records = weeks(8, |_| 3.0, "2.1.352");
        records.push(big(10_000_000));
        records.push(unpriced(10_000_000));
        let r = report(&records, &Changes::new(), None);
        assert_eq!(r.verdict, Some(Verdict::UnpricedModel));
        assert_eq!(r.comparison.as_ref().unwrap().after.unpriced, 1);
        let out = render(&r);
        assert!(out.contains("no price for claude-new"), "{out}");
        assert!(!out.contains("costs less than"), "{out}");
        // Under 5% of the tokens it doesn't decide the verdict, and is still named.
        records.pop();
        records.push(unpriced(100_000));
        let r = report(&records, &Changes::new(), None);
        assert_eq!(r.verdict, Some(Verdict::CostsLess));
        assert!(
            render(&r).contains("no price for claude-new"),
            "{}",
            render(&r)
        );
    }

    #[test]
    fn requests_and_writes_per_commit_have_their_own_swings() {
        // Dollars and requests hold still; writes per commit grow tenfold.
        let mut records: Vec<Record> = weeks(8, |w| 3.0 + (w % 2) as f64 * 0.1, "2.1.352")
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                with(r, move |t| {
                    t.requests = Some(1_000 + 10 * (i as u64 % 2));
                    t.cache_write = 1_000_000 + 50_000 * (i as u64 % 2);
                })
            })
            .collect();
        records.push(with(
            rec(8 * WEEK, turn("n", Some("2.1.354"), 77_000_000, 25)),
            |t| {
                t.requests = Some(1_000);
                t.cache_write = 10_000_000;
            },
        ));
        let r = report(&records, &Changes::new(), None);
        let c = r.comparison.as_ref().unwrap();
        let w = c.writes.as_ref().unwrap();
        assert!(
            w.stands_out && w.ratio > 9.0 && w.swing.unwrap() < 0.2,
            "{w:?}"
        );
        let q = c.requests.as_ref().unwrap();
        assert!(!q.stands_out && (q.ratio - 1.0).abs() < 0.02, "{q:?}");
        let out = render(&r);
        let line = out
            .lines()
            .find(|l| l.contains("cache writes/commit"))
            .unwrap();
        assert!(line.contains("beyond a normal week"), "{line}");
        let line = out.lines().find(|l| l.contains("requests/commit")).unwrap();
        assert!(line.contains("within a normal week"), "{line}");
        // No writes at all means none were recorded, not a change to report.
        let last = records.pop().unwrap();
        records.push(with(last, |t| t.cache_write = 0));
        let r = report(&records, &Changes::new(), None);
        let c = r.comparison.as_ref().unwrap();
        assert!(c.writes.is_none() && c.requests.is_some(), "{c:?}");
    }

    #[test]
    fn the_same_projects_are_compared_with_their_own_before() {
        let at = |ts, v: &'static str, p: &'static str, micros, commits| {
            with(rec(ts, turn("s", Some(v), micros, commits)), move |t| {
                t.project = p.into()
            })
        };
        let now = 8 * WEEK;
        let records = vec![
            // Project a: $2 → $3 per commit. Project b: $10 → $15. All +50%.
            at(now - 3 * DAY, "2.1.352", "/a", 40_000_000, 20),
            at(now - 2 * DAY, "2.1.352", "/b", 50_000_000, 5),
            at(now, "2.1.354", "/a", 15_000_000, 5),
            at(now + 1, "2.1.354", "/b", 300_000_000, 20),
            // Under 5 commits on a side: left out.
            at(now - DAY, "2.1.352", "/c", 1_000_000, 4),
            at(now + 2, "2.1.354", "/c", 90_000_000, 9),
        ];
        let r = report(&records, &Changes::new(), Some("2.1.354"));
        let s = r
            .comparison
            .as_ref()
            .unwrap()
            .same_projects
            .as_ref()
            .unwrap();
        assert_eq!((s.projects, s.commits), (2, 25));
        assert!((s.ratio - 1.5).abs() < 1e-9, "{s:?}");
        let out = render(&r);
        assert!(
            out.contains("same 2 projects on both sides: +50% per commit"),
            "{out}"
        );
        // No project on both sides: nothing to say.
        let r = report(&records[..3], &Changes::new(), Some("2.1.354"));
        assert!(r.comparison.unwrap().same_projects.is_some());
        let r = report(&records[1..3], &Changes::new(), Some("2.1.354"));
        assert!(r.comparison.unwrap().same_projects.is_none());
    }
}
