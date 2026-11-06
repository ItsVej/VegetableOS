//! Bounded, non-redirecting transport. API diagnostics never include response bodies.
use serde_json::Value;
use std::{
    io::Read,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use ureq::unversioned::{
    resolver::{ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use zeroize::Zeroizing;

/// Production redirect polling: brand-new DNS names and Access apps take seconds to
/// reach Cloudflare's edge, so wait first and poll for up to three minutes.
const EDGE_WAIT: (Duration, Duration, Duration) = (
    Duration::from_secs(5),
    Duration::from_secs(180),
    Duration::from_secs(5),
);
/// Loopback tests keep the original three quick attempts.
#[cfg(test)]
const TEST_WAIT: (Duration, Duration, Duration) = (
    Duration::ZERO,
    Duration::from_secs(20),
    Duration::from_millis(200),
);

/// Resolves the redirect check's hostname through Cloudflare's public DNS over HTTPS.
/// The local resolver may still hold the "no such name" answer it cached while the
/// record did not exist yet (up to the zone's 30-minute negative TTL), which would
/// fail every rerun. Falls back to the system resolver if 1.1.1.1 is unreachable.
#[derive(Debug)]
struct EdgeResolver(ureq::Agent);
impl EdgeResolver {
    fn lookup(
        &self,
        host: &str,
        port: u16,
        out: &mut ResolvedSocketAddrs,
        deadline: Instant,
    ) -> Result<(), ()> {
        let mut succeeded = false;
        for (kind, code) in [("A", 1), ("AAAA", 28)] {
            let result = (|| {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(());
                }
                let mut response = self
                    .0
                    .get("https://1.1.1.1/dns-query")
                    .query("name", host)
                    .query("type", kind)
                    .header("accept", "application/dns-json")
                    .config()
                    .timeout_global(Some(remaining.min(Duration::from_secs(3))))
                    .build()
                    .call()
                    .map_err(|_| ())?;
                if response.status().as_u16() != 200 {
                    return Err(());
                }
                let mut text = String::new();
                response
                    .body_mut()
                    .as_reader()
                    .take(64 * 1024 + 1)
                    .read_to_string(&mut text)
                    .map_err(|_| ())?;
                parse_answers(&text, code)
            })();
            succeeded |= append_answers(result, port, out);
        }
        if succeeded { Ok(()) } else { Err(()) }
    }
}

fn parse_answers(text: &str, code: u64) -> Result<Vec<IpAddr>, ()> {
    if text.len() > 64 * 1024 {
        return Err(());
    }
    let value: Value = serde_json::from_str(text).map_err(|_| ())?;
    if value["Status"] != 0 {
        return Err(());
    }
    Ok(value["Answer"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|answer| {
            let ip = answer["data"].as_str()?.parse::<IpAddr>().ok()?;
            (answer["type"].as_u64() == Some(code)
                && matches!((code, ip), (1, IpAddr::V4(_)) | (28, IpAddr::V6(_))))
            .then_some(ip)
        })
        .collect())
}
fn append_answers(
    result: Result<Vec<IpAddr>, ()>,
    port: u16,
    out: &mut ResolvedSocketAddrs,
) -> bool {
    let Ok(ips) = result else {
        return false;
    };
    for ip in ips {
        let _ = out.try_push(SocketAddr::new(ip, port));
    }
    true
}

impl Resolver for EdgeResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        mut timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let host = uri.host().ok_or(ureq::Error::HostNotFound)?;
        let started = Instant::now();
        let budget = if timeout.after.is_not_happening() {
            Duration::from_secs(20)
        } else {
            *timeout.after
        };
        if budget.is_zero() {
            return Err(ureq::Error::Timeout(timeout.reason));
        }
        let mut out = self.empty();
        if self
            .lookup(
                host,
                uri.port_u16().unwrap_or(443),
                &mut out,
                started + budget,
            )
            .is_err()
        {
            let remaining = budget.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err(ureq::Error::Timeout(timeout.reason));
            }
            timeout.after = remaining.into();
            return ureq::unversioned::resolver::DefaultResolver::default()
                .resolve(uri, config, timeout);
        }
        if out.is_empty() {
            Err(ureq::Error::HostNotFound)
        } else {
            Ok(out)
        }
    }
}

