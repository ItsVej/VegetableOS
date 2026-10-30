//! Build and lint the bootc image with Docker.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Workspace root, so `cargo xtask image` works from any subdirectory.
pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn parse_tag(args: &[String]) -> Result<&str, String> {
    match args {
        [] => Ok("veg:dev"),
        [flag, tag] if flag == "--tag" && !tag.is_empty() && !tag.starts_with('-') => Ok(tag),
        _ => Err("usage: cargo xtask image [--tag <tag>]".into()),
    }
}

fn commands(tag: &str) -> [Command; 4] {
    let source = format!("{tag}-unrechunked");
    let mut build = Command::new("docker");
    build.current_dir(workspace_root());
    build.args(["build", "-f", "image/Containerfile", "-t", &source, "."]);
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
    let tag = parse_tag(args)?;
    let [build, rechunk, verify, lint] = commands(tag);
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
        let [build, rechunk, verify, lint] = commands("veg:test");
        assert_eq!(build.get_program(), "docker");
        assert_eq!(
            build.get_args().collect::<Vec<_>>(),
            [
                "build",
                "-f",
                "image/Containerfile",
                "-t",
                "veg:test-unrechunked",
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
        assert_eq!(parse_tag(&[]), Ok("veg:dev"));
        assert_eq!(parse_tag(&["--tag".into(), "veg:x".into()]), Ok("veg:x"));
        assert!(parse_tag(&["--tag".into()]).is_err());
        assert!(parse_tag(&["--tag".into(), "--bad".into()]).is_err());
        assert!(parse_tag(&["veg:x".into()]).is_err());
    }
}
