//! Exercise the real CLI, Git and cargo-release against disposable local remotes.
use anyhow::Result;
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use xshell::{Shell, cmd};

struct Fixture {
    _temp: TempDir,
    dir: PathBuf,
    sh: Shell,
    base: String,
    local_head: String,
    pending: PathBuf,
}

fn stub(path: &Path) -> Result<()> {
    fs::write(path, include_str!("services.sh"))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let local = dir.join("local");
        let tap = dir.join("tap");
        let bin = dir.join("bin");
        let sh = Shell::new()?;
        sh.set_var("FIXTURE", &dir);
        sh.set_var("PAIL_TAP", &tap);
        sh.set_var("GIT_CONFIG_GLOBAL", "/dev/null");
        sh.set_var("GIT_CONFIG_NOSYSTEM", "1");
        sh.set_var("GIT_ALLOW_PROTOCOL", "file");
        sh.set_var("CARGO_NET_OFFLINE", "true");
        sh.set_var("CARGO_TARGET_DIR", dir.join("build"));
        for role in ["AUTHOR", "COMMITTER"] {
            sh.set_var(format!("GIT_{role}_NAME"), "Release Test");
            sh.set_var(format!("GIT_{role}_EMAIL"), "test@example.com");
        }

        fs::create_dir_all(local.join("crates/pail/src"))?;
        fs::create_dir_all(local.join("crates/pail-core/src"))?;
        fs::create_dir_all(local.join("scripts"))?;
        fs::create_dir_all(local.join(".github/workflows"))?;
        sh.change_dir(&local);
        cmd!(sh, "git init -q -b main").run()?;
        cmd!(
            sh,
            "git remote add origin https://github.com/ryanmercadante/pail.git"
        )
        .run()?;
        // Exercise workspace version inheritance with an unversioned path dependency.
        sh.write_file(
            "Cargo.toml",
            r#"[workspace]
members = ["crates/pail", "crates/pail-core"]
resolver = "3"

# This dependency must stay at the original version when Pail is bumped.
[workspace.dependencies.example]
version = "0.2.0"

[workspace.package]
version = "0.2.0"
edition = "2024"
publish = false
"#,
        )?;
        sh.write_file(
            "crates/pail/Cargo.toml",
            r#"[package]
name = "pail"
version.workspace = true
edition.workspace = true
publish.workspace = true

[dependencies]
pail-core = { path = "../pail-core" }
"#,
        )?;
        sh.write_file(
            "crates/pail-core/Cargo.toml",
            r#"[package]
name = "pail-core"
edition.workspace = true
publish.workspace = true
"#,
        )?;
        sh.write_file(
            "crates/pail/src/main.rs",
            "fn main() {\n    pail_core::run();\n}\n",
        )?;
        sh.write_file(
            "crates/pail-core/src/lib.rs",
            r#"pub fn run() {}

#[test]
fn core_test() {
    std::fs::write(concat!(env!("FIXTURE"), "/core-tested"), "").unwrap();
}
"#,
        )?;
        sh.write_file("release.toml", include_str!("../../release.toml"))?;
        sh.write_file(".gitignore", "/target\n")?;
        sh.write_file(".github/workflows/ci.yml", "")?;
        stub(&local.join("scripts/package.sh"))?;
        cmd!(sh, "cargo generate-lockfile").run()?;
        cmd!(sh, "git add .").run()?;
        cmd!(sh, "git commit -qm 'Release 0.2.0'").run()?;
        cmd!(sh, "git tag v0.2.0").run()?;
        cmd!(sh, "git commit --allow-empty -qm 'Include me'").run()?;
        let base = cmd!(sh, "git rev-parse HEAD").read()?;
        cmd!(sh, "git clone --bare -q . {dir}/origin.git").run()?;
        cmd!(sh, "git commit --allow-empty -qm 'Keep this local'").run()?;
        let local_head = cmd!(sh, "git rev-parse HEAD").read()?;
        sh.write_file("dirty", "local work")?;

        fs::create_dir_all(tap.join("Casks"))?;
        {
            let _cwd = sh.push_dir(&tap);
            cmd!(sh, "git init -q -b main").run()?;
            cmd!(
                sh,
                "git remote add origin https://github.com/ryanmercadante/homebrew-tap.git"
            )
            .run()?;
            sh.write_file(
                "Casks/pail.rb",
                "cask \"pail\" do\n  version \"0.2.0\"\n  sha256 \"old\"\nend\n",
            )?;
            cmd!(sh, "git add .").run()?;
            cmd!(sh, "git commit -qm 'Previous release'").run()?;
            cmd!(sh, "git clone --bare -q . {dir}/tap.git").run()?;
        }

        fs::write(dir.join("ci"), "success")?;
        fs::create_dir(&bin)?;
        sh.set_var("REAL_GIT", cmd!(sh, "which git").read()?);
        sh.set_var("REAL_CARGO", cmd!(sh, "which cargo").read()?);
        for tool in [
            "git", "gh", "cargo", "rustup", "curl", "ditto", "codesign", "xcrun", "lipo", "plutil",
            "spctl",
        ] {
            stub(&bin.join(tool))?;
        }
        sh.set_var("PATH", format!("{}:{}", bin.display(), env::var("PATH")?));
        Ok(Self {
            _temp: temp,
            dir,
            sh,
            base,
            local_head,
            pending: local.join("target/ship/pending.json"),
        })
    }

    fn invoke(&self, args: &[&str], answer: &str, success: bool) -> Result<String> {
        let sh = &self.sh;
        let out = sh
            .cmd(env!("CARGO_BIN_EXE_pail-xtask"))
            .args(args)
            .stdin(answer)
            .ignore_status()
            .output()?;
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.status.success(), success, "{log}");
        assert_eq!(cmd!(sh, "git rev-parse HEAD").read()?, self.local_head);
        assert_eq!(cmd!(sh, "git status --porcelain").read()?, "?? dirty");
        Ok(log)
    }

    fn cask(&self) -> Result<String> {
        let sh = &self.sh;
        let dir = &self.dir;
        Ok(cmd!(sh, "git -C {dir}/tap.git show main:Casks/pail.rb").read()?)
    }
}

