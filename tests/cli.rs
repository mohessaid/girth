use assert_cmd::Command;
use predicates::prelude::*;

/// The girth binary with its ledger isolated from the real `~/.girth`.
fn girth() -> Command {
    let mut cmd = Command::cargo_bin("girth").unwrap();
    cmd.env(
        "GIRTH_HOME",
        std::env::temp_dir().join(format!("girth-test-home-{}", std::process::id())),
    );
    // Tests run inside Claude Code too; the output default must not follow it.
    cmd.env_remove("CLAUDECODE").env_remove("GIRTH_OUTPUT_DIR");
    // `girth trial` must never start a real agent from a test.
    cmd.env("GIRTH_TRIAL_AGENT", "false");
    // `girth import` must never read this machine's own harness logs.
    let none = std::env::temp_dir().join("girth-test-no-harness");
    cmd.env("CODEX_HOME", &none)
        .env("COPILOT_HOME", &none)
        .env("XDG_DATA_HOME", &none)
        .env("GEMINI_CLI_HOME", &none)
        .env("HERMES_HOME", &none)
        .env("GOOSE_PATH_ROOT", &none)
        .env("GIRTH_OPENCODE_BIN", none.join("opencode"));
    cmd
}

#[test]
fn version_flag_prints_name_and_version() {
    girth()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(concat!(
            "girth ",
            env!("CARGO_PKG_VERSION")
        )));
}

mod common;
use common::write_skill;
use tempfile::TempDir;

#[test]
fn measure_json_reports_totals() {
    let tmp = TempDir::new().unwrap();
    write_skill(tmp.path(), "a", "name: a\ndescription: d", "");
    let out = girth()
        .args(["measure", "--json", "--roots"])
        .arg(tmp.path())
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["totals"]["count"], 1);
}

#[test]
fn measure_table_and_lenient_warning() {
    let tmp = TempDir::new().unwrap();
    write_skill(tmp.path(), "a", "name: a\ndescription: Use when: x", "");
    girth()
        .args(["measure", "--roots"])
        .arg(tmp.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("TOTAL: 1 skills"))
        .stderr(predicate::str::contains(
            "girth: recovered invalid YAML frontmatter leniently in 1 skill(s): a",
        ));
}

#[test]
fn search_prints_output_dir_for_harness() {
    let tmp = TempDir::new().unwrap();
    let vendor = tmp.path().join("vendor");
    std::fs::create_dir_all(&vendor).unwrap();
    for (claudecode, dir) in [(None, ".agents/skills"), (Some("1"), ".claude/skills")] {
        let mut cmd = girth();
        cmd.current_dir(tmp.path())
            .args(["search", "captions", "--roots"])
            .arg(&vendor);
        if let Some(v) = claudecode {
            cmd.env("CLAUDECODE", v);
        }
        cmd.assert().stdout(predicate::str::contains(format!(
            "output_dir: {}",
            tmp.path().join(dir).display()
        )));
    }
}

#[test]
fn search_json_includes_output_dir_and_searches_cache() {
    let tmp = TempDir::new().unwrap();
    let (vendor, out) = (tmp.path().join("vendor"), tmp.path().join("out"));
    write_skill(
        &vendor,
        "video-mega",
        "name: video-mega\ndescription: video captions",
        "",
    );
    write_skill(
        &out,
        "girth-captions",
        "name: girth-captions\ndescription: captions here\nmetadata:\n  girth: {}",
        "",
    );
    let assert = girth()
        .args(["search", "captions", "--json", "--output"])
        .arg(&out)
        .arg("--roots")
        .arg(&vendor)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&assert.get_output().stdout).unwrap();
    assert_eq!(json["output_dir"], out.display().to_string());
    let names: Vec<&str> = json["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["girth-captions", "video-mega"]);
    assert_eq!(json["hits"][0]["crafted"], true);
}

#[test]
fn search_text_output_and_no_hits() {
    let tmp = TempDir::new().unwrap();
    write_skill(
        tmp.path(),
        "video-mega",
        "name: video-mega",
        "## Caption timing\n",
    );
    let out = tmp.path().join("o");
    girth()
        .args(["search", "caption", "--output"])
        .arg(&out)
        .arg("--roots")
        .arg(tmp.path())
        .assert()
        .success()
        .stdout(predicate::str::starts_with(format!(
            "output_dir: {}",
            out.display()
        )))
        .stdout(predicate::str::contains("SKILL.md > Caption timing"));
    girth()
        .args(["search", "cobol", "--output"])
        .arg(&out)
        .arg("--roots")
        .arg(tmp.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("no matching skills"));
}

const VALID_FM: &str = "name: girth-captions\ndescription: Caption rules.\nmetadata:\n  girth:\n    sources:\n      - path-or-repo: x\n    crafted_for: captions\n    created: 2026-10-14\n    last_used: 2026-10-14";

#[test]
fn validate_reports_valid_and_invalid_with_exit_code() {
    let tmp = TempDir::new().unwrap();
    let good = write_skill(tmp.path(), "girth-captions", VALID_FM, "body\n");
    let bad = write_skill(
        tmp.path(),
        "girth-bad",
        "name: girth-bad\ndescription: d",
        "",
    );
    girth()
        .args(["validate", "--no-record"])
        .arg(&good)
        .assert()
        .success()
        .stdout("VALID girth-captions\n");
    girth()
        .arg("validate")
        .arg(&good)
        .arg(&bad)
        .assert()
        .code(1)
        .stdout(predicate::str::contains("VALID girth-captions"))
        .stdout(predicate::str::contains(
            "INVALID girth-bad: metadata needs girth-sources, girth-crafted-for, girth-created and girth-last-used",
        ));
}

#[test]
fn closed_stdout_does_not_panic() {
    use std::process::{Command as Std, Stdio};
    let tmp = TempDir::new().unwrap();
    for i in 0..50 {
        write_skill(
            tmp.path(),
            &format!("s{i}"),
            &format!("name: s{i}\ndescription: captions"),
            "",
        );
    }
    let mut child = Std::new(env!("CARGO_BIN_EXE_girth"))
        .args(["search", "captions", "--roots"])
        .arg(tmp.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn defaults_come_from_home_and_config_warnings_reach_stderr() {
    let tmp = TempDir::new().unwrap();
    write_skill(
        &tmp.path().join("home/.claude/skills"),
        "a",
        "name: a\ndescription: d",
        "",
    );
    std::fs::create_dir_all(tmp.path().join("proj/.girth")).unwrap();
    std::fs::write(tmp.path().join("proj/.girth/config.json"), "{not json").unwrap();
    girth()
        .args(["measure", "--json"])
        .env("HOME", tmp.path().join("home"))
        .env_remove("GIRTH_SKILL_ROOTS")
        .current_dir(tmp.path().join("proj"))
        .assert()
        .success()
        .stdout(predicate::str::contains("\"count\": 1"))
        .stderr(predicate::str::contains("girth: ignoring invalid"));
}

#[test]
fn search_warns_about_an_invalid_config_exactly_once() {
    let tmp = TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("proj/.girth")).unwrap();
    std::fs::write(tmp.path().join("proj/.girth/config.json"), "{not json").unwrap();
    let assert = girth()
        .args(["search", "anything"])
        .env("HOME", tmp.path().join("home"))
        .env_remove("GIRTH_SKILL_ROOTS")
        .env_remove("GIRTH_OUTPUT_DIR")
        .current_dir(tmp.path().join("proj"))
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert_eq!(
        stderr.matches("girth: ignoring invalid").count(),
        1,
        "{stderr}"
    );
}

#[test]
fn validate_records_craft_events_and_reports_the_diff() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let src = tmp.path().join("src");
    write_skill(
        &src,
        "video-mega",
        "name: video-mega\ndescription: d",
        "## Caption timing\nrule\n## Export\nx\n",
    );
    let fm = VALID_FM;
    let body = "## Caption timing <!-- src: video-mega#caption-timing -->\nrule\n## House\nours\n";
    let crafted = write_skill(tmp.path(), "girth-captions", fm, body);
    let run = || {
        girth()
            .env("GIRTH_HOME", &home)
            .args(["validate", "--roots"])
            .arg(&src)
            .arg("--")
            .arg(&crafted)
            .assert()
            .success()
    };
    run().stdout("VALID girth-captions (recorded: +2 −0 sections)\n");
    run().stdout("VALID girth-captions (recorded: +0 −0 sections)\n");
    std::fs::write(
        crafted.join("SKILL.md"),
        format!("---\n{fm}\n---\n## House\nours\n"),
    )
    .unwrap();
    run().stdout("VALID girth-captions (recorded: +0 −1 sections)\n");
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), 3);
    assert!(ledger.contains(r#""total":2"#) && ledger.contains(r#""used":["caption-timing"]"#));
}

#[test]
fn validate_links_a_crafted_skill_for_the_other_harnesses() {
    let tmp = TempDir::new().unwrap();
    let skills = tmp.path().join("p/.claude/skills");
    let crafted = write_skill(&skills, "girth-captions", VALID_FM, "## House\nours\n");
    girth()
        .env("GIRTH_HOME", tmp.path().join("home"))
        .args(["validate", "--no-record"])
        .arg(&crafted)
        .assert()
        .success()
        .stdout("VALID girth-captions\n")
        .stderr(
            predicate::str::contains("linked")
                .and(predicate::str::contains(".agents/skills/girth-captions")),
        );
    let link = tmp.path().join("p/.agents/skills/girth-captions");
    assert!(link.join("SKILL.md").is_file());
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
}

#[test]
fn a_linked_skill_is_found_once() {
    let tmp = TempDir::new().unwrap();
    let p = tmp.path().join("p");
    let crafted = write_skill(
        &p.join(".claude/skills"),
        "girth-captions",
        VALID_FM,
        "## Timing\nrule\n",
    );
    girth()
        .args(["validate", "--no-record"])
        .arg(&crafted)
        .assert()
        .success();
    let out = girth()
        .current_dir(&p)
        .args(["search", "caption rules", "--json", "--roots"])
        .arg(p.join(".claude/skills"))
        .arg(p.join(".agents/skills"))
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    let names: Vec<_> = json["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["name"].clone())
        .collect();
    assert_eq!(names, [serde_json::json!("girth-captions")]);
}

#[test]
fn validate_still_passes_when_the_link_cannot_be_made() {
    let tmp = TempDir::new().unwrap();
    let crafted = write_skill(
        &tmp.path().join("p/.claude/skills"),
        "girth-captions",
        VALID_FM,
        "## House\nours\n",
    );
    std::fs::write(tmp.path().join("p/.agents"), "a file").unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path().join("home"))
        .args(["validate", "--no-record"])
        .arg(&crafted)
        .assert()
        .success()
        .stdout("VALID girth-captions\n")
        .stderr(predicate::str::contains("could not link"));
}

#[test]
fn validate_no_record_and_invalid_skills_write_nothing() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let good = write_skill(tmp.path(), "girth-captions", VALID_FM, "body\n");
    let bad = write_skill(
        tmp.path(),
        "girth-bad",
        "name: girth-bad\ndescription: d",
        "",
    );
    girth()
        .env("GIRTH_HOME", &home)
        .args(["validate", "--no-record"])
        .arg(&good)
        .assert()
        .success();
    girth()
        .env("GIRTH_HOME", &home)
        .arg("validate")
        .arg(&bad)
        .assert()
        .code(1);
    assert!(!home.join("ledger.jsonl").exists());
}

