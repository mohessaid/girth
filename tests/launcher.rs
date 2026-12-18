//! The POSIX launcher the skill calls: `skills/girth/scripts/girth`.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

fn launcher() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/girth/scripts/girth")
}

fn fake_bin(path: &Path, says: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\necho {says} \"$@\"\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Copy the launcher into a fake install at `<root>/skills/girth/scripts/girth`.
fn install(root: &Path) -> PathBuf {
    let target = root.join("skills/girth/scripts/girth");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::copy(launcher(), &target).unwrap();
    target
}

fn run(script: &Path, env: &[(&str, &str)]) -> std::process::Output {
    let mut cmd = Command::new("sh");
    cmd.arg(script)
        .arg("--flag")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir(std::env::temp_dir());
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

#[test]
fn girth_bin_env_wins() {
    let tmp = TempDir::new().unwrap();
    let script = install(tmp.path());
    fake_bin(&tmp.path().join("skills/girth/bin/girth"), "bundled");
    fake_bin(&tmp.path().join("custom"), "custom");
    let out = run(
        &script,
        &[("GIRTH_BIN", tmp.path().join("custom").to_str().unwrap())],
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "custom --flag\n");
}

#[test]
fn bundled_binary_beats_repo_build() {
    let tmp = TempDir::new().unwrap();
    let script = install(tmp.path());
    fake_bin(&tmp.path().join("skills/girth/bin/girth"), "bundled");
    std::fs::write(tmp.path().join("Cargo.toml"), "").unwrap();
    fake_bin(&tmp.path().join("target/release/girth"), "repo");
    assert_eq!(
        String::from_utf8_lossy(&run(&script, &[]).stdout),
        "bundled --flag\n"
    );
}

#[test]
fn a_checkouts_release_build_beats_the_cached_download() {
    // The cache is shared with the installed plugin; a checkout runs its own build.
    let tmp = TempDir::new().unwrap();
    let script = install(tmp.path());
    std::fs::write(tmp.path().join("Cargo.toml"), "").unwrap();
    fake_bin(&tmp.path().join("target/release/girth"), "repo");
    let xdg = tmp.path().join("xdg");
    fake_bin(&cached(&xdg), "cached");
    let out = run(&script, &[("XDG_CACHE_HOME", xdg.to_str().unwrap())]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "repo --flag\n");
}

#[test]
fn repo_release_build_is_used_in_a_checkout() {
    let tmp = TempDir::new().unwrap();
    let script = install(tmp.path());
    std::fs::write(tmp.path().join("Cargo.toml"), "").unwrap();
    fake_bin(&tmp.path().join("target/release/girth"), "repo");
    assert_eq!(
        String::from_utf8_lossy(&run(&script, &[]).stdout),
        "repo --flag\n"
    );
}

#[test]
fn a_failed_download_falls_back_to_the_newest_earlier_plugin_version() {
    // Claude Code's plugin cache: <cache>/<version>/, one folder per installed version.
    let tmp = TempDir::new().unwrap();
    let cache = tmp.path().join("cache/girth/girth");
    let script = install(&cache.join("0.17.0"));
    for v in ["0.9.0", "0.15.0", "0.16.0"] {
        fake_bin(
            &cache.join(v).join("skills/girth/bin/girth"),
            &format!("v{v}"),
        );
    }
    // A folder that is not a version is never used.
    fake_bin(&cache.join("latest/skills/girth/bin/girth"), "latest");
    let env = [("GIRTH_DOWNLOAD_BASE", "file:///nonexistent-girth-release")];
    let out = run(&script, &env);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "v0.16.0 --flag\n");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("using 0.16.0 for now"), "{err}");
    // Not cached: the next run tries the download again.
    assert!(!cache.join("0.17.0/skills/girth/bin/girth").exists());
    // A checkout (not a version folder) never looks at its neighbours.
    let repo = tmp.path().join("work/girth");
    let script = install(&repo);
    fake_bin(
        &tmp.path().join("work/0.1.0/skills/girth/bin/girth"),
        "neighbour",
    );
    let out = run(&script, &env);
    assert_eq!(out.status.code(), Some(127));
}

