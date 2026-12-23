//! Let more PCs join. The secret on an install stick expires within days, so a PC that arrives
//! later needs a stick with a new one. `veg iso add` asks for it here, over the owner's SSH.
use serde_json::{Value, json};
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::Path};
use veg_common::{
    identity,
    install_config::{
        Blank, Install, Network, Owner, Target,
        fleet::{Claim, FleetConfig, JoinCredential, Naming, OwnerPin, Profile, machine_uuid},
    },
};

type Result<T> = std::result::Result<T, String>;
const STATE: &str = "var/lib/vegetableos/fleet.json";
const SECONDS: u64 = 7 * 86400;
const USES: u32 = 16;

/// Prints settings for a stick that joins this hub. Joining still needs the owner's passkey.
pub(crate) fn invite() -> Result<()> {
    if fs::read_to_string("/etc/vegetableos/role").map_or(true, |role| role.trim() != "hub") {
        return Err("only the hub can let PCs join".into());
    }
    // The restart below would cut it short.
    if updating(Path::new("/")) {
        return Err("An update is running. Try again when it has finished.".into());
    }
    let hostname = fs::read_to_string("/etc/hostname").map_err(|e| e.to_string())?;
    let owner = veg_common::authz::Store::open(
        Path::new("/var/lib/vegetableos/authorization"),
        hostname.trim(),
    )
    .and_then(|store| store.export_owner())
    .and_then(|owner| owner.media_pin())
    .map_err(
        |_| "Sign in to Canopy and create your passkey first. You need it to approve the new PC.",
    )?;
    let dmi = fs::read_to_string("/sys/class/dmi/id/product_uuid").unwrap_or_default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "invalid clock")?
        .as_secs();
    let stick = renew(Path::new("/"), owner, &dmi, now)?;
    // The hub reads the new secret's hash when it starts. Workspaces keep running.
    let restarted = std::process::Command::new("/usr/bin/systemctl")
        .args([
            "restart",
            "vegetableos-hub-prepare.service",
            "vegetableos-hub.service",
        ])
        .status()
        .is_ok_and(|status| status.success());
    if !restarted {
        return Err("the hub did not start again; look at journalctl -u vegetableos-hub".into());
    }
    let stick = zeroize::Zeroizing::new(serde_json::to_string(&stick).map_err(|e| e.to_string())?);
    println!("{}", stick.as_str());
    Ok(())
}
fn updating(root: &Path) -> bool {
    fs::read(root.join("var/lib/vegetableos-hub/update-rollout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|record| veg_common::updates::rollout_running(&record))
}
/// The hub keeps only a hash of the new secret, like the one its own install stick left behind.
fn renew(root: &Path, owner: OwnerPin, dmi: &str, now: u64) -> Result<FleetConfig> {
    let path = root.join(STATE);
    // A hub that was not installed from a fleet stick gave itself an identity (`veg-hub bootstrap`).
    let mut fleet: Value = fs::read(&path)
        .or_else(|_| fs::read(path.with_file_name("discovery.json")))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or("this hub has no fleet of its own, so no PC can join it")?;
    let field = |name: &str| fleet[name].as_str().unwrap_or_default().to_owned();
    let keys = fs::read_to_string(root.join("etc/ssh/vegetableos-owner.keys"))
        .map_err(|e| format!("owner keys: {e}"))?;
    let secret = identity::random_hex(32)?;
    let sha256 = identity::digest_hex(secret.as_bytes());
    let stick = FleetConfig {
        version: 2,
        fleet: Profile {
            id: field("fleet_id"),
            recovery: None,
            owner: Owner {
                username: veg_common::owner_user::configured(root),
                password_hash: None,
                ssh_keys: keys.lines().map(str::to_owned).collect(),
                github: None,
            },
            // The owner chooses both when making the stick.
            install: Install {
                target: Target::Blank(Blank::Blank),
                storage: None,
            },
            network: Network::default(),
            naming: Naming::default(),
            owner_passkey: Some(owner),
            overrides: Vec::new(),
        },
        hub: None,
        // Names this hub, so the stick can never install over it or make a second one.
        claim: Some(Claim {
            dmi_uuid: machine_uuid(&dmi.trim().to_ascii_lowercase()).map(str::to_owned),
            serial: Some(field("disk_serial"))
                .filter(|serial| !serial.is_empty())
                .unwrap_or_else(|| "unknown".into()),
            claimed_at: now,
            hub_public_key: field("hub_public_key"),
        }),
        restore: None,
        join: JoinCredential {
            secret: secret.to_string().into(),
            expires_at: now + SECONDS,
            use_cap: USES,
        },
    };
    stick.validate()?;
    fleet["verifier"] =
        json!({"sha256": sha256, "expires_at": stick.join.expires_at, "use_cap": USES});
    let parent = path.parent().ok_or("missing parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(fleet.to_string().as_bytes())
        .and_then(|()| {
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))
        })
        .and_then(|()| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(&path).map_err(|e| e.to_string())?;
    fs::File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(stick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_stick_joins_this_hub_and_can_never_replace_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let owner = || OwnerPin {
            cose_key: "a0".into(),
            rp_id: "vegos.example.test".into(),
            origin: "https://vegos.example.test".into(),
        };
        assert!(renew(root, owner(), "", 1_800_000_000).is_err());
        let state = root.join(STATE);
        fs::create_dir_all(state.parent().unwrap()).unwrap();
        fs::create_dir_all(root.join("etc/ssh")).unwrap();
        let (_, public) = identity::generate().unwrap();
        let before = json!({
            "model": "FAKE", "disk_serial": "HUB-DISK", "hub_public_key": public,
            "fleet_id": "00000000-0000-0000-0000-000000000020", "owner_passkey": null, "join": null,
            "verifier": {"sha256": "ab".repeat(32), "expires_at": 1, "use_cap": 1},
        });
        fs::write(&state, before.to_string()).unwrap();
        let example = FleetConfig::parse(include_str!(
            "../../veg-common/tests/fixtures/fleet-v2.toml"
        ))
        .unwrap();
        fs::write(
            root.join("etc/ssh/vegetableos-owner.keys"),
            example.fleet.owner.ssh_keys.join("\n"),
        )
        .unwrap();

        let dmi = "4C4C4544-0042-3510-8054-B4C04F4A4D32\n";
        let stick = renew(root, owner(), dmi, 1_800_000_000).unwrap();
        // What the owner's computer reads is what this hub wrote.
        let sent = serde_json::to_string(&stick).unwrap();
        let stick: FleetConfig = serde_json::from_str(&sent).unwrap();
        stick.validate().unwrap();
        assert!(stick.hub.is_none() && stick.fleet.owner_passkey.is_some());
        let claim = stick.claim.unwrap();
        assert_eq!(claim.hub_public_key, public);
        assert!(claim.matches_target("HUB-DISK", ""));
        assert!(claim.matches_target("other", dmi.trim()));
        assert!(!claim.matches_target("other", ""));

        let mut after: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        assert_eq!(
            after["verifier"],
            json!({
                "sha256": identity::digest_hex(stick.join.secret.expose().as_bytes()),
                "expires_at": 1_800_604_800, "use_cap": 16,
            })
        );
        assert!(!after.to_string().contains(stick.join.secret.expose()));
        after["verifier"] = before["verifier"].clone();
        assert_eq!(after, before);
        assert_eq!(
            fs::metadata(&state).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // A hub without a fleet stick keeps the same fleet and key in another file.
        fs::remove_file(&state).unwrap();
        let own = json!({"fleet_id": before["fleet_id"], "hub_public_key": public});
        fs::write(state.with_file_name("discovery.json"), own.to_string()).unwrap();
        let stick = renew(root, owner(), dmi, 1_800_000_000).unwrap();
        assert_eq!(stick.fleet.id, before["fleet_id"].as_str().unwrap());
        let claim = stick.claim.unwrap();
        assert_eq!(claim.hub_public_key, public);
        assert_eq!(claim.serial, "unknown");
        let after: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        assert_eq!(after["fleet_id"], before["fleet_id"]);
        assert_eq!(after["hub_public_key"], public);
        assert_eq!(after["verifier"]["use_cap"], 16);
    }
    #[test]
    fn no_new_stick_while_an_update_runs() {
        let dir = tempfile::tempdir().unwrap();
        let record = dir
            .path()
            .join("var/lib/vegetableos-hub/update-rollout.json");
        fs::create_dir_all(record.parent().unwrap()).unwrap();
        assert!(!updating(dir.path()));
        for (state, running) in [
            ("staging", true),
            ("restarting_hub", true),
            ("applied", false),
            ("interrupted", false),
        ] {
            fs::write(&record, json!({"state": state}).to_string()).unwrap();
            assert_eq!(updating(dir.path()), running, "{state}");
        }
    }
}
