//! Owner-side releases: one folder with every published file. No signing key enters Actions.
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use veg_common::release::{self, Image, Iso, Manifest, ReleaseKey};
mod evidence;
const REPO: &str = "ItsVej/VegetableOS";
/// The downloads that the main guide names.
const GUIDE_CLI: [&str; 2] = ["aarch64-apple-darwin", "x86_64-unknown-linux-musl"];
const USAGE: &str = "usage: cargo xtask release <step>
  keygen   --out KEY
  cli      --image IMAGE --out DIR
  gate     --image IMAGE
  manifest --tag TAG --image IMAGE --iso ISO --out DIR [--cli-dir DIR] [--workspace-template JSON] [--evidence DIR]
  sign     --dir DIR --key KEY [--override REASON]
  verify   --dir DIR
  publish  --dir DIR";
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
fn now() -> Result<String, String> {
    output(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))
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
fn manifest(tag: &str, commit: &str, iso: &Path, digest: &str) -> Result<Manifest, String> {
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
        created: now()?,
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
        "cli" => &["--image", "--out"],
        "gate" => &["--image"],
        "manifest" => &["--tag", "--image", "--iso", "--out"],
        "sign" => &["--dir", "--key"],
        "verify" | "publish" => &["--dir"],
        _ => return Err(USAGE.into()),
    };
    let mut optional = |step, name| (sub == step).then(|| options.remove(name)).flatten();
    let cli = optional("manifest", "--cli-dir").map(Path::new);
    let template = optional("manifest", "--workspace-template").map(Path::new);
    let itest = optional("manifest", "--evidence").map(Path::new);
    let reason = optional("sign", "--override");
    if options.len() != expected.len() || expected.iter().any(|k| !options.contains_key(k)) {
        return Err(USAGE.into());
    }
    let get = |key| options[key];
    let path = |key| Path::new(options[key]);
    let pinned: Vec<ReleaseKey> = serde_json::from_str(release::KEYS).map_err(|e| e.to_string())?;
    match sub.as_str() {
        "keygen" => {
            let path = outside(path("--out"))?;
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
        "cli" => build_cli(&evidence::image(get("--image"))?.commit, path("--out"))?,
        "gate" => evidence::gate(get("--image"))?,
        "manifest" => {
            let image = evidence::image(get("--image"))?;
            let mut m = manifest(get("--tag"), &image.commit, path("--iso"), &image.digest)?;
            if let Some(dir) = cli {
                add_cli(&mut m, dir)?;
            }
            add_template(&mut m, template)?;
            let itest = itest.map_or_else(
                || super::image::workspace_root().join("target/itest"),
                Path::to_owned,
            );
            let evidence = evidence::collect(&itest, &m.image.digest)?;
            assemble(&m, path("--iso"), cli, path("--out"), release::ISO_PART)?;
            evidence::write(&path("--out").join(evidence::FILE), &evidence)?;
            evidence::report(&evidence, &m);
        }
        "sign" => sign(path("--dir"), &load_key(path("--key"))?, &pinned, reason)?,
        "verify" => {
            let m = verify(path("--dir"), &pinned, release::ISO_PART)?;
            println!("Verified {}", m.tag);
        }
        _ => publish(path("--dir"), &pinned)?,
    }
    Ok(())
}
/// Build `veg` for the main guide from the commit the image was built from.
fn build_cli(commit: &str, out: &Path) -> Result<(), String> {
    if fs::read_dir(out)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("veg-"))
    {
        return Err(format!("{} already holds veg-* files", out.display()));
    }
    let root = super::image::workspace_root();
    let committed = output(
        Command::new("git")
            .current_dir(&root)
            .env("TZ", "UTC")
            .args(["show", "--no-patch", "--format=%cd"])
            .args(["--date=format-local:%Y-%m-%dT%H:%M:%SZ", commit]),
    )?;
    let mut source = Command::new("git")
        .args(["archive", commit])
        .current_dir(&root)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let tar = source.stdout.take().ok_or("git archive has no output")?;
    let built = Command::new("docker")
        .args(["build", "--file", "xtask/cli.Dockerfile", "--build-arg"])
        .arg(format!("VEG_COMMITTED={committed}"))
        .arg("--output")
        .arg(out)
        .arg("-")
        .stdin(tar)
        .status()
        .map_err(|e| e.to_string())?;
    if !source.wait().map_err(|e| e.to_string())?.success() || !built.success() {
        return Err("building veg failed".into());
    }
    Ok(())
}
/// Every published file except the manifest and its signature, with its size.
fn files(m: &Manifest, part: u64) -> Vec<(String, u64)> {
    let parts = m.iso.size.div_ceil(part);
    let isos = (0..parts).map(|i| {
        let size = part.min(m.iso.size - i * part);
        (release::iso_part_name(i), size)
    });
    let cli = m.cli.iter().flatten();
    isos.chain(cli.map(|a| (format!("veg-{}", a.platform), a.size)))
        .collect()
}
fn assemble(
    m: &Manifest,
    iso: &Path,
    cli: Option<&Path>,
    out: &Path,
    part: u64,
) -> Result<(), String> {
    fs::create_dir(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut iso = File::open(iso).map_err(|e| e.to_string())?;
    for (name, size) in files(m, part) {
        let mut file = File::create_new(out.join(&name)).map_err(|e| e.to_string())?;
        let copied = if let (true, Some(cli)) = (name.starts_with("veg-"), cli) {
            io::copy(
                &mut File::open(cli.join(&name)).map_err(|e| e.to_string())?,
                &mut file,
            )
        } else {
            io::copy(&mut Read::take(&mut iso, size), &mut file)
        }
        .map_err(|e| e.to_string())?;
        if copied != size {
            return Err(format!("{name} changed while it was copied"));
        }
    }
    write_new(&out.join("manifest.json"), &m.canonical()?)
}
/// Only `manifest.json` and `evidence.json` have to be here, so the key can stay on another computer.
fn sign(
    dir: &Path,
    key: &Ed25519KeyPair,
    pinned: &[ReleaseKey],
    reason: Option<&str>,
) -> Result<(), String> {
    signing_key_allowed(pinned, key.public_key().as_ref())?;
    let bytes = fs::read(dir.join("manifest.json")).map_err(|e| e.to_string())?;
    evidence::require(dir, &release::parse(&bytes)?, reason)?;
    let signature = release::hex(key.sign(&bytes).as_ref());
    release::verify_with(pinned, &bytes, &signature)?;
    write_new(&dir.join("manifest.json.sig"), signature.as_bytes())
}
/// Check the folder the way `veg` checks a download.
fn verify(dir: &Path, pinned: &[ReleaseKey], part: u64) -> Result<Manifest, String> {
    let read = |name: &str| fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
    let signature = String::from_utf8(read("manifest.json.sig")?).map_err(|e| e.to_string())?;
    let m = release::verify_with(pinned, &read("manifest.json")?, &signature)?;
    let mut iso: Box<dyn Read> = Box::new(io::empty());
    for (name, size) in files(&m, part) {
        let file = File::open(dir.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        if file.metadata().map_err(|e| e.to_string())?.len() != size {
            return Err(format!("{name} has the wrong size"));
        }
        if let Some(platform) = name.strip_prefix("veg-") {
            let cli = m.cli.iter().flatten().find(|a| a.platform == platform);
            if cli.is_none_or(|a| release::checksum(&file) != Ok((a.size, a.sha256.clone()))) {
                return Err(format!("{name} checksum mismatch"));
            }
        } else {
            iso = Box::new(iso.chain(file));
        }
    }
    release::verify_iso(&m, iso)?;
    Ok(m)
}
// Compare bytes, never labels: retaining the public fixture key invalidates the whole pin set.
fn signing_key_allowed(keys: &[ReleaseKey], public: &[u8]) -> Result<(), String> {
    let fixture =
        release::unhex("8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c")?;
    if keys.is_empty() {
        return Err("no release key pinned".into());
    }
    if keys
        .iter()
        .any(|k| release::unhex(&k.public_key).is_ok_and(|k| k == fixture))
    {
        return Err("refusing the fixture public key in pinned set".into());
    }
    if !keys
        .iter()
        .any(|k| release::unhex(&k.public_key).is_ok_and(|k| k == public))
    {
        return Err("sign with a pinned production key".into());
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
fn publish(dir: &Path, pinned: &[ReleaseKey]) -> Result<(), String> {
    let m = verify(dir, pinned, release::ISO_PART)?;
    evidence::require(dir, &m, None)?;
    for platform in GUIDE_CLI {
        if !m.cli.iter().flatten().any(|a| a.platform == platform) {
            return Err(format!(
                "the guide needs veg-{platform}: run release cli, then release manifest with --cli-dir"
            ));
        }
    }
    check_remote_tag(&m.tag, &m.commit, |endpoint| {
        let response = output(Command::new("gh").args(["api", endpoint]))?;
        serde_json::from_str(&response).map_err(|e| e.to_string())
    })?;
    let image = format!("ghcr.io/itsvej/vegetableos@{}", m.image.digest);
    output(Command::new("docker").args(["buildx", "imagetools", "inspect", "--raw", &image]))
        .map_err(|e| format!("machines cannot get the signed image: {e}"))?;
    let names = files(&m, release::ISO_PART)
        .into_iter()
        .map(|(name, _)| name);
    output(
        Command::new("gh")
            .args(["release", "create", &m.tag, "--repo", REPO, "--verify-tag"])
            .args(["--title", &m.tag, "--notes"])
            .arg("Install with the guide in docs/personalised-install.md. `veg` downloads and checks the installer.")
            .args(names.chain(["manifest.json", "manifest.json.sig", evidence::FILE].map(Into::into)))
            .current_dir(dir),
    )?;
    println!("Published {}", m.tag);
    Ok(())
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    /// The TEST key. Its seed is public on purpose, see fixtures/releases/README.md.
    fn test_key() -> (Ed25519KeyPair, Vec<ReleaseKey>) {
        let key = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
        let pinned = vec![ReleaseKey {
            label: "TEST".into(),
            public_key: release::hex(key.public_key().as_ref()),
        }];
        (key, pinned)
    }
    fn signed(dir: &Path, key: &Ed25519KeyPair) {
        let bytes = fs::read(dir.join("manifest.json")).unwrap();
        fs::write(
            dir.join("manifest.json.sig"),
            release::hex(key.sign(&bytes).as_ref()),
        )
        .unwrap();
    }
    #[test]
    fn a_release_folder_holds_exactly_what_the_manifest_signs() {
        let tmp = tempfile::tempdir().unwrap();
        let (iso, cli) = (tmp.path().join("in.iso"), tmp.path().join("cli"));
        fs::write(&iso, [7; 2500]).unwrap();
        fs::create_dir(&cli).unwrap();
        fs::write(cli.join("veg-aarch64-apple-darwin"), "mac").unwrap();
        let mut m = manifest(
            "v0.0.1",
            &"a".repeat(40),
            &iso,
            &format!("sha256:{}", "b".repeat(64)),
        )
        .unwrap();
        add_cli(&mut m, &cli).unwrap();
        let out = tmp.path().join("release");
        assemble(&m, &iso, Some(&cli), &out, 1000).unwrap();
        assert!(assemble(&m, &iso, Some(&cli), &out, 1000).is_err());
        assert_eq!(
            files(&m, 1000),
            [
                ("vegetableos-live.iso.part0".into(), 1000),
                ("vegetableos-live.iso.part1".into(), 1000),
                ("vegetableos-live.iso.part2".into(), 500),
                ("veg-aarch64-apple-darwin".into(), 3),
            ]
        );
        assert_eq!(files(&m, 2500).len(), 2);
        let (key, pinned) = test_key();
        assert!(verify(&out, &pinned, 1000).is_err(), "unsigned");
        // The TEST key can check a folder in a test, but `sign` refuses it.
        assert!(sign(&out, &key, &pinned, None).is_err());
        signed(&out, &key);
        assert_eq!(verify(&out, &pinned, 1000).unwrap().tag, "v0.0.1");
        for name in ["vegetableos-live.iso.part1", "veg-aarch64-apple-darwin"] {
            let path = out.join(name);
            let good = fs::read(&path).unwrap();
            let mut changed = good.clone();
            changed[1] ^= 1;
            for bad in [&changed[..], &good[1..]] {
                fs::write(&path, bad).unwrap();
                assert!(verify(&out, &pinned, 1000).is_err(), "{name}");
            }
            fs::remove_file(&path).unwrap();
            assert!(verify(&out, &pinned, 1000).is_err(), "{name} missing");
            fs::write(&path, good).unwrap();
        }
        verify(&out, &pinned, 1000).unwrap();
    }
    #[test]
    fn signing_pin_guards() {
        let public = [3; 32];
        let key = |public_key| ReleaseKey {
            label: "production".into(),
            public_key,
        };
        let fixture: Vec<ReleaseKey> =
            serde_json::from_str(include_str!("../../fixtures/releases/keys.json")).unwrap();
        assert_eq!(
            signing_key_allowed(&[], &public).unwrap_err(),
            "no release key pinned"
        );
        assert_eq!(
            signing_key_allowed(&fixture, &public).unwrap_err(),
            "refusing the fixture public key in pinned set"
        );
        let mut mixed = fixture;
        mixed.push(key(release::hex(&public)));
        assert_eq!(
            signing_key_allowed(&mixed, &public).unwrap_err(),
            "refusing the fixture public key in pinned set"
        );
        assert_eq!(
            signing_key_allowed(&[key(release::hex(&[4; 32]))], &public).unwrap_err(),
            "sign with a pinned production key"
        );
        signing_key_allowed(&[key(release::hex(&public))], &public).unwrap();
        // The real production pin list allows only the owner's key.
        let pinned: Vec<ReleaseKey> = serde_json::from_str(release::KEYS).unwrap();
        let owner = release::unhex(&pinned[0].public_key).unwrap();
        signing_key_allowed(&pinned, &owner).unwrap();
        let fixture_public =
            release::unhex("8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c")
                .unwrap();
        assert_eq!(
            signing_key_allowed(&pinned, &fixture_public).unwrap_err(),
            "sign with a pinned production key"
        );
    }
    #[test]
    fn signing_needs_evidence_or_a_recorded_reason() {
        let tmp = tempfile::tempdir().unwrap();
        let key = tmp.path().join("key");
        run(&[
            "keygen".into(),
            "--out".into(),
            key.to_str().unwrap().into(),
        ])
        .unwrap();
        let key = load_key(&key).unwrap();
        let pinned = [ReleaseKey {
            label: "temporary".into(),
            public_key: release::hex(key.public_key().as_ref()),
        }];
        let manifest = include_bytes!("../../fixtures/releases/good.json");
        fs::write(tmp.path().join("manifest.json"), manifest).unwrap();
        fs::write(tmp.path().join(evidence::FILE), r#"{"runs":[]}"#).unwrap();
        let error = sign(tmp.path(), &key, &pinned, None).unwrap_err();
        assert!(error.contains("gate did not run"), "{error}");
        assert!(!tmp.path().join("manifest.json.sig").exists());
        sign(tmp.path(), &key, &pinned, Some("a test")).unwrap();
        let signature = fs::read_to_string(tmp.path().join("manifest.json.sig")).unwrap();
        release::verify_with(&pinned, manifest, &signature).unwrap();
        assert!(
            fs::read_to_string(tmp.path().join(evidence::FILE))
                .unwrap()
                .contains("a test")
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
