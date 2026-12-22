//! Root adds what the hub may not read (the fleet's certificate authority, the tunnel, its own
//! identity) to a recovery copy and locks it. The hub gets back only what the owner can open.
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use veg_common::{
    install_config::{
        Blank, Cloudflare, Install, Network, Owner, OwnerAccess, Secret, Target, Wifi,
        fleet::Profile,
    },
    operator_access::Identity,
    recovery::{self, Copy, KEY, Restore},
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, String>;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    state: BTreeMap<String, Secret>,
}
/// `veg recover code` stores the public half of a new code here, over the owner's SSH.
pub(crate) fn set_key(key: &str) -> Result<()> {
    if !recovery::valid_public(key) {
        return Err("invalid public recovery key".into());
    }
    if fs::read_to_string("/etc/vegetableos/role").is_ok_and(|role| role.trim() == "hub") {
        crate::init::write_changed(&Path::new("/").join(KEY), key, 0o600, false)?;
        println!("recovery key saved");
        return Ok(());
    }
    Err("only the hub makes recovery copies".into())
}
/// The locked copy, or null when the owner has no recovery code yet.
pub(crate) fn copy(request: Request, root: &Path, now: u64) -> Result<Value> {
    let key = match fs::read_to_string(root.join(KEY)) {
        Ok(key) => key,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(e) => return Err(e.to_string()),
    };
    let copy = collect(request, root, now, &key)?;
    let locked = recovery::lock(&key, &copy)?;
    Ok(json!({"copy": recovery::encode(&locked)}))
}
fn read(root: &Path, name: &str) -> Result<Zeroizing<String>> {
    fs::read_to_string(root.join(name))
        .map(Zeroizing::new)
        .map_err(|e| format!("{name}: {e}"))
}
fn collect(request: Request, root: &Path, now: u64, key: &str) -> Result<Copy> {
    // A hub that was not installed from a fleet stick gave itself an identity (`veg-hub bootstrap`).
    let fleet = read(root, "var/lib/vegetableos/fleet.json")
        .or_else(|_| read(root, "var/lib/vegetableos/discovery.json"))?;
    let fleet: Value = serde_json::from_str(&fleet).map_err(|_| "invalid fleet state")?;
    let store = root.join("var/lib/vegetableos/authorization");
    let hostname = read(root, "etc/hostname")?.trim().to_owned();
    let owner = veg_common::authz::Store::open(&store, &hostname)
        .and_then(|store| store.export_owner())
        .map_err(|e| e.to_string())?;
    let keys = read(root, "etc/ssh/vegetableos-owner.keys")?;
    Ok(Copy {
        version: 1,
        fleet: Profile {
            id: fleet["fleet_id"].as_str().ok_or("missing fleet id")?.into(),
            recovery: Some(key.into()),
            owner: Owner {
                username: veg_common::owner_user::configured(root),
                password_hash: None,
                ssh_keys: keys.lines().map(str::to_owned).collect(),
                github: None,
            },
            install: Install {
                target: Target::Blank(Blank::Blank),
                storage: veg_common::install_config::Storage::default(),
            },
            network: Network { wifi: wifi(root) },
            naming: veg_common::install_config::fleet::Naming::default(),
            owner_passkey: None,
            overrides: Vec::new(),
        },
        hub: tunnel(root)?,
        restore: Restore {
            created: now,
            hostname,
            identity: read(root, "var/lib/vegetableos/hub-identity.pkcs8")?
                .trim()
                .to_owned()
                .into(),
            credential: read(root, "var/lib/vegetableos/tls/local.json")?
                .to_string()
                .into(),
            owner: serde_json::to_string(&owner).map_err(|e| e.to_string())?,
            state: request.state,
        },
    })
}
/// The network that first boot wrote down (`veg_install::firstboot`), if the hub uses one.
fn wifi(root: &Path) -> Option<Wifi> {
    let file = "etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection";
    let text = read(root, file).ok()?;
    let value = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
    let ssid = value("ssid=")?
        .split_terminator(';')
        .map(|byte| byte.parse().ok())
        .collect::<Option<Vec<u8>>>()?;
    let mut escaped = value("psk=")?.chars();
    let mut passphrase = String::new();
    while let Some(c) = escaped.next() {
        passphrase.push(match c {
            // `\s` is a space and `\\` a backslash.
            '\\' if escaped.next()? == 's' => ' ',
            c => c,
        });
    }
    Some(Wifi {
        ssid: String::from_utf8(ssid).ok()?,
        passphrase: passphrase.into(),
    })
}
/// The tunnel settings behind the installed configuration. Earlier versions wrote it with other
/// comments and routes, so read what it says instead of comparing the text.
fn tunnel(root: &Path) -> Result<Cloudflare> {
    let config = read(root, "etc/cloudflared/config.yml")?;
    let missing = "the tunnel is not set up";
    let value = |text: &str, name: &str| {
        text.lines().find_map(|line| {
            line.trim()
                .strip_prefix(name)
                .map(|v| v.trim().trim_matches('"').to_owned())
        })
    };
    let ssh = config
        .split("- hostname:")
        .skip(1)
        .find(|route| value(route, "service:").is_some_and(|v| v.starts_with("ssh://")))
        .ok_or(missing)?;
    let audience = ssh
        .lines()
        .find_map(|line| line.trim().strip_prefix("- \"")?.strip_suffix('"'));
    let tunnel_id = value(&config, "tunnel:").ok_or(missing)?;
    if !veg_common::validation::valid_uuid(&tunnel_id) {
        return Err(missing.into());
    }
    let owner_access: OwnerAccess =
        serde_json::from_str(&read(root, "etc/vegetableos/owner-access.json")?)
            .map_err(|_| "invalid owner Access settings")?;
    let operator_access = match fs::read(root.join("etc/vegetableos/fleet-mcp.json")) {
        Ok(bytes) => {
            let v: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid MCP settings")?;
            Some(Identity {
                access: serde_json::from_value(v["access"].clone())
                    .map_err(|_| "invalid MCP settings")?,
                access_client_id: v["service_identity"]
                    .as_str()
                    .ok_or("invalid MCP settings")?
                    .to_owned()
                    .into(),
                // The hub never kept this secret and a new one does not import it.
                access_client_secret: "not-kept-by-this-hub".repeat(2).into(),
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let mut hub = Cloudflare {
        operator_access,
        owner_bootstrap: None,
        credentials_json: read(root, &format!("etc/cloudflared/{tunnel_id}.json"))?
            .to_string()
            .into(),
        tunnel_id,
        ssh_hostname: ssh
            .lines()
            .next()
            .ok_or(missing)?
            .trim()
            .trim_matches('"')
            .to_owned(),
        access_team: value(ssh, "teamName:").ok_or(missing)?,
        access_aud: audience.ok_or(missing)?.to_owned(),
        owner_access: Some(owner_access),
        access_verification: None,
    };
    // Remote access opens by itself only if Access was checked for these very names and audiences.
    let checked = read(root, "etc/cloudflared/ACCESS-POLICY-VERIFIED")
        .is_ok_and(|seen| seen == config)
        && hub.owner_access.as_ref().is_some_and(|owner| {
            [&owner.hostname, &owner.audience]
                .iter()
                .all(|name| config.contains(&format!("\"{name}\"")))
        });
    if checked {
        hub.access_verification = Some(veg_common::install_config::AccessVerification {
            // `Copy::stick` renders the configuration again and fills in its digest.
            config_sha256: veg_common::tunnel::digest(
                veg_common::tunnel::from_hub(&hub).as_bytes(),
            ),
            verified_at: 1,
            owner_policy: true,
            ui_redirect: true,
            ssh_redirect: true,
        });
    }
    Ok(hub)
}

#[cfg(test)]
mod tests {
    use super::*;
    use veg_common::install_config::fleet::FleetConfig;

    fn write(root: &Path, name: &str, text: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    #[test]
    fn the_tunnel_and_wifi_survive_as_they_were_installed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let fleet = FleetConfig::parse(include_str!(
            "../../veg-common/tests/fixtures/fleet-v2.toml"
        ))
        .unwrap();
        let mut hub = fleet.hub.unwrap();
        hub.owner_access = Some(OwnerAccess {
            hostname: "owner.example.test".into(),
            team: hub.access_team.clone(),
            audience: hub.access_aud.clone(),
            email: "owner@example.test".into(),
        });
        let config = veg_common::tunnel::from_hub(&hub);
        write(root, "etc/cloudflared/config.yml", &config);
        write(
            root,
            &format!("etc/cloudflared/{}.json", hub.tunnel_id),
            hub.credentials_json.expose(),
        );
        write(
            root,
            "etc/vegetableos/owner-access.json",
            &json!(hub.owner_access).to_string(),
        );
        let copied = tunnel(root).unwrap();
        assert_eq!(veg_common::tunnel::from_hub(&copied), config);
        assert_eq!(
            copied.credentials_json.expose(),
            hub.credentials_json.expose()
        );
        // Remote access opens by itself only if these very settings passed the check before.
        assert!(copied.access_verification.is_none());
        write(root, "etc/cloudflared/ACCESS-POLICY-VERIFIED", &config);
        let copied = tunnel(root).unwrap();
        assert!(veg_common::tunnel::verified(&copied, config.as_bytes()).is_ok());
        // An earlier version wrote the same settings in other words.
        let config = format!("# older\n{}", config.replace("  # BEGIN", "  # Begin"));
        write(root, "etc/cloudflared/config.yml", &config);
        let copied = tunnel(root).unwrap();
        assert_eq!(copied.ssh_hostname, hub.ssh_hostname);
        assert_eq!(copied.access_aud, hub.access_aud);
        assert!(copied.access_verification.is_none());
        write(root, "etc/cloudflared/ACCESS-POLICY-VERIFIED", &config);
        assert!(tunnel(root).unwrap().access_verification.is_some());
        // Nobody checked Access for an address that the tunnel does not serve.
        let config = config.replace("owner.example.test", "other.example.test");
        write(root, "etc/cloudflared/config.yml", &config);
        write(root, "etc/cloudflared/ACCESS-POLICY-VERIFIED", &config);
        assert!(tunnel(root).unwrap().access_verification.is_none());

        assert!(wifi(root).is_none());
        write(
            root,
            "etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection",
            "[wifi]\nssid=71;195;169;\n[wifi-security]\npsk=\\sa\\\\s=b\\s\n",
        );
        let wifi = wifi(root).unwrap();
        assert_eq!(wifi.ssid, "G\u{e9}");
        assert_eq!(wifi.passphrase.expose(), " a\\s=b ");
    }
}