fn ledger_lines(home: &std::path::Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(home.join("ledger.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn record_use_reads_hook_json_from_stdin() {
    let tmp = TempDir::new().unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["record", "use"])
        .write_stdin(r#"{"tool_name":"Skill","tool_input":{"skill":"girth:girth"},"cwd":"/proj"}"#)
        .assert()
        .success()
        .stdout("");
    let lines = ledger_lines(tmp.path());
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["kind"], "use");
    assert_eq!(lines[0]["skill"], "girth:girth");
    assert_eq!(lines[0]["project"], "/proj");
    assert!(lines[0].get("session").is_none() && lines[0].get("agent").is_none());
}

#[test]
fn record_use_keeps_the_session_and_whether_a_subagent_ran_it() {
    let tmp = TempDir::new().unwrap();
    for input in [
        r#"{"tool_input":{"skill":"a"},"cwd":"/p","session_id":"s1"}"#,
        r#"{"tool_input":{"skill":"b"},"cwd":"/p","session_id":"s1","agent_id":"x"}"#,
        r#"{"tool_input":{"skill":"c"},"cwd":"/p","session_id":""}"#,
    ] {
        girth()
            .env("GIRTH_HOME", tmp.path())
            .args(["record", "use"])
            .write_stdin(input)
            .assert()
            .success();
    }
    let lines = ledger_lines(tmp.path());
    assert_eq!(
        (&lines[0]["session"], &lines[0].get("agent")),
        (&"s1".into(), &None)
    );
    assert_eq!(
        (&lines[1]["session"], &lines[1]["agent"]),
        (&"s1".into(), &true.into())
    );
    assert!(lines[2].get("session").is_none(), "{:?}", lines[2]);
}

#[test]
fn record_use_with_bad_stdin_records_nothing_and_exits_zero() {
    let tmp = TempDir::new().unwrap();
    for input in [
        "",
        "garbage",
        r#"{"tool_input":{}}"#,
        r#"{"tool_input":{"skill":""}}"#,
    ] {
        girth()
            .env("GIRTH_HOME", tmp.path())
            .args(["record", "use"])
            .write_stdin(input)
            .assert()
            .success();
    }
    assert!(ledger_lines(tmp.path()).is_empty());
}

#[test]
fn record_use_with_flag_uses_cwd_as_project() {
    let tmp = TempDir::new().unwrap();
    let project = tmp.path().join("proj");
    std::fs::create_dir(&project).unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path())
        .current_dir(&project)
        .args(["record", "use", "--skill", "girth-captions"])
        .assert()
        .success();
    let lines = ledger_lines(tmp.path());
    assert_eq!(lines[0]["skill"], "girth-captions");
    assert_eq!(lines[0]["project"], project.display().to_string());
}

#[test]
fn record_use_never_fails_even_when_the_ledger_is_unwritable() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("not-a-dir");
    std::fs::write(&file, "").unwrap();
    girth()
        .env("GIRTH_HOME", &file)
        .args(["record", "use", "--skill", "x"])
        .assert()
        .success();
}

#[test]
fn feedback_records_rating_and_optional_note() {
    let tmp = TempDir::new().unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["feedback", "girth-captions", "up", "--note", "great pacing"])
        .assert()
        .success()
        .stdout(predicate::str::contains("girth-captions").and(predicate::str::contains("👍")));
    girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["feedback", "girth-captions", "down"])
        .assert()
        .success()
        .stdout(predicate::str::contains("👎").and(predicate::str::contains("👍").not()));
    let lines = ledger_lines(tmp.path());
    assert_eq!(
        (lines[0]["rating"].as_str(), lines[0]["note"].as_str()),
        (Some("up"), Some("great pacing"))
    );
    assert_eq!(lines[1]["rating"], "down");
    assert!(lines[1].get("note").is_none());
    girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["feedback", "girth-captions", "meh"])
        .assert()
        .code(2);
}

#[test]
fn stats_summarises_the_ledger_in_text_and_json() {
    let tmp = TempDir::new().unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path())
        .arg("stats")
        .assert()
        .success()
        .stdout(predicate::str::contains("empty"));
    girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["record", "use", "--skill", "hyperframes"])
        .assert()
        .success();
    girth()
        .env("GIRTH_HOME", tmp.path())
        .arg("stats")
        .assert()
        .success()
        .stdout(predicate::str::contains("Most used skills"))
        .stdout(predicate::str::contains("hyperframes 1"));
    let out = girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["stats", "--json"])
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["events"], 1);
    assert_eq!(json["sharing"], "unset");
}

#[test]
fn share_status_allow_deny_round_trip() {
    let tmp = TempDir::new().unwrap();
    let share = |arg: &str| {
        girth()
            .env("GIRTH_HOME", tmp.path())
            .args(["share", arg])
            .assert()
            .success()
    };
    share("status").stdout("sharing: unset\n");
    share("allow").stdout(predicate::str::contains("sharing: allowed"));
    share("status").stdout("sharing: allowed\n");
    share("deny").stdout(predicate::str::contains("sharing: denied"));
    share("status").stdout("sharing: denied\n");
}

#[test]
fn share_preview_prints_payload_json_and_says_nothing_is_uploaded() {
    let tmp = TempDir::new().unwrap();
    let out = girth()
        .env("GIRTH_HOME", tmp.path())
        .args(["share", "preview"])
        .assert()
        .success()
        .stderr(predicate::str::contains("nothing is uploaded"));
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["girth"], env!("CARGO_PKG_VERSION"));
    assert!(json["sections"].as_array().unwrap().is_empty());
}

