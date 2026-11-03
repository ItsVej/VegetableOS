//! Root-only identity import. Secret input and child output never enter diagnostics.
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
use zeroize::Zeroizing;
fn safe(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(m)
                if (m.uid() == rustix::process::geteuid().as_raw() || m.uid() == 0)
                    && m.mode() & 0o022 == 0
                    && (m.is_dir() || ancestor == path && m.is_file() && m.nlink() == 1) => {}
            Err(e) if ancestor == path && e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("unsafe operator identity path".into()),
        }
    }
    Ok(())
}
fn write(path: &Path, data: &[u8], mode: u32) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    safe(path)?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing parent")?)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)
        .map_err(|_| "cannot publish operator identity")?;
    fs::File::open(path.parent().ok_or("missing parent")?)?.sync_all()?;
    Ok(())
}
pub(super) fn import(from_file: bool) -> Result<(), Box<dyn std::error::Error>> {
    import_at(
        Path::new("/"),
        rustix::process::geteuid().is_root(),
        from_file,
    )
}
fn import_at(
    root: &Path,
    is_root: bool,
    from_file: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if !is_root || fs::read_to_string(root.join("etc/vegetableos/role"))?.trim() != "hub" {
        return Err("operator identity import requires hub root".into());
    }
    let _lock = crate::file_lock(&root.join("run/vegetableos-operator-access.lock"))?;
    let mut body = Zeroizing::new(String::new());
    if from_file {
        let path = root.join("etc/vegetableos/operator-access.pending.json");
        safe(&path)?;
        if fs::metadata(&path)?.mode() & 0o777 != 0o600 {
            return Err("unsafe operator transport mode".into());
        }
        fs::File::open(path)?
            .take(16385)
            .read_to_string(&mut body)?;
    } else {
        std::io::stdin()
            .lock()
            .take(16385)
            .read_to_string(&mut body)?;
    }
    let identity = veg_common::operator_access::Identity::parse(&body)?;
    let owner: veg_common::install_config::OwnerAccess =
        serde_json::from_slice(&fs::read(root.join("etc/vegetableos/owner-access.json"))?)
            .map_err(|_| "invalid owner Access config")?;
    if identity.access.hostname != owner.hostname
        || identity.access.team != owner.team
        || identity.access.email != owner.email
        || identity.access.audience == owner.audience
    {
        return Err("operator identity belongs to another hub".into());
    }
    // Validate before rotating a bearer or writing any identity/tunnel state.
    // Firstboot init already rendered the route. An unverified install must
    // still import its identity and requeue LAN SSH while leaving the tunnel off.
    let tunnel = import_tunnel(root, &owner, &identity.access.audience, from_file)?;
    let dest = root.join("etc/vegetableos/operator-fleet.json");
    safe(&dest)?;
    // prepare-state creates the unprivileged token store and public config directory.
    crate::privilege::prepare()?;
    prepare_token_store()?;
    let output = std::process::Command::new("/usr/sbin/runuser")
        .args([
            "-u",
            "veg-hub",
            "--",
            "/usr/bin/veg-hub",
            "mcp",
            "rotate-operator",
        ])
        .output()
        .map_err(|_| "operator bearer issuance failed")?;
    if !output.status.success() {
        return Err("operator bearer issuance failed".into());
    }
    let bearer = Zeroizing::new(String::from_utf8(output.stdout).map_err(|_| "invalid bearer")?);
    let bearer = bearer.trim();
    if bearer.len() != 64 || !bearer.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid operator bearer".into());
    }
    let config = super::Config {
        access: identity.access.clone(),
        service_identity: identity.access_client_id.expose().into(),
    };
    let config = serde_json::to_vec(&config)?;
    write(
        &root.join(super::CONFIG.trim_start_matches('/')),
        &config,
        0o600,
    )?;
    write(
        &root.join("var/lib/vegetableos-hub-public/fleet-mcp.json"),
        &config,
        0o644,
    )?;
    let data = Zeroizing::new(serde_json::to_vec(
        &serde_json::json!({"kind":"fleet","upstream":format!("https://{}/mcp",identity.access.hostname),"bearer":bearer,"access_client_id":identity.access_client_id.expose(),"access_client_secret":identity.access_client_secret.expose()}),
    )?);
    write(&dest, &data, 0o600)?;
    if let Some(tunnel) = tunnel {
        publish_tunnel(root, &tunnel)?;
        let status = std::process::Command::new("restorecon")
            .args(["-RF", "/etc/cloudflared"])
            .status()?;
        if !status.success() {
            return Err("identity installed; tunnel relabel failed".into());
        }
    }
    restart_services(|args| {
        let status = std::process::Command::new("systemctl")
            .args(args)
            .status()
            .map_err(|_| "identity installed; service restart request failed")?;
        if status.success() {
            Ok(())
        } else {
            Err("identity installed; service restart request failed")
        }
    })?;
    Ok(())
}

