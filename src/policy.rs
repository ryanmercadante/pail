//! What a sandbox's network policy refused it, from `sbx policy log --json NAME`. sbx's proxy logs
//! each host a sandbox asked for, allowed or blocked, once per host with a count, and keeps the
//! log after the sandbox is removed. A blocked host stays logged after it's allowed and reached,
//! as an allowed one too.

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
    /// sbx's reason, with the rule's ID when a rule refused it:
    /// `Denied by local rule 5cf818ab`.
    pub why: String,
    pub count: u64,
    pub last_seen: Option<Timestamp>,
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
                (!reached_since).then(|| Blocked {
                    host: shown_host(&entry.host),
                    why: why(entry),
                    count: entry.count,
                    last_seen,
                })
            })
            .collect();
        blocked.sort_by_key(|b| std::cmp::Reverse(b.last_seen));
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
    let rule = entry
        .rule
        .split_once("rule \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(rule, _)| rule.rsplit(':').next().unwrap_or(rule));
    match rule.map(|id| id.chars().take(8).collect::<String>()) {
        Some(id) if !id.is_empty() => format!("{reason} {id}"),
        _ => reason,
    }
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