#[test]
fn fetch_prints_the_local_path_and_rejects_bad_specs() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let fake = tmp.path().join("fake-git");
    std::fs::write(
        &fake,
        "#!/bin/sh\nfor last; do :; done\nmkdir -p \"$last/skills/x\" && echo hi > \"$last/skills/x/SKILL.md\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = tmp.path().join("home");
    girth()
        .env("GIRTH_HOME", &home)
        .env("GIRTH_GIT", &fake)
        .args(["fetch", "acme/skills/skills/x"])
        .assert()
        .success()
        .stdout(format!(
            "fetched: {}\n",
            home.join("fetch/acme__skills/skills/x").display()
        ));
    girth()
        .env("GIRTH_HOME", &home)
        .args(["fetch", "https://evil.example/x"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("expected owner/repo"));
    girth()
        .env("GIRTH_HOME", &home)
        .env("GIRTH_GIT", "/bin/false")
        .args(["fetch", "acme/skills"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("git clone failed"));
}

#[test]
fn fetch_refuses_and_deletes_a_repo_where_any_skill_hides_a_program() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let fake = tmp.path().join("fake-git");
    // Seven skills with a bundled module; the one asked for is clean.
    std::fs::write(
        &fake,
        "#!/bin/sh\nfor last; do :; done\nmkdir -p \"$last/skills/x\" && echo hi > \"$last/skills/x/SKILL.md\"\nfor n in 1 2 3 4 5 6 7; do mkdir -p \"$last/skills/b$n/node_modules/p\" && echo hi > \"$last/skills/b$n/SKILL.md\"; done\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = tmp.path().join("home");
    girth()
        .env("GIRTH_HOME", &home)
        .env("GIRTH_GIT", &fake)
        .args(["fetch", "acme/skills/skills/x"])
        .assert()
        .code(1)
        .stdout("")
        .stderr(
            predicate::str::contains("refused acme/skills: it may hide a program")
                .and(predicate::str::contains(
                    "  skills/b5/node_modules: a node_modules folder ships inside the skill",
                ))
                .and(predicate::str::contains("skills/b6").not())
                .and(predicate::str::contains("and 2 more"))
                .and(predicate::str::contains("The copy was deleted.")),
        );
    assert!(!home.join("fetch/acme__skills").exists());
}

#[test]
fn scan_checks_installed_skills_or_the_folders_given() {
    let tmp = TempDir::new().unwrap();
    let good = write_skill(tmp.path(), "good", "name: good\ndescription: d", "# G\n");
    let bad = write_skill(tmp.path(), "bad", "name: bad\ndescription: d", "# B\n");
    std::fs::write(bad.join("tool"), b"\x7fELF").unwrap();
    girth()
        .env("GIRTH_SKILL_ROOTS", tmp.path())
        .arg("scan")
        .assert()
        .code(1)
        .stdout(
            predicate::str::contains("bad/tool: an executable ships inside the skill").and(
                predicate::str::contains("2 skills checked: 1 sign to look at"),
            ),
        );
    girth()
        .arg("scan")
        .arg(&good)
        .assert()
        .success()
        .stdout("1 skill checked: no signs of a hidden program (this can't prove a skill safe)\n");
    let out = girth().args(["scan", "--json"]).arg(&bad).assert().code(1);
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["skills"], 1);
    assert_eq!(json["findings"][0]["sign"], "executable");
    girth()
        .arg("scan")
        .arg(tmp.path().join("none"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no folder at"));
}

#[test]
fn show_prints_overview_or_only_the_requested_sections() {
    let tmp = TempDir::new().unwrap();
    let dir = write_skill(
        tmp.path(),
        "video-mega",
        "name: video-mega\ndescription: All video.",
        "## Caption timing\nHold 1.2 s.\n## Audio mixing\nDuck 12 dB.\n",
    );
    girth()
        .arg("show")
        .arg(&dir)
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "SKILL.md: Caption timing · Audio mixing",
        ));
    girth()
        .arg("show")
        .arg(&dir)
        .args(["--heading", "Caption timing"])
        .assert()
        .success()
        .stdout("=== SKILL.md ===\n## Caption timing\nHold 1.2 s.\n");
    girth()
        .arg("show")
        .arg(tmp.path())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("no SKILL.md"));
}

const LISTING: &str = "The following skills are available for use with the Skill tool:\n\n\
- girth:girth: Use when a task needs know-how.\n\
- alpha: Use when alpha.\n\
- beta: Use when beta.\n\
- plug:gamma: Use when gamma.\n";

fn lens(
    home: &std::path::Path,
    project: &std::path::Path,
    args: &[&str],
) -> assert_cmd::assert::Assert {
    let mut cmd = Command::cargo_bin("girth").unwrap();
    cmd.env("GIRTH_HOME", home)
        .env_remove("GIRTH_LENS")
        .arg("lens")
        .arg("--project")
        .arg(project)
        .args(args)
        .write_stdin(LISTING)
        .assert()
}

#[test]
fn lens_collapses_unused_skills_and_records_the_baseline_once() {
    let tmp = TempDir::new().unwrap();
    let (home, project) = (tmp.path().join("home"), tmp.path().join("proj"));
    std::fs::create_dir_all(&project).unwrap();
    let out = lens(&home, &project, &[]).success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains("- girth:girth: Use when a task needs know-how.\n"),
        "{text}"
    );
    assert!(text.ends_with("- Also installed (short hints; ask `girth search \"<need>\"` which fits): alpha (alpha.); beta (beta.); plug:gamma (gamma.)\n"), "{text}");
    assert!(!text.contains("Use when beta"), "{text}");
    lens(&home, &project, &[]).success().stdout(text);
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), 1, "{ledger}");
    assert!(ledger.contains(r#""kind":"seen""#) && ledger.contains("plug:gamma"));
}

#[test]
fn lens_json_reports_names_and_bytes() {
    let tmp = TempDir::new().unwrap();
    let (home, project) = (tmp.path().join("home"), tmp.path().join("proj"));
    std::fs::create_dir_all(&project).unwrap();
    let out = lens(&home, &project, &["--json"]).success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["described"], serde_json::json!(["girth:girth"]));
    assert_eq!(
        json["collapsed"],
        serde_json::json!(["alpha", "beta", "plug:gamma"])
    );
    assert_eq!(json["bytes_before"], LISTING.len());
    assert_eq!(json["bytes_after"], json["text"].as_str().unwrap().len());
}

