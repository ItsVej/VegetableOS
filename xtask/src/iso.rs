//! Build the generic UEFI live installer using Docker only.

use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

const BUILDER: &str =
    "fedora:45@sha256:a7d72ba2745b100a3351087472e5ee7b2450af7cf331e7673007e3817612839c";
const BUILD_SCRIPT: &str = include_str!("../../image/build-live-iso.sh");
const USAGE: &str = "usage: cargo xtask iso [--image <image>] [--out <directory>]";

fn options(args: &[String]) -> Result<(&str, &str), String> {
    let (mut image, mut out) = (None, None);
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err(USAGE.into());
        };
        if value.is_empty() || value.starts_with('-') {
            return Err(USAGE.into());
        }
        match flag.as_str() {
            "--image" if image.is_none() => image = Some(value.as_str()),
            "--out" if out.is_none() => out = Some(value.as_str()),
            _ => return Err(USAGE.into()),
        }
    }
    Ok((image.unwrap_or("veg:dev"), out.unwrap_or("target/iso")))
}

fn commands(image: &str, out: &Path, owner: &str) -> [Command; 3] {
    let mut save = Command::new("docker");
    save.args(["save", "--output"])
        .arg(out.join("source-image.tar"))
        .arg(image);
    let mut create = Command::new("docker");
    create.args(["create", image]);
    let mut build = Command::new("docker");
    build
        .args(["run", "--rm", "--privileged", "--mount"])
        .arg(format!("type=bind,src={},dst=/output", out.display()))
        .args([
            "--entrypoint",
            "/bin/sh",
            BUILDER,
            "-c",
            BUILD_SCRIPT,
            "sh",
            owner,
        ]);
    [save, create, build]
}

fn execute(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| format!("{command:?}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed with {status}"))
    }
}

fn output(command: &mut Command) -> Result<String, String> {
    let result = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    String::from_utf8(result.stdout)
        .map(|s| s.trim().into())
        .map_err(|e| e.to_string())
}

fn id(flag: &str) -> Result<String, String> {
    let value = output(Command::new("id").arg(flag))?;
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid id {flag} output"));
    }
    Ok(value)
}

/// Resolve `--out` against the workspace root and require it to stay inside `target/`,
/// without touching the filesystem (the privileged builder writes and chowns inside it).
fn resolve_out(root: &Path, out: &str) -> Result<PathBuf, String> {
    let requested = root.join(out);
    let escapes = requested
        .components()
        .any(|c| matches!(c, Component::ParentDir));
    // Docker --mount uses commas as delimiters; reject before anything is created.
    if out.contains(',') {
        return Err("ISO output path cannot contain a comma".into());
    }
    if escapes || !requested.starts_with(root.join("target")) {
        return Err(format!(
            "ISO output must be inside {}",
            root.join("target").display()
        ));
    }
    Ok(requested)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let (image, out) = options(args)?;
    let root = super::image::workspace_root();
    let requested = resolve_out(&root, out)?;
    fs::create_dir_all(&requested).map_err(|e| e.to_string())?;
    let out = fs::canonicalize(&requested).map_err(|e| e.to_string())?;
    // Re-check after resolving symlinks.
    let target = fs::canonicalize(root.join("target")).map_err(|e| e.to_string())?;
    if !out.starts_with(&target) {
        return Err(format!("ISO output must be inside {}", target.display()));
    }
    if image.starts_with("ghcr.io/itsvej/vegetableos@sha256:") {
        let digest = image.trim_start_matches("ghcr.io/itsvej/vegetableos@sha256:");
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid image digest".into());
        }
        execute(Command::new("docker").args(["pull", image]))?;
    } else {
        super::image::run(&["--tag".into(), image.into()])?;
    }
    let owner = format!("{}:{}", id("-u")?, id("-g")?);
    let [mut save, mut create, mut build] = commands(image, &out, &owner);
    execute(&mut save)?;
    let container = output(&mut create)?;
    if container.len() != 64 || !container.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("docker create returned an invalid container ID".into());
    }
    let exported = execute(
        Command::new("docker")
            .args(["export", "--output"])
            .arg(out.join("rootfs.tar"))
            .arg(&container),
    );
    // Always clean up precisely the stopped container created by this invocation.
    let removed = execute(Command::new("docker").args(["rm", &container]));
    exported?;
    removed?;
    execute(&mut build)?;
    println!(
        "Generic UEFI ISO: {}",
        out.join("vegetableos-live.iso").display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_options() {
        assert_eq!(options(&[]), Ok(("veg:dev", "target/iso")));
        let args = ["--out", "target/custom iso", "--image", "veg:test"].map(String::from);
        assert_eq!(options(&args), Ok(("veg:test", "target/custom iso")));
        for args in [
            vec!["--image"],
            vec!["--out", ""],
            vec!["--image", "--bad"],
            vec!["--bad", "value"],
            vec!["--out", "a", "--out", "b"],
        ] {
            assert!(options(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
    }

    #[test]
    fn output_must_stay_inside_target_without_side_effects() {
        let root = Path::new("/nonexistent-workspace");
        assert_eq!(resolve_out(root, "target/iso"), Ok(root.join("target/iso")));
        assert!(resolve_out(root, "/tmp/x").is_err());
        assert!(resolve_out(root, "target/../x").is_err());
        assert!(resolve_out(root, "x/target").is_err());
        assert!(resolve_out(root, "target/a,b").is_err());
        assert!(!Path::new("/nonexistent-workspace").exists());
    }

    #[test]
    fn docker_arguments() {
        let [save, create, build] = commands(
            "veg:test",
            Path::new("/repo/target/custom iso"),
            "1000:1000",
        );
        assert_eq!(save.get_program(), "docker");
        assert_eq!(
            save.get_args().collect::<Vec<_>>(),
            [
                "save",
                "--output",
                "/repo/target/custom iso/source-image.tar",
                "veg:test"
            ]
        );
        assert_eq!(
            create.get_args().collect::<Vec<_>>(),
            ["create", "veg:test"]
        );
        assert_eq!(build.get_program(), "docker");
        assert_eq!(
            build.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--rm",
                "--privileged",
                "--mount",
                "type=bind,src=/repo/target/custom iso,dst=/output",
                "--entrypoint",
                "/bin/sh",
                BUILDER,
                "-c",
                BUILD_SCRIPT,
                "sh",
                "1000:1000",
            ]
        );
    }
}
