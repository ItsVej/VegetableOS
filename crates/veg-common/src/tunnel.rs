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
