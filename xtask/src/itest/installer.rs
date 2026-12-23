//! Containerized S1–S20c installer regression suite.
use super::{SUITE_IMAGE, execute};
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn command(root: &Path, out: &Path, iso: &Path, owner: &str) -> Command {
    let mut command = Command::new("docker");
    command
        .args([
            "run",
            "--rm",
            "--init",
            "--network",
            "none",
            "--env",
            "TINI_KILL_PROCESS_GROUP=1",
            "--privileged",
            "--device",
            "/dev/kvm",
            "--mount",
        ])
        .arg(format!("type=bind,src={},dst=/work", out.display()))
        .arg("--mount")
        .arg(format!(
            "type=bind,src={},dst=/suite,readonly",
            root.join("xtask/itest/installer").display()
        ))
        .arg("--mount")
        .arg(format!(
            "type=bind,src={},dst=/iso/installer.iso,readonly",
            iso.display()
        ))
        .arg("--env")
        .arg(format!("OWNER={owner}"))
        .args([SUITE_IMAGE, "bash", "/suite/run.sh", "/work"]);
    command
}

// Test media only: normal config goes through the CLI; malformed media bypasses
// its schema validation using exactly the FAT writer used by the product.
fn personal_media(root: &Path, out: &Path, iso: &Path) -> Result<(), String> {
    use std::io::Write;
    execute(
        Command::new("docker")
            .args(["run", "--rm", "--network", "none"])
            .args([
                "--env",
                &format!(
                    "OWNER={}:{}",
                    super::output(Command::new("id").arg("-u"))?,
                    super::output(Command::new("id").arg("-g"))?
                ),
            ])
            .arg("--mount")
            .arg(format!("type=bind,src={},dst=/work", out.display()))
            .arg("--mount")
            .arg(format!(
                "type=bind,src={},dst=/suite,readonly",
                root.join("xtask/itest/installer").display()
            ))
            .args([SUITE_IMAGE, "bash", "/suite/prepare-personal.sh"]),
    )?;
    let cli = |config: &str, output: &str| {
        let mut c = Command::new("cargo");
        c.current_dir(root)
            .args([
                "run",
                "--locked",
                "-p",
                "veg-cli",
                "--",
                "iso",
                "personalize",
                "--iso",
            ])
            .arg(iso)
            .arg("--config")
            .arg(out.join(config))
            .arg("--out")
            .arg(out.join(output));
        c
    };
    execute(&mut cli("s9-config.toml", "s9-personal.iso"))?;
    execute(&mut cli("s12-config.toml", "s12-personal.iso"))?;
    fs::copy(root.join("target/debug/veg"), out.join("veg-cli")).map_err(|e| e.to_string())?;
    let refused = cli("s10-no-wipe.toml", "s10-refused.iso")
        .output()
        .map_err(|e| e.to_string())?;
    fs::write(out.join("s10-cli.log"), &refused.stderr).map_err(|e| e.to_string())?;
    if refused.status.success()
        || out.join("s10-refused.iso").exists()
        || !String::from_utf8_lossy(&refused.stderr).contains("invalid vegos.toml syntax or schema")
    {
        return Err("S10: CLI did not reject missing wipe consent".into());
    }
    let mut generic = fs::File::open(iso).map_err(|e| e.to_string())?;
    let partition = veg_common::media::locate(&mut generic)?;
    fs::write(
        out.join("s9-config-extent.txt"),
        format!("{} {}\n", partition.offset / 512, partition.size / 512),
    )
    .map_err(|e| e.to_string())?;
    for name in ["s10-no-wipe", "s10-usb"] {
        let text =
            fs::read_to_string(out.join(format!("{name}.toml"))).map_err(|e| e.to_string())?;
        let bytes = veg_common::media::fat::image(&text)?;
        // Deliberately no InstallConfig::parse here: the live installer must
        // reject an invalid config carried by otherwise valid GPT/FAT media.
        let mut fat =
            fs::File::create(out.join(format!("{name}.fat"))).map_err(|e| e.to_string())?;
        fat.write_all(&bytes).map_err(|e| e.to_string())?;
        fat.sync_all().map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    if args == ["--help"] || args == ["-h"] {
        println!(
            "usage: cargo xtask itest installer [--iso <path>|--dry-run]\nOutputs: target/itest/installer/ (scratch removed on success; retained on failure)"
        );
        return Ok(());
    }
    if args == ["--dry-run"] {
        println!(
            "Installer suite S1–S20c: S18b installs on a 120 GB disk with a 44 GiB root and a pool; S20-reinstall-existing-pool, S20b-reinstall-largest-wipe and S20c-reinstall-rule-wipe reinstall S18 with serial, largest+wipe and rule+wipe targets; assert live boot and zram swap with fstab-generator masked; prove old pool signatures are gone and installed lvm.conf has no live override; then reboot again to prove thin pool auto-activation. Bench Docker/KVM required; no VM started."
        );
        return Ok(());
    }
    super::validate_iso_args(args)?;
    let root = super::workspace()?;
    // Validate an explicit input before creating output directories or taking locks.
    let iso = if args.is_empty() {
        None
    } else {
        Some(super::iso_path(&root, args)?)
    };
    let out = super::directory(&root.join("target/itest/installer"), &root)?;
    let _lock = super::lock(&out)?;
    // An interrupted run must not leave the previous one's result.
    let record = out.join("result.json");
    if record.exists() {
        fs::remove_file(&record).map_err(|e| e.to_string())?;
    }
    super::directory(&root.join("target/image"), &root)?;
    let iso = match iso {
        Some(iso) => iso,
        None => super::iso_path(&root, args)?,
    };
    let input = fs::File::open(&iso).map_err(|e| e.to_string())?;
    let mut run = json!({
        "drill": "installer",
        "iso": veg_common::release::checksum(input)?.1,
        "commit": super::commit(&root)?,
        "started": super::output(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))?,
    });
    // S12b/d are Phase 1 primitives, independent of the Phase 8 join protocol.
    let primitives = Command::new("cargo")
        .current_dir(&root)
        .args([
            "test",
            "--locked",
            "-p",
            "veg-node",
            "--test",
            "fleet",
            "--",
            "--nocapture",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let mut log = primitives.stdout;
    log.extend(primitives.stderr);
    fs::write(out.join("s12-primitives.log"), &log).map_err(|e| e.to_string())?;
    if !primitives.status.success() {
        return Err("S12b/S12d fleet primitive integration tests failed".into());
    }
    super::build_suite(&root)?;
    personal_media(&root, &out, &iso)?;
    execute(Command::new("docker").current_dir(&root).args([
        "build",
        "-f",
        "xtask/itest/installer/Containerfile.B",
        "-t",
        "vegetableos-itest-b:unrechunked",
        ".",
    ]))?;
    execute(Command::new("bash").current_dir(&root).args([
        "image/rechunk.sh",
        "vegetableos-itest-b:unrechunked",
        "vegetableos-itest-b:tested",
    ]))?;
    execute(
        Command::new("docker")
            .args(["save", "-o"])
            .arg(out.join("image-b.tar"))
            .arg("vegetableos-itest-b:tested"),
    )?;
    fs::write(
        out.join(".installer-output"),
        root.to_string_lossy().as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    let owner = format!(
        "{}:{}",
        super::output(Command::new("id").arg("-u"))?,
        super::output(Command::new("id").arg("-g"))?
    );
    let result = execute(&mut command(&root, &out, &iso, &owner));
    println!("Installer results and logs: {}", out.display());
    run["result"] = if result.is_ok() { "pass" } else { "fail" }.into();
    fs::write(record, format!("{run:#}\n")).map_err(|e| e.to_string())?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_arguments_fail_before_workspace_or_output_setup() {
        for args in [
            vec!["--bad"],
            vec!["--iso"],
            vec!["--iso", ""],
            vec!["extra"],
        ] {
            let args = args.into_iter().map(String::from).collect::<Vec<_>>();
            assert_eq!(
                run(&args).unwrap_err(),
                "usage: cargo xtask itest installer [--iso <path>|--dry-run]"
            );
        }
    }
    #[test]
    fn suite_is_privileged_but_mounts_only_output_and_readonly_inputs() {
        let cmd = command(
            Path::new("/repo"),
            Path::new("/repo/target/itest/installer"),
            Path::new("/repo/target/iso.iso"),
            "1000:1000",
        );
        assert_eq!(cmd.get_program(), "docker");
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--rm",
                "--init",
                "--network",
                "none",
                "--env",
                "TINI_KILL_PROCESS_GROUP=1",
                "--privileged",
                "--device",
                "/dev/kvm",
                "--mount",
                "type=bind,src=/repo/target/itest/installer,dst=/work",
                "--mount",
                "type=bind,src=/repo/xtask/itest/installer,dst=/suite,readonly",
                "--mount",
                "type=bind,src=/repo/target/iso.iso,dst=/iso/installer.iso,readonly",
                "--env",
                "OWNER=1000:1000",
                SUITE_IMAGE,
                "bash",
                "/suite/run.sh",
                "/work",
            ]
        );
    }
}
