use super::*;
const AUD: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|s| (*s).into()).collect()
}

#[test]
fn arguments_and_defaults() {
    let options = parse(&args(&[
        "init",
        "--hub",
        "--owner-ssh-key",
        "/public/key",
        "--dry-run",
    ]))
    .unwrap();
    assert_eq!(options.hostname, "veg-hub-01");
    assert_eq!(options.keys, vec![PathBuf::from("/public/key")]);
    assert!(options.tunnel.is_none());
    assert!(options.dry);
    assert!(
        parse(&args(&[
            "init",
            "--hub",
            "--owner-ssh-key",
            "key",
            "--tunnel-id",
            "11111111-1111-4111-8111-111111111111",
            "--ssh-hostname",
            "ssh.example.invalid",
            "--access-team",
            "veg-test",
            "--access-aud",
            AUD
        ]))
        .is_ok()
    );
}

#[test]
fn refuses_missing_duplicate_and_unpaired_arguments() {
    for tail in [
        vec![],
        vec!["--hub"],
        vec!["--owner-ssh-key", "key"],
        vec!["--hub", "--hub", "--owner-ssh-key", "key"],
        vec!["--hub", "--owner-ssh-key", "key", "--hostname"],
        vec!["--hub", "--owner-ssh-key", "key", "--dry-run", "--dry-run"],
        vec![
            "--hub",
            "--owner-ssh-key",
            "key",
            "--tunnel-id",
            "11111111-1111-4111-8111-111111111111",
        ],
        vec![
            "--hub",
            "--owner-ssh-key",
            "key",
            "--ssh-hostname",
            "ssh.example.invalid",
        ],
        vec!["--hub", "--owner-ssh-key", "key", "--unknown"],
    ] {
        let mut values = vec!["init"];
        values.extend(tail);
        assert!(parse(&args(&values)).is_err(), "{values:?}");
    }
}

#[test]
fn validates_names_and_uuid_without_yaml_injection() {
    for value in [
        "",
        "-host",
        "host-",
        "A",
        "host\nroot",
        "host_name",
        "x..y",
        "127.0.0.1",
        "x/y",
        "x: y",
        "a.",
    ] {
        assert!(!valid_dns(value, false), "{value}");
    }
    assert!(valid_dns("veg-hub-01", false));
    assert!(!valid_dns("localhost", true));
    assert!(valid_dns("ssh.example.invalid", true));
    assert!(!valid_uuid("11111111-1111-4111-8111-111111111111\n"));
    assert!(!valid_uuid("../credentials"));
    assert!(!valid_uuid("AAAAAAAA-1111-4111-8111-111111111111"));
    assert!(valid_uuid("11111111-1111-4111-8111-111111111111"));
}

