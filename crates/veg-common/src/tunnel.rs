//! The sole cloudflared configuration renderer, used by node init.
use crate::install_config::OwnerAccess;

/// Render the fleet template, omitting owner ingress for legacy SSH-only hubs.
#[must_use]
pub fn render(
    id: &str,
    hostname: &str,
    team: &str,
    aud: &str,
    owner: Option<&OwnerAccess>,
) -> String {
    render_with_mcp(id, hostname, team, aud, owner, None)
}

/// Render an independently audience-bound MCP route before owner ingress.
#[must_use]
pub fn render_with_mcp(
    id: &str,
    hostname: &str,
    team: &str,
    aud: &str,
    owner: Option<&OwnerAccess>,
    mcp_aud: Option<&str>,
) -> String {
    let template = include_str!("../../../deploy/cloudflared/fleet.yml");
    let (prefix, rest) = template.split_once("  # BEGIN MCP\n").unwrap_or_default();
    let (mcp, rest) = rest.split_once("  # END MCP\n").unwrap_or_default();
    let mcp = owner
        .zip(mcp_aud)
        .filter(|(o, a)| o.audience != *a)
        .map_or_else(String::new, |(o, a)| {
            mcp.replace("{{UI_HOSTNAME}}", &o.hostname)
                .replace("{{MCP_AUD}}", a)
        });
    let template = format!("{prefix}{mcp}{rest}");
    let (before, rest) = template.split_once("  # BEGIN OWNER\n").unwrap_or_default();
    let (ui, after) = rest.split_once("  # END OWNER\n").unwrap_or_default();
    let ui = owner.map_or_else(String::new, |o| {
        ui.replace("{{UI_HOSTNAME}}", &o.hostname)
            .replace("{{UI_AUD}}", &o.audience)
    });
    format!("{before}{ui}{after}")
        .replace("{{TUNNEL_ID}}", id)
        .replace("{{SSH_HOSTNAME}}", hostname)
        .replace("{{ACCESS_TEAM}}", team)
        .replace("{{ACCESS_AUD}}", aud)
}

/// Render exactly the config that node init writes.
#[must_use]
pub fn from_hub(hub: &crate::install_config::Cloudflare) -> String {
    render_with_mcp(
        &hub.tunnel_id,
        &hub.ssh_hostname,
        &hub.access_team,
        &hub.access_aud,
        hub.owner_access.as_ref(),
        hub.operator_access
            .as_ref()
            .map(|i| i.access.audience.as_str()),
    )
}
/// SHA-256 of the complete bytes, including comments and final newline.
#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    crate::identity::digest_hex(bytes)
}
/// Refuse absent, incomplete or changed acknowledgements.
/// # Errors
/// Returns a secret-free reason suitable for the console.
pub fn verified(hub: &crate::install_config::Cloudflare, bytes: &[u8]) -> Result<(), &'static str> {
    let record = hub
        .access_verification
        .as_ref()
        .ok_or("tunnel off: no owner-side Access verification")?;
    if record.verified_at == 0
        || !record.owner_policy
        || !record.ui_redirect
        || !record.ssh_redirect
    {
        return Err("tunnel off: incomplete Access verification");
    }
    if record.config_sha256 != digest(bytes) {
        return Err("tunnel off: generated config differs from verified SHA-256");
    }
    Ok(())
}

/// Read only the public audience from installed fleet MCP configuration.
/// # Errors
/// Refuse malformed or differently bound Access inputs.
pub fn installed_mcp(
    path: &std::path::Path,
    owner: Option<&OwnerAccess>,
) -> Result<Option<String>, &'static str> {
    #[derive(serde::Deserialize)]
    struct Config {
        access: OwnerAccess,
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("cannot read fleet MCP configuration"),
    };
    let c: Config =
        serde_json::from_slice(&bytes).map_err(|_| "invalid fleet MCP configuration")?;
    if !c.access.valid()
        || !owner.is_some_and(|o| {
            o.hostname == c.access.hostname
                && o.team == c.access.team
                && o.email == c.access.email
                && o.audience != c.access.audience
        })
    {
        return Err("fleet MCP configuration does not match owner");
    }
    Ok(Some(c.access.audience))
}

