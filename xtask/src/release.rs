//! Owner-side release signing. No key or release write permission enters Actions.
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use veg_common::release::{self, Image, Iso, Manifest};
const REPO: &str = "ItsVej/VegetableOS";
const USAGE: &str = "release keygen --out PATH | manifest --tag TAG --commit SHA --iso PATH --digest sha256:HEX --created RFC3339 --out PATH | sign --manifest PATH --key PATH --out PATH | verify --manifest PATH --signature PATH --iso PATH | publish --tag TAG --key PATH";
fn outside(path: &Path) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let resolved = fs::canonicalize(parent)
        .map_err(|e| e.to_string())?
        .join(path.file_name().ok_or("key filename required")?);
    let root = fs::canonicalize(super::image::workspace_root()).map_err(|e| e.to_string())?;
    if resolved.starts_with(&root) {
        return Err("release keys must be outside the repository".into());
    }
    Ok(resolved)
}
fn load_key(path: &Path) -> Result<Ed25519KeyPair, String> {
    let path = outside(path)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(path)
        .map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 {
        return Err("key must be a private regular file (0600)".into());
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    Read::take(file, 4096)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|e| e.to_string())
}
fn output(command: &mut Command) -> Result<String, String> {
    let result = command.output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    String::from_utf8(result.stdout)
        .map(|v| v.trim().to_string())
        .map_err(|e| e.to_string())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|e| e.to_string())
}
fn manifest(
    tag: &str,
    commit: &str,
    iso: &Path,
    digest: &str,
    created: &str,
) -> Result<Manifest, String> {
    let (size, sha256) = release::checksum(File::open(iso).map_err(|e| e.to_string())?)?;
    let m = Manifest {
        format: 1,
        tag: tag.into(),
        commit: commit.into(),
        iso: Iso {
            name: "vegetableos-live.iso".into(),
            size,
            sha256,
            url: format!("https://github.com/{REPO}/releases/download/{tag}/vegetableos-live.iso"),
        },
        image: Image {
            r#ref: format!("ghcr.io/itsvej/vegetableos:{tag}"),
            digest: digest.into(),
        },
        created: created.into(),
        cli: None,
        workspace_template: None,
    };
    m.validate()?;
    Ok(m)
}
pub fn run(args: &[String]) -> Result<(), String> {
    let (sub, args) = args.split_first().ok_or(USAGE)?;
    let mut options = BTreeMap::new();
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err(USAGE.into());
        };
        if options.insert(flag.as_str(), value.as_str()).is_some()
            || !flag.starts_with("--")
            || value.is_empty()
        {
            return Err(USAGE.into());
        }
    }
    let expected: &[&str] = match sub.as_str() {
        "keygen" => &["--out"],
        "manifest" => &[
            "--tag",
            "--commit",
            "--iso",
            "--digest",
            "--created",
            "--out",
        ],
        "sign" => &["--manifest", "--key", "--out"],
        "verify" => &["--manifest", "--signature", "--iso"],
        "publish" => &["--tag", "--key"],
        _ => return Err(USAGE.into()),
    };
    let workspace_template = options.remove("--workspace-template");
    if workspace_template.is_some() && !matches!(sub.as_str(), "manifest" | "publish") {
        return Err(USAGE.into());
    }
    let cli_dir = options.remove("--cli-dir");
    if cli_dir.is_some() && !matches!(sub.as_str(), "manifest" | "publish") {
        return Err(USAGE.into());
    }
    if options.len() != expected.len() || expected.iter().any(|k| !options.contains_key(k)) {
        return Err(USAGE.into());
    }
    let get = |key| options[key];
    match sub.as_str() {
        "keygen" => {
            let path = outside(Path::new(get("--out")))?;
            let key =
                Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|e| e.to_string())?;
            write_new(&path, key.as_ref())?;
            println!(
                "{}",
                release::hex(
                    Ed25519KeyPair::from_pkcs8(key.as_ref())
                        .map_err(|e| e.to_string())?
                        .public_key()
                        .as_ref()
                )
            );
        }
        "manifest" => {
            let mut m = manifest(
                get("--tag"),
                get("--commit"),
                Path::new(get("--iso")),
                get("--digest"),
                get("--created"),
            )?;
            if let Some(dir) = cli_dir {
                add_cli(&mut m, Path::new(dir))?;
            }
            add_template(&mut m, workspace_template.map(Path::new))?;
            write_new(Path::new(get("--out")), &m.canonical()?)?;
        }
        "sign" => {
            let key = load_key(Path::new(get("--key")))?;
            let bytes = fs::read(get("--manifest")).map_err(|e| e.to_string())?;
            release::parse(&bytes)?;
            write_new(
                Path::new(get("--out")),
                release::hex(key.sign(&bytes).as_ref()).as_bytes(),
            )?;
        }
        "verify" => {
            let bytes = fs::read(get("--manifest")).map_err(|e| e.to_string())?;
            let sig = fs::read_to_string(get("--signature")).map_err(|e| e.to_string())?;
            let m = release::verify(&bytes, &sig)?;
            release::verify_iso(&m, File::open(get("--iso")).map_err(|e| e.to_string())?)?;
            println!("Verified {}", m.tag);
        }
        "publish" => publish(
            get("--tag"),
            Path::new(get("--key")),
            cli_dir.map(Path::new),
            workspace_template.map(Path::new),
        )?,
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
/// GitHub Releases refuse assets of 2 GiB or more; the manifest format allows larger ISOs (decision 63).
const GITHUB_ASSET_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
fn github_asset_fits(size: u64) -> Result<(), String> {
    if size >= GITHUB_ASSET_LIMIT {
        return Err("ISO exceeds GitHub's per-asset limit; publish through the owner-supplied release source (decisions 62 and 63)".into());
    }
    Ok(())
}
// Compare bytes, never labels: retaining the public fixture key invalidates the whole pin set.
fn publish_key_allowed(keys: &[release::ReleaseKey], public: &[u8]) -> Result<(), String> {
    let fixture =
        release::unhex("8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c")?;
    if keys.is_empty() {
        return Err("no release key pinned".into());
    }
    if keys
        .iter()
        .any(|k| release::unhex(&k.public_key).is_ok_and(|k| k == fixture))
    {
        return Err("publish refuses fixture public key in pinned set".into());
    }
    if !keys
        .iter()
        .any(|k| release::unhex(&k.public_key).is_ok_and(|k| k == public))
    {
        return Err("publish requires a pinned production public key".into());
    }
    Ok(())
}
fn check_remote_tag(
    tag: &str,
    expected: &str,
    mut api: impl FnMut(&str) -> Result<serde_json::Value, String>,
) -> Result<(), String> {
    let mut value = api(&format!("repos/{REPO}/git/ref/tags/{tag}"))?;
    for _ in 0..16 {
        let object = &value["object"];
        let sha = object["sha"].as_str().ok_or("missing remote tag SHA")?;
        match object["type"].as_str() {
            Some("commit") => {
                return if sha == expected {
                    Ok(())
                } else {
                    Err("remote tag differs from manifest commit".into())
                };
            }
            Some("tag") => value = api(&format!("repos/{REPO}/git/tags/{sha}"))?,
            _ => return Err("remote tag does not resolve to a commit".into()),
        }
    }
    Err("remote tag nesting exceeds limit".into())
}
fn add_template(m: &mut Manifest, path: Option<&Path>) -> Result<(), String> {
    if let Some(path) = path {
        m.workspace_template = Some(
            serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
        );
        m.format = 3;
        m.validate()?;
    }
    Ok(())
}
fn add_cli(m: &mut Manifest, dir: &Path) -> Result<(), String> {
    let mut artifacts = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let Some(platform) = name.to_str().and_then(|n| n.strip_prefix("veg-")) else {
            continue;
        };
        let (size, sha256) =
            release::checksum(File::open(entry.path()).map_err(|e| e.to_string())?)?;
        artifacts.push(release::CliArtifact {
            platform: platform.into(),
            size,
            sha256,
            url: format!(
                "https://github.com/{REPO}/releases/download/{}/veg-{platform}",
                m.tag
            ),
        });
    }
    artifacts.sort_by(|a, b| a.platform.cmp(&b.platform));
    m.format = 2;
    m.cli = Some(artifacts);
    m.validate()
}
#[allow(clippy::too_many_lines)] // Keep signing and publication ordering visible together.
fn publish(
    tag: &str,
    path: &Path,
    cli_dir: Option<&Path>,
    workspace_template: Option<&Path>,
) -> Result<(), String> {
    if !release::valid_tag(tag) {
        return Err("invalid release tag".into());
    }
    let key = load_key(path)?;
    let keys: Vec<release::ReleaseKey> =
        serde_json::from_str(release::KEYS).map_err(|e| e.to_string())?;
    publish_key_allowed(&keys, key.public_key().as_ref())?;
    let sha =
        output(Command::new("git").args(["rev-parse", &format!("refs/tags/{tag}^{{commit}}")]))?;
    // Select completed successful tag-push runs for precisely this commit, never a PR artifact.
    let runs=output(Command::new("gh").args(["api",&format!("repos/{REPO}/actions/workflows/release.yml/runs?event=push&status=success&head_sha={sha}&per_page=100")]))?;
    let runs: serde_json::Value = serde_json::from_str(&runs).map_err(|e| e.to_string())?;
    let run = runs["workflow_runs"]
        .as_array()
        .and_then(|runs| {
            runs.iter().find(|r| {
                r["head_branch"] == tag
                    && r["head_sha"] == sha
                    && r["event"] == "push"
                    && r["conclusion"] == "success"
            })
        })
        .ok_or("no successful release artifact for this tag/commit")?;
    let id = run["id"].as_u64().ok_or("missing run ID")?.to_string();
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    output(
        Command::new("gh")
            .args([
                "run",
                "download",
                &id,
                "--repo",
                REPO,
                "--name",
                "vegetableos-release",
                "--dir",
            ])
            .arg(tmp.path()),
    )?;
    let iso = tmp.path().join("vegetableos-live.iso");
    let (size, hash) = release::checksum(File::open(&iso).map_err(|e| e.to_string())?)?;
    github_asset_fits(size)?;
    let sum = fs::read_to_string(tmp.path().join("vegetableos-live.iso.sha256"))
        .map_err(|e| e.to_string())?;
    if sum != format!("{hash}  vegetableos-live.iso\n") {
        return Err("artifact checksum mismatch".into());
    }
    let image = format!("ghcr.io/itsvej/vegetableos:{tag}");
    output(Command::new("docker").args(["pull", &image]))?;
    let repo_digest = output(Command::new("docker").args([
        "image",
        "inspect",
        &image,
        "--format",
        "{{index .RepoDigests 0}}",
    ]))?;
    let built_ref =
        fs::read_to_string(tmp.path().join("image-digest.txt")).map_err(|e| e.to_string())?;
    if built_ref.trim() != repo_digest {
        return Err("published image tag changed since ISO build".into());
    }
    let digest = repo_digest
        .strip_prefix("ghcr.io/itsvej/vegetableos@")
        .ok_or("unexpected image digest origin")?;
    let created = output(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))?;
    let mut m = manifest(tag, &sha, &iso, digest, &created)?;
    let mut assets = Vec::new();
    if let Some(dir) = cli_dir {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            if name.to_str().is_some_and(|s| s.starts_with("veg-")) {
                let dest = tmp.path().join(name);
                fs::copy(entry.path(), &dest).map_err(|e| e.to_string())?;
                assets.push(dest);
            }
        }
        add_cli(&mut m, tmp.path())?;
    }
    add_template(&mut m, workspace_template)?;
    let bytes = m.canonical()?;
    let sig = release::hex(key.sign(&bytes).as_ref());
    release::verify(&bytes, &sig)?;
    let mp = tmp.path().join("manifest.json");
    let sp = tmp.path().join("manifest.json.sig");
    write_new(&mp, &bytes)?;
    write_new(&sp, sig.as_bytes())?;
    check_remote_tag(tag, &m.commit, |endpoint| {
        let response = output(Command::new("gh").args(["api", endpoint]))?;
        serde_json::from_str(&response).map_err(|e| e.to_string())
    })?;
    output(
        Command::new("gh")
            .args([
                "release",
                "create",
                tag,
                "--repo",
                REPO,
                "--verify-tag",
                "--title",
                tag,
                "--notes",
                "Generic secret-free installer. Verify manifest.json.sig and the ISO before use.",
            ])
            .arg(iso)
            .arg(mp)
            .arg(sp)
            .args(assets),
    )?;
    Ok(())
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn publish_refuses_isos_over_the_github_asset_limit() {
        github_asset_fits(GITHUB_ASSET_LIMIT - 1).unwrap();
        assert!(
            github_asset_fits(GITHUB_ASSET_LIMIT)
                .unwrap_err()
                .contains("per-asset limit")
        );
        assert!(github_asset_fits(2_541_252_608).is_err());
    }
    #[test]
    fn publish_pin_guards() {
        let public = [3; 32];
        let key = |public_key| release::ReleaseKey {
            label: "production".into(),
            public_key,
        };
        let fixture: Vec<release::ReleaseKey> =
            serde_json::from_str(include_str!("../../fixtures/releases/keys.json")).unwrap();
        assert_eq!(
            publish_key_allowed(&[], &public).unwrap_err(),
            "no release key pinned"
        );
        assert_eq!(
            publish_key_allowed(&fixture, &public).unwrap_err(),
            "publish refuses fixture public key in pinned set"
        );
        let mut mixed = fixture;
        mixed.push(key(release::hex(&public)));
        assert_eq!(
            publish_key_allowed(&mixed, &public).unwrap_err(),
            "publish refuses fixture public key in pinned set"
        );
        assert_eq!(
            publish_key_allowed(&[key(release::hex(&[4; 32]))], &public).unwrap_err(),
            "publish requires a pinned production public key"
        );
        publish_key_allowed(&[key(release::hex(&public))], &public).unwrap();
        // The real production pin list allows only the owner's key.
        let pinned: Vec<release::ReleaseKey> = serde_json::from_str(release::KEYS).unwrap();
        let owner = release::unhex(&pinned[0].public_key).unwrap();
        publish_key_allowed(&pinned, &owner).unwrap();
        let fixture_public =
            release::unhex("8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c")
                .unwrap();
        assert_eq!(
            publish_key_allowed(&pinned, &fixture_public).unwrap_err(),
            "publish requires a pinned production public key"
        );
    }
    #[test]
    fn remote_tag_guards() {
        for annotated in [false, true] {
            for matches in [false, true] {
                let mut calls = Vec::new();
                let result = check_remote_tag("v1", "expected", |endpoint| {
                    calls.push(endpoint.to_string());
                    Ok(if annotated && calls.len() == 1 {
                        serde_json::json!({"object":{"type":"tag","sha":"annotation"}})
                    } else {
                        serde_json::json!({"object":{"type":"commit","sha": if matches {"expected"} else {"moved"}}})
                    })
                });
                assert_eq!(calls[0], format!("repos/{REPO}/git/ref/tags/v1"));
                if annotated {
                    assert_eq!(calls[1], format!("repos/{REPO}/git/tags/annotation"));
                }
                if matches {
                    result.unwrap();
                } else {
                    assert_eq!(
                        result.unwrap_err(),
                        "remote tag differs from manifest commit"
                    );
                }
            }
        }
        assert!(
            check_remote_tag("v1", "expected", |_| Ok(
                serde_json::json!({"object":{"type":"tree","sha":"expected"}})
            ))
            .is_err()
        );
        assert!(check_remote_tag("v1", "expected", |_| Err("API refused".into())).is_err());
    }
    #[test]
    fn key_guards() {
        assert!(outside(&super::super::image::workspace_root().join("key")).is_err());
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("key");
        run(&["keygen".into(), "--out".into(), p.to_str().unwrap().into()]).unwrap();
        assert!(load_key(&p).is_ok());
        assert!(write_new(&p, b"overwrite").is_err());
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load_key(&p).is_err());
    }
}
