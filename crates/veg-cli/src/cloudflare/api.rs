//! Bounded, non-redirecting transport. API diagnostics never include response bodies.
use serde_json::Value;
use std::{io::Read, time::Duration};
use zeroize::Zeroizing;

pub(super) struct Api<'a> {
    pub base: &'a str,
    pub token: &'a str,
    pub agent: ureq::Agent,
    pub redirect_base: Option<&'a str>,
}
impl<'a> Api<'a> {
    pub fn new(token: &'a str) -> Self {
        Self::at(token, "https://api.cloudflare.com/client/v4", None)
    }
    fn at(token: &'a str, base: &'a str, redirect_base: Option<&'a str>) -> Self {
        Self {
            base,
            token,
            redirect_base,
            agent: ureq::Agent::config_builder()
                .https_only(redirect_base.is_none())
                .max_redirects(0)
                .proxy(None)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(20)))
                .build()
                .into(),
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
    pub fn redirect(&self, hostname: &str, team: &str) -> Result<(), String> {
        let url = self.redirect_base.map_or_else(
            || format!("https://{hostname}/"),
            |base| format!("{base}/redirect/{hostname}"),
        );
        // Separate unauthenticated requests: no token, cookies or redirect following.
        // Retry only transient transport/5xx failures, never an unexpected redirect.
        for attempt in 0..3 {
            let response = self.agent.get(&url).call();
            if attempt < 2
                && response.as_ref().map_or_else(
                    |error| {
                        matches!(
                            error,
                            ureq::Error::Io(_)
                                | ureq::Error::ConnectionFailed
                                | ureq::Error::Timeout(_)
                        )
                    },
                    |r| r.status().is_server_error(),
                )
            {
                std::thread::sleep(Duration::from_millis(200 * (attempt + 1)));
                continue;
            }
            let response = response.map_err(|_| "Access redirect check failed (network or TLS)")?;
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let expected = format!("https://{team}.cloudflareaccess.com/");
            if !matches!(response.status().as_u16(), 302 | 303 | 307 | 308)
                || !location.starts_with(&expected)
            {
                return Err("Access redirect check failed: expected HTTPS redirect to the exact team domain".into());
            }
            return Ok(());
        }
        unreachable!("bounded redirect attempts always return")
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
    use super::*;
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
