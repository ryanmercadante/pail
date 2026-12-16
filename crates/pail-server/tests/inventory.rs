//! Exercise the actual helper with a stand-in for the remote host's sbx.
use pail_core::cli::ssh;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn only_inventory_is_accepted() {
    for args in [&[][..], &["stop"], &["inventory", "extra"]] {
        let result = Command::new(env!("CARGO_BIN_EXE_pail-server"))
            .args(args)
            .env("PAIL_SBX", "/nonexistent")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn inventory_is_versioned_and_omits_unrelated_fields_and_diagnostics() {
    let dir = std::env::temp_dir().join(format!("pail-server-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let sbx = dir.join("sbx");
    fs::write(
        &sbx,
        r#"#!/bin/sh
case "$*" in
  "--no-input version --json") echo '{"client":{"version":"v0.56.0"}}' ;;
  "--no-input ls --json")
    if [ "$SIGNED_OUT" = yes ]; then echo 'not signed in: private details' >&2; exit 1; fi
    echo '[{"name":"build","id":"one","status":"running","workspaces":["/home/dev/build"],"mounts":"private details"}]' ;;
  *) exit 2 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&sbx, fs::Permissions::from_mode(0o700)).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pail-server"));
    // Exercise binary discovery in a minimal, noninteractive SSH environment.
    cmd.arg("inventory")
        .env_remove("PAIL_SBX")
        .env("PATH", &dir);
    let ok = cmd.env("SIGNED_OUT", "no").output().unwrap();
    let err = cmd.env("SIGNED_OUT", "yes").output().unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(ok.status.success());
    let body = String::from_utf8(ok.stdout).unwrap();
    assert!(body.starts_with(r#"{"protocol":1,"sandboxes":[{"id":"one""#));
    assert!(body.contains(r#""workspaces":["/home/dev/build"]"#));
    assert!(!body.contains("private details"));
    assert_eq!(err.status.code(), Some(ssh::SIGNED_OUT.into()));
    assert!(err.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&err.stderr).contains("private details"));
}
