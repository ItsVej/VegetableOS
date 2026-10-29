//! Build and lint the bootc image with Docker.

use std::process::Command;

fn commands(tag: &str) -> [Command; 2] {
    let mut build = Command::new("docker");
    build.args(["build", "-f", "image/Containerfile", "-t", tag, "."]);
    let mut lint = Command::new("docker");
    lint.args([
        "run",
        "--rm",
        tag,
        "bootc",
        "container",
        "lint",
        "--fatal-warnings",
    ]);
    [build, lint]
}

pub fn run(args: &[String]) -> Result<(), String> {
    let tag = match args {
        [] => "veg:dev",
        [flag, tag] if flag == "--tag" && !tag.is_empty() && !tag.starts_with('-') => tag,
        _ => return Err("usage: cargo xtask image [--tag <tag>]".into()),
    };
    for mut command in commands(tag) {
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
        let [build, lint] = commands("veg:test");
        assert_eq!(build.get_program(), "docker");
        assert_eq!(
            build.get_args().collect::<Vec<_>>(),
            ["build", "-f", "image/Containerfile", "-t", "veg:test", "."]
        );
        assert_eq!(lint.get_program(), "docker");
        assert_eq!(
            lint.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--rm",
                "veg:test",
                "bootc",
                "container",
                "lint",
                "--fatal-warnings"
            ]
        );
        assert!(run(&["--tag".into()]).is_err());
        assert!(run(&["--tag".into(), "--bad".into()]).is_err());
    }
}
