#![allow(clippy::unwrap_used)]
//! Every CLI probe runs with an isolated HOME and fake tools, never owner SSH files.
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

fn tool(dir: &std::path::Path, name: &str, script: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
#[allow(clippy::too_many_lines)] // One isolated HOME exercises the full setup/retry lifecycle.
fn portable_output_and_write_preserve_lan_route_in_temporary_home() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    let ssh_dir = home.path().join(".ssh");
    fs::create_dir(&bin).unwrap();
    fs::create_dir(&ssh_dir).unwrap();
    tool(
        &bin,
        "ssh",
        "case \"$*\" in -G*) echo 'hostname test';; *veg-node*) echo '{\"version\":1,\"address\":\"10.231.2.3\",\"host_keys\":[\"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\"]}';; *) exit 1;; esac",
    );
    tool(&bin, "cloudflared", "[ \"$1\" = --version ]");
    tool(&bin, "curl", "exit 1");
    let fleet = "00000000-0000-0000-0000-000000000001";
    let route = format!(
        "# BEGIN VegetableOS hub {fleet}\nHost veg-hub-{fleet}\n    HostName 192.168.1.2\n    User devuser\n    ProxyCommand cloudflared access ssh --hostname ssh.example.com\n# END VegetableOS hub {fleet}\nHost personal\n    User me\n"
    );
    fs::write(ssh_dir.join("config"), &route).unwrap();
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_veg"))
            .args(["workspace", "ssh-config", "alpha"])
            .args(extra)
            .env("HOME", home.path())
            .env("PATH", &bin)
            .current_dir(home.path())
            .output()
            .unwrap()
    };
    let output = run(&[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("HostName ssh.example.com"));
    assert!(text.contains("ProxyCommand cloudflared access ssh --hostname ssh.example.com"));
    assert!(text.contains("Host veg-workspace-alpha"));
    assert!(!text.contains("Sign in"));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("cloudflared access login https://ssh.example.com")
    );
    // Fake curl fails, so runtime setup reports failure after saving the config.
    assert!(!run(&["--write"]).status.success());
    let first = fs::read_to_string(ssh_dir.join("config")).unwrap();
    assert!(first.ends_with(&route));
    assert!(first.contains("HostName 192.168.1.2"));
    assert!(!run(&["--write"]).status.success());
    assert_eq!(fs::read_to_string(ssh_dir.join("config")).unwrap(), first);
    assert_eq!(
        fs::metadata(ssh_dir.join("config"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    // A fresh computer needs no pre-existing hub alias when hub.toml is available.
    let hub = format!(
        r#"fleet_id = "{fleet}"
[cloudflare]
tunnel_id = "{fleet}"
ssh_hostname = "ssh.example.com"
access_team = "example"
access_aud = "{}"
credentials_json = '{{"AccountTag":"00000000000000000000000000000000","TunnelID":"{fleet}","TunnelSecret":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}}'
"#,
        "a".repeat(64)
    );
    fs::write(home.path().join("hub.toml"), hub).unwrap();
    let lan_route = route.replace(
        "ProxyCommand cloudflared access ssh --hostname ssh.example.com",
        "ProxyCommand none",
    );
    fs::write(ssh_dir.join("config"), &lan_route).unwrap();
    assert!(run(&["--hub-config", "hub.toml"]).status.success());
    assert!(
        !run(&["--write", "--hub-config", "hub.toml"])
            .status
            .success()
    );
    assert!(
        fs::read_to_string(ssh_dir.join("config"))
            .unwrap()
            .ends_with(&lan_route)
    );
    fs::remove_file(ssh_dir.join("config")).unwrap();
    let fresh = run(&["--hub-config", "hub.toml"]);
    assert!(
        fresh.status.success(),
        "{}",
        String::from_utf8_lossy(&fresh.stderr)
    );
    assert!(
        String::from_utf8(fresh.stdout)
            .unwrap()
            .contains("HostName ssh.example.com")
    );
    assert!(!ssh_dir.join("config").exists());
    assert!(
        !run(&["--write", "--hub-config", "hub.toml"])
            .status
            .success()
    );
    assert!(
        fs::read_to_string(ssh_dir.join("config"))
            .unwrap()
            .contains("# BEGIN VegetableOS hub")
    );
    // Pure LAN setup must also work with no secret hub block supplied.
    fs::write(ssh_dir.join("config"), &lan_route).unwrap();
    fs::remove_file(home.path().join("hub.toml")).unwrap();
    assert!(!run(&[]).status.success()); // Portable output still needs the public hostname.
    // A completed guest cache must not require any new download on rerun.
    tool(
        &bin,
        "cloudflared",
        "echo unexpected-cloudflared-probe >&2; exit 1",
    );
    tool(
        &bin,
        "ssh",
        "case \"$*\" in -G*) echo 'hostname test';; *veg-node*) echo '{\"version\":1,\"address\":\"10.231.2.3\",\"host_keys\":[\"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\"]}';; *) exit 0;; esac",
    );
    let lan = run(&["--write"]);
    assert!(
        lan.status.success(),
        "{}",
        String::from_utf8_lossy(&lan.stderr)
    );
    assert!(!String::from_utf8_lossy(&lan.stderr).contains("Install cloudflared"));
    assert!(
        fs::read_to_string(ssh_dir.join("config"))
            .unwrap()
            .ends_with(&lan_route)
    );
    assert!(
        !run(&["--uninstall", "--hub-config", "hub.toml"])
            .status
            .success()
    );
    let hosts = ssh_dir.join("vegetableos_known_hosts");
    let pinned = fs::read_to_string(&hosts).unwrap();
    assert!(pinned.starts_with("veg-workspace-alpha ssh-ed25519 "));
    assert_eq!(pinned.lines().count(), 1);
    assert!(run(&["--uninstall"]).status.success());
    assert_eq!(fs::read_to_string(&hosts).unwrap(), "");
}