#[test]
fn missing_binary_explains_how_to_install() {
    let tmp = TempDir::new().unwrap();
    let script = install(tmp.path());
    let out = run(
        &script,
        &[("GIRTH_DOWNLOAD_BASE", "file:///nonexistent-girth-release")],
    );
    assert_eq!(out.status.code(), Some(127));
    assert!(String::from_utf8_lossy(&out.stderr).contains("girth: binary not found"));
}

#[test]
fn real_launcher_runs_the_real_binary_from_another_cwd() {
    let out = run(&launcher(), &[("GIRTH_BIN", env!("CARGO_BIN_EXE_girth"))]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "unknown --flag should be a clap usage error"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("Usage: girth"));
}

/// The Rust target triple the launcher should pick on this machine.
fn host_target() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-musl",
        ("linux", "aarch64") => "aarch64-unknown-linux-musl",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        other => panic!("unsupported test host {other:?}"),
    }
}

fn sha256(path: &Path) -> String {
    let out = Command::new("sh")
        .arg("-c")
        .arg("sha256sum \"$1\" 2>/dev/null || shasum -a 256 \"$1\"")
        .arg("sh")
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

/// A fake GitHub release dir: `<root>/v<version>/{girth-<target>,SHA256SUMS}`.
fn fake_release(root: &Path, checksum_override: Option<&str>) -> String {
    let dir = root.join(format!("v{}", env!("CARGO_PKG_VERSION")));
    let asset = dir.join(format!("girth-{}", host_target()));
    fake_bin(&asset, "downloaded");
    let sum = checksum_override.map_or_else(|| sha256(&asset), str::to_string);
    std::fs::write(
        dir.join("SHA256SUMS"),
        format!("{sum}  girth-{}\n", host_target()),
    )
    .unwrap();
    format!("file://{}", root.display())
}

/// Where the launcher caches this version's binary under `$XDG_CACHE_HOME`.
fn cached(xdg: &Path) -> PathBuf {
    xdg.join(format!("girth/v{}/girth", env!("CARGO_PKG_VERSION")))
}

#[test]
fn downloads_verifies_and_caches_the_release_binary_outside_the_skill() {
    // A binary inside the skill folder is code a skill scanner can't read: it goes to the
    // user's cache instead, one folder per version.
    let tmp = TempDir::new().unwrap();
    let script = install(&tmp.path().join("install"));
    let base = fake_release(&tmp.path().join("release"), None);
    let xdg = tmp.path().join("xdg");
    let xdg_env = ("XDG_CACHE_HOME", xdg.to_str().unwrap());
    let out = run(&script, &[("GIRTH_DOWNLOAD_BASE", &base), xdg_env]);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "downloaded --flag\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(cached(&xdg).is_file());
    assert!(!tmp.path().join("install/skills/girth/bin").exists());
    let again = run(
        &script,
        &[
            ("GIRTH_DOWNLOAD_BASE", "file:///nonexistent-girth-release"),
            xdg_env,
        ],
    );
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        "downloaded --flag\n"
    );
}

#[test]
fn without_a_home_the_download_stays_in_the_skill_folder() {
    let tmp = TempDir::new().unwrap();
    let script = install(&tmp.path().join("install"));
    let base = fake_release(&tmp.path().join("release"), None);
    let out = run(&script, &[("GIRTH_DOWNLOAD_BASE", &base)]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "downloaded --flag\n");
    assert!(tmp.path().join("install/skills/girth/bin/girth").is_file());
    let again = run(
        &script,
        &[("GIRTH_DOWNLOAD_BASE", "file:///nonexistent-girth-release")],
    );
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        "downloaded --flag\n"
    );
}

#[test]
fn checksum_mismatch_refuses_and_leaves_nothing_behind() {
    let tmp = TempDir::new().unwrap();
    let script = install(&tmp.path().join("install"));
    let base = fake_release(&tmp.path().join("release"), Some(&"0".repeat(64)));
    let xdg = tmp.path().join("xdg");
    let out = run(
        &script,
        &[
            ("GIRTH_DOWNLOAD_BASE", &base),
            ("XDG_CACHE_HOME", xdg.to_str().unwrap()),
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("checksum mismatch"));
    let dir = cached(&xdg).parent().unwrap().to_path_buf();
    let left = std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0, "left in {}", dir.display());
}

