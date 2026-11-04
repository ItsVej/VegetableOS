//! Explicit, slow integration tests. Never included in the local check gate.
pub mod containment2;
pub mod drills;
pub mod installer;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const SUITE_IMAGE: &str = "vegetableos-itest:t14";
const USAGE: &str = "usage: cargo xtask itest <drills-all [--hermetic|--dry-run]|multinode [--hermetic]|adoption-spoofing [--hermetic]|installer [--iso <path>|--dry-run]|smoke|pool|template|workspace|worktree|guest-mcp|restore|containment-1|containment-2|egress|owner-plane|t3-access|monitoring|operator|changeset|recipe-codex|recipe-rakazo|runner-escape [--dry-run]|garm [--dry-run]>\n  installer  Build the ISO (or use --iso), then run S1–S20c in Docker/KVM\n  template   Boot the pinned Ubuntu workspace with no NIC and check its inventory\n  workspace  Check workspace lifecycle and isolation in a disposable dev VM\n  worktree   Check btrfs worktrees and cache relocation in a disposable workspace\n  containment-1  Prove root guest containment with live controls and wire counters\n  restore    Check paired snapshots, restore barriers and interrupted capture recovery\n  pool       Check dedicated LVM-thin provisioning and admission in a disposable dev VM\n  smoke      Check dev VM SSH and nested /dev/kvm (devvm up first)";

#[allow(clippy::too_many_lines)] // Closed suite dispatch stays in one match.
pub fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("drills-disk") if args.len() == 1 => super::devvm::offline_test("drills-disk"),
        Some("drills-restore") if args.len() == 1 => super::devvm::offline_test("drills-restore"),
        Some("drills-hub") if args.len() == 1 => super::devvm::offline_test("drills-hub"),
        Some("drills-stopped") if args.len() == 1 => super::devvm::offline_test("drills-stopped"),
        Some("fleet-update") if args.len() == 2 && args[1] == "--hermetic" => {
            for package in ["veg-common", "veg-node", "veg-hub"] {
                execute(Command::new("cargo").args(["test", "-p", package, "fleet_update", "--locked", "--features", "veg-common/authz"]))?;
            }
            execute(Command::new("cargo").args(["test", "-p", "veg-hub", "fleet_mcp", "--locked"]))
        }
        Some("vej-shadow") if args.len() == 1 => {
            for package in ["veg-common", "veg-vej"] {
                execute(Command::new("cargo").args(["test", "-p", package, "vej_shadow", "--all-features", "--locked", "--offline"]))?;
            }
            Ok(())
        },
        Some("drills-all") => drills::run(&args[1..]),
        Some("multinode") if args.len() == 2 && args[1] == "--hermetic" => {
            execute(Command::new("cargo").args(["test", "-p", "veg-hub", "multinode", "--locked"]))?;
            execute(Command::new("cargo").args(["test", "-p", "veg-node", "activation", "--locked"]))
        }
        Some("multinode") => Err("Live multinode requires two installed nodes; see docs/testing/multinode.md. Use --hermetic for the two-node transport and credential suite.".into()),
        None | Some("help" | "--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        Some("operator") if args.len() == 1 => super::devvm::offline_test("operator"),
        Some("operator") if args.len() == 2 && args[1] == "--dry-run" => execute(
            Command::new("python3")
                .arg(super::image::workspace_root().join("recipes/opencode-operator/bench.py"))
                .args(&args[1..]),
        ),
        Some("adoption-spoofing") if args.len()==2 && args[1]=="--hermetic" => {
            // The full hub adoption module includes round-1 route, expiry and console regressions.
            for (package,filter) in [("veg-hub","adopt::tests"),("veg-node","adopt"),("veg-common","concurrent_adopters")] {
                let mut command = Command::new("cargo");
                command.args(["test","-p",package,filter,"--locked"]);
                if package == "veg-common" { command.args(["--features","authz"]); }
                execute(&mut command)?;
            }
            Ok(())
        }
        Some("adoption-spoofing") if args.len()==1 => {
            Err("Live adoption-spoofing requires installed nodes and a physical console/passkey; see docs/testing/adoption-spoofing.md. Use --hermetic for the executable protocol suite.".into())
        }
        Some("garm") if args.len() == 2 && args[1] == "--dry-run" => {
            execute(Command::new("cargo").args([
                "test", "-p", "veg-node", "--bin", "veg-node", "runner", "--locked",
            ]))?;
            execute(Command::new("cargo").args([
                "test", "-p", "veg-node", "--bin", "veg-node", "garm", "--locked",
            ]))?;
            execute(
                Command::new("python3")
                    .arg(super::image::workspace_root().join("deploy/garm/test_provider.py")),
            )
        }
        Some("garm") if args.len() == 1 => execute(
            Command::new("python3")
                .arg(super::image::workspace_root().join("deploy/garm/bench.py")),
        ),
        Some("runner-escape") => {
            let mut command = Command::new("python3");
            command.arg(super::image::workspace_root().join("templates/runner/bench.py"));
            command.args(&args[1..]);
            execute(&mut command)
        }
        Some("recipe-rakazo") if args.len() == 1 || (args.len() == 2 && args[1] == "--dry-run") => {
            let mut command = Command::new("python3");
            command
                .arg(super::image::workspace_root().join("recipes/rakazo/bench.py"))
                .args(&args[1..]);
            execute(&mut command)
        }
        Some("recipe-codex") if args.len() == 2 && args[1] == "--dry-run" => {
            println!(
                "IT recipe codex: fresh disposable node and workspace; verify catalog SHA-256; offline install; assert Codex 0.166.0, launcher refusals and unchanged production egress policy; run egress controls. Requires current ISO, template artifacts and staged recipe. No Incus or VM started."
            );
            Ok(())
        }
        Some("recipe-codex") if args.len() == 1 => super::devvm::offline_test("recipe-codex"),
        Some("changeset") if args.len() == 2 && args[1] == "--dry-run" => {
            execute(
                Command::new("bash")
                    .arg("-n")
                    .arg(super::image::workspace_root().join("xtask/itest/changeset.sh")),
            )?;
            println!("{}", include_str!("../../docs/testing/changeset.md"));
            Ok(())
        }
        Some("changeset") if args.len() == 1 => super::devvm::offline_test("changeset"),
        Some("containment-2") => containment2::run(&args[1..]),
        Some("monitoring") if args.len() == 1 => {
            println!("{}", include_str!("../../docs/testing/monitoring.md"));
            Err("monitoring is a bench-only outline, not an executed integration test".into())
        }
        Some("installer") => installer::run(&args[1..]),
        Some("smoke") if args.len() == 1 => super::devvm::smoke(),
        Some("owner-plane") if args.len() == 1 => super::devvm::owner_plane_test(),
        Some("t3-access") if args.len() == 1 => super::devvm::t3_access_test(),
        Some("egress") if args.len() == 1 => super::devvm::egress_test(),
        Some("containment-1") if args.len() == 1 => super::devvm::containment_test(),
        Some("restore") if args.len() == 1 => super::devvm::restore_test(),
        Some("guest-mcp") if args.len() == 1 => super::devvm::guest_mcp_test(),
        Some("worktree") if args.len() == 1 => super::devvm::worktree_test(),
        Some("workspace") if args.len() == 1 => super::devvm::workspace_test(),
        Some("pool") if args.len() == 1 => super::devvm::pool_test(),
        Some("template") if args.len() == 1 => super::template::test(),
        _ => Err(USAGE.into()),
    }
}

