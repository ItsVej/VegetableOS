//! Containerized S1–S8 installer regression suite.
use super::{SUITE_IMAGE, execute};
use std::{fs, path::Path, process::Command};

fn command(root: &Path, out: &Path, iso: &Path, owner: &str) -> Command {
    let mut command = Command::new("docker");
    command
        .args([
            "run",
            "--rm",
            "--init",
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

pub fn run(args: &[String]) -> Result<(), String> {
    if args == ["--help"] || args == ["-h"] {
        println!(
            "usage: cargo xtask itest installer [--iso <path>]\nOutputs: target/itest/installer/ (scratch disks removed on exit)"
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
    super::directory(&root.join("target/image"), &root)?;
    let iso = match iso {
        Some(iso) => iso,
        None => super::iso_path(&root, args)?,
    };
    super::build_suite(&root)?;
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
                "usage: cargo xtask itest installer [--iso <path>]"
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