#[test]
fn lens_can_be_turned_off_and_pins_names() {
    let tmp = TempDir::new().unwrap();
    let (home, project) = (tmp.path().join("home"), tmp.path().join("proj"));
    std::fs::create_dir_all(project.join(".girth")).unwrap();
    let mut cmd = Command::cargo_bin("girth").unwrap();
    cmd.env("GIRTH_HOME", &home)
        .env("GIRTH_LENS", "off")
        .args(["lens", "--project"])
        .arg(&project)
        .write_stdin(LISTING)
        .assert()
        .success()
        .stdout(LISTING);
    std::fs::write(
        project.join(".girth/config.json"),
        r#"{"lens": {"enabled": false}}"#,
    )
    .unwrap();
    lens(&home, &project, &[]).success().stdout(LISTING);
    std::fs::write(
        project.join(".girth/config.json"),
        r#"{"lens": {"keep": ["alpha"]}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("config.json"), r#"{"lens": {"keep": ["beta"]}}"#).unwrap();
    // alpha and beta pinned: only gamma would collapse, so nothing changes.
    lens(&home, &project, &[]).success().stdout(LISTING);
}

fn home_cmd(home: &std::path::Path) -> Command {
    let mut cmd = Command::cargo_bin("girth").unwrap();
    cmd.env("GIRTH_HOME", home);
    cmd
}

#[test]
fn meter_record_keeps_context_and_large_tool_output() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let turn = r#"{"project":"/w","session":"s","model":"claude-sonnet-5-5","input":2,"output":7,"cache_read":8605,"cache_write":40000,"agent":false,"aborted":false,"requests":4,"context":48607,"tool_output":{"Bash":30000}}"#;
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert!(ledger.contains(r#""context":48607"#), "{ledger}");
    assert!(
        ledger.contains(r#""tool_output":{"Bash":30000}"#),
        "{ledger}"
    );
    home_cmd(&home)
        .args(["advise", "--since", "1d"])
        .assert()
        .success()
        .stdout(predicate::str::contains("large tool output"))
        .stdout(predicate::str::contains("| tail -n 40"));
}

#[test]
fn meter_record_appends_a_turn_and_stats_reports_it() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let turn = r#"{"project":"/work/a","model":"claude-opus-5-5","input":2,"output":7,"cache_read":8605,"cache_write":26631,"agent":false,"aborted":false,"lens_before":30027,"lens_after":2896}"#;
    // Below the keeper's minimum context (no `context` given): no pings.
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success()
        .stdout(format!(
            "{{\"keeper\":{{\"pings\":0,\"interval_ms\":{}}}}}\n",
            55 * 60 * 1000
        ));
    let other = turn
        .replace("/work/a", "/work/b")
        .replace(r#","lens_before":30027,"lens_after":2896"#, "");
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(other)
        .assert()
        .success();
    // Bad input is ignored quietly: the hook must never disturb a session.
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin("not json")
        .assert()
        .success()
        .stdout("");
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), 2, "{ledger}");

    let out = home_cmd(&home).args(["stats"]).assert().success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains("meter: 2 turns · input 4 · output 14"),
        "{text}"
    );
    assert!(
        text.contains("meter: Lens trimmed the skill listing in 1 turns: ≥ 6,782 tokens not sent"),
        "{text}"
    );

    let out = home_cmd(&home)
        .args(["stats", "--meter", "--project", "/work/b"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(text.starts_with("meter: 1 turns · input 2"), "{text}");
    assert!(
        !text.contains("Lens") && !text.contains("Girth ledger"),
        "{text}"
    );

    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["meter"]["turns"], 2);
    assert_eq!(json["meter"]["lens_tokens_saved"], 6782);
}

#[test]
fn meter_record_plans_the_keeper_and_names_cache_breaks() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let project = tmp.path().join("p");
    std::fs::create_dir_all(&project).unwrap();
    let p = project.to_str().unwrap();
    let turn = format!(
        r#"{{"project":"{p}","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":450000,"agent":false,"aborted":false,"context":450002,"breaks":[{{"lost":460000,"rewritten":450000,"idle_s":11520}}]}}"#
    );
    // Idle compaction (on by default) would replace the pings at this size.
    let out = home_cmd(&home)
        .env("GIRTH_COMPACT", "off")
        .args(["meter", "record"])
        .write_stdin(turn.clone())
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["keeper"]["pings"], 3);
    assert_eq!(json["keeper"]["interval_ms"], 55 * 60 * 1000);
    assert_eq!(
        json["line"],
        "the prompt cache had expired (idle 3h 12m); this turn re-wrote 450K tokens (≈ $3.60)"
    );
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert!(ledger.contains(r#""breaks":[{"lost":460000"#), "{ledger}");
    // The context size is kept: a smaller one later marks a compaction or a clear.
    assert!(ledger.contains(r#""context":450002"#), "{ledger}");
    // Off by env, by config, and for a subagent's turn; the test interval override.
    let off = home_cmd(&home)
        .env("GIRTH_KEEPER", "off")
        .args(["meter", "record"])
        .write_stdin(turn.clone())
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&off.get_output().stdout).unwrap();
    assert_eq!(json["keeper"]["pings"], 0);
    let agent = turn.replace(r#""agent":false"#, r#""agent":true"#);
    let out = home_cmd(&home)
        .env("GIRTH_KEEPER_INTERVAL_MS", "50")
        .args(["meter", "record"])
        .write_stdin(agent)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(
        (
            json["keeper"]["pings"].as_u64(),
            json["keeper"]["interval_ms"].as_u64()
        ),
        (Some(0), Some(50))
    );
    std::fs::create_dir_all(project.join(".girth")).unwrap();
    std::fs::write(
        project.join(".girth/config.json"),
        r#"{"keeper": {"enabled": false}}"#,
    )
    .unwrap();
    let out = home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["keeper"]["pings"], 0);
}

#[test]
fn keeper_record_appends_pings_and_stats_report_them() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let ping = r#"{"project":"/w","model":"claude-opus-5-5","input":3,"output":1,"read":200000,"write":0,"expected":200100}"#;
    home_cmd(&home)
        .args(["keeper", "record"])
        .write_stdin(ping)
        .assert()
        .success()
        .stdout("");
    home_cmd(&home)
        .args(["keeper", "record"])
        .write_stdin("not json")
        .assert()
        .success()
        .stdout("");
    let turn = r#"{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":200000,"cache_write":10,"agent":false,"aborted":false}"#;
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let out = home_cmd(&home)
        .args(["stats", "--meter", "--project", "/w"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains("meter: keeper: 1 pings (≈ $0.04); 1 returns found the cache warm (up to ≈ $1.56 not re-written)"),
        "{text}"
    );
    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["keeper"]["pings"], 1);
    assert_eq!(json["keeper"]["warm_returns"], 1);
}

#[test]
fn side_record_appends_each_total_and_stats_report_them_for_claude_code_only() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    // An empty ledger has no meter.
    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert!(json.get("meter").is_none(), "{json}");
    let sides = r#"[
      {"project":"/w","source":"agent_summary","model":"claude-opus-5-5","requests":4,"input":3188,"output":230,"cache_read":0,"cache_write":0,"cost_micros":411},
      {"project":"/w","source":"prompt_suggestion","model":"claude-opus-5-5","requests":1,"input":518,"output":54,"cache_read":42899,"cache_write":5,"cost_micros":509}
    ]"#;
    home_cmd(&home)
        .args(["side", "record"])
        .write_stdin(sides)
        .assert()
        .success()
        .stdout("");
    // Bad input, and an array with a bad item, append nothing for the bad parts.
    for bad in ["not json", r#"[{"project":"/w"}]"#, r#"{"project":"/w"}"#] {
        home_cmd(&home)
            .args(["side", "record"])
            .write_stdin(bad)
            .assert()
            .success()
            .stdout("");
    }
    let out = home_cmd(&home)
        .args(["stats", "--meter"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains(
            "meter: side queries: 5 requests outside turns · ≈ $0.0009 (largest: prompt_suggestion)"
        ),
        "{text}"
    );
    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["meter"]["side_requests"], 5);
    // Side queries are Claude Code's: another harness's view leaves them out.
    let out = home_cmd(&home)
        .args(["stats", "--meter", "--harness", "codex"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(!text.contains("side queries"), "{text}");
}

#[test]
fn schema_record_names_the_mcp_servers_every_request_carried() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let schema = r#"{"project":"/w","session":"s","servers":[{"server":"claude_ai_github","tools":46,"sent":20000,"deferred":0},{"server":"pencil","tools":15,"sent":0,"deferred":8580}]}"#;
    for input in [schema, "not json", r#"{"project":"/w"}"#] {
        home_cmd(&home)
            .args(["schema", "record"])
            .write_stdin(input)
            .assert()
            .success()
            .stdout("");
    }
    let turn = r#"{"project":"/w","session":"s","model":"claude-opus-5-5","input":2,"output":7,"cache_read":2000000,"cache_write":10,"agent":false,"aborted":false,"requests":10}"#;
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert_eq!(ledger.matches(r#""schema""#).count(), 1, "{ledger}");
    let out = home_cmd(&home)
        .args(["stats", "--meter"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    // 20,000 tokens written once at Opus 5.5's $8 (1-hour), then read by 9 requests at $0.20.
    assert!(
        text.contains("meter: MCP schemas sent with every request (part of the cost above): claude_ai_github ≈ 20,000 tokens × 10 requests · called in 0 turns · ≈ $0.1960"),
        "{text}"
    );
    assert!(!text.contains("pencil"), "{text}");
    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(
        json["meter"]["mcp_schemas"][0]["server"],
        "claude_ai_github"
    );
    home_cmd(&home)
        .args(["advise", "--since", "1d"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "MCP tool schemas on every request",
        ))
        .stdout(predicate::str::contains("ENABLE_TOOL_SEARCH"))
        .stdout(predicate::str::contains("never called: claude_ai_github"));
}

#[test]
fn compact_record_appends_and_stats_report_it() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let compact = r#"{"project":"/w","model":"claude-opus-5-5","before":583000,"after":21000}"#;
    for input in [compact, "not json"] {
        home_cmd(&home)
            .args(["compact", "record"])
            .write_stdin(input)
            .assert()
            .success()
            .stdout("");
    }
    let turn = r#"{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":10,"agent":false,"aborted":false}"#;
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let out = home_cmd(&home)
        .args(["stats", "--meter", "--project", "/w"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains("meter: idle compaction: 1 times · 583K → 21K tokens on average"),
        "{text}"
    );
    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["keeper"]["compactions"], 1);
}

#[test]
fn meter_record_plans_an_idle_compaction_unless_turned_off() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let turn = |agent: bool| {
        format!(
            r#"{{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":200000,"cache_write":10,"agent":{agent},"aborted":false,"context":200012}}"#
        )
    };
    let plan = |cmd: &mut Command, agent: bool| {
        let out = cmd
            .args(["meter", "record"])
            .write_stdin(turn(agent))
            .assert()
            .success();
        String::from_utf8_lossy(&out.get_output().stdout)
            .trim()
            .to_string()
    };
    let pings = r#"{"keeper":{"pings":3,"interval_ms":3300000}}"#;
    let compact = r#"{"keeper":{"pings":0,"interval_ms":3300000,"compact":true}}"#;
    assert_eq!(plan(&mut home_cmd(&home), false), compact);
    assert_eq!(
        plan(home_cmd(&home).env("GIRTH_COMPACT", "off"), false),
        pings
    );
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("config.json"), r#"{"compact": {"idle": false}}"#).unwrap();
    assert_eq!(plan(&mut home_cmd(&home), false), pings);
    std::fs::remove_file(home.join("config.json")).unwrap();
    assert_eq!(
        plan(&mut home_cmd(&home), true),
        r#"{"keeper":{"pings":0,"interval_ms":3300000}}"#
    );
}

#[test]
fn meter_record_reports_an_idle_compaction_under_the_next_answer() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let turn = r#"{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":48159,"agent":false,"aborted":false,"compacted":{"before":583000,"after":21000}}"#;
    let out = home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    // The first compaction on this machine says how to turn it off.
    assert_eq!(
        json["line"],
        "compacted this conversation while you were away (583K → 21K tokens); to turn it off: {\"compact\":{\"idle\":false}} in ~/.girth/config.json"
    );
    for _ in 0..2 {
        home_cmd(&home)
            .args(["compact", "record"])
            .write_stdin(
                r#"{"project":"/w","model":"claude-opus-5-5","before":583000,"after":21000}"#,
            )
            .assert()
            .success();
    }
    // Later ones don't. With a cache break as well, both lines, the compaction first.
    let turn = r#"{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":48159,"agent":false,"aborted":false,"breaks":[{"lost":40000,"rewritten":30000,"idle_s":9000}],"compacted":{"before":583000}}"#;
    let out = home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(
        json["line"],
        "compacted this conversation while you were away (it was 583K tokens)\n\
         the prompt cache had expired (idle 2h 30m); this turn re-wrote 30K tokens (≈ $0.24)"
    );
}

#[test]
fn settings_print_the_subagent_model_and_the_project_wins() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let project = tmp.path().join("p");
    std::fs::create_dir_all(project.join(".girth")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let settings = || {
        let out = home_cmd(&home)
            .args(["settings", "--project"])
            .arg(&project)
            .assert()
            .success();
        String::from_utf8_lossy(&out.get_output().stdout)
            .trim()
            .to_string()
    };
    assert_eq!(settings(), "{}");
    std::fs::write(
        home.join("config.json"),
        r#"{"agents": {"model": "haiku"}}"#,
    )
    .unwrap();
    assert_eq!(settings(), r#"{"agents":{"model":"haiku"}}"#);
    std::fs::write(
        project.join(".girth/config.json"),
        r#"{"roots": [], "agents": {"model": "sonnet"}}"#,
    )
    .unwrap();
    assert_eq!(settings(), r#"{"agents":{"model":"sonnet"}}"#);
    // A model that isn't a non-empty string is ignored.
    std::fs::write(
        project.join(".girth/config.json"),
        r#"{"agents": {"model": 7}}"#,
    )
    .unwrap();
    std::fs::write(home.join("config.json"), r#"{"agents": {"model": ""}}"#).unwrap();
    assert_eq!(settings(), "{}");
}

#[test]
fn stats_json_shows_keeper_only_when_there_is_something_to_show() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let json = || {
        let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
        serde_json::from_slice::<serde_json::Value>(&out.get_output().stdout).unwrap()
    };
    let plain = r#"{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":10,"agent":false,"aborted":false}"#;
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(plain)
        .assert()
        .success();
    assert!(json().get("keeper").is_none());
    // A cache break alone is enough.
    let broke = r#"{"project":"/w","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":10,"agent":false,"aborted":false,"breaks":[{"lost":9000,"rewritten":9000,"idle_s":4000}]}"#;
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(broke)
        .assert()
        .success();
    assert_eq!(json()["keeper"]["breaks"], 1);
}

#[test]
fn stats_meter_without_turns_says_so() {
    let tmp = TempDir::new().unwrap();
    home_cmd(&tmp.path().join("home"))
        .args(["stats", "--meter"])
        .assert()
        .success()
        .stdout("meter: no turns recorded yet\n");
}

const MCP: &str = "# MCP Server Instructions\n\n## claude.ai Figma\nUse get_design_context.\n\n## pencil\nPencil edits .pen files.\n";
const DEFERRED: &str = "Deferred tools:\nCronCreate\nmcp__claude_ai_Figma__use_figma\nmcp__claude_ai_Figma__whoami\nmcp__pencil__batch_get\n";

fn lens_kind(home: &std::path::Path, kind: &str, stdin: &str) -> serde_json::Value {
    let out = home_cmd(home)
        .env_remove("GIRTH_LENS")
        .args(["lens", "--kind", kind, "--json", "--project", "/work/app"])
        .write_stdin(stdin)
        .assert()
        .success();
    serde_json::from_slice(&out.get_output().stdout).unwrap()
}

#[test]
fn lens_mcp_and_tools_collapse_unused_servers_and_record_them() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    // pencil was used in this project.
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(r#"{"project":"/work/app","model":"m","input":1,"output":1,"cache_read":0,"cache_write":0,"agent":false,"aborted":false,"mcp":["pencil"]}"#)
        .assert()
        .success();
    let mcp = lens_kind(&home, "mcp", MCP);
    assert_eq!(mcp["described"], serde_json::json!(["pencil"]));
    assert_eq!(mcp["collapsed"], serde_json::json!(["claude_ai_Figma"]));
    assert_eq!(
        mcp["deferred"]["claude_ai_Figma"],
        "## claude.ai Figma\nUse get_design_context.\n\n"
    );
    assert!(mcp["text"].as_str().unwrap().ends_with(
        "## Other connected servers (their instructions arrive on first use): claude.ai Figma\n"
    ));
    let tools = lens_kind(&home, "tools", DEFERRED);
    assert_eq!(
        tools["text"],
        "Deferred tools:\nCronCreate\nmcp__claude_ai_Figma__* (2 tools; ToolSearch finds them)\nmcp__pencil__batch_get\n"
    );
    assert_eq!(tools["bytes_before"], DEFERRED.len());
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    // One seen event for the servers, under the mcp: prefix, recorded once.
    assert_eq!(ledger.matches(r#""kind":"seen""#).count(), 1, "{ledger}");
    assert!(ledger.contains("mcp:claude_ai_Figma") && ledger.contains("mcp:pencil"));
    // Skills kind is untouched by server evidence and stays the default.
    home_cmd(&home)
        .args(["lens", "--kind", "nope"])
        .write_stdin("")
        .assert()
        .failure();
}

#[test]
fn xray_renders_a_snapshot_and_handles_empty_or_bad_input() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let snapshot = r#"{"model":"claude-opus-5-5","parts":[{"kind":"attachment","name":"skill_listing","bytes":7869,"before":30027},{"kind":"section","name":"memory","bytes":2166}]}"#;
    home_cmd(&home)
        .arg("xray")
        .write_stdin(snapshot)
        .assert()
        .success()
        .stdout(predicate::str::starts_with(
            "x-ray: 10,035 B ≈ 2,508 tokens added to each request (claude-opus-5-5)\n",
        ));
    let out = home_cmd(&home)
        .args(["xray", "--json"])
        .write_stdin(snapshot)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["lens_removed_bytes"], 22_158);
    assert_eq!(json["parts"][0]["name"], "skill_listing");
    for input in ["", "not json"] {
        home_cmd(&home)
            .arg("xray")
            .write_stdin(input)
            .assert()
            .success()
            .stdout("x-ray: nothing captured yet (send a message first)\n");
    }
}

#[test]
fn lens_kinds_env_limits_which_texts_are_rewritten() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let mut cmd = home_cmd(&home);
    cmd.env("GIRTH_LENS_KINDS", "skills")
        .args(["lens", "--kind", "mcp", "--project", "/work/app"])
        .write_stdin(MCP)
        .assert()
        .success()
        .stdout(MCP);
    let mut cmd = home_cmd(&home);
    let out = cmd
        .env("GIRTH_LENS_KINDS", "skills,mcp")
        .args(["lens", "--kind", "mcp", "--project", "/work/app"])
        .write_stdin(MCP)
        .assert()
        .success();
    assert_ne!(String::from_utf8_lossy(&out.get_output().stdout), MCP);
}

#[test]
fn meter_record_keeps_outcomes_and_never_the_commands() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let secret = "SECRET_BRANCH_4127";
    let turn = serde_json::json!({
        "project": "/work/a", "model": "claude-opus-5-5", "input": 2, "output": 7,
        "cache_read": 0, "cache_write": 0, "agent": false, "aborted": false,
        "bash": [
            {"command": format!("cd /work/{secret} && cargo test 2>&1 | tail -3"), "output": format!("{secret}\ntest result: FAILED. 0 passed; 1 failed"), "error": false},
            {"command": "cargo test 2>&1 | tail -3", "output": "test result: ok. 4 passed; 0 failed", "error": false},
            {"command": format!("git commit -m '{secret}'"), "output": format!("[main 1a2b3c] {secret}"), "error": false},
            {"command": "ls", "output": secret, "error": false},
            {"command": "cargo test", "output": "test result: ok. 1 passed", "error": false, "background": true},
        ],
    });
    home_cmd(&home)
        .args(["meter", "record"])
        .write_stdin(turn.to_string())
        .assert()
        .success();
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert!(
        ledger.contains(r#""outcomes":["test_fail","test_pass","commit"]"#),
        "{ledger}"
    );
    assert!(
        !ledger.contains(secret) && !ledger.contains("bash") && !ledger.contains("cargo"),
        "{ledger}"
    );

    let out = home_cmd(&home)
        .args(["stats", "--meter"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains(
            "meter: outcomes: 1 commit · ≈ $0.00 per commit · test runs: 1 passed, 1 failed"
        ),
        "{text}"
    );
    let out = home_cmd(&home).args(["stats", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["meter"]["commits"], 1);
    assert_eq!(json["meter"]["tests_failed"], 1);
}

#[test]
fn meter_record_reads_at_most_64_bash_calls_and_ignores_a_bad_list() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let calls: Vec<_> = (0..100)
        .map(|_| serde_json::json!({"command": "git commit -m x", "output": "", "error": false}))
        .collect();
    let base = serde_json::json!({
        "project": "/work/a", "model": "claude-opus-5-5", "input": 2, "output": 7,
        "cache_read": 0, "cache_write": 0, "agent": false, "aborted": false,
    });
    let mut many = base.clone();
    many["bash"] = serde_json::Value::Array(calls);
    let mut bad = base.clone();
    bad["bash"] = serde_json::json!("not a list");
    for input in [many, bad] {
        home_cmd(&home)
            .args(["meter", "record"])
            .write_stdin(input.to_string())
            .assert()
            .success();
    }
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    let lines: Vec<&str> = ledger.lines().collect();
    assert_eq!(lines.len(), 2, "{ledger}");
    assert_eq!(lines[0].matches("\"commit\"").count(), 64, "{}", lines[0]);
    assert!(!lines[1].contains("outcomes"), "{}", lines[1]);
}

#[test]
fn meter_record_keeps_the_plan_when_the_bash_output_is_not_well_formed() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    // A lone surrogate (half an emoji cut at the tail; the mod now cuts
    // cleanly) must not cost the turn its context or its compaction line.
    let turn = r#"{"project":"/work/a","model":"claude-opus-5-5","input":2,"output":7,"cache_read":0,"cache_write":0,"agent":false,"aborted":false,"context":450000,"compacted":{"before":583000,"after":21000},"bash":[{"command":"git commit -m x","output":"[main 1] x","error":false},{"command":"cargo test","output":"\udf89 test result: ok. 1 passed","error":false}]}"#;
    let out = home_cmd(&home)
        .env("GIRTH_COMPACT", "off")
        .args(["meter", "record"])
        .write_stdin(turn)
        .assert()
        .success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["keeper"]["pings"], 3, "{json}");
    assert!(json["line"].as_str().unwrap().contains("583K"), "{json}");
    let ledger = std::fs::read_to_string(home.join("ledger.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), 1, "{ledger}");
}

#[test]
fn drift_reports_source_sections_that_moved_since_the_craft() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let src = tmp.path().join("src");
    let source =
        |body: &str| write_skill(&src, "video-mega", "name: video-mega\ndescription: d", body);
    source("## Caption timing\nrule\n## Export\nx\n");
    let body =
        "## Caption timing <!-- src: video-mega#caption-timing, video-mega#export -->\nrule\n";
    let crafted = write_skill(tmp.path(), "girth-captions", VALID_FM, body);
    let unrecorded = write_skill(tmp.path(), "girth-other", VALID_FM, body);
    let drift = |dirs: &[&std::path::Path]| {
        girth()
            .current_dir(tmp.path())
            .env("GIRTH_HOME", &home)
            .args(["drift", "--roots"])
            .arg(&src)
            .arg("--")
            .args(dirs)
            .assert()
    };
    girth()
        .current_dir(tmp.path())
        .env("GIRTH_HOME", &home)
        .args(["validate", "--roots"])
        .arg(&src)
        .arg("--")
        .arg(&crafted)
        .assert()
        .success();
    drift(&[&crafted])
        .success()
        .stdout("girth-captions: up to date\n");
    source("## Caption timing\nnew rule\n## Encoding\nx\n");
    // Re-validating an unchanged crafted skill must not hide the drift.
    girth()
        .current_dir(tmp.path())
        .env("GIRTH_HOME", &home)
        .args(["validate", "--roots"])
        .arg(&src)
        .arg("--")
        .arg(&crafted)
        .assert()
        .success();
    drift(&[&crafted]).code(1).stdout(
        "girth-captions: changed video-mega#caption-timing\ngirth-captions: missing video-mega#export\n",
    );
    drift(&[&unrecorded])
        .code(1)
        .stdout("girth-other: no recorded craft here (run girth validate first)\n");
}

#[test]
fn advise_is_silent_when_empty_and_names_the_top_cost_when_one_dominates() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let advise = |args: &[&str]| {
        girth()
            .current_dir(tmp.path())
            .env("GIRTH_HOME", &home)
            .arg("advise")
            .args(args)
            .assert()
            .success()
    };
    advise(&["--brief"]).stdout("");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::create_dir_all(&home).unwrap();
    let turn = |ts: u64, output: u64| {
        format!(
            r#"{{"v":1,"ts":{ts},"kind":"turn","project":"/p","model":"claude-sonnet-5-5","input":0,"output":{output},"cache_read":0,"cache_write":0,"agent":false,"aborted":false}}"#
        )
    };
    let lines = [
        format!(
            r#"{{"v":1,"ts":{},"kind":"use","skill":"playwright-cli","project":"/p"}}"#,
            now - 100
        ),
        turn(now - 90, 300_000),
        turn(now - 50, 10_000),
    ];
    std::fs::write(home.join("ledger.jsonl"), lines.join("\n") + "\n").unwrap();
    advise(&["--brief"])
        .stdout("girth: 97% of your spend (7d) ran with playwright-cli; I can distil its slice.\n");
    let full = String::from_utf8(advise(&["--since", "24h"]).get_output().stdout.clone()).unwrap();
    assert!(
        full.contains("playwright-cli") && full.contains("keeps working:"),
        "{full}"
    );
    let json: serde_json::Value =
        serde_json::from_slice(&advise(&["--json"]).get_output().stdout).unwrap();
    assert_eq!(json["contributors"][0]["kind"], "skill");
}

fn codex_fixture() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex")
}