pub fn execute(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| format!("{command:?}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?}: {status}"))
    }
}

pub fn output(command: &mut Command) -> Result<String, String> {
    let result = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    String::from_utf8(result.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|e| e.to_string())
}

pub fn agent_root() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is unset")?;
    fs::canonicalize(PathBuf::from(home).join("Projects/_agent-work")).map_err(|e| e.to_string())
}

/// Reject symlinks before creating anything, including a target/ link to elsewhere.
pub fn directory(path: &Path, allowed: &Path) -> Result<PathBuf, String> {
    if !path.starts_with(allowed) || path == allowed || path.to_string_lossy().contains(',') {
        return Err(format!("output must be below {}", allowed.display()));
    }
    let suffix = path.strip_prefix(allowed).map_err(|e| e.to_string())?;
    let mut cursor = allowed.to_path_buf();
    for part in suffix.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return Err("unsafe output path".into());
        }
        cursor.push(part);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if !meta.is_dir() || meta.is_symlink() => {
                return Err(format!("unsafe output directory: {}", cursor.display()));
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    if path.is_dir() {
        reject_symlinks(path)?;
    }
    fs::create_dir_all(path).map_err(|e| e.to_string())?;
    fs::canonicalize(path).map_err(|e| e.to_string())
}

fn reject_symlinks(path: &Path) -> Result<(), String> {
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            return Err(format!(
                "symlink in bench output: {}",
                entry.path().display()
            ));
        }
        if kind.is_dir() {
            reject_symlinks(&entry.path())?;
        }
    }
    Ok(())
}

pub fn workspace() -> Result<PathBuf, String> {
    workspace_path(&super::image::workspace_root(), &agent_root()?)
}

fn workspace_path(path: &Path, agent: &Path) -> Result<PathBuf, String> {
    let root = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !root.starts_with(agent) || root.to_string_lossy().contains(',') {
        return Err(
            "bench tooling requires a workspace under ~/Projects/_agent-work (no commas)".into(),
        );
    }
    Ok(root)
}

pub fn build_suite(root: &Path) -> Result<(), String> {
    execute(Command::new("docker").current_dir(root).args([
        "build",
        "-t",
        SUITE_IMAGE,
        "-f",
        "xtask/itest/installer/Dockerfile",
        "xtask/itest/installer",
    ]))
}