#[test]
fn offline_it_runs_the_newest_earlier_cached_version_and_never_a_newer_one() {
    let tmp = TempDir::new().unwrap();
    let script = install(&tmp.path().join("install"));
    let xdg = tmp.path().join("xdg");
    for v in ["0.1.0", "0.2.0", "0.10.0"] {
        fake_bin(&xdg.join(format!("girth/v{v}/girth")), &format!("v{v}"));
    }
    // Not versions, or newer than this launcher: never used.
    fake_bin(&xdg.join("girth/vlatest/girth"), "latest");
    fake_bin(&xdg.join("girth/v999.0.0/girth"), "newer");
    let out = run(
        &script,
        &[
            ("GIRTH_DOWNLOAD_BASE", "file:///nonexistent-girth-release"),
            ("XDG_CACHE_HOME", xdg.to_str().unwrap()),
        ],
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "v0.10.0 --flag\n");
    assert!(String::from_utf8_lossy(&out.stderr).contains("using 0.10.0 for now"));
    assert!(!cached(&xdg).exists());
}

#[test]
fn launcher_version_matches_the_crate() {
    let text = std::fs::read_to_string(launcher()).unwrap();
    assert!(text.contains(&format!("GIRTH_VERSION={}\n", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn launcher_exports_its_own_path_for_the_taste_record_line() {
    let tmp = TempDir::new().unwrap();
    let script = install(tmp.path());
    let bin = tmp.path().join("skills/girth/bin/girth");
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    std::fs::write(&bin, "#!/bin/sh\necho \"$GIRTH_LAUNCHER\"\n").unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = run(&script, &[]);
    let expected = std::fs::canonicalize(&script).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        expected.display().to_string()
    );
}

/// A fake `curl` first on PATH: records its arguments, then runs `then`.
fn fake_curl(dir: &Path, then: &str) -> String {
    let curl = dir.join("curl");
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        &curl,
        format!(
            "#!/bin/sh\necho \"$@\" >> \"{}\"\n{then}\n",
            dir.join("curl.args").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:/usr/bin:/bin", dir.display())
}

#[test]
fn a_stalled_download_is_bounded_and_announced() {
    let tmp = TempDir::new().unwrap();
    let script = install(&tmp.path().join("install"));
    let path = fake_curl(&tmp.path().join("fakebin"), "exit 28");
    let out = run(&script, &[("PATH", &path)]);
    assert_eq!(out.status.code(), Some(127));
    let args = std::fs::read_to_string(tmp.path().join("fakebin/curl.args")).unwrap();
    assert!(args.contains("--connect-timeout"), "{args}");
    assert!(args.contains("--max-time"), "{args}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("girth: downloading v"), "{stderr}");
}

#[test]
fn an_interrupted_download_leaves_nothing_behind() {
    let tmp = TempDir::new().unwrap();
    let script = install(&tmp.path().join("install"));
    let path = fake_curl(&tmp.path().join("fakebin"), "sleep 1; exit 1");
    let mut child = Command::new("sh")
        .arg(&script)
        .env_clear()
        .env("PATH", &path)
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let bin_dir = tmp.path().join("install/skills/girth/bin");
    let leftovers = || std::fs::read_dir(&bin_dir).map(|d| d.count()).unwrap_or(0);
    let start = std::time::Instant::now();
    while leftovers() == 0 && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(leftovers() > 0, "the download never started");
    Command::new("kill")
        .arg("-TERM")
        .arg(child.id().to_string())
        .status()
        .unwrap();
    child.wait().unwrap();
    assert_eq!(leftovers(), 0, "temp files left in {}", bin_dir.display());
}

#[test]
fn skills_cli_install_through_a_symlink_downloads_the_binary() {
    // `npx skills add` installs into ~/.agents/skills and links other harnesses' dirs to it.
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    install(&home.join(".agents"));
    std::fs::create_dir_all(home.join(".codex/skills")).unwrap();
    std::os::unix::fs::symlink(
        home.join(".agents/skills/girth"),
        home.join(".codex/skills/girth"),
    )
    .unwrap();
    let base = fake_release(&tmp.path().join("release"), None);
    let out = run(
        &home.join(".codex/skills/girth/scripts/girth"),
        &[
            ("GIRTH_DOWNLOAD_BASE", &base),
            ("HOME", home.to_str().unwrap()),
        ],
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "downloaded --flag\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(cached(&home.join(".cache")).is_file());
    assert!(!home.join(".agents/skills/girth/bin").exists());
}
