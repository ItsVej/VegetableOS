use super::*;
use std::os::unix::fs::PermissionsExt;
const CONFIG: &str = include_str!("../../../veg-common/tests/fixtures/vegos.toml");
fn prepare(text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    private_write(&dir.path().join(PENDING), text).unwrap();
    dir
}
#[test]
fn hub_runs_once_and_preserves_only_private_destinations() {
    let text = format!(
        "{CONFIG}\n[network.wifi]\nssid = 'FAKE wifi;\\network'\npassphrase = 'FAKE-Secret-WIFI'\n"
    );
    let dir = prepare(&text);
    let mut commands = Vec::new();
    consume(dir.path(), |cmd, args| {
        commands.push(format!("{cmd} {args:?}"));
        Ok(())
    })
    .unwrap();
    assert_eq!(fs::read_to_string(dir.path().join(RESULT)).unwrap(), "ok\n");
    assert!(!dir.path().join(PENDING).exists());
    for p in [
        "var/home/owner/.ssh/authorized_keys",
        "etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection",
    ] {
        assert_eq!(
            fs::metadata(dir.path().join(p))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    let wifi = fs::read_to_string(
        dir.path()
            .join("etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection"),
    )
    .unwrap();
    assert!(
        wifi.contains("ssid=70;65;75;69;32;119;105;102;105;59;92;110;101;116;119;111;114;107;")
    );
    assert!(
        commands
            .iter()
            .any(|c| c.contains("veg-node") && c.contains("--defer-services"))
    );
    assert!(!commands.join("\n").contains("FAKE-Secret-WIFI"));
    assert!(
        !dir.path()
            .join("var/roothome/.ssh/authorized_keys")
            .exists()
    );
    assert!(
        commands
            .iter()
            .any(|c| c == "usermod [\"--lock\", \"root\"]")
    );
    assert!(
        commands
            .iter()
            .any(|c| c.contains("useradd") && c.contains("/usr/bin/fish") && c.contains("wheel"))
    );
    assert!(
        commands
            .iter()
            .any(|c| c == "chown [\"-R\", \"owner:owner\", \"/var/home/owner/.ssh\"]")
    );
    assert!(
        commands
            .iter()
            .any(|c| c == "systemctl [\"--no-block\", \"start\", \"sshd.service\"]")
    );
    assert!(
        !commands
            .iter()
            .any(|c| c.contains("vegetableos-cloudflared.service"))
    );
    assert_public_modes(dir.path());
    consume(dir.path(), |_, _| panic!("must never rerun")).unwrap();
}
#[test]
fn node_stores_adoption_without_activating_hub() {
    let text = CONFIG.replace("role = \"hub\"", "role = \"node\"")
        + "\n[adoption]\nhub='192.0.2.1:443'\npairing_secret='FAKE-pairing-secret'\n";
    let dir = prepare(&text);
    consume(dir.path(), |cmd, _| {
        assert_ne!(cmd, "veg-node");
        Ok(())
    })
    .unwrap();
    assert_public_modes(dir.path());
    let dest = dir.path().join("var/lib/vegetableos/adoption.json");
    assert!(
        fs::read_to_string(&dest)
            .unwrap()
            .contains("FAKE-pairing-secret")
    );
    assert_eq!(
        fs::metadata(dest).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
#[test]
fn failed_step_is_redacted_consumed_and_never_retried() {
    let dir = prepare(CONFIG);
    let error = consume(dir.path(), |cmd, _| {
        if cmd == "veg-node" {
            Err("FAKE-secret-command-output")
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error, "hub-init");
    assert_eq!(
        fs::read_to_string(dir.path().join(RESULT)).unwrap(),
        "failed:hub-init\n"
    );
    assert!(!dir.path().join(PENDING).exists());
    assert_eq!(
        consume(dir.path(), |_, _| panic!("must never rerun")),
        Err("interrupted")
    );
}
#[test]
fn invalid_and_interrupted_configs_are_consumed() {
    let dir = prepare("FAKE-secret-invalid-toml");
    assert_eq!(consume(dir.path(), |_, _| Ok(())), Err("config"));
    assert!(!dir.path().join(PENDING).exists());
    // A step that failed is final even if its config could not be deleted.
    let dir = prepare(CONFIG);
    private_write(&dir.path().join(RESULT), "failed:hub-init\n").unwrap();
    assert_eq!(
        consume(dir.path(), |_, _| panic!("must not reapply")),
        Err("interrupted")
    );
    assert!(!dir.path().join(PENDING).exists());
    // So is an interruption whose config is gone: there is nothing left to apply.
    let dir = tempfile::tempdir().unwrap();
    private_write(&dir.path().join(RESULT), "failed:interrupted\n").unwrap();
    assert_eq!(
        consume(dir.path(), |_, _| panic!("must not reapply")),
        Err("interrupted")
    );
}
/// Cut power before every command the setup runs, then boot again.
#[test]
fn power_loss_at_any_step_finishes_on_the_next_boot() {
    let mut steps = 0;
    consume(prepare(CONFIG).path(), |_, _| {
        steps += 1;
        Ok(())
    })
    .unwrap();
    assert!(steps > 5);
    for cut in 1..=steps {
        let dir = prepare(CONFIG);
        let mut step = 0;
        let power = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            consume(dir.path(), |_, _| {
                step += 1;
                if step == cut {
                    std::panic::resume_unwind(Box::new("power lost"));
                }
                Ok(())
            })
        }));
        assert!(power.is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join(RESULT)).unwrap(),
            "failed:interrupted\n",
            "remote access stays closed until setup finishes"
        );
        let mut again = 0;
        consume(dir.path(), |_, _| {
            again += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(again, steps, "cut before command {cut}");
        assert_eq!(fs::read_to_string(dir.path().join(RESULT)).unwrap(), "ok\n");
        assert!(!dir.path().join(PENDING).exists());
        assert_public_modes(dir.path());
    }
}
fn assert_public_modes(root: &Path) {
    for (p, mode) in [
        ("etc/hostname", 0o644),
        ("etc/vegetableos/role", 0o644),
        ("etc/vegetableos", 0o755),
    ] {
        assert_eq!(
            fs::metadata(root.join(p)).unwrap().permissions().mode() & 0o777,
            mode
        );
    }
}
#[test]
fn tunnel_credentials_are_private_but_owner_access_check_is_still_required() {
    let text = format!(
        "{CONFIG}\n[cloudflare]\ntunnel_id='00000000-0000-0000-0000-000000000000'\ncredentials_json='{{\"AccountTag\":\"00000000000000000000000000000000\",\"TunnelID\":\"00000000-0000-0000-0000-000000000000\",\"TunnelSecret\":\"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"}}'\nssh_hostname='ssh.example.invalid'\naccess_team='fake-team'\naccess_aud='{}'\n",
        "0".repeat(64)
    );
    let text = format!(
        "{text}\n[cloudflare.owner_access]\nhostname='vegos.example.invalid'\nteam='fake-team'\naudience='{}'\nemail='owner@example.invalid'\n",
        "a".repeat(64)
    );
    let dir = prepare(&text);
    let credential = dir
        .path()
        .join("etc/cloudflared/00000000-0000-0000-0000-000000000000.json");
    fs::create_dir_all(credential.parent().unwrap()).unwrap();
    fs::write(credential.with_extension("pending"), "FAKE-stale-secret").unwrap();
    consume(dir.path(), |cmd, args| {
        assert!(!args.contains(&"vegetableos-cloudflared.service"));
        if cmd == "veg-node" {
            let owner: veg_common::install_config::OwnerAccess = serde_json::from_slice(
                &fs::read(dir.path().join("etc/vegetableos/owner-access.json")).unwrap(),
            )
            .unwrap();
            let config = veg_common::tunnel::render(
                args[args.iter().position(|a| *a == "--tunnel-id").unwrap() + 1],
                "ssh.example.invalid",
                "fake-team",
                &"0".repeat(64),
                Some(&owner),
            );
            fs::write(dir.path().join("etc/cloudflared/config.yml"), config).unwrap();

            assert!(args.starts_with(&["init", "--hub", "--defer-services"]));
            for value in [
                "--tunnel-id",
                "--ssh-hostname",
                "ssh.example.invalid",
                "--access-team",
                "fake-team",
                "--access-aud",
            ] {
                assert!(args.contains(&value));
            }
        }
        Ok(())
    })
    .unwrap();
    let public: serde_json::Value = serde_json::from_slice(
        &fs::read(dir.path().join("etc/vegetableos/owner-access.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(public["hostname"], "vegos.example.invalid");
    assert_eq!(public["audience"], "a".repeat(64));
    let config = fs::read_to_string(dir.path().join("etc/cloudflared/config.yml")).unwrap();
    assert!(config.contains("service: http://127.0.0.1:9080"));
    assert!(config.contains("hostname: \"vegos.example.invalid\""));
    assert!(!config.contains("{{"));
    assert!(config.ends_with("  - service: http_status:404\n"));
    assert_eq!(
        fs::metadata(&credential).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        fs::read_to_string(&credential)
            .unwrap()
            .contains("TunnelSecret")
    );
    assert!(!credential.with_extension("pending").exists());
    assert!(
        !dir.path()
            .join("etc/cloudflared/ACCESS-POLICY-VERIFIED")
            .exists()
    );
    assert_eq!(fs::read_to_string(dir.path().join(RESULT)).unwrap(), "ok\n");
    assert!(!dir.path().join(PENDING).exists());
}
#[test]
fn stale_result_temp_is_replaced_and_transport_is_consumed() {
    let dir = prepare(CONFIG);
    let result = dir.path().join(RESULT);
    fs::write(result.with_extension("pending"), "FAKE-partial-result").unwrap();
    consume(dir.path(), |_, _| Ok(())).unwrap();
    assert_eq!(fs::read_to_string(&result).unwrap(), "ok\n");
    assert!(!result.with_extension("pending").exists());
    assert!(!dir.path().join(PENDING).exists());
    consume(dir.path(), |_, _| panic!("must never rerun")).unwrap();
}
#[test]
fn intent_write_failure_destroys_secrets_but_keeps_the_gate_closed() {
    let dir = prepare(CONFIG);
    let blocker = dir.path().join(RESULT).with_extension("pending");
    fs::create_dir(&blocker).unwrap();
    assert_eq!(
        consume(dir.path(), |_, _| panic!("no effects")),
        Err("result")
    );
    // The transport stays (so the SSH gate stays closed) but holds no secrets.
    assert_eq!(fs::read(dir.path().join(PENDING)).unwrap(), b"");
    fs::remove_dir(blocker).unwrap();
    let mut commands = Vec::new();
    assert_eq!(
        consume(dir.path(), |cmd, _| {
            commands.push(cmd.to_owned());
            Ok(())
        }),
        Err("config")
    );
    // Only the fail-closed stop of remote entry points runs; nothing is applied.
    assert!(
        commands.iter().all(|cmd| cmd == "systemctl"),
        "{commands:?}"
    );
    assert!(!dir.path().join(PENDING).exists());
    assert_eq!(
        fs::read_to_string(dir.path().join(RESULT)).unwrap(),
        "failed:config\n"
    );
}
/// A full disk may refuse the final result. The config must survive to try again.
#[test]
fn unrecorded_success_is_applied_again() {
    let dir = prepare(CONFIG);
    let blocker = dir.path().join(RESULT).with_extension("pending");
    let mut full = false;
    assert_eq!(
        consume(dir.path(), |_, _| {
            if !std::mem::replace(&mut full, true) {
                fs::create_dir(&blocker).unwrap();
            }
            Ok(())
        }),
        Err("result")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join(PENDING)).unwrap(),
        CONFIG
    );
    fs::remove_dir(blocker).unwrap();
    // Locks that a useradd cut short would leave behind do not get in the way.
    fs::write(dir.path().join("etc/passwd.lock"), "1").unwrap();
    consume(dir.path(), |_, _| Ok(())).unwrap();
    assert!(!dir.path().join("etc/passwd.lock").exists());
    assert_eq!(fs::read_to_string(dir.path().join(RESULT)).unwrap(), "ok\n");
    assert!(!dir.path().join(PENDING).exists());
}
#[test]
fn stale_installer_handoff_temp_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join(PENDING).with_extension("pending");
    fs::create_dir_all(temp.parent().unwrap()).unwrap();
    fs::write(&temp, "FAKE-stale-config").unwrap();
    consume(dir.path(), |_, _| panic!("nothing to apply")).unwrap();
    assert!(!temp.exists());
    // Like a generic install: no result, so the gate does not report a failure.
    assert!(!dir.path().join(RESULT).exists());
}
#[test]
fn private_write_rejects_a_symlinked_ancestor() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("etc")).unwrap();
    assert!(private_write(&dir.path().join("etc/cloudflared/fake.json"), "FAKE-secret").is_err());
    assert!(!outside.path().join("cloudflared").exists());
}
#[test]
fn failed_setup_removes_private_destination_temps_without_retry() {
    let dir = prepare(CONFIG);
    private_write(&dir.path().join(RESULT), "failed:hub-init\n").unwrap();
    let temp = dir
        .path()
        .join("etc/cloudflared/00000000-0000-0000-0000-000000000000.pending");
    fs::create_dir_all(temp.parent().unwrap()).unwrap();
    fs::write(&temp, "FAKE-stale-credential").unwrap();
    assert_eq!(
        consume(dir.path(), |_, _| panic!("must not reapply")),
        Err("interrupted")
    );
    assert!(!temp.exists());
    assert!(!dir.path().join(PENDING).exists());
    assert_eq!(
        consume(dir.path(), |_, _| panic!("must not reapply")),
        Err("interrupted")
    );
}
#[test]
fn healthy_system_ignores_owner_symlinks_after_success() {
    let dir = tempfile::tempdir().unwrap();
    private_write(&dir.path().join(RESULT), "ok\n").unwrap();
    let ssh = dir.path().join("var/roothome/.ssh");
    fs::create_dir_all(&ssh).unwrap();
    std::os::unix::fs::symlink("/dev/null", ssh.join("authorized_keys")).unwrap();
    consume(dir.path(), |_, _| panic!("nothing to apply")).unwrap();
}
#[test]
fn intent_failure_refuses_a_symlinked_transport_and_leaves_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("elsewhere");
    fs::write(&target, "FAKE-untouched").unwrap();
    let pending = dir.path().join(PENDING);
    fs::create_dir_all(pending.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &pending).unwrap();
    fs::create_dir(dir.path().join(RESULT).with_extension("pending")).unwrap();
    assert_eq!(
        consume(dir.path(), |_, _| panic!("no effects")),
        Err("cleanup")
    );
    assert_eq!(fs::read_to_string(target).unwrap(), "FAKE-untouched");
}

