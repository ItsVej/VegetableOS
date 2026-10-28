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
        "var/roothome/.ssh/authorized_keys",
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
    let dir = prepare(CONFIG);
    private_write(&dir.path().join(RESULT), "failed:interrupted\n").unwrap();
    assert_eq!(
        consume(dir.path(), |_, _| panic!("interrupted")),
        Err("interrupted")
    );
    assert!(!dir.path().join(PENDING).exists());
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
    let dir = prepare(&text);
    let credential = dir
        .path()
        .join("etc/cloudflared/00000000-0000-0000-0000-000000000000.json");
    fs::create_dir_all(credential.parent().unwrap()).unwrap();
    fs::write(credential.with_extension("pending"), "FAKE-stale-secret").unwrap();
    consume(dir.path(), |cmd, args| {
        assert!(!args.contains(&"vegetableos-cloudflared.service"));
        if cmd == "veg-node" {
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
fn interrupted_boot_removes_private_destination_temps_without_retry() {
    let dir = prepare(CONFIG);
    private_write(&dir.path().join(RESULT), "failed:interrupted\n").unwrap();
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
