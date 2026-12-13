//! The detail card's Blocked hosts: what the selected sandbox's network policy refused it.

use super::*;
use pail_core::policy::{Check, Entry, Log, Scope, Standing};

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
    assert_eq!(
        text_of(&rt, "detail-blocked-none").as_deref(),
        Some("No blocked hosts in the log.")
    );
}

#[test]
fn toggling_hosts_keeps_the_header_and_fading_rows_in_place() {
    let mut rt = launch_with(
        (900.0, 664.0),
        Backend {
            policy_log: |_, _| {
                Ok(Log {
                    allowed: Vec::new(),
                    blocked: vec![entry("example.com:443", "Blocked", 1)],
                })
            },
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.blocked.get(LONG_NAME).is_some());
    let toggle = rect(&rt, "toggle-hosts");
    let host = rect(&rt, "detail-blocked-0");
    // Reverse mid-collapse, then exercise both complete transitions. The usual
    // click helper settles the animation and would miss an exiting second header.
    for (frames, collapsed) in [(5, true), (45, false), (45, true), (45, false)] {
        let (x, y) = rt.find("toggle-hosts").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..frames {
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.presented("toggle-hosts"), Some((toggle, 1.0)));
            if let Some((bounds, _)) = rt.presented("detail-blocked-0") {
                assert_eq!(bounds, host);
            }
        }
        assert_eq!(rt.find("detail-blocked-0").is_none(), collapsed);
    }
}

/// Allow… asks which sandboxes, sbx adds the rule, and the host shows as allowed once sbx says so.
#[test]
fn allows_a_blocked_host_for_the_sandbox_or_every_one() {
    static ALLOWED: Mutex<Vec<(String, String, Scope)>> = Mutex::new(Vec::new());
    static REFUSE: Mutex<Option<String>> = Mutex::new(None);
    fn policy_log(_: &Path, _: &str) -> Result<Log, String> {
        let default_deny = "No matching allow rule (default deny)";
        Ok(Log {
            allowed: Vec::new(),
            blocked: vec![
                entry("example.com:443", default_deny, 1),
                entry("neverssl.com:80", default_deny, 2),
            ],
        })
    }
    fn policy_check(_: &Path, name: &str, target: &str) -> Result<Check, String> {
        let allowed = ALLOWED
            .lock()
            .unwrap()
            .iter()
            .any(|(of, host, _)| of == name && host == target);
        Ok(Check {
            allowed,
            deny_kind: if allowed { "" } else { "implicit" }.into(),
            ..Check::default()
        })
    }
    fn allow_host(_: &Path, name: &str, target: &str, scope: Scope) -> Result<(), String> {
        if let Some(why) = REFUSE.lock().unwrap().take() {
            return Err(why);
        }
        ALLOWED
            .lock()
            .unwrap()
            .push((name.into(), target.into(), scope));
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 900.0),
        Backend {
            policy_log,
            policy_check,
            allow_host,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.blocked.get(LONG_NAME).is_some());
    assert!(rt.find("detail-blocked-scopes").is_none());

    click(&mut rt, "toggle-hosts");
    assert!(rt.find("detail-blocked-allow-0").is_none());
    click(&mut rt, "toggle-hosts");

    // Asked, then cancelled.
    click(&mut rt, "detail-blocked-allow-0");
    assert_eq!(
        text_of(&rt, "detail-blocked-scopes/lead").as_deref(),
        Some("example.com:443")
    );
    click(&mut rt, "network-cancel");
    assert!(rt.find("detail-blocked-scopes").is_none());

    // sbx refuses: it says why, under the host.
    *REFUSE.lock().unwrap() = Some("error: daemon unavailable".into());
    click(&mut rt, "detail-blocked-allow-0");
    click(&mut rt, "detail-blocked-allow-sandbox");
    click(&mut rt, "confirm-allow");
    wait_until(&mut rt, |s| {
        s.allow_busy.is_none() && s.allow_error.is_some()
    });
    assert_eq!(
        text_of(&rt, "detail-blocked-0/error").as_deref(),
        Some("error: daemon unavailable")
    );

    click(&mut rt, "detail-blocked-allow-0");
    click(&mut rt, "detail-blocked-allow-sandbox");
    click(&mut rt, "confirm-allow");
    wait_until(&mut rt, |s| {
        s.allow_busy.is_none()
            && matches!(s.blocked.get(LONG_NAME), Some(Ok(list)) if list[0].standing == Standing::Allowed)
    });
    assert_eq!(
        text_of(&rt, "detail-blocked-0/allowed").as_deref(),
        Some("Allowed now. It leaves this list once the sandbox reaches it.")
    );
    assert!(rt.find("detail-blocked-0/error").is_none());
    assert!(
        rt.find("detail-blocked-allow-0").is_none(),
        "nothing left to allow"
    );

    click(&mut rt, "detail-blocked-allow-1");
    click(&mut rt, "detail-blocked-allow-every");
    assert_eq!(ALLOWED.lock().unwrap().len(), 1);
    click(&mut rt, "confirm-allow");
    wait_until(&mut rt, |s| {
        s.allow_busy.is_none() && ALLOWED.lock().unwrap().len() == 2
    });
    assert_eq!(
        *ALLOWED.lock().unwrap(),
        [
            (LONG_NAME.into(), "example.com:443".into(), Scope::Sandbox),
            (LONG_NAME.into(), "neverssl.com:80".into(), Scope::Every),
        ]
    );
}