#[test]
fn fleet_hub_and_node_private_destinations_and_recovery() {
    use crate::fleet::{Handoff, PRIVATE_KEY, PUBLIC_KEY, RECOVERY, STATE};
    use veg_common::install_config::fleet::FleetConfig;
    let c = FleetConfig::parse(include_str!(
        "../../../veg-common/tests/fixtures/fleet-v2.toml"
    ))
    .unwrap();
    let (hub, marker) = Handoff::prepare(&c, "FAKE-HUB", "", "XPS", 1).unwrap();
    let claimed = c.claimed_text(marker.unwrap()).unwrap();
    let c = FleetConfig::parse(&claimed).unwrap();
    assert_eq!(
        Handoff::prepare(&c, "FAKE-HUB", "", "XPS", 2).unwrap_err(),
        RECOVERY
    );
    let (node, marker) = Handoff::prepare(&c, "FAKE-NODE", "", "ProBook", 2).unwrap();
    assert!(marker.is_none());
    for h in [&hub, &node] {
        let dir = prepare(&h.encode().unwrap());
        consume(dir.path(), |_, _| Ok(())).unwrap();
        for file in [STATE, PUBLIC_KEY] {
            assert_eq!(
                fs::metadata(dir.path().join(file))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        assert_eq!(
            dir.path().join(PRIVATE_KEY).exists(),
            h.hub_private_key.is_some()
        );
        assert_eq!(
            fs::read_to_string(dir.path().join(PUBLIC_KEY)).unwrap(),
            hub.state.hub_public_key
        );
        let state = fs::read_to_string(dir.path().join(STATE)).unwrap();
        assert_eq!(state.contains("secret"), h.hub_private_key.is_none());
        assert!(!dir.path().join(PENDING).exists());
    }
}

#[test]
fn machine_identity_retry_and_tampered_handoff_fail_closed() {
    use crate::fleet::{DISCOVERY, DUPLICATE_UUID, Handoff, RECOVERY};
    use veg_common::install_config::fleet::{FleetConfig, machine_uuid};
    let c = FleetConfig::parse(include_str!(
        "../../../veg-common/tests/fixtures/fleet-v2.toml"
    ))
    .unwrap();
    let uuid = "12345678-1234-1234-1234-123456789abc";
    let (mut hub, marker) = Handoff::prepare(&c, "FAKE-HUB", uuid, "XPS", 1).unwrap();
    let claimed = FleetConfig::parse(&c.claimed_text(marker.unwrap()).unwrap()).unwrap();
    assert_eq!(
        Handoff::prepare(&claimed, "REPLACED-DISK", uuid, "XPS", 2).unwrap_err(),
        DUPLICATE_UUID
    );
    assert_eq!(
        Handoff::prepare(&claimed, "FAKE-HUB", "", "XPS", 2).unwrap_err(),
        RECOVERY
    );
    assert!(DUPLICATE_UUID.contains("If the hub already runs on another PC"));
    assert!(DUPLICATE_UUID.contains("keep that hub and its tunnel credential"));
    assert!(DUPLICATE_UUID.contains("this stick refuses this PC on every start, because the two share a firmware UUID. Compare /sys/class/dmi/id/product_uuid on the hub to confirm."));
    assert!(
        DUPLICATE_UUID.contains("if the hub install failed on this PC, run `veg iso personalize`")
    );
    assert!(RECOVERY.contains("remove the stick"));
    assert_eq!(
        Handoff::prepare(&claimed, "FAKE-HUB", uuid, "XPS", 2).unwrap_err(),
        RECOVERY
    );
    for placeholder in [
        "",
        "00000000-0000-0000-0000-000000000000",
        "ffffffff-ffff-ffff-ffff-ffffffffffff",
        "03000200-0400-0500-0006-000700080009",
    ] {
        assert_eq!(machine_uuid(placeholder), None);
    }
    let dir = prepare(&hub.encode().unwrap());
    consume(dir.path(), |_, _| Ok(())).unwrap();
    let public = dir.path().join(DISCOVERY);
    assert_eq!(
        fs::metadata(&public).unwrap().permissions().mode() & 0o777,
        0o644
    );
    let content = fs::read_to_string(public).unwrap();
    assert!(
        !content.contains("verifier") && !content.contains("join") && !content.contains("owner")
    );
    hub.state.hub_public_key = "ab".repeat(32);
    assert!(Handoff::parse(&serde_json::to_string(&hub).unwrap()).is_err());
    let (mut node, _) = Handoff::prepare(&claimed, "FAKE-NODE", "", "Node", 2).unwrap();
    node.config.cloudflare = c.hub.clone();
    assert!(Handoff::parse(&serde_json::to_string(&node).unwrap()).is_err());
}

#[test]
fn failed_fleet_handoff_removes_every_staging_destination_without_reapply() {
    for relative in [
        crate::fleet::STATE,
        crate::fleet::PRIVATE_KEY,
        crate::fleet::PUBLIC_KEY,
        crate::fleet::DISCOVERY,
    ] {
        let dir = prepare(CONFIG);
        private_write(&dir.path().join(RESULT), "failed:fleet-state\n").unwrap();
        let dest = dir.path().join(relative);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, "FAKE-published").unwrap();
        let temp = dest.with_extension("pending");
        fs::write(&temp, "FAKE-private-staging").unwrap();
        for _ in 0..2 {
            assert_eq!(
                consume(dir.path(), |_, _| panic!("must not reapply")),
                Err("interrupted")
            );
            assert!(!temp.exists(), "{relative}");
            assert!(!dir.path().join(PENDING).exists());
            assert_eq!(fs::read_to_string(&dest).unwrap(), "FAKE-published");
        }
    }
}

#[test]
fn verified_setup_config_enables_only_matching_bytes() {
    for matches in [true, false] {
        let text = format!(
            "{CONFIG}\n[cloudflare]\ntunnel_id='00000000-0000-0000-0000-000000000000'\ncredentials_json='{{\"AccountTag\":\"00000000000000000000000000000000\",\"TunnelID\":\"00000000-0000-0000-0000-000000000000\",\"TunnelSecret\":\"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"}}'\nssh_hostname='ssh.example.invalid'\naccess_team='fake-team'\naccess_aud='{}'\n",
            "a".repeat(64)
        );
        let mut config = InstallConfig::parse(&text).unwrap();
        let hub = config.cloudflare.as_mut().unwrap();
        let rendered = veg_common::tunnel::from_hub(hub);
        hub.access_verification = Some(veg_common::install_config::AccessVerification {
            config_sha256: veg_common::tunnel::digest(rendered.as_bytes()),
            verified_at: 1,
            owner_policy: true,
            ui_redirect: true,
            ssh_redirect: true,
        });
        let record = hub.access_verification.as_ref().unwrap();
        let dir = prepare(&format!(
            "{text}\n[cloudflare.access_verification]\nconfig_sha256='{}'\nverified_at=1\nowner_policy=true\nui_redirect=true\nssh_redirect=true\n",
            record.config_sha256
        ));
        let mut enabled = false;
        consume(dir.path(), |cmd, args| {
            if cmd == "veg-node" {
                private_write(
                    &dir.path().join("etc/cloudflared/config.yml"),
                    if matches { &rendered } else { "changed" },
                )
                .unwrap();
            }
            enabled |= cmd == "systemctl" && args == ["enable", "vegetableos-cloudflared.service"];
            Ok(())
        })
        .unwrap();
        assert_eq!(enabled, matches);
        assert_eq!(
            dir.path()
                .join("etc/cloudflared/ACCESS-POLICY-VERIFIED")
                .exists(),
            matches
        );
        if matches {
            assert_eq!(
                fs::read(dir.path().join("etc/cloudflared/ACCESS-POLICY-VERIFIED")).unwrap(),
                rendered.as_bytes()
            );
        }
    }
}

