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
}

#[test]
fn pre_removal_verified_tunnel_bytes_are_unchanged() {
    let owner = OwnerAccess {
        hostname: "ui.example.com".into(),
        team: "test".into(),
        audience: "a".repeat(64),
        email: "owner@example.com".into(),
    };
    // Golden digests computed from the 873c2643 template, including historical comments.
    for (audience, expected) in [
        (
            None,
            "416aa00b072c0f8d95512a245f613ee66202b61ecbfc53200df2b1f7c34c9c4a",
        ),
        (
            Some("b".repeat(64)),
            "52d4143ba5bb96244e1844b221eac8f061383ab3c524262cc86b6df1c6330295",
        ),
    ] {
        let text = render_with_mcp(
            "11111111-1111-4111-8111-111111111111",
            "ssh.example.com",
            "test",
            &"d".repeat(64),
            Some(&owner),
            audience.as_deref(),
        );
        assert_eq!(digest(text.as_bytes()), expected);
    }
}
