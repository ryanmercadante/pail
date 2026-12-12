//! What a sandbox's network policy refused it, from `sbx policy log --json NAME`. sbx's proxy logs
//! each host a sandbox asked for, allowed or blocked, once per host with a count, and keeps the
//! log after the sandbox is removed. A blocked host stays logged after it's allowed and reached,
//! as an allowed one too. `sbx policy check` says where each stands now, and `sbx policy allow`
//! allows one.

use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;

use crate::sandbox::null_as_empty;

/// `sbx policy log --json`: the hosts allowed and blocked, newest first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Log {
    #[serde(default, deserialize_with = "null_as_empty")]
    pub allowed: Vec<Entry>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub blocked: Vec<Entry>,
}

/// One host in the log. As sbx v0.56.0 writes it:
///
/// ```json
/// {"sandbox_id": "my-box", "host": "example.com:443", "proxy_type": "forward",
///  "rule": "no applicable policies for op(action=net:connect:tcp, resource=net:domain:example.com:443)",
///  "reason": "No matching allow rule (default deny)", "count": 1,
///  "first_seen": "2026-12-12T11:45:21.640953-05:00", "last_seen": "2026-12-12T11:45:21.640953-05:00"}
/// ```
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Entry {
    /// `example.com:443`, or a name looked up, `_http._tcp.gateway.docker.internal`.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub host: String,
    /// What decided it, as sbx's policy engine says it: for a deny rule,
    /// `denied: rule "local:5cf818ab-..." matched op(...)`.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub rule: String,
    /// Why, in words: `No matching allow rule (default deny)`, `Denied by local rule`.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub reason: String,
    #[serde(default)]
    pub count: u64,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub last_seen: String,
}

/// A host the sandbox was refused, as Pail shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Blocked {
    /// Without `:443`, which most are.
    pub host: String,
    /// As logged, `example.com:443`: what's checked, and what Allow allows.
    pub target: String,
    /// sbx's reason, with the rule's ID when a rule refused it:
    /// `Denied by local rule 5cf818ab`.
    pub why: String,
    pub count: u64,
    pub last_seen: Option<Timestamp>,
    pub standing: Standing,
}

/// Where a blocked host stands now.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// A name looked up, not a connection: there's nothing for an allow rule to match.
    Lookup,
    /// Not checked, one of those past [`SHOWN`] or one `sbx policy check` failed for, and logged
    /// as no rule allowing it.
    Unchecked,
    /// Still refused, by no rule allowing it.
    Refused,
    /// A deny rule refuses it, by its ID's start. It wins over any allow rule.
    DeniedByRule(String),
    /// A rule allows it now. It stays logged as blocked until the sandbox reaches it.
    Allowed,
}

/// How many of the blocked hosts the card shows, newest first. The rest are counted.
pub const SHOWN: usize = 8;

/// What `sbx policy check network --json` says of a host, as sbx v0.56.0 writes it:
///
/// ```json
/// {"allowed": false, "deny_kind": "explicit", "reason": "Denied by local rule",
///  "rule": "local:a5c3eb95-e2d0-4453-9793-06dc171f6868", "target": "evil.example.org:443", ...}
/// ```
///
/// `deny_kind` is `implicit` when no rule allows it, and missing when it's allowed.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Check {
    #[serde(default)]
    pub allowed: bool,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub deny_kind: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub rule: String,
}

impl Check {
    pub fn standing(&self) -> Standing {
        if self.allowed {
            Standing::Allowed
        } else if self.deny_kind == "explicit" {
            Standing::DeniedByRule(short_id(&self.rule))
        } else {
            Standing::Refused
        }
    }
}

/// Which sandboxes an allow rule is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// `--sandbox NAME`.
    Sandbox,
    /// Every sandbox: sbx's global policy.
    Every,
}