/// Upgrade only a byte-exact known renderer output, including the original template comments.
/// # Errors
/// Refuses any edited acknowledgement; never interprets arbitrary YAML as policy.
pub fn upgrade(
    verified: &str,
    owner: &OwnerAccess,
    audience: &str,
) -> Result<String, &'static str> {
    let refused = "operator tunnel upgrade requires an exact verified configuration";
    let values = |prefix: &'static str| {
        verified
            .lines()
            .filter_map(move |l| l.strip_prefix(prefix).and_then(|v| v.strip_suffix('"')))
    };
    let id = values("tunnel: \"").next().ok_or(refused)?;
    let host = values("  - hostname: \"").next_back().ok_or(refused)?;
    let aud = values("          - \"").next_back().ok_or(refused)?;
    if !crate::validation::valid_uuid(id)
        || !crate::validation::valid_dns(host, true)
        || !crate::validation::valid_aud(aud)
        || !crate::validation::valid_aud(audience)
        || !owner.valid()
        || audience == owner.audience
    {
        return Err(refused);
    }
    let plain = render(id, host, &owner.team, aud, Some(owner));
    let legacy = plain.replace(NEW_COMMENTS, LEGACY_COMMENTS);
    // The acknowledgement is the committed policy. fleet-mcp.json may already
    // contain the replacement audience after an interrupted identity import.
    let previous = values("          - \"").find(|a| {
        crate::validation::valid_aud(a)
            && *a != owner.audience
            && verified == render_with_mcp(id, host, &owner.team, aud, Some(owner), Some(a))
    });
    let current = render_with_mcp(id, host, &owner.team, aud, Some(owner), previous);
    if verified != plain && verified != legacy && verified != current {
        return Err(refused);
    }
    Ok(render_with_mcp(
        id,
        host,
        &owner.team,
        aud,
        Some(owner),
        Some(audience),
    ))
}

const NEW_COMMENTS: &str = "# Fleet MCP is rendered automatically for the separate path-scoped Service Auth app.\n# Its AUD never enters the owner UI rule. Guests cannot reach this listener.\n";
const LEGACY_COMMENTS: &str = "# Fleet MCP opt-in: after creating a separate path-specific Service Auth app,\n# insert a route for the owner's exact hostname and path /mcp before BEGIN OWNER.\n# Use service http://127.0.0.1:9080 and originRequest.access with that app's AUD.\n# Do not reuse UI_AUD or broaden the owner app. See docs/runbooks/fleet-mcp.md.\n";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_audience_cannot_be_used_for_mcp() {
        let owner = OwnerAccess {
            hostname: "ui.example.com".into(),
            team: "test".into(),
            audience: "a".repeat(64),
            email: "owner@example.com".into(),
        };
        let plain = render(
            "11111111-1111-4111-8111-111111111111",
            "ssh.example.com",
            "test",
            &"d".repeat(64),
            Some(&owner),
        );
        assert!(upgrade(&plain, &owner, &owner.audience).is_err());
        assert_eq!(
            render_with_mcp(
                "11111111-1111-4111-8111-111111111111",
                "ssh.example.com",
                "test",
                &"d".repeat(64),
                Some(&owner),
                Some(&owner.audience)
            ),
            plain
        );
    }
    #[test]
    fn mcp_ingress_is_separate_and_digest_bound() {
        #[derive(serde::Deserialize)]
        struct Block {
            hub: Option<crate::install_config::Cloudflare>,
        }
        let mut hub: Block =
            toml::from_str(include_str!("../tests/fixtures/fleet-v2.toml")).unwrap();
        let hub = hub.hub.as_mut().unwrap();
        let owner = OwnerAccess {
            hostname: "ui.example.com".into(),
            team: hub.access_team.clone(),
            audience: "a".repeat(64),
            email: "owner@example.com".into(),
        };
        hub.owner_access = Some(owner.clone());
        let plain = from_hub(hub);
        hub.operator_access = Some(crate::operator_access::Identity {
            access: OwnerAccess {
                audience: "b".repeat(64),
                ..owner
            },
            access_client_id: "synthetic.access".to_owned().into(),
            access_client_secret: "c".repeat(64).into(),
        });
        let rendered = from_hub(hub);
        let legacy = plain.replace(NEW_COMMENTS, LEGACY_COMMENTS);
        assert_eq!(
            upgrade(&legacy, hub.owner_access.as_ref().unwrap(), &"b".repeat(64)).unwrap(),
            rendered
        );
        assert!(
            upgrade(
                &format!("{legacy}# edit\n"),
                hub.owner_access.as_ref().unwrap(),
                &"b".repeat(64)
            )
            .is_err()
        );
        assert!(rendered.contains("path: ^/mcp(/.*)?$"));
        let (mcp, ui) = rendered
            .split_once("  - hostname: \"ui.example.com\"\n    service:")
            .unwrap();
        assert!(mcp.contains(&"b".repeat(64)));
        assert!(!ui.contains(&"b".repeat(64)));
        assert!(!plain.contains("path:"));
        hub.access_verification = Some(crate::install_config::AccessVerification {
            config_sha256: digest(rendered.as_bytes()),
            verified_at: 1,
            owner_policy: true,
            ui_redirect: true,
            ssh_redirect: true,
        });
        assert!(verified(hub, rendered.as_bytes()).is_ok());
        assert!(verified(hub, plain.as_bytes()).is_err());
    }
}