fn restart_services(
    mut run: impl FnMut(&[&str]) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    run(&[
        "try-restart",
        "vegetableos-hub.service",
        "veg-operator-proxy@fleet.service",
    ])?;
    // Queue only after local consumers are ready: SSH delivery uses this tunnel.
    // Success acknowledges the queued job, not completion of the tunnel restart.
    run(&[
        "--no-block",
        "try-restart",
        "vegetableos-cloudflared.service",
    ])
}

fn import_tunnel(
    root: &Path,
    owner: &veg_common::install_config::OwnerAccess,
    audience: &str,
    from_file: bool,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    if from_file {
        Ok(None)
    } else {
        tunnel_upgrade(root, owner, audience).map(Some)
    }
}

fn tunnel_upgrade(
    root: &Path,
    owner: &veg_common::install_config::OwnerAccess,
    audience: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let refused = "operator tunnel upgrade requires an exact verified configuration";
    let config = root.join("etc/cloudflared/config.yml");
    let ack = root.join("etc/cloudflared/ACCESS-POLICY-VERIFIED");
    for path in [&config, &ack] {
        safe(path)?;
    }
    let verified = fs::read_to_string(&ack).map_err(|_| refused)?;
    if fs::read(&config).map_err(|_| refused)? != verified.as_bytes() {
        return Err(refused.into());
    }
    Ok(veg_common::tunnel::upgrade(&verified, owner, audience)?)
}

fn publish_tunnel(root: &Path, rendered: &str) -> Result<(), Box<dyn std::error::Error>> {
    // Replace config first: any interruption leaves cmp failing until acknowledgement commits.
    for name in ["config.yml", "ACCESS-POLICY-VERIFIED"] {
        write(
            &root.join("etc/cloudflared").join(name),
            rendered.as_bytes(),
            0o600,
        )?;
    }
    Ok(())
}