pub fn iso_path(root: &Path, args: &[String]) -> Result<PathBuf, String> {
    iso_path_in(root, args, &agent_root()?)
}

fn iso_path_in(root: &Path, args: &[String], agent: &Path) -> Result<PathBuf, String> {
    let path = match args {
        [] => {
            directory(&root.join("target/iso"), root)?;
            directory(&root.join("target/image"), root)?;
            super::iso::run(&[])?;
            root.join("target/iso/vegetableos-live.iso")
        }
        [flag, value] if flag == "--iso" && !value.is_empty() => root.join(value),
        _ => return Err("usage: cargo xtask itest installer [--iso <path>|--dry-run]".into()),
    };
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !path.starts_with(agent) || !path.is_file() || path.to_string_lossy().contains(',') {
        return Err("ISO must be a file below ~/Projects/_agent-work (no commas)".into());
    }
    Ok(path)
}

pub fn validate_iso_args(args: &[String]) -> Result<(), String> {
    if args.is_empty() || matches!(args, [flag, value] if flag == "--iso" && !value.is_empty()) {
        Ok(())
    } else {
        Err("usage: cargo xtask itest installer [--iso <path>|--dry-run]".into())
    }
}

pub fn lock(directory: &Path) -> Result<fs::File, String> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join(".lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|e| format!("{} is already in use: {e}", directory.display()))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(parent: &Path, name: &str) -> Self {
            fs::create_dir_all(parent).expect("fixture parent");
            let path = parent.join(format!("xtask-{name}-test-{}", std::process::id()));
            fs::create_dir(&path).expect("test directory");
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rejects_symlinked_output_and_files() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new(
            &super::super::image::workspace_root().join("target"),
            "path",
        );
        let root = &fixture.0;
        symlink("/tmp", root.join("escape")).expect("symlink fixture");
        assert!(directory(&root.join("escape/sub"), root).is_err());
        assert!(directory(&root.join("escape"), root).is_err());
        fs::create_dir(root.join("out")).expect("output fixture");
        symlink("/tmp/outside", root.join("out/file")).expect("file symlink fixture");
        assert!(directory(&root.join("out"), root).is_err());
    }

    #[test]
    fn workspace_rejects_commas() {
        let fixture = Fixture::new(
            &super::super::image::workspace_root().join("target"),
            "workspace",
        );
        let agent = fs::canonicalize(&fixture.0).unwrap();
        assert_eq!(workspace_path(&fixture.0, &agent), Ok(agent.clone()));
        let comma = fixture.0.join("a,b");
        fs::create_dir(&comma).unwrap();
        assert!(
            workspace_path(&comma, &agent)
                .unwrap_err()
                .contains("no commas")
        );
        let outside = Fixture::new(&std::env::temp_dir(), "outside-workspace");
        assert!(
            workspace_path(&outside.0, &agent)
                .unwrap_err()
                .contains("_agent-work")
        );
    }

    #[test]
    fn iso_resolves_from_root_and_rejects_commas_and_outside_agent_work() {
        let fixture = Fixture::new(&super::super::image::workspace_root().join("target"), "iso");
        fs::write(fixture.0.join("ok.iso"), []).unwrap();
        fs::write(fixture.0.join("a,b.iso"), []).unwrap();
        let agent = fs::canonicalize(&fixture.0).unwrap();
        assert_eq!(
            iso_path_in(&fixture.0, &["--iso".into(), "ok.iso".into()], &agent),
            Ok(agent.join("ok.iso"))
        );
        assert!(
            iso_path_in(&fixture.0, &["--iso".into(), "a,b.iso".into()], &agent)
                .unwrap_err()
                .contains("no commas")
        );
        let outside = Fixture::new(&std::env::temp_dir(), "outside-iso");
        let path = outside.0.join("outside.iso");
        fs::write(&path, []).unwrap();
        assert!(
            iso_path_in(
                &fixture.0,
                &["--iso".into(), path.to_string_lossy().into_owned()],
                &agent
            )
            .unwrap_err()
            .contains("below ~/Projects/_agent-work")
        );
    }

    #[test]
    fn rejects_unsafe_paths_without_writes() {
        let root = Path::new("/nonexistent-t14");
        for bad in [
            "/tmp/escape",
            "/nonexistent-t14/../escape",
            "/nonexistent-t14/a,b",
            "/nonexistent-t14",
        ] {
            assert!(directory(Path::new(bad), root).is_err());
        }
        assert!(!root.exists());
    }
}

#[cfg(test)]
mod tenant_template_tests {
    #[test]
    fn generated_agent_instructions_and_registrations() {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../templates/ubuntu-26.04/test-agents-md.py");
        assert!(
            std::process::Command::new("python3")
                .arg(script)
                .status()
                .unwrap()
                .success()
        );
    }
}