#[test]
fn declining_and_previewing_leave_both_remotes_untouched() -> Result<()> {
    let f = Fixture::new()?;
    let sh = &f.sh;
    let dir = &f.dir;
    assert!(f.invoke(&["minor"], "\n", true)?.contains("Cancelled"));
    let log = f.invoke(&["--dry-run", "minor"], "", true)?;
    assert!(log.contains("Include me") && log.contains("Keep this local"));
    assert!(dir.join("core-tested").exists(), "{log}");
    assert!(!f.pending.exists() && !dir.join("builds").exists());
    assert_eq!(
        cmd!(sh, "git -C {dir}/origin.git rev-parse main").read()?,
        f.base
    );
    assert_eq!(cmd!(sh, "git -C {dir}/origin.git tag").read()?, "v0.2.0");
    assert!(f.cask()?.contains("0.2.0"));
    Ok(())
}

#[test]
fn legacy_checkpoint_before_push_requires_the_approved_base() -> Result<()> {
    let f = Fixture::new()?;
    let sh = &f.sh;
    let dir = &f.dir;
    let base = &f.base;
    // The original launcher saved these four fields before the atomic push.
    let checkpoint = serde_json::json!({
        "base": base,
        "tag": "v0.3.0",
        "commit": "a".repeat(40),
        "tag_object": "b".repeat(40),
    });
    fs::create_dir_all(f.pending.parent().unwrap())?;
    fs::write(&f.pending, serde_json::to_vec_pretty(&checkpoint)?)?;
    cmd!(
        sh,
        "git -C {dir}/origin.git update-ref refs/heads/main v0.2.0"
    )
    .run()?;
    let log = f.invoke(&["--resume"], "", false)?;
    assert!(log.contains("main moved"), "{log}");
    assert!(!dir.join("builds").exists());
    cmd!(
        sh,
        "git -C {dir}/origin.git update-ref refs/heads/main {base}"
    )
    .run()?;
    f.invoke(&["--resume"], "", true)?;
    assert_eq!(
        cmd!(sh, "git -C {dir}/origin.git rev-parse v0.3.0^").read()?,
        *base
    );
    assert!(!f.pending.exists());
    Ok(())
}