pub(super) struct Api<'a> {
    pub base: &'a str,
    pub token: &'a str,
    pub agent: ureq::Agent,
    pub redirect_base: Option<&'a str>,
    redirect_agent: ureq::Agent,
    redirect_wait: (Duration, Duration, Duration),
}
impl<'a> Api<'a> {
    pub fn new(token: &'a str) -> Self {
        Self::at(token, "https://api.cloudflare.com/client/v4", None)
    }
    fn at(token: &'a str, base: &'a str, redirect_base: Option<&'a str>) -> Self {
        let config = |timeout| {
            ureq::Agent::config_builder()
                .https_only(redirect_base.is_none())
                .max_redirects(0)
                .proxy(None)
                .http_status_as_error(false)
                .timeout_global(Some(timeout))
                .build()
        };
        let agent: ureq::Agent = config(Duration::from_secs(20)).into();
        let (redirect_agent, redirect_wait) = match redirect_base {
            None => (
                ureq::Agent::with_parts(
                    config(Duration::from_secs(20)),
                    DefaultConnector::default(),
                    EdgeResolver(config(Duration::from_secs(3)).into()),
                ),
                EDGE_WAIT,
            ),
            #[cfg(test)]
            Some(_) => (agent.clone(), TEST_WAIT),
            #[cfg(not(test))]
            Some(_) => unreachable!("redirect_base is test-only"),
        };
        Self {
            base,
            token,
            agent,
            redirect_base,
            redirect_agent,
            redirect_wait,
        }
    }
    #[cfg(test)]
    pub fn local(token: &'a str, base: &'a str) -> Self {
        assert!(base.starts_with("http://127.0.0.1:"));
        Self::at(token, base, Some(base))
    }
    pub fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
        permission: &str,
        step: &str,
    ) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let auth = Zeroizing::new(format!("Bearer {}", self.token));
        let response = match method {
            "GET" => self
                .agent
                .get(&url)
                .header("Authorization", auth.as_str())
                .call(),
            "DELETE" => self
                .agent
                .delete(&url)
                .header("Authorization", auth.as_str())
                .call(),
            "POST" => self
                .agent
                .post(&url)
                .header("Authorization", auth.as_str())
                .header("Content-Type", "application/json")
                .send(body.unwrap_or("{}")),
            "PUT" => self
                .agent
                .put(&url)
                .header("Authorization", auth.as_str())
                .header("Content-Type", "application/json")
                .send(body.unwrap_or("{}")),
            _ => return Err("unsupported API operation".into()),
        };
        let mut response =
            response.map_err(|_| format!("Cloudflare failed {step} (network or timeout)"))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(refusal(status, permission, step));
        }
        let mut text = Zeroizing::new(String::new());
        response
            .body_mut()
            .as_reader()
            .take(1024 * 1024 + 1)
            .read_to_string(&mut text)
            .map_err(|_| "cannot read Cloudflare response")?;
        if text.len() > 1024 * 1024 {
            return Err("Cloudflare response exceeds 1 MiB".into());
        }
        let value: Value =
            serde_json::from_str(&text).map_err(|_| "invalid Cloudflare response")?;
        if value["success"] != true {
            return Err(refusal(status, permission, step));
        }
        Ok(value)
    }
    pub fn get(&self, path: &str, permission: &str, step: &str) -> Result<Value, String> {
        Ok(self.call("GET", path, None, permission, step)?["result"].take())
    }
    pub fn list(&self, path: &str, permission: &str, step: &str) -> Result<Vec<Value>, String> {
        let mut all = Vec::new();
        for page in 1..=100 {
            let separator = if path.contains('?') { '&' } else { '?' };
            let mut value = self.call(
                "GET",
                &format!("{path}{separator}page={page}&per_page=100"),
                None,
                permission,
                step,
            )?;
            let items = value["result"]
                .as_array_mut()
                .ok_or("invalid Cloudflare list")?;
            let len = items.len();
            all.append(items);
            if value["result_info"]["total_pages"]
                .as_u64()
                .is_some_and(|n| page >= n)
                || len < 100
            {
                return Ok(all);
            }
        }
        Err("Cloudflare list exceeds safety limit".into())
    }
    pub fn redirect(&self, hostname: &str, team: &str) -> Result<(), RedirectError> {
        let url = self.redirect_base.map_or_else(
            || format!("https://{hostname}/"),
            |base| format!("{base}/redirect/{hostname}"),
        );
        let (first, budget, step) = self.redirect_wait;
        std::thread::sleep(first);
        poll_redirect(
            budget,
            step,
            if self.redirect_base.is_some() {
                3
            } else {
                u32::MAX
            },
            |remaining| {
                self.redirect_agent
                    .get(&url)
                    .config()
                    .timeout_global(Some(remaining.min(Duration::from_secs(20))))
                    .build()
                    .call()
                    .map(|response| {
                        (
                            response.status().as_u16(),
                            response
                                .headers()
                                .get("location")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_owned(),
                        )
                    })
            },
            hostname,
            team,
        )
    }
}