/// No Allow for a host a deny rule refuses, which wins over any allow, for a name looked up, nor
/// for a pattern logged from inside the sandbox, which would allow more than that host.
#[test]
fn offers_no_allow_where_it_wouldnt_help_or_would_allow_more() {
    static ALLOWED: AtomicUsize = AtomicUsize::new(0);
    fn policy_log(_: &Path, _: &str) -> Result<Log, String> {
        let default_deny = "No matching allow rule (default deny)";
        Ok(Log {
            allowed: Vec::new(),
            blocked: vec![
                Entry {
                    rule: "denied: rule \"local:5cf818ab-01a6\" matched op(...)".into(),
                    ..entry("evil.example.org:443", "Denied by local rule", 1)
                },
                Entry {
                    rule: "<dns proxy policy>".into(),
                    ..entry(
                        "_http._tcp.gateway.docker.internal",
                        "DNS lookup blocked by proxy policy",
                        2,
                    )
                },
                entry("**:443", default_deny, 3),
            ],
        })
    }
    fn policy_check(_: &Path, _: &str, target: &str) -> Result<Check, String> {
        Ok(Check {
            deny_kind: if target.starts_with("evil") {
                "explicit"
            } else {
                "implicit"
            }
            .into(),
            rule: "local:5cf818ab-01a6".into(),
            ..Check::default()
        })
    }
    fn allow_host(_: &Path, _: &str, _: &str, _: Scope) -> Result<(), String> {
        ALLOWED.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 900.0),
        Backend {
            policy_log,
            policy_check,
            allow_host,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.blocked.get(LONG_NAME).is_some());
    assert_eq!(
        text_of(&rt, "detail-blocked-0/why").as_deref(),
        Some("Denied by rule 5cf818ab, which no allow rule overrides · 2 times · 1 min ago")
    );
    for i in 0..3 {
        assert!(rt.find(&format!("detail-blocked-{i}")).is_some());
        assert!(
            rt.find(&format!("detail-blocked-allow-{i}")).is_none(),
            "{i}"
        );
    }
    for target in ["evil.example.org:443", "**:443", "example.com:443"] {
        rt.update(move |s, tx| crate::app::policy_log::allow_host(s, target, Scope::Every, tx));
    }
    settle(&mut rt);
    assert_eq!(
        ALLOWED.load(Ordering::SeqCst),
        0,
        "only a host logged, spelled literally"
    );
}
