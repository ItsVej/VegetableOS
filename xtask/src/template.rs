//! Versioned, checksum-locked workspace image and offline integration test.
use crate::itest::{self, execute};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, process::Command};

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Tool {
    name: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package_version: Option<String>,
    purpose: String,
    command: Vec<String>,
    pattern: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    schema_version: u32,
    template: String,
    version: String,
    architecture: String,
    source_date_epoch: u64,
    tools: Vec<Tool>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Inventory {
    schema_version: u32,
    template: String,
    template_version: String,
    tools: Vec<Tool>,
}

fn inventory(definition: &str) -> Result<Inventory, String> {
    let d: Definition = serde_json::from_str(definition).map_err(|e| e.to_string())?;
    let mut names = BTreeSet::new();
    if d.schema_version != 1
        || d.template != "ubuntu-26.04"
        || d.architecture != "x86_64"
        || d.source_date_epoch == 0
        || d.version.is_empty()
        || !d.version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || d.tools.is_empty()
    {
        return Err("invalid template identity/schema".into());
    }
    for t in &d.tools {
        if t.name.is_empty()
            || !names.insert(&t.name)
            || t.version.is_empty()
            || t.purpose.is_empty()
            || t.pattern.is_empty()
            || t.command.is_empty()
            || t.command.iter().any(String::is_empty)
            || t.package.is_some() != t.package_version.is_some()
            || t.package.as_ref().is_some_and(String::is_empty)
            || t.package_version.as_ref().is_some_and(String::is_empty)
        {
            return Err(format!("invalid or duplicate tool: {}", t.name));
        }
    }
    Ok(Inventory {
        schema_version: 1,
        template: d.template,
        template_version: d.version,
        tools: d.tools,
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    if matches!(args, [a] if matches!(a.as_str(), "--help" | "-h" | "help")) {
        println!("usage: cargo xtask template [--manifest-only]");
        return Ok(());
    }
    if !args.is_empty() && args != ["--manifest-only"] {
        return Err("usage: cargo xtask template [--manifest-only]".into());
    }
    let root = itest::workspace()?;
    let out = itest::directory(&root.join("target/template"), &root)?;
    let _lock = itest::lock(&out)?;
    let dir = root.join("templates/ubuntu-26.04");
    let manifest =
        inventory(&fs::read_to_string(dir.join("template.json")).map_err(|e| e.to_string())?)?;
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    fs::write(dir.join("tools.json"), json).map_err(|e| e.to_string())?;
    execute(Command::new("pnpm").current_dir(&root).args([
        "exec",
        "biome",
        "format",
        "--write",
        "templates/ubuntu-26.04/tools.json",
    ]))?;
    if args.is_empty() {
        execute(
            Command::new("python3")
                .current_dir(&root)
                .arg(dir.join("build.py")),
        )?;
    }
    Ok(())
}

pub fn test() -> Result<(), String> {
    // The devvm profile owns a disposable disk and passes only a public script.
    super::devvm::template_test()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_cache_fails_closed() {
        let status = Command::new("python3")
            .arg(crate::image::workspace_root().join("templates/ubuntu-26.04/test_cache.py"))
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn inventory_schema_and_generated_file_match_definition() {
        let d = include_str!("../../templates/ubuntu-26.04/template.json");
        let expected = inventory(d).unwrap();
        let actual: Inventory =
            serde_json::from_str(include_str!("../../templates/ubuntu-26.04/tools.json")).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(actual.tools.len(), 60);
        for name in [
            "uv",
            "uvx",
            "mise",
            "volta",
            "node",
            "npm",
            "pnpm",
            "bun",
            "ruff",
            "python",
            "rustup",
            "rustc",
            "cargo",
            "clippy",
            "rustfmt",
            "rust-analyzer",
            "dotnet",
            "sccache",
        ] {
            assert!(actual.tools.iter().any(|t| t.name == name));
        }
        for invalid in [
            d.replace("\"schema_version\": 1", "\"schema_version\": 2"),
            d.replace("\"purpose\":", "\"unknown\":"),
            d.replace("\"name\": \"findutils\"", "\"name\": \"coreutils\""),
        ] {
            assert!(inventory(&invalid).is_err());
        }
    }
}