/// Whether `target` is a host Pail offers to allow: a name or IP address, with a port or not,
/// spelled literally. The log's hosts come from inside the sandbox, and `sbx policy allow` takes
/// patterns, so one logged as `**:443`, say, would allow every host. Only names, IPv4 addresses
/// and bracketed IPv6 ones get through.
pub fn allowable(target: &str) -> bool {
    let (host, port) = match target.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') || host.starts_with('[') => (host, Some(port)),
        _ => (target, None),
    };
    let port_ok = port.is_none_or(|p| {
        p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|p| p != 0)
    });
    let host_ok = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(v6) => {
            port.is_some()
                && !v6.is_empty()
                && v6
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        }
        None => {
            !host.is_empty()
                && host.len() <= 253
                && host.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                })
        }
    };
    port_ok && host_ok
}

impl Log {
    /// The hosts the sandbox was refused and hasn't reached since, newest first. Not ones logged
    /// before `since`, when the sandbox was created: sbx logs by name, so they'd be another
    /// sandbox's, removed, that had its name.
    pub fn blocked(&self, since: Option<Timestamp>) -> Vec<Blocked> {
        let mut blocked: Vec<Blocked> = self
            .blocked
            .iter()
            .filter_map(|entry| {
                let last_seen = entry.last_seen.parse::<Timestamp>().ok();
                if since
                    .zip(last_seen)
                    .is_some_and(|(since, seen)| seen < since)
                {
                    return None;
                }
                let reached_since = self.allowed.iter().any(|allowed| {
                    allowed.host == entry.host
                        && allowed
                            .last_seen
                            .parse::<Timestamp>()
                            .ok()
                            .zip(last_seen)
                            .is_some_and(|(allowed, refused)| allowed > refused)
                });
                let lookup = entry.rule == "<dns proxy policy>" || entry.reason.contains("DNS");
                (!reached_since).then(|| Blocked {
                    host: shown_host(&entry.host),
                    target: entry.host.clone(),
                    why: why(entry),
                    count: entry.count,
                    last_seen,
                    // Until it's checked, as the log has it.
                    standing: match denying_rule(entry) {
                        _ if lookup => Standing::Lookup,
                        Some(id) => Standing::DeniedByRule(id),
                        None => Standing::Unchecked,
                    },
                })
            })
            .collect();
        blocked.sort_by_key(|b| std::cmp::Reverse(b.last_seen));
        blocked
    }

    /// [`Log::blocked`], with where each shown connection stands now, as `check` says, all at
    /// once, since each check is a run of sbx.
    pub fn blocked_now(
        &self,
        since: Option<Timestamp>,
        check: impl Fn(&str) -> Result<Check, String> + Sync,
    ) -> Vec<Blocked> {
        let mut blocked = self.blocked(since);
        std::thread::scope(|scope| {
            let checks: Vec<_> = blocked
                .iter_mut()
                .take(SHOWN)
                .filter(|b| b.standing != Standing::Lookup)
                .map(|b| {
                    let check = &check;
                    scope.spawn(move || {
                        if let Ok(found) = check(&b.target) {
                            b.standing = found.standing()
                        }
                    })
                })
                .collect();
            for each in checks {
                let _ = each.join();
            }
        });
        blocked
    }
}

/// `example.com` for `example.com:443`; any other port stays, `neverssl.com:80`.
fn shown_host(host: &str) -> String {
    host.strip_suffix(":443").unwrap_or(host).to_owned()
}

/// sbx's reason, and the ID of the rule that refused it, if one did, shortened as `sbx policy ls`
/// starts it: `Denied by local rule 5cf818ab`.
fn why(entry: &Entry) -> String {
    let reason = match entry.reason.trim() {
        "" => "Blocked".to_owned(),
        reason => reason.to_owned(),
    };
    match denying_rule(entry) {
        Some(id) => format!("{reason} {id}"),
        None => reason,
    }
}

