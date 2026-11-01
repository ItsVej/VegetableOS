//! Compensating transaction: restore updates, delete only resources created here.
use super::{ACCESS, DNS, ORG, Options, TUNNEL, ZONE, api::Api};
use base64::Engine;
use serde_json::{Value, json};
use veg_common::{
    install_config::Cloudflare,
    validation::{valid_aud, valid_dns, valid_team, valid_uuid},
};
use zeroize::Zeroizing;

// Contains the locally generated tunnel credential, never the setup API token.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resume {
    binding: [String; 5],
    pub hub: Cloudflare,
    pub old: Vec<String>,
    undo: Vec<Undo>,
    apps: Vec<(String, String)>,
    dns: Vec<String>,
}
#[derive(serde::Deserialize)]
struct SavedAccount<'a> {
    #[serde(rename = "AccountTag")]
    tag: &'a str,
}
impl Resume {
    pub fn matches(&self, o: &Options) -> Result<(), String> {
        if self.binding != binding(o) {
            return Err("Resume options differ: use the same fleet ID, zone, hostnames and owner email. Use the original options with --restart to abandon.".into());
        }
        self.validate_paths()
    }
    fn account(&self) -> Result<&str, String> {
        let account: SavedAccount<'_> = serde_json::from_str(self.hub.credentials_json.expose())
            .map_err(|_| "invalid saved credentials")?;
        Ok(account.tag)
    }
    pub(super) fn validate_paths(&self) -> Result<(), String> {
        self.hub.validate_credentials()?;
        let account = self.account()?;
        let root = format!("/accounts/{account}");
        let app_root = format!("{root}/access/apps/");
        let tunnel_root = format!("{root}/cfd_tunnel/");
        let policy_root = format!("{root}/access/policies/");
        let valid_id = |id: &str| {
            !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        let child = |path: &str, prefix: &str| path.strip_prefix(prefix).is_some_and(valid_id);
        let dns_valid = |path: &str| {
            let parts: Vec<_> = path.split('/').collect();
            parts.len() == 5
                && parts[0].is_empty()
                && parts[1] == "zones"
                && valid_id(parts[2])
                && parts[3] == "dns_records"
                && valid_id(parts[4])
        };
        let policy_valid = |path: &str| {
            self.apps.iter().any(|(app, policy)| {
                path == format!("{policy_root}{policy}")
                    || path == format!("{app}/policies/{policy}")
            })
        };
        if self.apps.len() != 2
            || self.dns.len() != 2
            || self
                .apps
                .iter()
                .any(|(path, policy)| !child(path, &app_root) || !valid_id(policy))
            || self.dns.iter().any(|path| !dns_valid(path))
            || self.old.iter().enumerate().any(|(i, path)| {
                !path.strip_prefix(&tunnel_root).is_some_and(valid_uuid)
                    || path == &format!("{tunnel_root}{}", self.hub.tunnel_id)
                    || self.old[..i].contains(path)
            })
            || self.undo.iter().any(|undo| {
                !(self.apps.iter().any(|(path, _)| path == &undo.path)
                    || policy_valid(&undo.path)
                    || self.dns.contains(&undo.path)
                    || undo.path == format!("{tunnel_root}{}", self.hub.tunnel_id)
                        && undo.body.is_none())
                    || !self.valid_restore(undo)
            })
        {
            return Err(
                "Invalid resume resource path; refusing saved setup before any API mutation."
                    .into(),
            );
        }
        Ok(())
    }
    fn valid_restore(&self, undo: &Undo) -> bool {
        let Some(body) = &undo.body else { return true };
        let Ok(body) = serde_json::from_str::<Value>(body) else {
            return false;
        };
        if let Some(i) = self.apps.iter().position(|(path, _)| path == &undo.path) {
            valid_app_restore(
                &body,
                &format!("vegetableos-{}-{}", self.fleet(), ["ui", "ssh"][i]),
                Some(&self.apps[i].1),
            )
        } else if undo.path.contains("/access/") {
            valid_policy_restore(&body)
        } else if let Some(i) = self.dns.iter().position(|path| path == &undo.path) {
            self.old.iter().any(|path| {
                path.rsplit('/')
                    .next()
                    .is_some_and(|id| valid_dns_restore(&body, &self.binding[i + 2], id))
            })
        } else {
            false
        }
    }

    pub fn fleet(&self) -> &str {
        &self.binding[0]
    }
}
fn valid_app_restore(body: &Value, name: &str, policy: Option<&str>) -> bool {
    body["name"] == name
        && body["type"] == "self_hosted"
        && body["domain"]
            .as_str()
            .is_some_and(|host| valid_dns(host, true))
        && body.get("policies").is_none_or(|links| {
            links.as_array().is_some_and(|links| {
                links.len() <= 1
                    && links.iter().all(|link| {
                        link.as_object().is_some_and(|fields| fields.len() == 2)
                            && link["id"].as_str().is_some_and(|id| Some(id) == policy)
                            && (link["precedence"].is_i64() || link["precedence"].is_u64())
                    })
            })
        })
}
fn valid_policy_restore(body: &Value) -> bool {
    body["decision"] == "allow"
        && body["include"].as_array().is_some_and(|rules| {
            rules.len() == 1
                && rules[0].as_object().is_some_and(|rule| rule.len() == 1)
                && rules[0]["email"]
                    .as_object()
                    .is_some_and(|email| email.len() == 1)
                && rules[0]["email"]["email"]
                    .as_str()
                    .is_some_and(super::valid_email)
        })
        && ["require", "exclude"]
            .iter()
            .all(|key| body.get(key).is_none_or(|rules| rules == &json!([])))
}
fn valid_dns_restore(body: &Value, host: &str, tunnel: &str) -> bool {
    body["type"] == "CNAME"
        && body["name"] == host
        && body["proxied"] == true
        && body["content"] == format!("{tunnel}.cfargotunnel.com")
}
// Cloudflare may return full policy objects; setup restores only their links.
fn normalize_policy_links(body: &mut Value) -> Result<(), String> {
    if let Some(policies) = body.get("policies").and_then(Value::as_array) {
        body["policies"] = policies.iter().map(|p| {
            Ok(json!({"id":id(p)?, "precedence":p.get("precedence").cloned().unwrap_or(json!(1))}))
        }).collect::<Result<Vec<_>, String>>()?.into();
    }
    Ok(())
}

fn binding(o: &Options) -> [String; 5] {
    [
        o.fleet.clone(),
        o.zone.clone(),
        o.ui.clone(),
        o.ssh.clone(),
        o.email.clone(),
    ]
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Undo {
    path: String,
    body: Option<String>,
    permission: String,
}
pub(super) struct Transaction<'a, 'b> {
    api: &'a Api<'b>,
    undo: Vec<Undo>,
    uncertain: bool,
    apps: Vec<(String, String)>,
    dns: Vec<String>,
}
impl<'a, 'b> Transaction<'a, 'b> {
    pub fn new(api: &'a Api<'b>) -> Self {
        Self {
            api,
            undo: Vec::new(),
            uncertain: false,
            apps: Vec::new(),
            dns: Vec::new(),
        }
    }
    fn change(
        &mut self,
        collection: &str,
        previous: Option<&Value>,
        body: &Value,
        permission: &'static str,
        step: &str,
    ) -> Result<Value, String> {
        let encoded = serde_json::to_string(body).map_err(|_| "cannot encode resource")?;
        if let Some(old) = previous {
            let path = format!("{collection}/{}", id(old)?);
            let mut restore = old.clone();
            for key in [
                "id",
                "aud",
                "created_at",
                "updated_at",
                "created_on",
                "modified_on",
                "uid",
                "reusable",
                "app_count",
                "created_by",
                "updated_by",
                "meta",
                "proxiable",
                "locked",
                "zone_id",
                "zone_name",
                "comment_modified_on",
                "tags_modified_on",
            ] {
                restore
                    .as_object_mut()
                    .ok_or("invalid resource")?
                    .remove(key);
            }
            normalize_policy_links(&mut restore)?;
            self.undo.push(Undo {
                path: path.clone(),
                body: Some(restore.to_string()),
                permission: permission.into(),
            });
            let response = self
                .api
                .call("PUT", &path, Some(&encoded), permission, step);
            if response.as_ref().is_err_and(|e| ambiguous(e)) {
                self.uncertain = true;
            }
            Ok(response?["result"].take())
        } else {
            self.create(
                collection,
                body["name"]
                    .as_str()
                    .ok_or("resource needs a stable name")?,
                &encoded,
                permission,
                step,
            )
        }
    }
    fn create(
        &mut self,
        collection: &str,
        name: &str,
        encoded: &str,
        permission: &'static str,
        step: &str,
    ) -> Result<Value, String> {
        let response = self
            .api
            .call("POST", collection, Some(encoded), permission, step);
        let result = response.map(|mut v| v["result"].take());
        if let Ok(value) = &result
            && let Ok(created_id) = id(value)
        {
            self.undo.push(Undo {
                path: format!("{collection}/{created_id}"),
                body: None,
                permission: permission.into(),
            });
            return result;
        }
        // A POST can succeed before its response is lost. Reconcile by the name
        // that preflight proved absent, never by deleting arbitrary list entries.
        if result.as_ref().is_ok() || result.as_ref().is_err_and(|e| ambiguous(e)) {
            let recovered = self
                .api
                .list(collection, permission, "reconciling a created resource")
                .and_then(|values| unique(&values, |v| v["name"] == name))
                .ok()
                .flatten();
            if let Some(value) = recovered
                && let Ok(created_id) = id(&value)
            {
                self.undo.push(Undo {
                    path: format!("{collection}/{created_id}"),
                    body: None,
                    permission: permission.into(),
                });
            } else {
                self.uncertain = true;
            }
        }
        match result {
            Err(e) => Err(e),
            Ok(_) => Err("invalid Cloudflare resource ID".into()),
        }
    }
    pub fn changed(&self) -> bool {
        !self.undo.is_empty() || self.uncertain
    }
    pub fn rollback(&mut self) -> bool {
        let mut clean = !self.uncertain;
        while let Some(undo) = self.undo.pop() {
            clean &= self
                .api
                .call(
                    if undo.body.is_some() { "PUT" } else { "DELETE" },
                    &undo.path,
                    undo.body.as_deref(),
                    &undo.permission,
                    "restoring this run's resources",
                )
                .map_or_else(|e| undo.body.is_none() && e.contains("HTTP 404"), |_| true);
        }
        clean
    }
    // Keep the ordered remote transaction together for auditing and rollback.
    #[allow(clippy::too_many_lines)]
    pub fn provision(
        &mut self,
        options: &Options,
        progress: &mut impl FnMut(&str),
    ) -> Result<(Cloudflare, Vec<String>), String> {
        progress("Reading your Cloudflare account");
        let zones = self.api.list(
            &format!("/zones?name={}", options.zone),
            ZONE,
            "looking up the zone",
        )?;
        if zones.len() != 1 || zones[0]["name"] != options.zone {
            return Err("zone lookup must return exactly the requested zone".into());
        }
        let zone = id(&zones[0])?;
        let account = zones[0]["account"]["id"]
            .as_str()
            .ok_or("zone lacks account ID")?;
        if account.len() != 32 || !account.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid account ID".into());
        }
        let root = format!("/accounts/{account}");
        let org = self.api.get(
            &format!("{root}/access/organizations"),
            ORG,
            "reading the Access organisation",
        )?;
        let team = org["auth_domain"]
            .as_str()
            .and_then(|s| s.strip_suffix(".cloudflareaccess.com"))
            .filter(|s| valid_team(s))
            .ok_or("Access organization must have a valid team auth_domain")?;
        require_org_mfa(&org)?;
        let tunnels_path = format!("{root}/cfd_tunnel");
        let prefix = format!("vegetableos-{}-hub-", options.fleet);
        let old_tunnels: Vec<_> = self
            .api
            .list(
                &format!("{tunnels_path}?is_deleted=false"),
                TUNNEL,
                "reading existing tunnels",
            )?
            .into_iter()
            .filter(|v| v["name"].as_str().is_some_and(|s| s.starts_with(&prefix)))
            .collect();
        for tunnel in &old_tunnels {
            if tunnel["config_src"] != "local" || !valid_uuid(id(tunnel)?) {
                return Err(
                    "existing managed tunnel is not locally managed; refusing rotation".into(),
                );
            }
        }
        if old_tunnels.len() > 1 {
            return Err("multiple managed tunnels found; reconcile the interrupted rotation before retrying".into());
        }
        // Read all potentially affected objects before the first mutation.
        let apps_path = format!("{root}/access/apps");
        let apps = self
            .api
            .list(&apps_path, ACCESS, "reading Access applications")?;
        let mut prior_apps = Vec::new();
        let mut prior_policies = Vec::new();
        let mut prior_dns = Vec::new();
        let mut reusable = Vec::new();
        for (kind, host) in [("ui", &options.ui), ("ssh", &options.ssh)] {
            let name = format!("vegetableos-{}-{kind}", options.fleet);
            let app = unique(&apps, |v| v["name"] == name)?;
            if apps
                .iter()
                .any(|v| v["name"] != name && app_covers(v, host))
            {
                return Err("hostname is owned by another Access application".into());
            }
            let app = app
                .map(|app| {
                    self.api.get(
                        &format!("{apps_path}/{}", id(&app)?),
                        ACCESS,
                        "reading an existing Access application",
                    )
                })
                .transpose()?;
            let (policies, is_reusable) = if let Some(app) = &app {
                self.policies(app, &format!("{apps_path}/{}", id(app)?), &root)?
            } else {
                (Vec::new(), false)
            };
            if policies.iter().any(|p| p["name"] != "VegetableOS owner") {
                return Err(extra_policies(host, !self.changed()));
            }
            if policies.iter().any(|p| !valid_policy_restore(p)) {
                return Err("The existing owner policy cannot be safely restored. Restore its single owner email include and remove require/exclude rules before retrying. Nothing was changed.".into());
            }
            if let Some(app) = &app {
                let mut restore = app.clone();
                normalize_policy_links(&mut restore)?;
                if !valid_app_restore(&restore, &name, policies.first().map(id).transpose()?) {
                    return Err(format!(
                        "The existing Access application {name} cannot be safely restored. Make sure it is self-hosted, its domain is a plain lowercase hostname with no path or wildcard, and it links only the VegetableOS owner policy, then retry. Nothing was changed."
                    ));
                }
            }
            reusable.push(is_reusable);
            prior_policies.push(policies.into_iter().next());
            prior_apps.push(app);
            let records = self.api.list(
                &format!("/zones/{zone}/dns_records?name={host}"),
                DNS,
                "reading existing DNS records",
            )?;
            if let [record] = records.as_slice()
                && record["proxied"] != true
                && old_tunnels.first().is_some_and(|old| {
                    id(old).is_ok_and(|id| {
                        record["type"] == "CNAME"
                            && record["content"] == format!("{id}.cfargotunnel.com")
                    })
                })
            {
                return Err(format!(
                    "{host} points to setup's previous tunnel but is set to DNS only. Turn proxying back on for that record in the Cloudflare DNS dashboard, then retry. Nothing was changed."
                ));
            }
            if records.len() > 1
                || records.first().is_some_and(|r| {
                    !old_tunnels
                        .first()
                        .is_some_and(|old| id(old).is_ok_and(|id| valid_dns_restore(r, host, id)))
                })
            {
                return Err(format!(
                    "{host} already has a DNS record that setup did not create. Setup only updates a CNAME that points to its own previous tunnel. Remove that record in the Cloudflare DNS dashboard, or run setup again with a different UI or SSH hostname. Nothing was changed."
                ));
            }
            prior_dns.push(records.into_iter().next());
        }
        for (i, policy) in prior_policies.iter().enumerate() {
            let Some(policy) = policy else {
                continue;
            };
            if !reusable[i] && policy["reusable"] != true {
                continue;
            }
            let managed = prior_policies
                .iter()
                .flatten()
                .filter(|p| p["id"] == policy["id"])
                .count();
            if policy["app_count"]
                .as_u64()
                .is_none_or(|count| count > managed as u64)
            {
                return Err("The owner policy on this fleet's Access applications is also attached to other applications, or Cloudflare did not report how many use it. Setup only manages a policy used by its own two applications. In Zero Trust open Access > Policies, detach the VegetableOS owner policy from any other application, then run setup again. Nothing was changed.".into());
            }
        }
        progress("Creating the tunnel");
        let secret = tunnel_secret()?;
        let name = format!("{prefix}{}", veg_common::identity::random_hex(8)?.as_str());
        // Our encoded secret body is zeroized and never retained in the undo log.
        // Transport/internal copies cannot be guaranteed erased (see setup).
        let encoded = Zeroizing::new(format!(
            r#"{{"name":"{name}","config_src":"local","tunnel_secret":"{}"}}"#,
            secret.as_str()
        ));
        let tunnel = self.create(
            &tunnels_path,
            &name,
            &encoded,
            TUNNEL,
            "creating the tunnel",
        )?;
        let tunnel_id = id(&tunnel)?;
        if !valid_uuid(tunnel_id) || tunnel["config_src"] != "local" {
            return Err("invalid locally managed tunnel response".into());
        }
        let mfa = json!({"allowed_authenticators":["security_key"]});
        let policy = json!({"name":"VegetableOS owner", "decision":"allow", "precedence":1, "session_duration":"15m", "include":[{"email":{"email": options.email}}], "exclude":[], "require":[], "mfa_config":mfa});
        progress("Creating two Access applications");
        let mut auds = Vec::new();
        for (i, (kind, host)) in [("ui", &options.ui), ("ssh", &options.ssh)]
            .iter()
            .enumerate()
        {
            let mut body = json!({"name":format!("vegetableos-{}-{kind}", options.fleet), "type":"self_hosted", "domain":host, "session_duration":"15m", "mfa_config":mfa});
            if let Some(policy) = &prior_policies[i] {
                body["policies"] = json!([{"id":id(policy)?, "precedence":1}]);
            }
            let app = self.change(
                &apps_path,
                prior_apps[i].as_ref(),
                &body,
                ACCESS,
                "the Access application that requires a security key",
            )?;
            let app_id = id(&app)?;
            let app_path = format!("{apps_path}/{app_id}");
            let owner_policy = self.change(
                &if reusable[i] {
                    format!("{root}/access/policies")
                } else {
                    format!("{app_path}/policies")
                },
                prior_policies[i].as_ref(),
                &policy,
                ACCESS,
                "the Access policy that requires a security key",
            )?;
            let checked = self
                .api
                .get(&app_path, ACCESS, "checking the Access application")?;
            let (policies, _) = self.policies(&checked, &app_path, &root)?;
            let aud = check_app(
                &checked,
                &policies,
                host,
                id(&owner_policy)?,
                &options.email,
            )?;
            self.apps.push((app_path, id(&owner_policy)?.to_owned()));
            auds.push(aud.to_owned());
        }
        progress("Saving two DNS records");
        for (i, host) in [&options.ui, &options.ssh].iter().enumerate() {
            let body = json!({"type":"CNAME", "name":host, "content":format!("{tunnel_id}.cfargotunnel.com"), "proxied":true, "ttl":1});
            let collection = format!("/zones/{zone}/dns_records");
            let record = self.change(
                &collection,
                prior_dns[i].as_ref(),
                &body,
                DNS,
                "saving the DNS record",
            )?;
            let checked = self.api.get(
                &format!("{collection}/{}", id(&record)?),
                DNS,
                "checking the DNS record",
            )?;
            self.dns.push(format!("{collection}/{}", id(&record)?));
            if !policy_matches(&checked, &body) {
                return Err("DNS read-back did not match the proxied tunnel CNAME".into());
            }
        }
        // Re-read the organization too; never derive the team name from a user guess.
        let checked_org = self.api.get(
            &format!("{root}/access/organizations"),
            ORG,
            "checking the Access organisation",
        )?;
        if checked_org["auth_domain"] != org["auth_domain"] {
            return Err("Access team changed during setup".into());
        }
        require_org_mfa(&checked_org)?;
        let checked_tunnel = self.api.get(
            &format!("{tunnels_path}/{tunnel_id}"),
            TUNNEL,
            "checking the tunnel",
        )?;
        if id(&checked_tunnel)? != tunnel_id
            || checked_tunnel["config_src"] != "local"
            || !checked_tunnel["deleted_at"].is_null()
        {
            return Err("tunnel read-back did not match the locally managed tunnel".into());
        }
        let credentials = Zeroizing::new(format!(
            r#"{{"AccountTag":"{account}","TunnelID":"{tunnel_id}","TunnelSecret":"{}"}}"#,
            secret.as_str()
        ));
        // The current media schema consumes SSH only. The UI AUD is verified above;
        // UI origin provisioning belongs to its later task, not to node changes here.
        let hub = Cloudflare {
            tunnel_id: tunnel_id.into(),
            credentials_json: credentials.as_str().to_owned().into(),
            ssh_hostname: options.ssh.clone(),
            access_team: team.into(),
            access_aud: auds[1].clone(),
            owner_access: Some(veg_common::install_config::OwnerAccess {
                hostname: options.ui.clone(),
                team: team.into(),
                audience: auds[0].clone(),
                email: options.email.clone(),
            }),
        };
        hub.validate_credentials()?;
        Ok((
            hub,
            old_tunnels
                .iter()
                .map(|v| id(v).map(|id| format!("{tunnels_path}/{id}")))
                .collect::<Result<_, _>>()?,
        ))
    }
    pub fn checkpoint(&self, o: &Options, hub: Cloudflare, old: Vec<String>) -> Resume {
        Resume {
            binding: binding(o),
            hub,
            old,
            undo: self.undo.clone(),
            apps: self.apps.clone(),
            dns: self.dns.clone(),
        }
    }
    pub fn check_scope(&self, state: &Resume, o: &Options) -> Result<(), String> {
        state.matches(o)?;
        if !o.restart {
            self.check_old(state)?;
        }
        let zones = self.api.list(
            &format!("/zones?name={}", o.zone),
            ZONE,
            "checking saved resource scope",
        )?;
        let account = state.account()?;
        if zones.len() != 1
            || zones[0]["name"] != o.zone
            || zones[0]["account"]["id"] != account
            || state.dns.iter().any(|path| {
                !path.starts_with(&format!(
                    "/zones/{}/dns_records/",
                    zones[0]["id"].as_str().unwrap_or("")
                ))
            })
        {
            return Err("saved account or DNS zone changed".into());
        }
        let tunnel = self.api.get(
            &format!("/accounts/{account}/cfd_tunnel/{}", state.hub.tunnel_id),
            TUNNEL,
            "checking saved tunnel ownership",
        );
        match tunnel {
            Ok(tunnel)
                if !tunnel["name"].as_str().is_some_and(|name| {
                    name.starts_with(&format!("vegetableos-{}-hub-", o.fleet))
                }) =>
            {
                return Err("saved tunnel name changed".into());
            }
            Err(error) if !error.contains("HTTP 404") => return Err(error),
            _ => (),
        }
        Ok(())
    }
    pub fn check_old(&self, state: &Resume) -> Result<(), String> {
        for path in &state.old {
            match self.api.get(path, TUNNEL, "checking old tunnel ownership") {
                Ok(tunnel)
                    if id(&tunnel).ok() == path.rsplit('/').next()
                        && tunnel["name"].as_str().is_some_and(|name| {
                            name.starts_with(&format!("vegetableos-{}-hub-", state.fleet()))
                        }) => {}
                // An earlier cleanup may already have removed the old tunnel.
                Err(error) if error.contains("HTTP 404") => (),
                Err(error) => return Err(error),
                _ => return Err("saved old tunnel ownership changed".into()),
            }
        }
        Ok(())
    }
    pub fn load_undo(&mut self, state: &Resume) {
        self.undo.clone_from(&state.undo);
        // The allowlist also drops custom fields on fresh rollback, matching setup's PUT.
        // Restore only validated security fields; ignore API metadata and any
        // unrecognised saved fields that could affect Access behaviour.
        for undo in &mut self.undo {
            if undo.path.contains("/access/")
                && let Some(encoded) = &mut undo.body
            {
                let mut body: Value = serde_json::from_str(encoded).unwrap_or(Value::Null);
                let app = state.apps.iter().any(|(path, _)| path == &undo.path);
                if let Some(fields) = body.as_object_mut() {
                    fields.retain(|key, _| {
                        if app {
                            [
                                "name",
                                "type",
                                "domain",
                                "session_duration",
                                "mfa_config",
                                "policies",
                            ]
                            .contains(&key.as_str())
                        } else {
                            [
                                "name",
                                "decision",
                                "precedence",
                                "session_duration",
                                "include",
                                "exclude",
                                "require",
                                "mfa_config",
                            ]
                            .contains(&key.as_str())
                        }
                    });
                }
                *encoded = body.to_string();
            }
        }
    }
    pub fn restart(&mut self, state: &Resume) -> bool {
        self.load_undo(state);
        self.rollback()
    }
    // Re-run the complete security read-back before using a saved credential.
    #[allow(clippy::too_many_lines)]
    pub fn recheck(&self, state: &Resume, o: &Options) -> Result<(), String> {
        state.matches(o)?;
        self.check_old(state)?;
        state.hub.validate_credentials()?;
        if state.hub.ssh_hostname != o.ssh
            || !valid_team(&state.hub.access_team)
            || state.hub.owner_access.as_ref().is_none_or(|owner| {
                !owner.valid()
                    || owner.hostname != o.ui
                    || owner.email != o.email
                    || owner.team != state.hub.access_team
            })
        {
            return Err("saved hub settings differ from the setup options".into());
        }
        let zones = self.api.list(
            &format!("/zones?name={}", o.zone),
            ZONE,
            "checking the saved zone",
        )?;
        if zones.len() != 1 || zones[0]["name"] != o.zone {
            return Err("saved zone changed".into());
        }
        let zone = id(&zones[0])?;
        let account = state.account()?;
        if zones[0]["account"]["id"] != account {
            return Err("saved account changed".into());
        }
        let root = format!("/accounts/{account}");
        let org = self.api.get(
            &format!("{root}/access/organizations"),
            ORG,
            "checking the Access organisation",
        )?;
        require_org_mfa(&org)?;
        if org["auth_domain"] != format!("{}.cloudflareaccess.com", state.hub.access_team) {
            return Err("Access team changed during setup".into());
        }
        let tunnel = self.api.get(
            &format!("{root}/cfd_tunnel/{}", state.hub.tunnel_id),
            TUNNEL,
            "checking the saved tunnel",
        )?;
        if id(&tunnel)? != state.hub.tunnel_id
            || !tunnel["name"]
                .as_str()
                .is_some_and(|name| name.starts_with(&format!("vegetableos-{}-hub-", o.fleet)))
            || tunnel["config_src"] != "local"
            || !tunnel["deleted_at"].is_null()
        {
            return Err("saved tunnel changed or missing".into());
        }
        if state.apps.len() != 2 || state.dns.len() != 2 {
            return Err("invalid saved resource IDs".into());
        }
        let apps = self.api.list(
            &format!("{root}/access/apps"),
            ACCESS,
            "checking hostname ownership",
        )?;
        for (i, host) in [&o.ui, &o.ssh].iter().enumerate() {
            let (path, policy_id) = &state.apps[i];
            let app = self
                .api
                .get(path, ACCESS, "checking the saved Access application")?;
            if apps
                .iter()
                .any(|v| v["id"] != app["id"] && app_covers(v, host))
            {
                return Err("hostname is owned by another Access application".into());
            }
            if id(&app)? != path.rsplit('/').next().ok_or("invalid saved app path")? {
                return Err("saved Access application ID changed".into());
            }
            let (policies, reusable) = self.policies(&app, path, &root)?;
            if reusable
                && policies.iter().any(|p| {
                    let managed = state.apps.iter().filter(|(_, id)| p["id"] == *id).count();
                    p["app_count"]
                        .as_u64()
                        .is_none_or(|count| count > managed as u64)
                })
            {
                return Err("saved owner policy usage changed or is unknown".into());
            }
            let aud = check_app(&app, &policies, host, policy_id, &o.email)?;
            let saved_aud = if i == 0 {
                &state
                    .hub
                    .owner_access
                    .as_ref()
                    .ok_or("missing owner Access")?
                    .audience
            } else {
                &state.hub.access_aud
            };
            if aud != saved_aud {
                return Err("saved Access audience changed".into());
            }
            let record = self
                .api
                .get(&state.dns[i], DNS, "checking the saved DNS record")?;
            if id(&record)?
                != state.dns[i]
                    .rsplit('/')
                    .next()
                    .ok_or("invalid saved DNS path")?
            {
                return Err("saved DNS record ID changed".into());
            }
            if !state.dns[i].starts_with(&format!("/zones/{zone}/dns_records/"))
                || !policy_matches(
                    &record,
                    &json!({"type":"CNAME", "name":host,"content":format!("{}.cfargotunnel.com",state.hub.tunnel_id),"proxied":true,"ttl":1}),
                )
            {
                return Err("DNS read-back did not match the proxied tunnel CNAME".into());
            }
        }
        Ok(())
    }
    // Check both policy models. A reusable attachment need not appear in the
    // legacy per-app endpoint. Every nonempty representation must identify the
    // same sole owner policy; an explicitly empty app attachment list is binding.
    fn policies(
        &self,
        app: &Value,
        app_path: &str,
        root: &str,
    ) -> Result<(Vec<Value>, bool), String> {
        let extra = || {
            extra_policies(
                app["domain"].as_str().unwrap_or("this fleet"),
                !self.changed(),
            )
        };
        let legacy = self.api.list(
            &format!("{app_path}/policies"),
            ACCESS,
            "reading attached Access policies",
        )?;
        let attached = app
            .get("policies")
            .map(|v| v.as_array().ok_or_else(extra))
            .transpose()?;
        if legacy.len() > 1
            || attached.is_some_and(|p| p.len() > 1 || p.is_empty() && !legacy.is_empty())
        {
            return Err(extra());
        }
        let reusable = legacy.first().is_some_and(|p| p["reusable"] == true)
            || legacy.is_empty() && attached.is_some_and(|p| !p.is_empty());
        let mut policies = legacy;
        if let Some(reference) = attached.and_then(|p| p.first()) {
            let attached_id = id(reference)?;
            if policies
                .first()
                .is_some_and(|p| id(p).ok() != Some(attached_id))
            {
                return Err(extra());
            }
            let full = if reusable
                || reference["reusable"] == true
                || policies.first().is_some_and(|p| p["reusable"] == true)
            {
                self.api.get(
                    &format!("{root}/access/policies/{attached_id}"),
                    ACCESS,
                    "reading the reusable Access policy",
                )?
            } else if reference.get("include").is_some() {
                reference.clone()
            } else if let Some(policy) = policies.first() {
                policy.clone()
            } else {
                self.api.get(
                    &format!("{root}/access/policies/{attached_id}"),
                    ACCESS,
                    "reading the reusable Access policy",
                )?
            };
            if id(&full)? != attached_id {
                return Err(extra());
            }
            policies = vec![full];
        } else if let Some(policy) = policies.first()
            && policy["reusable"] == true
        {
            let policy_id = id(policy)?;
            let full = self.api.get(
                &format!("{root}/access/policies/{policy_id}"),
                ACCESS,
                "reading the reusable Access policy",
            )?;
            if id(&full)? != policy_id {
                return Err(extra());
            }
            policies = vec![full];
            return Ok((policies, true));
        }
        Ok((policies, reusable))
    }
    /// False means retirement was deferred/uncertain: keep the validated rotation.
    pub fn retire(&self, old: &[String]) -> bool {
        for path in old {
            if self
                .api
                .call("DELETE", path, None, TUNNEL, "retiring the old tunnel")
                .is_err()
            {
                match self.api.get(path, TUNNEL, "checking old tunnel retirement") {
                    Ok(value)
                        if id(&value).ok() == path.rsplit('/').next()
                            && !value["deleted_at"].is_null() => {}
                    Err(e) if e.contains("HTTP 404") => (),
                    // Includes active connections: never undo a validated rotation
                    // or restore a credential that may already have been revoked.
                    _ => return false,
                }
            }
        }
        true
    }
}
// Access hostname wildcards occupy whole labels, e.g. *.example.com.
// Mid-label strings such as vegos-*.example.com are not Access hostname globs.
// Access scopes may be a domain, path or wildcard in any of these fields.
fn app_covers(app: &Value, host: &str) -> bool {
    fn covers(value: &Value, host: &str) -> bool {
        match value {
            Value::String(scope) => {
                let domain = scope
                    .split('/')
                    .next()
                    .unwrap_or(scope)
                    .trim_end_matches('.');
                domain.eq_ignore_ascii_case(host)
                    || domain == "*"
                    || domain.strip_prefix("*.").is_some_and(|suffix| {
                        host.to_ascii_lowercase()
                            .ends_with(&format!(".{}", suffix.to_ascii_lowercase()))
                    })
            }
            Value::Array(values) => values.iter().any(|v| covers(v, host)),
            Value::Object(values) => values.values().any(|v| covers(v, host)),
            _ => false,
        }
    }
    ["domain", "self_hosted_domains", "destinations"]
        .iter()
        .any(|key| covers(&app[*key], host))
}
fn extra_policies(host: &str, unchanged: bool) -> String {
    format!(
        "The Access application for {host} has policies that setup did not create. Setup never relaxes or deletes policies. In Zero Trust open Access > Applications, remove the extra policies from the two VegetableOS applications, then run setup again.{}",
        if unchanged {
            " Nothing was changed."
        } else {
            ""
        }
    )
}
fn require_org_mfa(org: &Value) -> Result<(), String> {
    let mfa = &org["mfa_config"];
    if mfa["mfa_disabled"] == true
        || mfa["session_duration"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        || !mfa["allowed_authenticators"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == "security_key"))
    {
        return Err("Your Zero Trust organisation is not ready for security-key MFA. In the Zero Trust dashboard open Settings > Authentication, enable Access MFA, allow Security key, and set an MFA session duration. You do not need to require MFA for all apps: setup's own apps require it themselves. Then run setup again. Setup never changes these settings itself.".into());
    }
    Ok(())
}
fn mfa_matches(mfa: &Value) -> bool {
    mfa["allowed_authenticators"] == json!(["security_key"])
        && (mfa.get("mfa_disabled").is_none() || mfa["mfa_disabled"] == false)
}
fn owner_policy_matches(p: &Value, email: &str) -> bool {
    p["decision"] == "allow"
        && p["session_duration"] == "15m"
        && p["include"] == json!([{"email":{"email":email}}])
        && ["require", "exclude"].iter().all(|key| {
            p.get(key)
                .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
        })
        && mfa_matches(&p["mfa_config"])
}

fn check_app<'a>(
    checked: &'a Value,
    policies: &[Value],
    host: &str,
    policy_id: &str,
    email: &str,
) -> Result<&'a str, String> {
    if checked["domain"] != host
        || checked["type"] != "self_hosted"
        || checked["session_duration"] != "15m"
        || !mfa_matches(&checked["mfa_config"])
        || policies.len() != 1
        || policies.iter().any(|p| {
            p["id"] != policy_id
                || p["name"] != "VegetableOS owner"
                || !owner_policy_matches(p, email)
        })
    {
        return Err(
            "Access read-back did not enforce owner-only security_key MFA and 15-minute sessions"
                .into(),
        );
    }
    checked["aud"]
        .as_str()
        .filter(|s| valid_aud(s))
        .ok_or_else(|| "Access application has invalid AUD".into())
}
fn ambiguous(error: &str) -> bool {
    error.contains("network or timeout")
        || error.contains("cannot read Cloudflare")
        || error.contains("invalid Cloudflare response")
        || error.contains("exceeds 1 MiB")
        || error.contains("HTTP 5")
}
fn policy_matches(actual: &Value, expected: &Value) -> bool {
    expected
        .as_object()
        .is_some_and(|map| map.iter().all(|(key, value)| actual[key] == *value))
}
fn unique(values: &[Value], predicate: impl Fn(&Value) -> bool) -> Result<Option<Value>, String> {
    let found: Vec<_> = values.iter().filter(|v| predicate(v)).collect();
    if found.len() > 1 {
        return Err("duplicate managed resources; refusing ambiguous update".into());
    }
    Ok(found.first().map(|v| (*v).clone()))
}
fn id(value: &Value) -> Result<&str, String> {
    value["id"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .ok_or_else(|| "invalid Cloudflare resource ID".into())
}
fn tunnel_secret() -> Result<Zeroizing<String>, String> {
    use std::io::Read;
    let mut bytes = Zeroizing::new([0u8; 32]);
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(bytes.as_mut()))
        .map_err(|_| "system random unavailable")?;
    // Reuse the existing base64 dependency rather than adding a random stack.
    Ok(Zeroizing::new(
        base64::engine::general_purpose::STANDARD.encode(bytes.as_slice()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn organisation_mfa_ignores_the_global_requirement() {
        let mut org = json!({"mfa_config":{"allowed_authenticators":["security_key"],"session_duration":"15m"}});
        assert!(require_org_mfa(&org).is_ok());
        org["mfa_required_for_all_apps"] = false.into();
        assert!(require_org_mfa(&org).is_ok());
        org["mfa_required_for_all_apps"] = true.into();
        assert!(require_org_mfa(&org).is_ok());
        org["mfa_config"]["mfa_disabled"] = true.into();
        assert!(require_org_mfa(&org).is_err());
    }
    #[test]
    fn readback_compares_security_invariants_not_response_metadata() {
        let email = "owner@example.invalid";
        let p = json!({"decision":"allow", "session_duration":"15m", "include":[{"email":{"email":email}}], "mfa_config":{"allowed_authenticators":["security_key"],"mfa_disabled":false,"session_duration":"15m"},"created_at":"2026-10-29T00:00:00Z"});
        assert!(owner_policy_matches(&p, email));
        for (field, value) in [
            ("include", json!([{"everyone":{}}])),
            ("require", json!([{"email":{"email":email}}])),
            ("exclude", json!([{"email":{"email":email}}])),
            ("session_duration", json!("24h")),
            ("decision", json!("bypass")),
            (
                "mfa_config",
                json!({"allowed_authenticators":["security_key","totp"]}),
            ),
            (
                "mfa_config",
                json!({"allowed_authenticators":["security_key"],"mfa_disabled":true}),
            ),
        ] {
            let mut changed = p.clone();
            changed[field] = value;
            assert!(!owner_policy_matches(&changed, email), "{field}");
        }
    }
}
