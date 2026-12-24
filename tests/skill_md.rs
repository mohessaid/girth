//! Girth's own SKILL.md, held to the rules in .claude/skills/girth-skill-authoring.

use std::path::Path;

use girth::frontmatter::{parse_strict, split_frontmatter};
use girth::skill::load_skill;

fn skill_dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/skills/girth"))
}

#[test]
fn description_is_a_trigger_not_a_workflow_summary() {
    let info = load_skill(skill_dir()).expect("skills/girth/SKILL.md exists");
    assert_eq!(info.name, "girth");
    assert!(
        info.description.starts_with("Use when"),
        "{}",
        info.description
    );
    assert!(info.description.len() < 500);
    assert!(
        info.description.contains("lasting preference"),
        "taste must be able to trigger the skill"
    );
    for workflow_word in ["search", "validate", "distil", "write", "step"] {
        assert!(
            !info.description.to_lowercase().contains(workflow_word),
            "description mentions '{workflow_word}'"
        );
    }
}

#[test]
fn frontmatter_is_strict_yaml() {
    let text = std::fs::read_to_string(skill_dir().join("SKILL.md")).unwrap();
    let (frontmatter, _) = split_frontmatter(&text);
    assert!(parse_strict(&frontmatter).is_ok());
}

#[test]
fn body_names_every_helper_and_rule() {
    let text = std::fs::read_to_string(skill_dir().join("SKILL.md")).unwrap();
    let (_, body) = split_frontmatter(&text);
    for needle in [
        "scripts/girth search",
        "scripts/girth show",
        "scripts/girth validate",
        "output_dir",
        "matched_headings",
        "no source found",
        "verbatim",
        "3 KB",
        "never run",
        "scripts/girth share status",
        "<!-- src:",
        "references/review.md",
        "references/feedback.md",
        "references/stats.md",
        "references/sharing.md",
        "references/taste.md",
        "references/remote.md",
        "scripts/girth taste",
        "scripts/girth made",
        "scripts/girth taste show",
        "never drop",
        "Also installed",
        "scripts/girth drift",
        "references/advise.md",
    ] {
        assert!(body.contains(needle), "body lacks '{needle}'");
    }
    assert!(
        body.split_whitespace().count() <= 700,
        "body has {} words",
        body.split_whitespace().count()
    );
}

#[test]
fn reference_flows_exist_are_small_and_name_their_command() {
    for (file, command) in [
        ("review.md", "scripts/girth validate"),
        ("feedback.md", "scripts/girth feedback"),
        ("stats.md", "scripts/girth stats"),
        ("sharing.md", "scripts/girth share"),
        ("taste.md", "scripts/girth taste add"),
        ("remote.md", "scripts/girth fetch"),
        ("advise.md", "scripts/girth advise"),
    ] {
        let path = skill_dir().join("references").join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing {file}"));
        assert!(text.len() <= 1536, "{file} is {} bytes", text.len());
        assert!(text.contains(command), "{file} lacks '{command}'");
    }
    let sharing = std::fs::read_to_string(skill_dir().join("references/sharing.md")).unwrap();
    for promise in ["Never", "Nothing is uploaded", "preview"] {
        assert!(sharing.contains(promise), "sharing.md lacks '{promise}'");
    }
    let remote = std::fs::read_to_string(skill_dir().join("references/remote.md")).unwrap();
    for rule in [
        "npx skills@",
        "untrusted",
        "never run",
        "--roots",
        "refused",
        "prove nothing",
    ] {
        assert!(remote.contains(rule), "remote.md lacks '{rule}'");
    }
}

#[test]
fn crafted_template_tells_the_skill_to_record_deliverables() {
    // Hook context is tool output, which models rightly won't take orders from;
    // the instruction to record must live in the crafted skill itself.
    let text = std::fs::read_to_string(skill_dir().join("SKILL.md")).unwrap();
    let (_, body) = split_frontmatter(&text);
    let template = body
        .split("```markdown")
        .nth(1)
        .and_then(|t| t.split("```").next())
        .expect("crafted-skill template present");
    assert!(template.contains("## Record"), "{template}");
    assert!(template.contains("`made` command"), "{template}");
    // Crafted skills load on any Agent Skills platform; only Girth's hosts have the command.
    assert!(template.contains("If Girth is installed"), "{template}");
}

#[test]
fn consent_never_blocks_and_comes_after_the_task_is_served() {
    let text = std::fs::read_to_string(skill_dir().join("SKILL.md")).unwrap();
    let (_, body) = split_frontmatter(&text);
    let consent = body
        .find("scripts/girth share status")
        .expect("consent check present");
    let report = body
        .find("## 6. Report and continue")
        .expect("report step present");
    assert!(
        consent > report,
        "consent must come after the task is served"
    );
    assert!(
        body.contains("Never block"),
        "consent must say it never blocks the task"
    );
}

/// `npx skills add mohessaid/girth` installs every SKILL.md it finds in the repo.
/// Repo-internal skills must be marked `metadata.internal: true` so the skills
/// CLI hides them; only the shipped skill may be installable.
#[test]
fn only_the_shipped_skill_is_installable_by_the_skills_cli() {
    let internal = |path: &Path| {
        let text = std::fs::read_to_string(path.join("SKILL.md")).unwrap();
        let (frontmatter, _) = split_frontmatter(&text);
        let meta = parse_strict(&frontmatter).unwrap();
        meta.get("metadata")
            .and_then(|m| m.get("internal"))
            .and_then(|v| v.as_bool())
            == Some(true)
    };
    assert!(!internal(skill_dir()), "the shipped skill must stay public");
    let repo_skills = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.claude/skills"));
    let mut seen = 0;
    for entry in std::fs::read_dir(repo_skills).unwrap() {
        let dir = entry.unwrap().path();
        if dir.join("SKILL.md").is_file() {
            seen += 1;
            assert!(internal(&dir), "{} is not marked internal", dir.display());
        }
    }
    assert!(seen > 0);
}

#[test]
fn crafted_template_meets_the_agent_skills_spec_and_validates() {
    // agentskills.io: `metadata` is a map from string keys to string values.
    let text = std::fs::read_to_string(skill_dir().join("SKILL.md")).unwrap();
    let (_, body) = split_frontmatter(&text);
    let template = body
        .split("```markdown")
        .nth(1)
        .and_then(|t| t.split("```").next())
        .expect("crafted-skill template present");
    let filled = template
        .replace("<domain>", "captions")
        .replace("<YYYY-MM-DD>", "2026-10-23")
        .replace(
            "<the situations in this project that need this slice; ≤30 words>",
            "caption timing in promo videos",
        );
    let (fm, _) = split_frontmatter(filled.trim_start());
    let meta = parse_strict(&fm).expect("template frontmatter is strict YAML");
    let metadata = meta["metadata"].as_object().expect("metadata map");
    for (k, v) in metadata {
        assert!(v.is_string(), "metadata.{k} must be a string: {v}");
    }
    assert_eq!(
        girth::validate::validate_text("girth-captions", filled.trim_start()),
        Vec::<String>::new()
    );
}