#[test]
fn key_parser_checks_type_wire_body_and_single_line() {
    // Synthetic public bytes, never an owner/test-run credential or private key.
    let key = format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}A", "A".repeat(42));
    let canonical = public_key(&key).unwrap();
    assert_eq!(canonical, format!("{key}\n"));
    assert_eq!(
        public_key(&format!("{key} comment\r\n")).unwrap(),
        canonical
    );
    for bad in [
        String::new(),
        "-----BEGIN OPENSSH PRIVATE KEY-----".into(),
        format!("command=foo {key}"),
        format!("{key}\n{key}"),
        format!("{key}\n\n"),
        "ssh-dss AAAA".into(),
        key.replacen("ssh-ed25519", "ssh-rsa", 1),
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5".into(),
        "ssh-ed25519 invalid%%%".into(),
        format!("{key}\0"),
    ] {
        assert!(public_key(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn render_is_byte_identical_and_uses_committed_template() {
    let id = "11111111-1111-4111-8111-111111111111";
    let config = render_tunnel(id, "ssh.example.invalid", "veg-test", AUD);
    assert_eq!(
        config,
        render_tunnel(id, "ssh.example.invalid", "veg-test", AUD)
    );
    assert!(!config.contains("{{"));
    assert!(config.contains(
        "credentials-file: /etc/cloudflared/11111111-1111-4111-8111-111111111111.json\n"
    ));
    assert!(config.contains("    service: ssh://localhost:22\n    originRequest:\n      access:\n        required: true\n        teamName: \"veg-test\"\n        audTag:\n          - \""));
    assert!(config.contains(&format!(
        "          - \"{AUD}\"\n  - service: http_status:404\n"
    )));
    assert!(
        SERVICE
            .replace("{{TUNNEL_ID}}", id)
            .contains(&format!("ConditionPathExists=/etc/cloudflared/{id}.json\n"))
    );
}

#[test]
fn editor_preserves_bootc_default_and_is_idempotent() {
    let config = editor_config("# comment\ndefault bootc-*\ntimeout 5\neditor yes\nEDITOR true\n");
    assert_eq!(config, "# comment\ndefault bootc-*\ntimeout 5\neditor no\n");
    assert_eq!(editor_config(&config), config);
    assert_eq!(editor_config(""), "editor no\n");
}

#[test]
fn refuses_nonroot_conditional_or_overridden_ssh_policy() {
    assert!(require_root("1000\n").is_err());
    assert!(require_root("0\n").is_ok());
    assert!(check_ssh_text("Match Address 1.2.3.4\nPasswordAuthentication yes\n").is_err());
    assert!(check_ssh_text("Include /unreviewed/*.conf\n").is_err());
    assert!(check_ssh_text("Match=Address 1.2.3.4\n").is_err());
    assert!(check_ssh_text("# Match User foo\nInclude /etc/ssh/sshd_config.d/*.conf\n").is_ok());
    let effective = include_str!("../../tests/sshd-root.txt")
        .to_ascii_lowercase()
        .replace("prohibit-password", "without-password");
    assert!(check_effective_at(&effective, tempfile::tempdir().unwrap().path()).is_ok());
    assert!(
        check_effective_at(
            &effective.replace("without-password", "prohibit-password"),
            tempfile::tempdir().unwrap().path()
        )
        .is_ok()
    );
    assert!(
        check_effective_at(
            &effective.replace("without-password", "yes"),
            tempfile::tempdir().unwrap().path()
        )
        .is_err()
    );
    assert!(
        check_effective_at(
            &effective.replace("passwordauthentication no", "passwordauthentication yes"),
            tempfile::tempdir().unwrap().path()
        )
        .is_err()
    );
    assert!(check_effective_at("", tempfile::tempdir().unwrap().path()).is_err());
}

#[test]
fn refuses_unsafe_filesystem_targets_and_credentials() {
    assert!(safe_path(Path::new("/tmp/writable-ancestor/keys")).is_err());
    assert!(check_credentials("../secret").is_err());
}

#[test]
fn refuses_runtime_sshd_command_overrides() {
    let command = "{ path=/usr/sbin/sshd ; argv[]=/usr/sbin/sshd -D -f /etc/ssh/sshd_config ; ignore_errors=no ; pid=0 }";
    assert!(check_ssh_command(command).is_ok());
    assert!(
        check_ssh_command(&command.replace(" -D -f", " -D -o AuthorizedKeysFile=/other -f"))
            .is_err()
    );
    assert!(
        check_ssh_command(&command.replace("path=/usr/sbin/sshd", "path=/usr/bin/other")).is_err()
    );
    assert!(check_ssh_command(&format!("{command} ; argv[]=/other")).is_err());
    assert!(check_ssh_command("").is_err());
}

#[test]
fn rejects_incomplete_or_invalid_access_configuration() {
    let good = [
        "init",
        "--hub",
        "--owner-ssh-key",
        "key",
        "--tunnel-id",
        "11111111-1111-4111-8111-111111111111",
        "--ssh-hostname",
        "ssh.example.invalid",
        "--access-team",
        "veg-test",
        "--access-aud",
        AUD,
    ];
    for index in [4, 6, 8, 10] {
        let mut incomplete = good.to_vec();
        incomplete.drain(index..index + 2);
        assert!(parse(&args(&incomplete)).is_err());
    }
    for (index, bad) in [
        (9, ""),
        (9, "-team"),
        (9, "team-"),
        (9, "Team"),
        (9, "team.cloudflareaccess.com"),
        (9, "team_name"),
        (9, "x\nrequired: false"),
        (11, "a"),
        (
            11,
            "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef",
        ),
    ] {
        let mut invalid = good;
        invalid[index] = bad;
        assert!(parse(&args(&invalid)).is_err(), "{bad:?}");
    }
    assert!(valid_team("0"));
    assert!(valid_team(&"a".repeat(63)));
    assert!(!valid_team(&"a".repeat(64)));
    assert!(!valid_aud(&"a".repeat(63)));
    assert!(!valid_aud(&"a".repeat(65)));
    assert!(!valid_aud(&"g".repeat(64)));
    let mut duplicate = good.to_vec();
    duplicate.extend(["--access-team", "other"]);
    assert!(parse(&args(&duplicate)).is_err());
}

#[test]
fn acknowledgement_covers_access_team_and_audience() {
    let config = render_tunnel(
        "11111111-1111-4111-8111-111111111111",
        "ssh.example.invalid",
        "veg-test",
        AUD,
    );
    assert!(matching_ack(config.as_bytes(), config.as_bytes()).is_ok());
    for changed in [
        config.replace("veg-test", "other-team"),
        config.replace(AUD, &"a".repeat(64)),
    ] {
        assert!(matching_ack(changed.as_bytes(), config.as_bytes()).is_err());
    }
}

#[test]
fn repeatable_key_files_and_multiline_validation() {
    let options = parse(&args(&[
        "init",
        "--hub",
        "--owner-ssh-key",
        "first",
        "--owner-ssh-key",
        "second",
    ]))
    .unwrap();
    assert_eq!(options.keys.len(), 2);
    let dir = std::env::temp_dir().join(format!("veg-node-keys-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("fake.pub");
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    fs::write(&path, format!("{key} FAKE-first\n{key} FAKE-duplicate\n")).unwrap();
    assert_eq!(
        read_owner_keys(&[path.clone(), path.clone()]).unwrap(),
        format!("{key}\n")
    );
    fs::write(&path, format!("{key}\ninvalid key\n")).unwrap();
    assert!(read_owner_keys(std::slice::from_ref(&path)).is_err());
    fs::write(&path, format!("{key}\n").repeat(9)).unwrap();
    assert_eq!(
        read_owner_keys(std::slice::from_ref(&path)).unwrap(),
        format!("{key}\n")
    );
    let unique = [
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgIC",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMD",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUF",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAYGBgYGBgYGBgYGBgYGBgYGBgYGBgYGBgYGBgYGBgYG",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI",
    ]
    .join("\n");
    fs::write(&path, unique).unwrap();
    assert!(read_owner_keys(&[path]).unwrap_err().contains("1–8"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ssh_only_tunnel_can_be_reinitialized_with_commented_owner_service() {
    let dir = tempfile::tempdir().unwrap();
    let owner_path = dir.path().join("owner-access.json");
    let config_path = dir.path().join("config.yml");
    let id = "11111111-1111-4111-8111-111111111111";
    let original = render_tunnel(id, "ssh.example.invalid", "veg-test", AUD);
    fs::write(
        &config_path,
        format!("{original}# Use service http://127.0.0.1:9080\n"),
    )
    .unwrap();
    assert_eq!(
        installed_tunnel(
            id,
            "ssh.example.invalid",
            "veg-test",
            AUD,
            &owner_path,
            &config_path,
        )
        .unwrap(),
        original
    );
}

#[test]
fn init_preserves_owner_ingress_and_matches_firstboot_renderer() {
    // Exercise the installed-file renderer; bootstrap separately validates trusted ancestry.
    let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let owner_path = dir.path().join("owner-access.json");
    let config_path = dir.path().join("config.yml");
    let owner = veg_common::install_config::OwnerAccess {
        hostname: "vegos.example.invalid".into(),
        team: "veg-test".into(),
        audience: "a".repeat(64),
        email: "owner@example.invalid".into(),
    };
    fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    let id = "11111111-1111-4111-8111-111111111111";
    let firstboot =
        veg_common::tunnel::render(id, "ssh.example.invalid", "veg-test", AUD, Some(&owner));
    for _ in 0..2 {
        let rendered = installed_tunnel(
            id,
            "ssh.example.invalid",
            "veg-test",
            AUD,
            &owner_path,
            &config_path,
        )
        .unwrap();
        assert_eq!(rendered, firstboot);
        assert!(rendered.contains("http://127.0.0.1:9080"));
        assert!(!rendered.contains("{{"));
        fs::write(&config_path, rendered).unwrap();
    }
    fs::write(dir.path().join("fleet-mcp.json"), serde_json::to_vec(&serde_json::json!({"access": veg_common::install_config::OwnerAccess { audience: "b".repeat(64), ..owner.clone() }})).unwrap()).unwrap();
    let rendered = installed_tunnel(
        id,
        "ssh.example.invalid",
        "veg-test",
        AUD,
        &owner_path,
        &config_path,
    )
    .unwrap();
    assert!(rendered.contains("path: ^/mcp(/.*)?$"));
    assert!(rendered.contains(&"b".repeat(64)));
    fs::write(&config_path, &rendered).unwrap();
    fs::remove_file(owner_path).unwrap();
    assert!(
        installed_tunnel(
            id,
            "ssh.example.invalid",
            "veg-test",
            AUD,
            &dir.path().join("owner-access.json"),
            &config_path
        )
        .unwrap_err()
        .contains("refusing to drop")
    );
    assert_eq!(fs::read_to_string(config_path).unwrap(), rendered);
}

#[test]
fn captured_effective_policy_compares_every_list_element() {
    let text = &include_str!("../../tests/sshd-root.txt").to_ascii_lowercase();
    assert!(check_effective_at(text, tempfile::tempdir().unwrap().path()).is_ok());
    for wrong in [
        text.replace("allowusers veg-jump\n", ""),
        text.replace("allowusers root\n", ""),
        text.clone() + "allowusers intruder\n",
        text.replace(
            "allowusers root\nallowusers veg-jump",
            "allowusers root veg-jump",
        ),
        text.clone() + "passwordauthentication yes\n",
    ] {
        assert!(check_effective_at(&wrong, tempfile::tempdir().unwrap().path()).is_err());
    }
}

#[test]
fn installed_renderer_matches_common_hub_block_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let hub: veg_common::install_config::Cloudflare = serde_json::from_value(serde_json::json!({"tunnel_id":"00000000-0000-0000-0000-000000000000", "credentials_json":"{}", "ssh_hostname":"ssh.example.invalid", "access_team":"fake-team", "access_aud":"a".repeat(64), "owner_access":{"hostname":"ui.example.invalid", "team":"fake-team", "audience":"b".repeat(64), "email":"owner@example.invalid"}})).unwrap();
    let owner = dir.path().join("owner.json");
    fs::write(&owner, serde_json::to_vec(&hub.owner_access).unwrap()).unwrap();
    assert_eq!(
        installed_tunnel(
            &hub.tunnel_id,
            &hub.ssh_hostname,
            &hub.access_team,
            &hub.access_aud,
            &owner,
            &dir.path().join("config.yml")
        )
        .unwrap()
        .as_bytes(),
        veg_common::tunnel::from_hub(&hub).as_bytes()
    );
}

#[test]
fn boot_policy_normalizes_old_hub_before_workspace_validation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let hub = root.join("etc/ssh/sshd_config.d/00-vegetableos-hub.conf");
    fs::create_dir_all(hub.parent().unwrap()).unwrap();
    let legacy = include_str!("../../tests/sshd-root-legacy.txt");
    for owner in [None, Some("devuser")] {
        fs::write(
            &hub,
            SSH.replace(
                "AuthorizedKeysFile .ssh/authorized_keys",
                "AuthorizedKeysFile /root/.ssh/authorized_keys",
            )
            .replace("AllowUsers root veg-jump owner", "AllowUsers root veg-jump")
                + "PermitRootLogin prohibit-password\n",
        )
        .unwrap();
        if let Some(name) = owner {
            fs::create_dir_all(root.join("etc/vegetableos")).unwrap();
            fs::write(root.join(veg_common::owner_user::MARKER), name).unwrap();
            fs::write(
                root.join("etc/passwd"),
                "devuser:x:1000:1000::/var/home/devuser:/usr/bin/fish\n",
            )
            .unwrap();
            fs::create_dir_all(root.join("var/home/devuser/.ssh")).unwrap();
            fs::write(
                root.join("var/home/devuser/.ssh/authorized_keys"),
                "ssh-ed25519 test\n",
            )
            .unwrap();
        }
        veg_common::owner_user::configure_ssh(root, &mut |_, _| Ok(())).unwrap();
        let policy = fs::read_to_string(&hub).unwrap();
        assert!(!policy.contains("PermitRootLogin"));
        assert!(policy.contains("AuthorizedKeysFile .ssh/authorized_keys"));
        let allow = policy
            .lines()
            .find_map(|l| l.strip_prefix("AllowUsers "))
            .unwrap();
        assert_eq!(
            allow,
            if owner.is_some() {
                "devuser veg-jump"
            } else {
                "root veg-jump owner"
            }
        );
        // Apply the emitted directives to the captured pre-PR sshd -T fixture.
        let mut effective = legacy
            .lines()
            .filter(|l| {
                !l.to_ascii_lowercase().starts_with("allowusers ")
                    && !l.to_ascii_lowercase().starts_with("permitrootlogin ")
                    && !l.to_ascii_lowercase().starts_with("authorizedkeysfile ")
            })
            .collect::<Vec<_>>()
            .join("\n");
        effective.push_str("\nAuthorizedKeysFile .ssh/authorized_keys\n");
        for name in allow.split_whitespace() {
            effective.push_str("AllowUsers ");
            effective.push_str(name);
            effective.push('\n');
        }
        effective.push_str(if owner.is_some() {
            "PermitRootLogin no\n"
        } else {
            "PermitRootLogin prohibit-password\n"
        });
        check_effective_at(&effective, root).unwrap();
        assert!(check_effective_at(&(effective.clone() + "AllowUsers intruder\n"), root).is_err());
    }
}

#[test]
fn bootstrap_pre_write_errors_restart_only_without_deferral() {
    for defer in [false, true] {
        for stop_fails in [false, true] {
            let mut calls = Vec::new();
            let error = with_ssh_restart(
                defer,
                |_, args| {
                    calls.push(args[0].to_owned());
                    if stop_fails && args[0] == "stop" {
                        Err("stop failed".into())
                    } else {
                        Ok(String::new())
                    }
                },
                |_| Err("missing keys".into()),
                |_| panic!("no configuration to validate"),
            )
            .unwrap_err();
            assert_eq!(
                error,
                if stop_fails {
                    "stop failed"
                } else {
                    "missing keys"
                }
            );
            assert_eq!(
                calls,
                if defer {
                    vec!["stop"]
                } else {
                    vec!["stop", "start"]
                }
            );
        }
    }
}

// A failed write skips the candidate check and goes straight to rollback.
fn expected_check(validations: usize, failure: &str) -> SshCheck {
    if validations == 1 && failure != "partial" {
        SshCheck::Candidate
    } else {
        SshCheck::Restored { pre_hub: false }
    }
}

#[test]
fn existing_hub_policy_is_not_pre_hub() {
    let dir = tempfile::tempdir().unwrap();
    let hub = dir.path().join("00-vegetableos-hub.conf");
    fs::write(&hub, "AllowUsers root veg-jump owner\n").unwrap();
    let mut snapshots = FileSnapshots {
        check_path: |_| Ok(()),
        hub_policy: hub.clone(),
        ..FileSnapshots::default()
    };
    snapshots.capture(&hub).unwrap();
    assert!(!snapshots.restored_pre_hub());
    fs::remove_file(&hub).unwrap();
    let mut absent = FileSnapshots {
        check_path: |_| Ok(()),
        hub_policy: hub.clone(),
        ..FileSnapshots::default()
    };
    absent.capture(&hub).unwrap();
    assert!(absent.restored_pre_hub());
}

#[test]
fn bootstrap_validation_failure_rolls_back_before_restart() {
    use std::cell::RefCell;
    // Only trust ancestry is substituted; real snapshot and atomic restore run on fixtures.
    for failure in [
        "policy", "command", "syntax", "rollback", "restored", "partial", "none",
    ] {
        for defer in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("policy.conf");
            let created = dir.path().join("new.conf");
            fs::write(&path, "previous").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
            let events = RefCell::new(Vec::new());
            let mut validations = 0;
            let result = with_ssh_restart(
                defer,
                |program, args| {
                    events.borrow_mut().push(if program == "restorecon" {
                        "restorecon".into()
                    } else {
                        args[0].to_owned()
                    });
                    if args[0] == "start" {
                        assert_eq!(
                            fs::read_to_string(&path).unwrap(),
                            if failure == "none" {
                                "candidate"
                            } else {
                                "previous"
                            }
                        );
                    }
                    Ok(String::new())
                },
                |snapshots| {
                    snapshots.check_path = |_| Ok(());
                    snapshots.write(&path, "staged", 0o600)?;
                    snapshots.write(&path, "candidate", 0o600)?; // Keep the first snapshot.
                    snapshots.write(&created, "new", 0o600)?;
                    if failure == "partial" {
                        return Err("partial write failed".into());
                    }
                    Ok(())
                },
                |check| {
                    validations += 1;
                    events.borrow_mut().push("validate".into());
                    assert_eq!(check, expected_check(validations, failure));
                    if failure == "none" {
                        return Ok(());
                    }
                    if validations == 1 && failure != "partial" {
                        if failure == "rollback" {
                            fs::remove_file(&path).unwrap();
                            fs::create_dir(&path).unwrap();
                        }
                        return match failure {
                            "policy" => check_effective_at(
                                &format!("PermitRootLogin prohibit-password\n{SSH}").replace(
                                    "PasswordAuthentication no",
                                    "PasswordAuthentication yes",
                                ),
                                dir.path(),
                            ),
                            "command" => check_ssh_command("unsafe command"),
                            _ => Err("sshd -t failed".into()),
                        };
                    }
                    assert_eq!(fs::read_to_string(&path).unwrap(), "previous");
                    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o640);
                    assert!(!created.exists());
                    if failure == "restored" {
                        Err("restored policy rejected".into())
                    } else {
                        Ok(())
                    }
                },
            );
            let events = events.into_inner();
            if defer {
                assert!(!events.iter().any(|s| s == "start" || s == "daemon-reload"));
            } else if ["rollback", "restored"].contains(&failure) {
                assert!(result.as_ref().unwrap_err().contains(SSH_RECOVERY));
                assert!(!events.iter().any(|s| s == "start"));
            } else if failure != "none" {
                assert!(result.is_err());
                assert!(events.ends_with(&[
                    "daemon-reload".into(),
                    "validate".into(),
                    "start".into()
                ]));
            } else {
                assert!(result.is_ok());
                assert!(events.ends_with(&["validate".into(), "start".into()]));
            }
        }
    }
}

#[test]
fn rollback_of_a_pre_hub_node_validates_restored_files_as_pre_hub() {
    let dir = tempfile::tempdir().unwrap();
    let hub = dir.path().join("00-vegetableos-hub.conf");
    let mut checks = Vec::new();
    let mut starts = 0;
    let result = with_ssh_restart(
        false,
        |_, args| {
            if args[0] == "start" {
                starts += 1;
            }
            Ok(String::new())
        },
        |snapshots| {
            snapshots.check_path = |_| Ok(());
            snapshots.hub_policy = hub.clone();
            // The hub policy did not exist before: this node was never a hub.
            snapshots.write(&hub, "AllowUsers root veg-jump owner\n", 0o600)?;
            Ok(())
        },
        |check| {
            checks.push(check);
            match check {
                SshCheck::Candidate => Err("stray ExecStart drop-in".into()),
                // Hub-only checks would reject the original non-hub files; they are not run.
                SshCheck::Restored { pre_hub } => {
                    assert!(pre_hub);
                    Ok(())
                }
            }
        },
    );
    assert!(result.is_err());
    assert!(!hub.exists(), "the created hub policy is removed");
    assert_eq!(
        checks,
        vec![SshCheck::Candidate, SshCheck::Restored { pre_hub: true }]
    );
    assert_eq!(starts, 1, "sshd starts on the restored pre-hub config");
}