#[test]
fn invalid_bundle_stops_before_creating_a_draft() -> Result<()> {
    let f = Fixture::new()?;
    let dir = &f.dir;
    f.sh.set_var("TEST_BUILD_VERSION", "0.2.0");
    let log = f.invoke(&["minor"], "y\n", false)?;
    assert!(
        log.contains("CFBundleVersion 0.2.0 differs from v0.3.0"),
        "{log}"
    );
    assert!(!dir.join("notes").exists());

    f.sh.set_var("TEST_BUILD_VERSION", "0.3.0");
    fs::write(dir.join("missing-font"), "")?;
    let log = f.invoke(&["--resume"], "", false)?;
    assert!(
        log.contains("Third-party notices missing") && log.contains("Inter"),
        "{log}"
    );
    assert!(!dir.join("notes").exists());
    assert!(f.cask()?.contains("0.2.0"));
    Ok(())
}

#[test]
fn interrupted_draft_requires_the_original_signed_archive() -> Result<()> {
    let f = Fixture::new()?;
    let dir = &f.dir;
    fs::write(dir.join("interrupt"), "")?;
    let log = f.invoke(&["minor"], "y\n", false)?;
    assert!(f.pending.exists() && dir.join("notes").exists(), "{log}");
    fs::remove_file(dir.join("interrupt"))?;
    let zip = dir.join("local/target/ship/build/release/Pail-0.3.0-macos-universal.zip");
    fs::write(&zip, "changed")?;
    let log = f.invoke(&["--resume"], "", false)?;
    assert!(log.contains("changed local archive"), "{log}");
    assert!(!dir.join("published").exists());
    fs::write(&zip, "signed\n")?;
    f.invoke(&["--resume"], "", true)?;
    assert_eq!(fs::read_to_string(dir.join("builds"))?, "build\n");
    assert!(!f.pending.exists());
    Ok(())
}

#[test]
fn resume_after_failed_ci_and_bad_download_is_idempotent() -> Result<()> {
    let f = Fixture::new()?;
    let sh = &f.sh;
    let dir = &f.dir;
    let base = &f.base;
    fs::write(dir.join("ci"), "failure")?;
    let log = f.invoke(&["minor"], "y\n", false)?;
    assert!(log.contains("CI ended"), "{log}");
    assert!(dir.join("core-tested").exists(), "{log}");
    assert_eq!(
        cmd!(sh, "git -C {dir}/origin.git log -1 --format=%s main").read()?,
        "Release 0.3.0"
    );
    assert!(!dir.join("builds").exists() && !dir.join("notes").exists());
    assert_eq!(
        cmd!(sh, "git -C {dir}/origin.git rev-parse v0.3.0^").read()?,
        *base
    );
    assert_eq!(
        cmd!(sh, "git -C {dir}/origin.git diff --name-only {base} main").read()?,
        "Cargo.lock\nCargo.toml"
    );
    assert!(f.invoke(&["patch"], "y\n", false)?.contains("pending"));
    fs::write(dir.join("ci"), "success")?;
    fs::write(dir.join("corrupt"), "")?;
    let log = f.invoke(&["--resume"], "", false)?;
    assert!(log.contains("public ZIP"), "{log}");
    assert!(f.cask()?.contains("0.2.0"));
    fs::remove_file(dir.join("corrupt"))?;
    let saved = fs::read(&f.pending)?;
    f.invoke(&["--resume"], "", true)?;
    assert!(!f.pending.exists());
    let state: serde_json::Value = serde_json::from_slice(&saved)?;
    let cask = f.cask()?;
    assert!(cask.contains("0.3.0") && cask.contains(state["sha"].as_str().unwrap()));

    // Simulate interruption after the tap push but before checkpoint removal.
    fs::write(&f.pending, saved)?;
    f.invoke(&["--resume"], "", true)?;
    assert_eq!(
        cmd!(sh, "git -C {dir}/tap.git rev-list --count main").read()?,
        "2"
    );
    assert_eq!(fs::read_to_string(dir.join("builds"))?, "build\n");
    Ok(())
}
