//! Narrow path-scoped Access app; never a bypass on the UI or SSH app.
use super::{
    ACCESS, Options, ZONE,
    api::Api,
    provision::{id, unique},
};
use serde_json::json;
use veg_common::operator_access::Identity;
const SERVICE: &str = "Account  Access: Service Tokens — Edit";
/// Probe before setup mutates anything. Existing identities are renewed only explicitly.
pub(super) fn setup_needed(api: &Api<'_>, o: &Options) -> Result<bool, String> {
    let zones = api.list(
        &format!("/zones?name={}", o.zone),
        ZONE,
        "looking up the zone",
    )?;
    let account = zones
        .first()
        .and_then(|z| z["account"]["id"].as_str())
        .ok_or("missing account")?;
    if zones.len() != 1
        || zones[0]["name"] != o.zone
        || account.len() != 32
        || !account.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("invalid zone or account lookup".into());
    }
    match api.list(
        &format!("/accounts/{account}/access/service_tokens"),
        SERVICE,
        "checking Service Tokens permission",
    ) {
        Ok(tokens) => {
            // An existing token may back an installed hub; never rotate it implicitly.
            let exists = tokens
                .iter()
                .any(|t| t["name"] == format!("vegetableos-{}-operator", o.fleet));
            if exists {
                eprintln!(
                    "Assistant access unchanged; to rotate it and update an installed hub, run `veg cloudflare setup --operator-access`"
                );
            }
            Ok(!exists)
        }
        Err(e) if e.contains("(HTTP 403)") => {
            eprintln!(
                "Assistant access not set up: add the Service Tokens permission and rerun with --operator-access"
            );
            Ok(false)
        }
        Err(e) => Err(e),
    }
}
#[allow(clippy::too_many_lines)] // Ordered owner-side provisioning and read-back.
pub(super) fn provision(api: &Api<'_>, o: &Options) -> Result<Identity, String> {
    let zones = api.list(
        &format!("/zones?name={}", o.zone),
        ZONE,
        "looking up the zone",
    )?;
    if zones.len() != 1 || zones[0]["name"] != o.zone {
        return Err("invalid zone lookup".into());
    }
    let account = zones[0]["account"]["id"]
        .as_str()
        .ok_or("missing account")?;
    if account.len() != 32 || !account.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid account".into());
    }
    let root = format!("/accounts/{account}/access");
    let apps_path = format!("{root}/apps");
    let apps = api.list(&apps_path, ACCESS, "reading MCP applications")?;
    let name = format!("vegetableos-{}-mcp", o.fleet);
    let domain = format!("{}/mcp", o.ui);
    let old = unique(&apps, |a| a["name"] == name)?;
    if old
        .as_ref()
        .is_some_and(|a| a["domain"] != domain || a["type"] != "self_hosted")
    {
        return Err("managed MCP app scope mismatch".into());
    }
    if apps
        .iter()
        .any(|a| a["name"] != name && a["domain"] == domain)
    {
        return Err("MCP path already managed by another app".into());
    }
    let tokens_path = format!("{root}/service_tokens");
    let token_name = format!("vegetableos-{}-operator", o.fleet);
    let tokens = api.list(&tokens_path, SERVICE, "reading operator service tokens")?;
    let previous = unique(&tokens, |t| t["name"] == token_name)?;
    let old_policies = if let Some(app) = &old {
        let full = api.get(
            &format!("{apps_path}/{}", id(app)?),
            ACCESS,
            "reading managed MCP policies",
        )?;
        let policies = full["policies"]
            .as_array()
            .ok_or("missing MCP inline policies")?
            .clone();
        let previous_id = previous
            .as_ref()
            .map(id)
            .transpose()?
            .ok_or_else(|| format!("MCP app has no dedicated operator token; delete Access application {name} before rerunning setup --operator-access"))?;
        if policies.len() != 2
            || policies.iter().any(|p| {
                p["reusable"] == true
                    || p["require"] != json!([])
                    || p["exclude"] != json!([])
                    || !((p["name"] == "VegetableOS owner"
                        && p["decision"] == "allow"
                        && p["include"] == json!([{"email":{"email":o.email}}]))
                        || (p["name"] == "VegetableOS operator"
                            && p["decision"] == "non_identity"
                            && p["include"] == json!([{"service_token":{"token_id":previous_id}}])))
            })
        {
            return Err("existing MCP policies are not exclusively managed by setup".into());
        }
        policies
    } else {
        Vec::new()
    };
    let path = previous
        .as_ref()
        .map(|t| id(t).map(|id| format!("{tokens_path}/{id}/rotate")))
        .transpose()?
        .unwrap_or_else(|| tokens_path.clone());
    let body = if previous.is_some() {
        json!({})
    } else {
        json!({"name":token_name,"duration":"8760h"})
    }
    .to_string();
    let token = api.call(
        "POST",
        &path,
        Some(&body),
        SERVICE,
        "creating or rotating operator service token",
    )?["result"]
        .take();
    let token_id = id(&token)?;
    // Verified against Cloudflare's public service-token docs on 2026-11-03:
    // https://developers.cloudflare.com/cloudflare-one/access-controls/service-credentials/service-tokens/
    // Rotate changes the secret; refresh separately renews expiration.
    if previous.is_some() {
        api.call(
            "POST",
            &format!("{tokens_path}/{token_id}/refresh"),
            None,
            SERVICE,
            "renewing operator service token",
        )?;
    }
    let checked_token = api.get(
        &format!("{tokens_path}/{token_id}"),
        SERVICE,
        "checking operator token expiry",
    )?;
    let expires = checked_token["expires_at"]
        .as_str()
        .and_then(super::expiry_seconds)
        .ok_or("missing or invalid operator token expiry")?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "invalid system clock")?
        .as_secs();
    if expires < i64::try_from(now).map_err(|_| "invalid system clock")? + 30 * 86400 {
        return Err("operator token expiry is less than 30 days away; refresh failed".into());
    }
    let mut owner = json!({"name":"VegetableOS owner","decision":"allow","precedence":2,"include":[{"email":{"email":o.email}}],"require":[],"exclude":[]});
    let mut policy = json!({"name":"VegetableOS operator","decision":"non_identity","precedence":1,"include":[{"service_token":{"token_id":token_id}}],"require":[],"exclude":[]});
    for old in &old_policies {
        if old["name"] == "VegetableOS owner" {
            owner["id"] = id(old)?.into();
        }
        if old["name"] == "VegetableOS operator" {
            policy["id"] = id(old)?.into();
        }
    }
    let otp = super::organization::otp_id(api, &format!("/accounts/{account}"))?;
    let body = json!({"allowed_idps":[otp],"auto_redirect_to_identity":true,"name":name,"type":"self_hosted","domain":domain,"session_duration":"15m","mfa_config":{"mfa_disabled":true},"policies":[policy,owner]}).to_string();
    let path = old
        .as_ref()
        .map(|a| id(a).map(|id| format!("{apps_path}/{id}")))
        .transpose()?
        .unwrap_or(apps_path);
    let app = api.call(
        if old.is_some() { "PUT" } else { "POST" },
        &path,
        Some(&body),
        ACCESS,
        "saving MCP Service Auth policy",
    )?["result"]
        .take();
    let checked = api.get(
        &format!("{root}/apps/{}", id(&app)?),
        ACCESS,
        "checking MCP policy",
    )?;
    let policies = checked["policies"]
        .as_array()
        .ok_or("MCP app did not return full inline policies")?;
    if checked["domain"] != domain
        || policies.len() != 2
        || policies.iter().any(|p| p["reusable"] == true)
        || !policies.iter().any(|p| {
            p["decision"] == "non_identity"
                && p["include"] == json!([{"service_token":{"token_id":token_id}}])
                && p["require"] == json!([])
                && p["exclude"] == json!([])
        })
        || !policies.iter().any(|p| {
            p["decision"] == "allow"
                && p["include"] == json!([{"email":{"email":o.email}}])
                && p["require"] == json!([])
                && p["exclude"] == json!([])
        })
    {
        return Err("MCP Service Auth read-back mismatch".into());
    }
    let org = api.get(
        &format!("{root}/organizations"),
        super::ORG,
        "reading Access team",
    )?;
    let identity = Identity {
        access: veg_common::install_config::OwnerAccess {
            hostname: o.ui.clone(),
            email: o.email.clone(),
            team: org["auth_domain"]
                .as_str()
                .and_then(|s| s.strip_suffix(".cloudflareaccess.com"))
                .ok_or("invalid team")?
                .into(),
            audience: checked["aud"].as_str().ok_or("missing MCP AUD")?.into(),
        },
        access_client_id: token["client_id"]
            .as_str()
            .ok_or("missing client id")?
            .to_owned()
            .into(),
        access_client_secret: token["client_secret"]
            .as_str()
            .ok_or("missing client secret")?
            .to_owned()
            .into(),
    };
    identity.validate()?;
    Ok(identity)
}