pub(super) enum RedirectError {
    Transient(String),
    Security(String),
}
impl RedirectError {
    pub fn security(&self) -> bool {
        matches!(self, Self::Security(_))
    }
    pub fn message(self) -> String {
        match self {
            Self::Transient(s) | Self::Security(s) => s,
        }
    }
}
fn retryable(error: &ureq::Error) -> bool {
    matches!(
        error,
        ureq::Error::Io(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Timeout(_)
    )
}
fn redirect_transient(status: u16, location: &str) -> bool {
    (500..600).contains(&status) || status == 429 || status == 403 && location.is_empty()
}
fn poll_redirect(
    budget: Duration,
    step: Duration,
    attempts: u32,
    mut request: impl FnMut(Duration) -> Result<(u16, String), ureq::Error>,
    hostname: &str,
    team: &str,
) -> Result<(), RedirectError> {
    let deadline = Instant::now() + budget;
    for attempt in 0..attempts {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let response = request(remaining);
        let transient = response
            .as_ref()
            .map_or_else(retryable, |(status, location)| {
                redirect_transient(*status, location)
            });
        if transient && attempt + 1 < attempts && Instant::now() < deadline {
            std::thread::sleep(
                (step * (attempt + 1).min(2))
                    .min(deadline.saturating_duration_since(Instant::now())),
            );
            continue;
        }
        let (status, location) = response.map_err(|error| {
            RedirectError::Transient(format!(
                "Access redirect check for {hostname} unavailable ({})",
                transport(&error)
            ))
        })?;
        if redirect_transient(status, &location) {
            break;
        }
        if !matches!(status, 302 | 303 | 307 | 308)
            || !location.starts_with(&format!("https://{team}.cloudflareaccess.com/"))
        {
            return Err(RedirectError::Security("Access redirect security mismatch: expected HTTPS redirect to the exact team domain".into()));
        }
        return Ok(());
    }
    Err(RedirectError::Transient(format!(
        "Access redirect check for {hostname} unavailable (DNS, transport or server timeout)"
    )))
}

/// A fixed, secret-free label for a redirect-check transport failure.
fn transport(error: &ureq::Error) -> &'static str {
    match error {
        ureq::Error::HostNotFound => "the name does not resolve yet",
        ureq::Error::Timeout(_) => "timed out",
        ureq::Error::ConnectionFailed | ureq::Error::Io(_) => "could not connect",
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "TLS certificate not ready or invalid",
        _ => "network or TLS",
    }
}