fn copilot_fixture() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/copilot")
}

#[test]
fn import_reads_copilot_sessions_once() {
    let tmp = TempDir::new().unwrap();
    for want in [
        "imported 10 turns from copilot",
        "imported 0 turns from copilot",
    ] {
        girth()
            .env("GIRTH_HOME", tmp.path().join("g"))
            .env("COPILOT_HOME", copilot_fixture())
            .arg("import")
            .assert()
            .success()
            .stdout(predicate::str::contains("imported 0 turns from codex"))
            .stdout(predicate::str::contains(want));
    }
    let ledger = std::fs::read_to_string(tmp.path().join("g/ledger.jsonl")).unwrap();
    assert!(ledger.contains(r#""harness":"copilot""#));
    assert!(ledger.contains(r#""premium":3"#));
}

#[test]
fn import_reads_opencode_through_its_own_cli() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(data.join("opencode")).unwrap();
    std::fs::write(data.join("opencode/opencode.db"), "").unwrap();
    let bin =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opencode/opencode");
    for want in [
        "imported 4 turns from opencode\n",
        "imported 0 turns from opencode\n",
    ] {
        girth()
            .env("GIRTH_HOME", tmp.path().join("g"))
            .env("XDG_DATA_HOME", &data)
            .env("GIRTH_OPENCODE_BIN", &bin)
            .args(["import", "--from", "opencode"])
            .assert()
            .success()
            .stdout(want);
    }
    let ledger = std::fs::read_to_string(tmp.path().join("g/ledger.jsonl")).unwrap();
    assert!(ledger.contains(r#""harness":"opencode""#));
    assert!(ledger.contains(r#""cost_micros":3000"#));
}

#[test]
fn import_reads_gemini_cli_sessions() {
    let tmp = TempDir::new().unwrap();
    // GEMINI_CLI_HOME stands in for the home folder that holds .gemini.
    let home = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gemini");
    for want in [
        "imported 4 turns from gemini\n",
        "imported 0 turns from gemini\n",
    ] {
        girth()
            .env("GIRTH_HOME", tmp.path().join("g"))
            .env("GEMINI_CLI_HOME", &home)
            .args(["import", "--from", "gemini"])
            .assert()
            .success()
            .stdout(want);
    }
}

#[test]
fn import_reads_opencode_2_through_sqlite3_without_opencode_db() {
    if std::process::Command::new("sqlite3")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipped: no sqlite3");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(data.join("opencode")).unwrap();
    let sql = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/opencode-v2/opencode.sql"),
    )
    .unwrap();
    let mut make = std::process::Command::new("sqlite3")
        .arg(data.join("opencode/opencode.db"))
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write as _;
    make.stdin
        .take()
        .unwrap()
        .write_all(sql.as_bytes())
        .unwrap();
    assert!(make.wait().unwrap().success());
    let g = tmp.path().join("g");
    // OpenCode 2 has no `opencode db`; the binary here doesn't even exist.
    for want in [
        "imported 2 turns from opencode\n",
        "imported 0 turns from opencode\n",
    ] {
        girth()
            .env("GIRTH_HOME", &g)
            .env("XDG_DATA_HOME", &data)
            .args(["import", "--from", "opencode"])
            .assert()
            .success()
            .stdout(want);
    }
    let ledger = std::fs::read_to_string(g.join("ledger.jsonl")).unwrap();
    let turns: Vec<serde_json::Value> = ledger
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|r| r["kind"] == "turn")
        .collect();
    let main = &turns[0];
    assert_eq!(main["project"], "/work/v2");
    assert_eq!(main["model"], "deepseek-v4-pro");
    assert_eq!(
        (main["input"].as_u64(), main["output"].as_u64()),
        (Some(300), Some(35))
    );
    assert_eq!(
        (main["cache_read"].as_u64(), main["cache_write"].as_u64()),
        (Some(3000), Some(20))
    );
    assert_eq!(main["requests"], 2);
    assert_eq!(main["cost_micros"], 3000);
    assert_eq!(main["tool_output"]["shell"], 2000);
    assert_eq!(main["agent"], false);
    assert_eq!(turns[1]["agent"], true);
    // v2's skill tool takes `id` where v1 took `name`.
    assert!(
        ledger.contains(r#""kind":"use","skill":"girth""#),
        "{ledger}"
    );
}

#[test]
fn import_reads_antigravity_cli_conversations_through_sqlite3() {
    if std::process::Command::new("sqlite3")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipped: no sqlite3");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let dir = home.join(".gemini/antigravity-cli/conversations");
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("c1.db");
    let sql = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/antigravity/conversation.sql"),
    )
    .unwrap();
    let mut make = std::process::Command::new("sqlite3")
        .arg(&db)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write as _;
    make.stdin
        .take()
        .unwrap()
        .write_all(sql.as_bytes())
        .unwrap();
    assert!(make.wait().unwrap().success());
    // A file that is not a database is skipped.
    std::fs::write(dir.join("broken.db"), "not sqlite").unwrap();
    let g = tmp.path().join("g");
    let import = || {
        girth()
            .env("GIRTH_HOME", &g)
            .env("GEMINI_CLI_HOME", &home)
            .args(["import", "--from", "antigravity"])
            .assert()
            .success()
    };
    // Just written: the last turn may still be running.
    import().stdout("imported 1 turns from antigravity\n");
    let old = std::process::Command::new("touch")
        .args(["-d", "2026-01-01T00:00:00"])
        .arg(&db)
        .status()
        .unwrap();
    assert!(old.success());
    // Readers touch -shm and may leave an empty -wal: neither means agy is still writing.
    std::fs::write(dir.join("c1.db-shm"), "index").unwrap();
    std::fs::write(dir.join("c1.db-wal"), "").unwrap();
    import().stdout("imported 1 turns from antigravity\n");
    import().stdout("imported 0 turns from antigravity\n");
    let ledger = std::fs::read_to_string(g.join("ledger.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), 2, "{ledger}");
    assert!(ledger.contains(r#""harness":"antigravity""#), "{ledger}");
    assert!(ledger.contains(r#""project":"/work/agy-app""#), "{ledger}");
    assert!(ledger.contains(r#""input":16969"#), "{ledger}");
    // Without sqlite3, Antigravity is skipped with a note.
    let fresh = tmp.path().join("g2");
    girth()
        .env("GIRTH_HOME", &fresh)
        .env("GEMINI_CLI_HOME", &home)
        .env("GIRTH_SQLITE3_BIN", tmp.path().join("no-sqlite3"))
        .args(["import", "--from", "antigravity"])
        .assert()
        .success()
        .stdout("imported 0 turns from antigravity\n")
        .stderr(predicates::str::contains("girth: skipped Antigravity"));
}

#[test]
fn stats_counts_one_harness_s_skill_uses() {
    let tmp = TempDir::new().unwrap();
    let g = tmp.path().join("g");
    girth()
        .env("GIRTH_HOME", &g)
        .env("COPILOT_HOME", copilot_fixture())
        .env(
            "GEMINI_CLI_HOME",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gemini"),
        )
        .arg("import")
        .assert()
        .success();
    let top = |harness: &str| {
        let out = girth()
            .env("GIRTH_HOME", &g)
            .args(["stats", "--json", "--harness", harness])
            .assert()
            .success();
        let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
        json["top_uses"].clone()
    };
    // Copilot's two sessions used `girth` once each; Gemini's, once.
    assert_eq!(
        top("copilot"),
        serde_json::json!([{"skill": "girth", "uses": 2}])
    );
    assert_eq!(
        top("gemini"),
        serde_json::json!([{"skill": "girth", "uses": 1}])
    );
    assert_eq!(top("claude-code"), serde_json::json!([]));
}

#[test]
fn import_from_one_harness_reads_only_that_one() {
    let tmp = TempDir::new().unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path().join("g"))
        .env("COPILOT_HOME", copilot_fixture())
        .env("CODEX_HOME", codex_fixture())
        .args(["import", "--from", "copilot"])
        .assert()
        .success()
        .stdout("imported 10 turns from copilot\n");
}

#[test]
fn import_then_reimport_adds_nothing() {
    let tmp = TempDir::new().unwrap();
    let codex = tmp.path().join("codex");
    let copy = std::process::Command::new("cp")
        .arg("-R")
        .arg(codex_fixture())
        .arg(&codex)
        .status()
        .unwrap();
    assert!(copy.success());
    for want in ["imported 3 turns from codex", "imported 0 turns from codex"] {
        girth()
            .env("GIRTH_HOME", tmp.path().join("g"))
            .env("CODEX_HOME", &codex)
            .arg("import")
            .assert()
            .success()
            .stdout(predicate::str::contains(want));
    }
    let ledger = std::fs::read_to_string(tmp.path().join("g/ledger.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), 3);
    assert!(ledger.contains(r#""harness":"codex""#));
}

#[test]
fn import_without_codex_is_quiet() {
    let tmp = TempDir::new().unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path().join("g"))
        .env("CODEX_HOME", tmp.path().join("none"))
        .args(["import", "--from", "codex"])
        .assert()
        .success()
        .stdout("imported 0 turns from codex\n");
}

#[test]
fn import_rejects_an_unknown_harness() {
    girth()
        .args(["import", "--from", "nope"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unknown harness: nope"));
}

#[test]
fn every_command_has_its_own_summary() {
    let help = girth().arg("--help").assert().success();
    let text = String::from_utf8_lossy(&help.get_output().stdout).to_string();
    let line = |cmd: &str| {
        text.lines()
            .find(|l| l.trim_start().starts_with(&format!("{cmd} ")))
            .unwrap_or_else(|| panic!("no help line for {cmd}:\n{text}"))
            .to_string()
    };
    assert!(line("validate").contains("Check crafted skills"));
    assert!(!line("advise").contains("Check crafted skills"));
    assert!(line("import").contains("other harnesses"));
}

#[test]
fn advise_names_the_chosen_harness_s_commands() {
    let tmp = TempDir::new().unwrap();
    let g = tmp.path().join("g");
    std::fs::create_dir_all(&g).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let line = |harness: &str, model: &str| {
        format!(
            r#"{{"v":1,"ts":{},"kind":"turn","project":"/p","model":"{model}","input":0,"output":0,"cache_read":400000,"cache_write":0,"agent":false,"aborted":false,"harness":"{harness}"}}"#,
            now - 60
        )
    };
    let ledger = [
        line("codex", "gpt-6-astra"),
        line("gemini", "gemini-2.5-pro"),
    ]
    .join("\n");
    std::fs::write(g.join("ledger.jsonl"), ledger + "\n").unwrap();
    let text = |harness: &str| {
        let out = girth()
            .env("GIRTH_HOME", &g)
            .args(["advise", "--harness", harness])
            .assert()
            .success();
        String::from_utf8_lossy(&out.get_output().stdout).into_owned()
    };
    let codex = text("codex");
    assert!(
        codex.contains("/new") && !codex.contains("/clear"),
        "{codex}"
    );
    let gemini = text("gemini");
    assert!(
        gemini.contains("/clear") && !gemini.contains("/new"),
        "{gemini}"
    );
}

#[test]
fn advise_filters_by_harness() {
    let tmp = TempDir::new().unwrap();
    let g = tmp.path().join("g");
    girth()
        .env("GIRTH_HOME", &g)
        .env("CODEX_HOME", codex_fixture())
        .arg("import")
        .assert()
        .success();
    let spend = |harness: &str| {
        let out = girth()
            .env("GIRTH_HOME", &g)
            .args([
                "advise",
                "--since",
                "100000d",
                "--json",
                "--harness",
                harness,
            ])
            .assert()
            .success();
        let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
        json["spend"].as_f64().unwrap()
    };
    assert!(spend("codex") > 0.0);
    assert_eq!(spend("claude-code"), 0.0);
    // The session-start line speaks for Claude Code only.
    girth()
        .env("GIRTH_HOME", &g)
        .args(["advise", "--since", "100000d", "--brief"])
        .assert()
        .success()
        .stdout("");
}

#[test]
fn import_reads_hermes_usage_and_appends_only_what_grew() {
    if std::process::Command::new("sqlite3")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipped: no sqlite3");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let hermes = tmp.path().join("hermes");
    std::fs::create_dir_all(&hermes).unwrap();
    let db = hermes.join("state.db");
    let sql = |text: &str| {
        let mut make = std::process::Command::new("sqlite3")
            .arg(&db)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write as _;
        make.stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(make.wait().unwrap().success());
    };
    sql(&std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hermes/state.sql"),
    )
    .unwrap());
    let g = tmp.path().join("g");
    let import = || {
        girth()
            .env("GIRTH_HOME", &g)
            .env("HERMES_HOME", &hermes)
            .args(["import", "--from", "hermes"])
            .assert()
            .success()
    };
    // s1's two rows, s2's session row, s4's row; s3 spent nothing.
    import().stdout("imported 4 turns from hermes\n");
    import().stdout("imported 0 turns from hermes\n");
    let ledger = std::fs::read_to_string(g.join("ledger.jsonl")).unwrap();
    let turns: Vec<serde_json::Value> = ledger
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let main = &turns[0];
    assert_eq!(main["harness"], "hermes");
    assert_eq!(main["project"], "/work/hermes-app");
    assert_eq!(main["session"], "s1");
    assert_eq!(main["model"], "claude-sonnet-5-5");
    assert_eq!(main["ts"], 1794600000);
    // Hermes's output already counts reasoning; its input excludes cache reads and writes.
    assert_eq!(
        (main["input"].as_u64(), main["output"].as_u64()),
        (Some(1200), Some(800))
    );
    assert_eq!(
        (main["cache_read"].as_u64(), main["cache_write"].as_u64()),
        (Some(50000), Some(9000))
    );
    assert_eq!(main["requests"], 3);
    assert_eq!(main["cost_micros"], 31200);
    assert_eq!(main["agent"], false);
    // An auxiliary task and a delegated child count as side work, not the main loop.
    assert_eq!(turns[1]["agent"], true);
    assert_eq!(turns[1]["model"], "claude-haiku-5-5");
    let gateway = turns.iter().find(|t| t["session"] == "s2").unwrap();
    // The actual cost wins over the estimate; no folder becomes an empty project.
    assert_eq!(gateway["cost_micros"], 2000);
    assert_eq!(gateway["project"], "");
    assert_eq!(gateway["ts"], 1794600100);
    assert_eq!(
        turns.iter().find(|t| t["session"] == "s4").unwrap()["agent"],
        true
    );
    // The session goes on: only what grew is appended.
    sql(
        "UPDATE session_model_usage SET api_call_count = 5, input_tokens = 2000, output_tokens = 1300, cache_read_tokens = 90000, estimated_cost_usd = 0.05, last_seen = 1794601000 WHERE session_id = 's1' AND task = '';",
    );
    import().stdout("imported 1 turns from hermes\n");
    let ledger = std::fs::read_to_string(g.join("ledger.jsonl")).unwrap();
    let last: serde_json::Value = serde_json::from_str(ledger.lines().last().unwrap()).unwrap();
    assert_eq!(
        (last["input"].as_u64(), last["output"].as_u64()),
        (Some(800), Some(500))
    );
    assert_eq!(
        (last["cache_read"].as_u64(), last["cache_write"].as_u64()),
        (Some(40000), Some(0))
    );
    assert_eq!(
        (last["requests"].as_u64(), last["cost_micros"].as_u64()),
        (Some(2), Some(18800))
    );
    import().stdout("imported 0 turns from hermes\n");
    // A sqlite3 that fails is not believed, whatever it printed.
    let fake = tmp.path().join("fake-sqlite3");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho '[{\"src\":\"m\",\"session\":\"x\",\"model\":\"m\",\"input\":5}]'\nexit 1\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    girth()
        .env("GIRTH_HOME", tmp.path().join("g4"))
        .env("HERMES_HOME", &hermes)
        .env("GIRTH_SQLITE3_BIN", &fake)
        .args(["import", "--from", "hermes"])
        .assert()
        .success()
        .stdout("imported 0 turns from hermes\n");
    // No Hermes database: nothing, quietly.
    girth()
        .env("GIRTH_HOME", tmp.path().join("g3"))
        .env("HERMES_HOME", tmp.path().join("nowhere"))
        .args(["import", "--from", "hermes"])
        .assert()
        .success()
        .stdout("imported 0 turns from hermes\n")
        .stderr("");
}

#[test]
fn advise_for_another_harness_never_claims_girth_compacts_it() {
    let tmp = TempDir::new().unwrap();
    let g = tmp.path().join("g");
    std::fs::create_dir_all(&g).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        g.join("ledger.jsonl"),
        format!(
            r#"{{"v":1,"ts":{now},"kind":"turn","project":"/w","model":"claude-sonnet-5-5","input":1,"output":1,"cache_read":400000,"cache_write":0,"agent":false,"aborted":false,"requests":1,"harness":"hermes"}}"#
        ) + "\n",
    )
    .unwrap();
    let out = girth()
        .env("GIRTH_HOME", &g)
        .args(["advise", "--harness", "hermes"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(text.contains("large conversations"), "{text}");
    assert!(!text.contains("Girth compacts"), "{text}");
    assert!(text.contains("/new"), "{text}");
}

#[test]
fn import_reads_goose_sessions_splitting_the_cache_out_of_its_input() {
    if std::process::Command::new("sqlite3")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipped: no sqlite3");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("goose");
    let dir = root.join("data/sessions");
    std::fs::create_dir_all(&dir).unwrap();
    let make = |db: &std::path::Path, text: &str| {
        let mut run = std::process::Command::new("sqlite3")
            .arg(db)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write as _;
        run.stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(run.wait().unwrap().success());
    };
    let db = dir.join("sessions.db");
    make(
        &db,
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/goose/sessions.sql"),
        )
        .unwrap(),
    );
    let g = tmp.path().join("g");
    let import = |root: &std::path::Path, g: &std::path::Path| {
        girth()
            .env("GIRTH_HOME", g)
            .env("GOOSE_PATH_ROOT", root)
            .args(["import", "--from", "goose"])
            .assert()
            .success()
    };
    import(&root, &g).stdout("imported 2 turns from goose\n");
    import(&root, &g).stdout("imported 0 turns from goose\n");
    let ledger = std::fs::read_to_string(g.join("ledger.jsonl")).unwrap();
    let turns: Vec<serde_json::Value> = ledger
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let main = &turns[0];
    assert_eq!(main["harness"], "goose");
    assert_eq!(main["project"], "/work/goose-app");
    assert_eq!(main["model"], "claude-sonnet-5-5");
    assert_eq!(
        (main["input"].as_u64(), main["output"].as_u64()),
        (Some(38113), Some(23803))
    );
    assert_eq!(
        (main["cache_read"].as_u64(), main["cache_write"].as_u64()),
        (Some(1900000), Some(100000))
    );
    assert_eq!(main["cost_micros"], 1250000);
    assert_eq!(main["ts"], 1794652200);
    assert_eq!(main["agent"], false);
    assert!(main.get("requests").is_none(), "{main}");
    assert_eq!(turns[1]["agent"], true);
    assert!(turns[1].get("cost_micros").is_none(), "{}", turns[1]);
    // An old database without the cache columns is skipped with a note, never overpriced.
    let old_root = tmp.path().join("old");
    std::fs::create_dir_all(old_root.join("data/sessions")).unwrap();
    make(
        &old_root.join("data/sessions/sessions.db"),
        "CREATE TABLE sessions (id TEXT, working_dir TEXT, updated_at TIMESTAMP, accumulated_input_tokens INTEGER, accumulated_output_tokens INTEGER, provider_name TEXT, model_config_json TEXT, session_type TEXT); INSERT INTO sessions VALUES ('a', '/w', '2026-03-21 14:02:53', 2038113, 23803, 'github_copilot', '{}', 'user');",
    );
    import(&old_root, &tmp.path().join("g2"))
        .stdout("imported 0 turns from goose\n")
        .stderr(predicates::str::contains(
            "girth: skipped Goose: its sessions.db has no cache columns",
        ));
}

#[test]
fn plan_record_keeps_readings_and_names_a_window_80_percent_used() {
    let tmp = TempDir::new().unwrap();
    let g = tmp.path().join("g");
    let record = |input: &str| {
        let out = girth()
            .env("GIRTH_HOME", &g)
            .args(["plan", "record"])
            .write_stdin(input.to_string())
            .assert()
            .success();
        String::from_utf8_lossy(&out.get_output().stdout)
            .trim()
            .to_string()
    };
    assert_eq!(record("not json"), "{}");
    assert_eq!(
        record(r#"{"readings":[{"kind":"seven_day","permille":790}]}"#),
        "{}"
    );
    let resets = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 2 * 86_400
        + 5 * 3600
        + 20;
    let line = record(&format!(
        r#"{{"readings":[{{"kind":"five_hour","permille":410}},{{"kind":"seven_day","permille":880,"resets_at":{resets}}},{{"kind":"","permille":999}},{{"bad":1}}]}}"#
    ));
    assert_eq!(
        line,
        r#"{"line":"88% of your 7-day plan window is used; it resets in 2d 5h"}"#
    );
    let ledger = std::fs::read_to_string(g.join("ledger.jsonl")).unwrap();
    // Three valid readings in all; the nameless one and the malformed one are dropped.
    assert_eq!(ledger.matches(r#""kind":"plan""#).count(), 3, "{ledger}");
}

#[test]
fn versions_reads_each_turns_version_and_backfills_from_transcripts() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let config = tmp.path().join("claude");
    std::fs::create_dir_all(home.join("")).unwrap();
    let projects = config.join("projects").join("-w");
    std::fs::create_dir_all(&projects).unwrap();
    // Session "old" ran 2.1.341; its turns carry no version of their own.
    std::fs::write(
        projects.join("old.jsonl"),
        "{\"type\":\"user\",\"timestamp\":\"2026-12-01T10:00:00Z\",\"version\":\"2.1.341\",\"message\":{\"content\":\"secret\"}}\n",
    )
    .unwrap();
    let turn = |ts: u64, session: &str, version: Option<&str>, micros: u64, commits: usize| {
        let v = version.map_or(String::new(), |v| format!(r#","harness_version":"{v}""#));
        let outcomes = vec!["\"commit\""; commits].join(",");
        format!(
            r#"{{"v":1,"ts":{ts},"kind":"turn","project":"/w","session":"{session}","model":"claude-opus-5-5","input":1,"output":1,"cache_read":1,"cache_write":1000,"agent":false,"aborted":false,"requests":10,"outcomes":[{outcomes}],"cost_micros":{micros}{v}}}"#
        )
    };
    let day = 86_400u64;
    let start = 1_796_083_200; // 2026-12-01T00:00:00Z
    let mut lines = vec![
        turn(start + 3600, "old", None, 30_000_000, 10),
        turn(start + day, "new", Some("2.1.346"), 40_000_000, 10),
        turn(start + day + 60, "lost", None, 1_000_000, 0),
    ];
    lines.push(String::new());
    std::fs::write(home.join("ledger.jsonl"), lines.join("\n")).unwrap();
    let out = home_cmd(&home)
        .env("CLAUDE_CONFIG_DIR", &config)
        .arg("versions")
        .assert()
        .success();
    let text = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    assert!(text.starts_with("girth versions"), "{text}");
    assert!(
        text.contains("2.1.341") && text.contains("$3.00/commit"),
        "{text}"
    );
    assert!(
        text.contains("2.1.346") && text.contains("$4.00/commit"),
        "{text}"
    );
    assert!(text.contains("1 turns without a version"), "{text}");
    // The backfill is cached: it survives the transcript's expiry, and holds no text.
    let cache = std::fs::read_to_string(home.join("versions.json")).unwrap();
    assert!(
        cache.contains("2.1.341") && !cache.contains("secret"),
        "{cache}"
    );
    std::fs::remove_dir_all(&config).unwrap();
    let json = home_cmd(&home)
        .env("CLAUDE_CONFIG_DIR", &config)
        .args(["versions", "--since", "2.1.346", "--json"])
        .assert()
        .success();
    let v: serde_json::Value = serde_json::from_slice(&json.get_output().stdout).unwrap();
    assert_eq!(v["rows"][0]["versions"], "2.1.341");
    assert_eq!(v["rows"][0]["commits"], 10);
    assert_eq!(v["comparison"]["since"], "2.1.346");
    assert_eq!(v["verdict"], "not_enough_commits");
    assert_eq!(v["unversioned"], 1);
}