#[test]
fn automatic_pool_requires_installer_identity_and_propagates_refusal() {
    let dir = tempfile::tempdir().unwrap();
    assert!(automatic_pool(dir.path(), |_, _| panic!("no marker")).is_err());
    private_write(&dir.path().join(POOL_CREATED), "vegetableos-pool").unwrap();
    assert!(automatic_pool(dir.path(), |_, _| panic!("invalid marker")).is_err());
    private_write(
        &dir.path().join(POOL_CREATED),
        "00000000-0000-4000-8000-000000000001\n",
    )
    .unwrap();
    let mut calls = Vec::new();
    automatic_pool(dir.path(), |cmd, args| {
        calls.push(format!("{cmd} {}", args.join(" ")));
        Ok(())
    })
    .unwrap();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0], "veg-node incus-fence");
    assert_eq!(calls[1], "systemctl start incus.service");
    assert!(
        calls[2].ends_with("--device /dev/disk/by-partuuid/00000000-0000-4000-8000-000000000001")
    );
    assert!(
        automatic_pool(dir.path(), |cmd, args| {
            assert_eq!((cmd, args), ("veg-node", ["incus-fence"].as_slice()));
            Err("invalid fence")
        })
        .is_err()
    );
    let mut admitted = false;
    assert!(
        automatic_pool(dir.path(), |_, args| {
            admitted |= args == ["pool", "admit"];
            if args.contains(&"ensure") {
                Err("signatures")
            } else {
                Ok(())
            }
        })
        .is_err()
    );
    assert!(!admitted);
}

