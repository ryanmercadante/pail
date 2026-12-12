//! The detail card's Blocked hosts: what the selected sandbox's network policy refused it.

use super::*;
use crate::policy::{Entry, Log};

/// A log entry for `host`, `minutes` ago.
fn entry(host: &str, reason: &str, minutes: i64) -> Entry {
    Entry {
        host: host.into(),
        rule: String::new(),
        reason: reason.into(),
        count: 2,
        last_seen: (jiff::Timestamp::now() - jiff::SignedDuration::from_mins(minutes)).to_string(),
    }
}

#[test]
fn lists_the_hosts_the_selected_sandbox_was_refused_and_hasnt_reached_since() {
    static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn policy_log(_: &Path, name: &str) -> Result<Log, String> {
        ASKED.lock().unwrap().push(name.into());
        if name != LONG_NAME {
            return Err("error: sandboxd is not running".into());
        }
        let default_deny = "No matching allow rule (default deny)";
        Ok(Log {
            // Allowed and reached after it was refused.
            allowed: vec![entry("api.ipify.org:443", "", 1)],
            blocked: vec![
                entry("api.ipify.org:443", default_deny, 5),
                entry("example.com:443", default_deny, 10),
                // Before the sandbox was made: another one's, with its name.
                entry("old.example.com:443", default_deny, 60 * 24 * 30),
            ],
        })
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        let made = (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24)).to_string();
        Ok(samples()
            .into_iter()
            .map(|sb| Sandbox {
                created_at: made.clone(),
                ..sb
            })
            .collect())
    }
    let mut rt = launch_with(
        (900.0, 900.0),
        Backend {
            list,
            policy_log,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.blocked.get(LONG_NAME).is_some());
    assert_eq!(
        text_of(&rt, "detail-blocked-0/host").as_deref(),
        Some("example.com")
    );
    assert_eq!(
        text_of(&rt, "detail-blocked-0/why").as_deref(),
        Some("No matching allow rule (default deny) · 2 times · 10 min ago")
    );
    assert!(rt.find("detail-blocked-1").is_none(), "only that one");

    click(&mut rt, "codex-pail");
    wait_until(&mut rt, |s| s.blocked.get("codex-pail").is_some());
    assert_eq!(
        text_of(&rt, "detail-blocked-failed").as_deref(),
        Some("Couldn't read the policy log: error: sandboxd is not running")
    );
    assert!(rt.find("detail-blocked-0").is_none(), "not another's");
    assert_eq!(&ASKED.lock().unwrap()[..2], [LONG_NAME, "codex-pail"]);
}

#[test]
fn says_none_and_counts_what_doesnt_show() {
    fn policy_log(_: &Path, _: &str) -> Result<Log, String> {
        Ok(Log {
            allowed: Vec::new(),
            blocked: (0..11)
                .map(|i| entry(&format!("host-{i}.example.com:443"), "Blocked", i))
                .collect(),
        })
    }
    let mut rt = launch_with(
        (900.0, 1400.0),
        Backend {
            policy_log,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.blocked.get(LONG_NAME).is_some());
    assert_eq!(
        text_of(&rt, "detail-blocked-0/host").as_deref(),
        Some("host-0.example.com"),
        "newest first"
    );
    assert!(rt.find("detail-blocked-7").is_some());
    assert!(rt.find("detail-blocked-8").is_none());
    assert_eq!(
        text_of(&rt, "detail-blocked-more"),
        Some(format!("And 3 more, in sbx policy log {LONG_NAME}."))
    );

    let mut rt = runtime((900.0, 900.0));
    wait_until(&mut rt, |s| s.blocked.get(LONG_NAME).is_some());
    assert_eq!(text_of(&rt, "detail-blocked-none").as_deref(), Some("None"));
}
