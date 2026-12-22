//! Build and lint the bootc image with Docker.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Workspace root, so `cargo xtask image` works from any subdirectory.
pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

const USAGE: &str = "usage: cargo xtask image [--tag <tag>] [--template <dir>]";
/// Default workspace template directory: artifacts.json plus the two Incus artifacts.
const TEMPLATE_DIR: &str = "target/template";

fn parse_args(args: &[String]) -> Result<(&str, &str), String> {
    let (mut tag, mut template) = ("veg:dev", TEMPLATE_DIR);
    let mut rest = args;
    while let [flag, value, tail @ ..] = rest {
        if value.is_empty() || value.starts_with('-') {
            return Err(USAGE.into());
        }
        match flag.as_str() {
            "--tag" => tag = value,
            "--template" => template = value,
            _ => return Err(USAGE.into()),
        }
        rest = tail;
    }
    if rest.is_empty() {
        Ok((tag, template))
    } else {
        Err(USAGE.into())
    }
}

/// The commit to name in the image. An image with local changes has none, so it cannot be released.
fn revision() -> Result<Option<String>, String> {
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(workspace_root())
            .args(args)
            .output()
            .map_err(|error| format!("git: {error}"))?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned());
        }
        Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
    };
    let clean = git(&["status", "--porcelain"])?.is_empty();
    clean.then(|| git(&["rev-parse", "HEAD"])).transpose()
}

fn commands(tag: &str, template: &str, revision: Option<&str>) -> [Command; 4] {
    let source = format!("{tag}-unrechunked");
    let context = format!("workspace-template={template}");
    let mut build = Command::new("docker");
    build.current_dir(workspace_root());
    build.args([
        "build",
        "-f",
        "image/Containerfile",
        "--build-context",
        &context,
        "-t",
        &source,
    ]);
    if let Some(revision) = revision {
        build.arg(format!(
            "--label=org.opencontainers.image.revision={revision}"
        ));
    }
    build.arg(".");
    let mut rechunk = Command::new("bash");
    rechunk.current_dir(workspace_root());
    rechunk.args(["image/rechunk.sh", &source, tag]);
    let mut verify = Command::new("bash");
    verify.current_dir(workspace_root());
    verify.args(["image/verify-rechunk.sh", &source, tag]);
    let mut lint = Command::new("docker");
    lint.args([
        "run",
        "--rm",
        "--pull=never",
        "--network=none",
        tag,
        "bootc",
        "container",
        "lint",
        "--fatal-warnings",
    ]);
    [build, rechunk, verify, lint]
}

pub fn run(args: &[String]) -> Result<(), String> {
    let (tag, template) = parse_args(args)?;
    if !workspace_root()
        .join(template)
        .join("artifacts.json")
        .is_file()
    {
        return Err(format!(
            "{template}/artifacts.json is missing: build the workspace template (cargo xtask template) or export it, then pass --template <dir>"
        ));
    }
    let [build, rechunk, verify, lint] = commands(tag, template, revision()?.as_deref());
    for mut command in [build, rechunk, verify, lint] {
        let status = command
            .status()
            .map_err(|error| format!("{command:?}: {error}"))?;
        if !status.success() {
            return Err(format!("{command:?} failed with {status}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_arguments() {
        let [build, rechunk, verify, lint] = commands("veg:test", "target/template", Some("abc"));
        assert_eq!(build.get_program(), "docker");
        assert_eq!(
            build.get_args().collect::<Vec<_>>(),
            [
                "build",
                "-f",
                "image/Containerfile",
                "--build-context",
                "workspace-template=target/template",
                "-t",
                "veg:test-unrechunked",
                "--label=org.opencontainers.image.revision=abc",
                "."
            ]
        );
        assert_eq!(lint.get_program(), "docker");
        assert_eq!(rechunk.get_program(), "bash");
        assert_eq!(
            rechunk.get_args().collect::<Vec<_>>(),
            ["image/rechunk.sh", "veg:test-unrechunked", "veg:test"]
        );
        assert_eq!(rechunk.get_current_dir(), Some(workspace_root().as_path()));
        assert_eq!(verify.get_program(), "bash");
        assert_eq!(
            verify.get_args().collect::<Vec<_>>(),
            [
                "image/verify-rechunk.sh",
                "veg:test-unrechunked",
                "veg:test"
            ]
        );
        assert_eq!(verify.get_current_dir(), Some(workspace_root().as_path()));
        assert_eq!(
            lint.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--rm",
                "--pull=never",
                "--network=none",
                "veg:test",
                "bootc",
                "container",
                "lint",
                "--fatal-warnings"
            ]
        );
        assert_eq!(build.get_current_dir(), Some(workspace_root().as_path()));
        assert!(workspace_root().join("image/Containerfile").is_file());
    }

    #[test]
    fn tag_parsing() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(parse_args(&[]), Ok(("veg:dev", TEMPLATE_DIR)));
        assert_eq!(
            parse_args(&args(&["--tag", "veg:x"])),
            Ok(("veg:x", TEMPLATE_DIR))
        );
        assert_eq!(
            parse_args(&args(&["--template", "/t", "--tag", "veg:x"])),
            Ok(("veg:x", "/t"))
        );
        assert!(parse_args(&args(&["--tag"])).is_err());
        assert!(parse_args(&args(&["--tag", "--bad"])).is_err());
        assert!(parse_args(&args(&["veg:x"])).is_err());
        assert!(parse_args(&args(&["--other", "x"])).is_err());
    }
}