#[test]
fn bootstrap_config_is_written_privately() {
    let fixture = include_str!("../../../../xtask/itest/installer/fixture-s9.toml");
    let mut config = InstallConfig::parse(fixture).unwrap();
    let bootstrap = veg_common::bootstrap::Bootstrap {
        hash: [42; 32],
        expires: u64::MAX,
        replaces: None,
    };
    config.cloudflare.as_mut().unwrap().owner_bootstrap = Some(bootstrap.clone());
    let dir = tempfile::tempdir().unwrap();
    apply(&config, dir.path(), &mut |_, _| Ok(())).unwrap();
    assert!(
        !dir.path()
            .join("etc/vegetableos/owner-bootstrap.json")
            .exists()
    );
    let path = dir.path().join("var/lib/vegetableos/owner-bootstrap.json");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let written: veg_common::bootstrap::Bootstrap =
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(written.hash, bootstrap.hash);
    assert_eq!(written.expires, bootstrap.expires);
}

fn operator_identity_config() -> String {
    let text = format!(
        "{CONFIG}\n[cloudflare.operator_access]\naccess_client_id = 'synthetic.access'\naccess_client_secret = '{}'\n[cloudflare.operator_access.access]\nhostname = 'vegos.example.com'\nteam = 'test'\naudience = '{}'\nemail = 'owner@example.com'\n",
        "b".repeat(64),
        "a".repeat(64)
    );
    let cloudflare = include_str!("../../../veg-common/tests/fixtures/fleet-v2.toml")
        .split_once("[hub]")
        .unwrap()
        .1;
    let text = text.replace(
        "[cloudflare.operator_access]",
        &format!("[cloudflare]{cloudflare}\n[cloudflare.operator_access]"),
    );
    let text = format!(
        "{}\n[cloudflare.owner_access]\nhostname='vegos.example.com'\nteam='test'\naudience='{}'\nemail='owner@example.com'\n",
        text.replace("fake-t18-team", "test"),
        "d".repeat(64)
    );
    let mut input = InstallConfig::parse(&text).unwrap();
    let cf = input.cloudflare.as_mut().unwrap();
    cf.access_verification = Some(veg_common::install_config::AccessVerification {
        config_sha256: veg_common::tunnel::digest(veg_common::tunnel::from_hub(cf).as_bytes()),
        verified_at: 1,
        owner_policy: true,
        ui_redirect: true,
        ssh_redirect: true,
    });
    let text = format!(
        "{text}\n[cloudflare.access_verification]\nconfig_sha256='{}'\nverified_at=1\nowner_policy=true\nui_redirect=true\nssh_redirect=true\n",
        cf.access_verification.as_ref().unwrap().config_sha256
    );
    text
}
#[test]
fn legacy_verified_media_keep_public_mcp_route_without_importing_secret() {
    let text = operator_identity_config();
    for verified in [true, false] {
        let text = if verified {
            text.clone()
        } else {
            text.split("[cloudflare.access_verification]")
                .next()
                .unwrap()
                .to_owned()
        };
        let dir = prepare(&text);
        let mut ssh_requeued = false;
        let mut tunnel_enabled = false;
        consume(dir.path(), |cmd, args| {
            assert!(!args.join(" ").contains(&"b".repeat(64)));
            if cmd == "veg-node" {
                let owner: veg_common::install_config::OwnerAccess = serde_json::from_slice(
                    &fs::read(dir.path().join("etc/vegetableos/owner-access.json")).unwrap(),
                )
                .unwrap();
                let mcp = veg_common::tunnel::installed_mcp(
                    &dir.path().join("etc/vegetableos/fleet-mcp.json"),
                    Some(&owner),
                )
                .unwrap();
                assert_eq!(mcp, Some("a".repeat(64)));
                let input = InstallConfig::parse(&text).unwrap();
                fs::write(
                    dir.path().join("etc/cloudflared/config.yml"),
                    veg_common::tunnel::from_hub(input.cloudflare.as_ref().unwrap()),
                )
                .unwrap();
            }
            assert_ne!(cmd, "veg-hub", "retired secret must never be imported");
            if cmd == "systemctl" && args == ["--no-block", "start", "sshd.service"] {
                ssh_requeued = true;
            }
            if cmd == "systemctl" && args == ["enable", "vegetableos-cloudflared.service"] {
                tunnel_enabled = true;
            }
            Ok(())
        })
        .unwrap();
        assert!(ssh_requeued);
        assert_eq!(tunnel_enabled, verified);
        assert_eq!(
            fs::read_to_string(dir.path().join(RESULT)).unwrap().trim(),
            "ok"
        );
        assert!(
            !dir.path()
                .join("etc/vegetableos/operator-access.pending.json")
                .exists()
        );
        assert!(!dir.path().join(PENDING).exists());
    }
}

