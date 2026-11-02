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
    let template = include_str!("../../../deploy/cloudflared/fleet.yml");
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
    render(
        &hub.tunnel_id,
        &hub.ssh_hostname,
        &hub.access_team,
        &hub.access_aud,
        hub.owner_access.as_ref(),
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