/// The start of the ID of the rule the log says refused it, if one did:
/// `denied: rule "local:5cf818ab-..." matched op(...)`.
fn denying_rule(entry: &Entry) -> Option<String> {
    entry
        .rule
        .split_once("rule \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(rule, _)| short_id(rule))
        .filter(|id| !id.is_empty())
}

/// A rule's ID as `sbx policy ls` starts it: `5cf818ab` for `local:5cf818ab-01a6-...`.
fn short_id(rule: &str) -> String {
    rule.rsplit(':')
        .next()
        .unwrap_or(rule)
        .chars()
        .take(8)
        .collect()
}

/// How long ago `then` was, from `now`: `just now`, `5 min ago`, `3 h ago`, `yesterday`, `4 days
/// ago`.
pub fn ago(now: Timestamp, then: Timestamp) -> String {
    let since = now.duration_since(then).max(SignedDuration::ZERO);
    let minutes = since.as_secs() / 60;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        1440..2880 => "yesterday".into(),
        _ => format!("{} days ago", minutes / 1440),
    }
}

/// A log for a sample sandbox, newest first, as of `now`: two hosts no rule allows, one a deny
/// rule refuses, and a name looked up.
pub fn sample_log(now: Timestamp) -> Log {
    let at = |minutes: i64| (now - SignedDuration::from_mins(minutes)).to_string();
    let entry = |host: &str, rule: String, reason: &str, count, minutes| Entry {
        host: host.into(),
        rule,
        reason: reason.into(),
        count,
        last_seen: at(minutes),
    };
    let default_deny = |host: &str| {
        format!("no applicable policies for op(action=net:connect:tcp, resource=net:domain:{host})")
    };
    Log {
        allowed: vec![entry("github.com:443", String::new(), "", 12, 1)],
        blocked: vec![
            entry(
                "registry.npmjs.org:443",
                default_deny("registry.npmjs.org:443"),
                "No matching allow rule (default deny)",
                14,
                2,
            ),
            entry(
                "api.stripe.com:443",
                "denied: rule \"local:5cf818ab-01a6-4377-a085-d0c6d45f4d17\" matched op(action=net:connect:tcp, resource=net:domain:api.stripe.com:443)".into(),
                "Denied by local rule",
                3,
                95,
            ),
            entry(
                "neverssl.com:80",
                default_deny("neverssl.com:80"),
                "No matching allow rule (default deny)",
                1,
                60 * 26,
            ),
            entry(
                "_http._tcp.gateway.docker.internal",
                "<dns proxy policy>".into(),
                "DNS lookup blocked by proxy policy",
                6,
                60 * 24 * 3,
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    /// As sbx v0.56.0 logged a sandbox that was refused example.com, neverssl.com over HTTP, a
    /// host a deny rule names, and api.ipify.org, which was then allowed and reached.
    const LOGGED: &str = r#"{
      "allowed": [
        {"sandbox_id": "pail-check-b8", "host": "api.ipify.org:443", "proxy_type": "forward-bypass", "count": 1, "first_seen": "2026-12-12T11:45:36.6-05:00", "last_seen": "2026-12-12T11:45:36.6-05:00"},
        {"sandbox_id": "pail-check-b8", "host": "github.com:443", "proxy_type": "forward-bypass", "count": 1, "first_seen": "2026-12-12T11:45:21.782035-05:00", "last_seen": "2026-12-12T11:45:21.782035-05:00"}
      ],
      "blocked": [
        {"sandbox_id": "pail-check-b8", "host": "api.ipify.org:443", "proxy_type": "forward", "rule": "no applicable policies for op(action=net:connect:tcp, resource=net:domain:api.ipify.org:443)", "reason": "No matching allow rule (default deny)", "count": 1, "first_seen": "2026-12-12T11:45:22.055543-05:00", "last_seen": "2026-12-12T11:45:22.055543-05:00"},
        {"sandbox_id": "pail-check-b8", "host": "evil.example.org:443", "proxy_type": "forward", "rule": "denied: rule \"local:5cf818ab-01a6-4377-a085-d0c6d45f4d17\" matched op(action=net:connect:tcp, resource=net:domain:evil.example.org:443)", "reason": "Denied by local rule", "count": 1, "first_seen": "2026-12-12T11:45:22.004386-05:00", "last_seen": "2026-12-12T11:45:22.004386-05:00"},
        {"sandbox_id": "pail-check-b8", "host": "neverssl.com:80", "proxy_type": "forward", "rule": "no applicable policies for op(action=net:connect:tcp, resource=net:domain:neverssl.com:80)", "reason": "No matching allow rule (default deny)", "count": 1, "first_seen": "2026-12-12T11:45:21.993099-05:00", "last_seen": "2026-12-12T11:45:21.993099-05:00"},
        {"sandbox_id": "pail-check-b8", "host": "example.com:443", "proxy_type": "forward", "rule": "no applicable policies for op(action=net:connect:tcp, resource=net:domain:example.com:443)", "reason": "No matching allow rule (default deny)", "count": 2, "first_seen": "2026-12-12T11:45:21.640953-05:00", "last_seen": "2026-12-12T11:45:21.640953-05:00"},
        {"sandbox_id": "pail-check-b8", "host": "_http._tcp.gateway.docker.internal", "proxy_type": "network", "rule": "<dns proxy policy>", "reason": "DNS lookup blocked by proxy policy", "count": 6, "first_seen": "2026-12-11T23:40:59.965607-05:00", "last_seen": "2026-12-11T23:40:59.965607-05:00"}
      ]
    }"#;

    #[test]
    fn lists_what_was_refused_and_not_reached_since_newest_first() {
        let log: Log = serde_json::from_str(LOGGED).unwrap();
        let blocked = log.blocked(None);
        let hosts: Vec<&str> = blocked.iter().map(|b| b.host.as_str()).collect();
        assert_eq!(
            hosts,
            [
                "evil.example.org",
                "neverssl.com:80",
                "example.com",
                "_http._tcp.gateway.docker.internal"
            ],
            "api.ipify.org was allowed and reached after"
        );
        let why: Vec<&str> = blocked.iter().map(|b| b.why.as_str()).collect();
        assert_eq!(
            why,
            [
                "Denied by local rule 5cf818ab",
                "No matching allow rule (default deny)",
                "No matching allow rule (default deny)",
                "DNS lookup blocked by proxy policy"
            ]
        );
        assert_eq!(blocked[2].count, 2);
        assert_eq!(
            blocked[0].last_seen,
            Some(time("2026-12-12T16:45:22.004386Z"))
        );
    }

    #[test]
    fn not_what_was_logged_before_the_sandbox_was_made() {
        let log: Log = serde_json::from_str(LOGGED).unwrap();
        let since = Some(time("2026-12-12T16:45:19Z"));
        assert!(
            !log.blocked(since)
                .iter()
                .any(|b| b.host.starts_with("_http")),
            "a sandbox before it, with its name"
        );
        assert_eq!(log.blocked(since).len(), 3);
    }

    #[test]
    fn reads_an_empty_log_and_nulls() {
        let log: Log = serde_json::from_str(r#"{"allowed": null, "blocked": []}"#).unwrap();
        assert_eq!(log, Log::default());
        assert!(log.blocked(None).is_empty());
    }

    /// Only a host spelled literally: a pattern logged from inside the sandbox could allow more.
    #[test]
    fn offers_to_allow_only_a_literal_host() {
        for ok in [
            "example.com:443",
            "neverssl.com:80",
            "example.com",
            "api-2.example.co.uk:8443",
            "1.2.3.4:443",
            "[2001:db8::1]:443",
            "localhost",
        ] {
            assert!(allowable(ok), "{ok}");
        }
        for wrong in [
            "**:443",
            "*.example.com:443",
            "**",
            "api?.example.com",
            "api[12].example.com:443",
            "example.com:0",
            "example.com:99999",
            "example.com:",
            ":443",
            "",
            "-x.example.com",
            "a..b",
            "2001:db8::1",
            "[2001:db8::1]",
            "example.com:443,evil.com:443",
            "example.com/path",
            "exa mple.com",
        ] {
            assert!(!allowable(wrong), "{wrong}");
        }
    }

    /// As sbx v0.56.0 answered `sbx policy check network --json` for each.
    #[test]
    fn reads_where_a_host_stands_now() {
        let standing = |json: &str| serde_json::from_str::<Check>(json).unwrap().standing();
        assert_eq!(
            standing(
                r#"{"action": "net:connect:tcp", "allowed": false, "context": "sandbox:pail-check-b9", "deny_kind": "explicit", "governance": {"active": false}, "origin": "local", "reason": "Denied by local rule", "resource_type": "net:domain", "resource_value": "evil.example.org:443", "rule": "local:a5c3eb95-e2d0-4453-9793-06dc171f6868", "target": "evil.example.org:443", "type": "network"}"#
            ),
            Standing::DeniedByRule("a5c3eb95".into())
        );
        assert_eq!(
            standing(
                r#"{"action": "net:connect:tcp", "allowed": false, "context": "sandbox:codex-pail", "deny_kind": "implicit", "governance": {"active": false}, "reason": "No matching allow rule (default deny)", "resource_type": "net:domain", "resource_value": "example.com:443", "target": "example.com:443", "type": "network"}"#
            ),
            Standing::Refused
        );
        assert_eq!(
            standing(
                r#"{"action": "net:connect:tcp", "allowed": true, "context": "sandbox:pail-check-b9", "governance": {"active": false}, "resource_type": "net:domain", "resource_value": "example.com:443", "rule": "2b854de4-2033-498f-9724-2024ebeedeb2", "target": "example.com:443", "type": "network"}"#
            ),
            Standing::Allowed
        );
    }

    #[test]
    fn checks_where_each_shown_connection_stands_but_not_a_lookup() {
        let log: Log = serde_json::from_str(LOGGED).unwrap();
        let checked = std::sync::Mutex::new(Vec::new());
        let blocked = log.blocked_now(None, |target| {
            checked.lock().unwrap().push(target.to_owned());
            match target {
                "example.com:443" => Ok(Check {
                    allowed: true,
                    ..Check::default()
                }),
                "neverssl.com:80" => Err("sbx didn't answer".into()),
                _ => Ok(Check {
                    deny_kind: "implicit".into(),
                    ..Check::default()
                }),
            }
        });
        let mut checked = checked.into_inner().unwrap();
        checked.sort();
        assert_eq!(
            checked,
            ["evil.example.org:443", "example.com:443", "neverssl.com:80"]
        );
        let standings: Vec<&Standing> = blocked.iter().map(|b| &b.standing).collect();
        assert_eq!(
            standings,
            [
                &Standing::Refused,
                &Standing::Unchecked,
                &Standing::Allowed,
                &Standing::Lookup
            ]
        );
        assert_eq!(blocked[0].target, "evil.example.org:443");
    }

    #[test]
    fn says_how_long_ago() {
        let now = time("2026-12-12T12:00:00Z");
        let before = |minutes| now - SignedDuration::from_mins(minutes);
        assert_eq!(ago(now, before(0)), "just now");
        assert_eq!(ago(now, now + SignedDuration::from_mins(3)), "just now");
        assert_eq!(ago(now, before(5)), "5 min ago");
        assert_eq!(ago(now, before(90)), "1 h ago");
        assert_eq!(ago(now, before(60 * 30)), "yesterday");
        assert_eq!(ago(now, before(60 * 24 * 4)), "4 days ago");
    }
}