#[test]
fn a_restored_hub_gets_its_identity_owner_and_state_back() {
    use crate::fleet::{HUB_STATE, Handoff, PRIVATE_KEY, RESTORED_OWNER};
    use std::os::unix::fs::MetadataExt;
    use veg_common::{install_config::fleet::FleetConfig, recovery};
    let mut c = FleetConfig::parse(include_str!(
        "../../../veg-common/tests/fixtures/fleet-v2.toml"
    ))
    .unwrap();
    let (identity, public) = veg_common::identity::generate().unwrap();
    let key = recovery::public(&recovery::code().unwrap()).unwrap();
    c.fleet.recovery = Some(key.clone());
    c.restore = Some(Box::new(recovery::Restore {
        created: 1,
        hostname: "veg-hub-01".into(),
        identity: identity.to_string().into(),
        credential: "FAKE-credential".to_owned().into(),
        owner: "FAKE-owner".into(),
        state: [(
            "push/vapid.pk8".to_owned(),
            recovery::encode(b"FAKE").into(),
        )]
        .into(),
    }));
    let (hub, claim) = Handoff::prepare(&c, "NEW-DISK", "", "XPS", 1).unwrap();
    // Members pinned this key, and every other machine still joins the same fleet.
    assert_eq!(claim.unwrap().hub_public_key, public);
    assert_eq!(hub.config.machine.hostname, "veg-hub-01");
    let dir = prepare(&hub.encode().unwrap());
    let calls = std::cell::RefCell::new(Vec::new());
    consume(dir.path(), |program, args| {
        if args.contains(&"pin-owner") {
            let owner = fs::read_to_string(dir.path().join(RESTORED_OWNER)).unwrap();
            assert_eq!(owner, "FAKE-owner");
        }
        calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        Ok(())
    })
    .unwrap();
    let read = |file: &str| fs::read_to_string(dir.path().join(file)).unwrap();
    assert_eq!(read(PRIVATE_KEY).trim(), identity.as_str());
    assert_eq!(read(recovery::KEY), key);
    assert_eq!(
        read("var/lib/vegetableos/tls/local.json"),
        "FAKE-credential"
    );
    let state = dir.path().join(HUB_STATE).join("push/vapid.pk8");
    assert_eq!(fs::read(&state).unwrap(), b"FAKE");
    assert_eq!(fs::metadata(&state).unwrap().mode() & 0o777, 0o600);
    assert!(!dir.path().join(RESTORED_OWNER).exists());
    assert!(
        calls
            .borrow()
            .iter()
            .any(|c| c == "chown -R veg-hub:veg-hub /var/lib/vegetableos-hub")
    );
    // Whatever fails, the console has to lead back to the recovery copy, and never to a new hub.
    let again = prepare(&hub.encode().unwrap());
    let step = consume(again.path(), |program, args| {
        if program == "veg-node" && !args.contains(&"pin-owner") {
            Err("no")
        } else {
            Ok(())
        }
    });
    assert_eq!(step, Err("hub-init"));
    let result = fs::read_to_string(again.path().join(RESULT)).unwrap();
    assert_eq!(result.trim(), "failed:restore-hub-init");
}