fn prepare_token_store() -> Result<(), Box<dyn std::error::Error>> {
    let state = Path::new("/var/lib/vegetableos-hub");
    match fs::symlink_metadata(state) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // StateDirectory is normally created when the service starts. Firstboot
            // imports before that start, so create the same fixed directory here.
            let status = std::process::Command::new("/usr/bin/install")
                .args([
                    "-d",
                    "-o",
                    "veg-hub",
                    "-g",
                    "veg-hub",
                    "-m",
                    "0700",
                    "/var/lib/vegetableos-hub",
                ])
                .status()?;
            if !status.success() {
                return Err("cannot prepare operator token store".into());
            }
        }
        Ok(m) if m.is_dir() && !m.is_symlink() && m.mode().trailing_zeros() >= 6 => {}
        _ => return Err("unsafe hub state directory".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firstboot_import_leaves_unverified_tunnel_off() {
        let dir = tempfile::tempdir().unwrap();
        let owner = veg_common::install_config::OwnerAccess {
            hostname: "ui.example.com".into(),
            team: "test".into(),
            audience: "a".repeat(64),
            email: "owner@example.com".into(),
        };
        assert!(
            import_tunnel(dir.path(), &owner, &"b".repeat(64), true)
                .unwrap()
                .is_none()
        );
        assert!(
            !dir.path()
                .join("etc/cloudflared/ACCESS-POLICY-VERIFIED")
                .exists()
        );
        assert!(import_tunnel(dir.path(), &owner, &"b".repeat(64), false).is_err());
    }
    #[test]
    fn restarts_consumers_before_queueing_tunnel_and_reports_failure() {
        let mut calls = Vec::new();
        restart_services(|args| {
            calls.push(args.iter().map(ToString::to_string).collect::<Vec<_>>());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            calls,
            [
                vec![
                    "try-restart",
                    "vegetableos-hub.service",
                    "veg-operator-proxy@fleet.service"
                ],
                vec![
                    "--no-block",
                    "try-restart",
                    "vegetableos-cloudflared.service"
                ],
            ]
        );
        for fail_at in [1, 2] {
            let mut count = 0;
            assert!(
                restart_services(|_| {
                    count += 1;
                    if count == fail_at {
                        Err("failed")
                    } else {
                        Ok(())
                    }
                })
                .is_err()
            );
            assert_eq!(count, fail_at);
        }
    }
    #[test]
    fn import_rejects_nonroot_nonhub_and_other_owner_bindings() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let root = dir.path();
        let etc = root.join("etc/vegetableos");
        fs::create_dir_all(&etc).unwrap();
        fs::create_dir(root.join("run")).unwrap();
        assert!(
            import_at(root, false, true)
                .unwrap_err()
                .to_string()
                .contains("hub root")
        );
        fs::write(etc.join("role"), "node").unwrap();
        assert!(
            import_at(root, true, true)
                .unwrap_err()
                .to_string()
                .contains("hub root")
        );
        fs::write(etc.join("role"), "hub").unwrap();
        let owner = veg_common::install_config::OwnerAccess {
            hostname: "vegos.example.com".into(),
            team: "test".into(),
            audience: "a".repeat(64),
            email: "owner@example.com".into(),
        };
        fs::write(
            etc.join("owner-access.json"),
            serde_json::to_vec(&owner).unwrap(),
        )
        .unwrap();
        for field in ["hostname", "team", "email"] {
            let mut access = owner.clone();
            match field {
                "hostname" => access.hostname = "other.example.com".into(),
                "team" => access.team = "other".into(),
                _ => access.email = "other@example.com".into(),
            }
            let identity = veg_common::operator_access::Identity {
                access,
                access_client_id: "synthetic.access".to_owned().into(),
                access_client_secret: "b".repeat(64).into(),
            };
            write(
                &etc.join("operator-access.pending.json"),
                &serde_json::to_vec(&identity).unwrap(),
                0o600,
            )
            .unwrap();
            assert!(
                import_at(root, true, true)
                    .unwrap_err()
                    .to_string()
                    .contains("another hub")
            );
            assert!(!etc.join("operator-fleet.json").exists());
        }
    }
    #[test]
    fn tunnel_upgrade_requires_exact_ack_and_preserves_audience_on_reimport() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("etc/cloudflared")).unwrap();
        fs::create_dir_all(root.join("etc/vegetableos")).unwrap();
        let owner = veg_common::install_config::OwnerAccess {
            hostname: "ui.example.com".into(),
            team: "test".into(),
            audience: "a".repeat(64),
            email: "owner@example.com".into(),
        };
        let legacy = veg_common::tunnel::render(
            "11111111-1111-4111-8111-111111111111",
            "ssh.example.com",
            "test",
            &"d".repeat(64),
            Some(&owner),
        );
        publish_tunnel(root, &legacy).unwrap();
        let upgraded = tunnel_upgrade(root, &owner, &"b".repeat(64)).unwrap();
        assert!(upgraded.contains("path: ^/mcp(/.*)?$"));
        publish_tunnel(root, &upgraded).unwrap();
        let config = |aud: &str| {
            serde_json::to_vec(&serde_json::json!({"access": {"audience": aud, "hostname": owner.hostname, "team": owner.team, "email": owner.email}, "service_identity":"synthetic.access"})).unwrap()
        };
        write(
            &root.join("etc/vegetableos/fleet-mcp.json"),
            &config(&"b".repeat(64)),
            0o600,
        )
        .unwrap();
        assert_eq!(
            tunnel_upgrade(root, &owner, &"b".repeat(64)).unwrap(),
            upgraded
        );
        // Identity state was written for C but tunnel publication was interrupted.
        write(
            &root.join("etc/vegetableos/fleet-mcp.json"),
            &config(&"c".repeat(64)),
            0o600,
        )
        .unwrap();
        let replacement = tunnel_upgrade(root, &owner, &"c".repeat(64)).unwrap();
        assert!(!replacement.contains(&"b".repeat(64)));
        assert!(replacement.contains(&"c".repeat(64)));
        let ack = root.join("etc/cloudflared/ACCESS-POLICY-VERIFIED");
        write(&ack, format!("{upgraded}# edited\n").as_bytes(), 0o600).unwrap();
        assert!(tunnel_upgrade(root, &owner, &"c".repeat(64)).is_err());
        assert_eq!(
            fs::read_to_string(root.join("etc/cloudflared/config.yml")).unwrap(),
            upgraded
        );
        write(
            &root.join("etc/cloudflared/config.yml"),
            &fs::read(&ack).unwrap(),
            0o600,
        )
        .unwrap();
        assert!(tunnel_upgrade(root, &owner, &"c".repeat(64)).is_err());
        assert_eq!(fs::metadata(ack).unwrap().mode() & 0o777, 0o600);
    }
    #[test]
    fn private_publication_refuses_symlinks_and_hardlinks() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let path = dir.path().join("operator.json");
        write(&path, b"synthetic-secret", 0o600).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        fs::hard_link(&path, dir.path().join("alias")).unwrap();
        assert!(write(&path, b"replacement", 0o600).is_err());
        fs::remove_file(dir.path().join("alias")).unwrap();
        let link = dir.path().join("symlink");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(write(&link, b"replacement", 0o600).is_err());
        let ancestor = dir.path().join("parent");
        std::os::unix::fs::symlink(dir.path(), &ancestor).unwrap();
        assert!(write(&ancestor.join("new"), b"replacement", 0o600).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"synthetic-secret");
    }
}