fn refusal(status: u16, permission: &str, step: &str) -> String {
    if matches!(status, 401 | 403) {
        return format!(
            "Cloudflare denied {step} (HTTP {status}). The token is missing the row \"{permission}\", or the account or zone was not selected. This may also be a plan or feature limit. Create a new token with the list above, revoke this one, and run setup again."
        );
    }
    if matches!(
        step,
        "the Access policy that requires a security key"
            | "the Access application that requires a security key"
    ) {
        return format!(
            "Cloudflare refused {step}\n(HTTP {status}). Setup never relaxes this policy. Check that Zero Trust is\nenabled for this account, then run setup again."
        );
    }
    if step == "creating the tunnel" {
        return format!(
            "Cloudflare refused creating the tunnel (HTTP {status}). Run setup again; if it\nrepeats, inspect the account's tunnels in the dashboard."
        );
    }
    format!(
        "Cloudflare refused {step} (HTTP {status}). Run setup again; if it\nrepeats, inspect the account's resources for this step in the dashboard."
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn redirect_rate_limits_and_headerless_challenges_are_resumable() {
        for (status, location) in [(429, ""), (429, "https://other.invalid/"), (403, "")] {
            let mut calls = 0;
            let result = poll_redirect(
                Duration::from_secs(1),
                Duration::ZERO,
                3,
                |_| {
                    calls += 1;
                    Ok((status, location.into()))
                },
                "host",
                "team",
            );
            assert!(matches!(result, Err(RedirectError::Transient(_))));
            assert_eq!(calls, 3);
        }
        let result = poll_redirect(
            Duration::from_secs(1),
            Duration::ZERO,
            3,
            |_| Ok((403, "https://other.invalid/".into())),
            "host",
            "team",
        );
        assert!(matches!(result, Err(RedirectError::Security(_))));
    }
    #[test]
    fn redirect_deadline_caps_requests_and_sleeps() {
        assert_eq!(EDGE_WAIT.1, Duration::from_secs(180));
        let started = Instant::now();
        let mut calls = 0;
        let result = poll_redirect(
            Duration::from_millis(30),
            Duration::from_secs(10),
            u32::MAX,
            |remaining| {
                calls += 1;
                assert!(remaining <= Duration::from_millis(30));
                std::thread::sleep(remaining);
                Err(ureq::Error::Timeout(ureq::Timeout::Global))
            },
            "host",
            "team",
        );
        assert!(matches!(result, Err(RedirectError::Transient(_))));
        assert_eq!(calls, 1);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    #[test]
    fn host_not_found_is_retried_and_transport_labels_are_fixed() {
        let mut calls = 0;
        assert!(
            poll_redirect(
                Duration::from_secs(1),
                Duration::ZERO,
                3,
                |_| {
                    calls += 1;
                    if calls < 3 {
                        Err(ureq::Error::HostNotFound)
                    } else {
                        Ok((302, "https://team.cloudflareaccess.com/login".into()))
                    }
                },
                "host",
                "team"
            )
            .is_ok()
        );
        assert_eq!(calls, 3);
        for (error, label) in [
            (ureq::Error::HostNotFound, "the name does not resolve yet"),
            (ureq::Error::Timeout(ureq::Timeout::Global), "timed out"),
            (ureq::Error::ConnectionFailed, "could not connect"),
            (
                ureq::Error::Io(std::io::Error::other("private")),
                "could not connect",
            ),
            (
                ureq::Error::Tls("private"),
                "TLS certificate not ready or invalid",
            ),
            (ureq::Error::BadUri("private".into()), "network or TLS"),
        ] {
            assert_eq!(transport(&error), label);
        }
    }
    #[test]
    fn edge_answers_parse_and_preserve_partial_success() {
        let a = parse_answers(r#"{"Status":0,"Answer":[{"type":1,"data":"192.0.2.1"},{"type":1,"data":"::1"},{"type":5,"data":"alias"},{"type":1,"data":"bad"}]}"#, 1).unwrap();
        let aaaa = parse_answers(
            r#"{"Status":0,"Answer":[{"type":28,"data":"2001:db8::1"}]}"#,
            28,
        )
        .unwrap();
        for (first, second) in [(Ok(a.clone()), Err(())), (Err(()), Ok(aaaa.clone()))] {
            let mut out = EdgeResolver(ureq::Agent::new_with_defaults()).empty();
            let success =
                append_answers(first, 443, &mut out) | append_answers(second, 443, &mut out);
            assert!(success);
            assert_eq!(out.len(), 1);
        }
        for invalid in ["bad", r#"{"Status":2}"#, r#"{"Status":3}"#] {
            assert!(parse_answers(invalid, 1).is_err());
        }
        assert!(parse_answers(r#"{"Status":0}"#, 1).unwrap().is_empty());
        assert!(parse_answers(&" ".repeat(65537), 1).is_err());
    }
    #[test]
    fn edge_resolver_respects_an_expired_next_timeout_without_network() {
        let resolver = EdgeResolver(ureq::Agent::new_with_defaults());
        let error = resolver
            .resolve(
                &"https://example.invalid/".parse().unwrap(),
                &ureq::config::Config::default(),
                NextTimeout {
                    after: Duration::ZERO.into(),
                    ..NextTimeout::default()
                },
            )
            .unwrap_err();
        assert!(matches!(error, ureq::Error::Timeout(ureq::Timeout::Global)));
    }

    #[test]
    fn refusals_name_the_step_permission_and_feature_limit_without_false_mfa() {
        assert_eq!(
            refusal(400, super::super::TUNNEL, "creating the tunnel"),
            "Cloudflare refused creating the tunnel (HTTP 400). Run setup again; if it\nrepeats, inspect the account's tunnels in the dashboard."
        );
        for status in [401, 403] {
            assert_eq!(
                refusal(status, super::super::TUNNEL, "creating the tunnel"),
                format!(
                    "Cloudflare denied creating the tunnel (HTTP {status}). The token is missing the row \"Account  Cloudflare Tunnel — Edit\", or the account or zone was not selected. This may also be a plan or feature limit. Create a new token with the list above, revoke this one, and run setup again."
                )
            );
        }
        assert_eq!(
            refusal(400, super::super::DNS, "saving the DNS record"),
            "Cloudflare refused saving the DNS record (HTTP 400). Run setup again; if it\nrepeats, inspect the account's resources for this step in the dashboard."
        );
        for step in [
            "the Access application that requires a security key",
            "the Access policy that requires a security key",
        ] {
            assert_eq!(
                refusal(400, super::super::ACCESS, step),
                format!(
                    "Cloudflare refused {step}\n(HTTP 400). Setup never relaxes this policy. Check that Zero Trust is\nenabled for this account, then run setup again."
                )
            );
        }
    }
}
