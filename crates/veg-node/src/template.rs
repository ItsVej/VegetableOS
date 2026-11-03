//! Explicit local root import; the manifest is integrity evidence, not a release signature.
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

#[derive(Deserialize)]
struct Manifest {
    template_version: String,
    artifacts: Vec<Artifact>,
}
#[derive(Deserialize)]
struct Artifact {
    file: String,
    size_bytes: u64,
    sha256: String,
}
pub(crate) fn import(directory: &Path) -> Result<(), String> {
    if crate::init::effective_uid()?.trim() != "0" {
        return Err("template import requires root".into());
    }
    import_with(directory, Path::new("/var/tmp"), |args| {
        // Image imports can take minutes; the generic command runner's 30s limit is too short.
        let mut command = std::process::Command::new("/usr/bin/timeout");
        command.env_clear();
        let status = crate::workspace::incus_environment(&mut command)
            .args(["--signal=KILL", "600", "/usr/bin/incus"])
            .args(args)
            .env("PATH", "/usr/sbin:/usr/bin")
            .stdin(std::process::Stdio::null())
            .status()
            .map_err(|_| "cannot run local Incus image import")?;
        if status.success() {
            Ok(())
        } else {
            Err("local Incus image import failed; inspect the image store before retrying".into())
        }
    })
}
fn import_with(
    directory: &Path,
    staging_root: &Path,
    mut runner: impl FnMut(&[&str]) -> Result<(), String>,
) -> Result<(), String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "invalid template directory")?;
    let manifest: Manifest = serde_json::from_slice(
        &fs::read(directory.join("artifacts.json")).map_err(|_| "cannot read artifacts.json")?,
    )
    .map_err(|_| "invalid artifacts.json")?;
    if format!("ubuntu-26.04-{}", manifest.template_version) != crate::workspace::TEMPLATE
        || manifest.artifacts.len() != 2
    {
        return Err("template version or artifact set does not match this node".into());
    }
    // Production enters here only as root; tempfile creates a private directory owned by this process.
    let staging = tempfile::Builder::new()
        .prefix("veg-template-")
        .tempdir_in(staging_root)
        .map_err(|_| "cannot stage template artifacts")?;
    fs::set_permissions(staging.path(), fs::Permissions::from_mode(0o700))
        .map_err(|_| "cannot protect template staging directory")?;
    let mut paths = Vec::new();
    // Incus requires metadata first, then the VM disk. Never trust manifest paths or order.
    for suffix in ["metadata.tar.xz", "qcow2"] {
        let name = format!("{}.{}", crate::workspace::TEMPLATE, suffix);
        let artifact = manifest
            .artifacts
            .iter()
            .find(|a| a.file == name)
            .ok_or("missing template artifact")?;
        let path = directory.join(&name);
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK)
                    .bits()
                    .cast_signed(),
            )
            .open(&path)
            .map_err(|_| "cannot open template artifact")?;
        let meta = file
            .metadata()
            .map_err(|_| "cannot inspect template artifact")?;
        if !meta.is_file() || meta.len() != artifact.size_bytes || artifact.size_bytes == 0 {
            return Err("template artifact size or type mismatch".into());
        }
        let copied = staging.path().join(name);
        let mut output = fs::File::create(&copied).map_err(|_| "cannot stage template artifact")?;
        let mut size = 0u64;
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buffer = [0; 8192];
        loop {
            let n = file
                .read(&mut buffer)
                .map_err(|_| "cannot read template artifact")?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > artifact.size_bytes {
                return Err("template artifact size mismatch".into());
            }
            output
                .write_all(&buffer[..n])
                .map_err(|_| "cannot stage template artifact")?;
            digest.update(&buffer[..n]);
        }
        let hash = veg_common::identity::hex(digest.finish().as_ref());
        if size != artifact.size_bytes || hash != artifact.sha256 {
            return Err("template artifact sha256 mismatch".into());
        }
        paths.push(
            copied
                .to_str()
                .ok_or("invalid template directory")?
                .to_owned(),
        );
    }
    runner(&[
        "image",
        "import",
        &paths[0],
        &paths[1],
        "--alias",
        crate::workspace::TEMPLATE,
        "--force-local",
        "--project",
        "default",
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[allow(clippy::too_many_lines)] // One fixture checks the full artifact validation and staging lifecycle.
    fn verifies_both_artifacts_before_running_incus() {
        let dir = tempfile::tempdir().unwrap();
        let staging_root = tempfile::tempdir().unwrap();
        let artifacts: Vec<_> = ["qcow2", "metadata.tar.xz"].iter().map(|suffix| {
            let name = format!("{}.{}", crate::workspace::TEMPLATE, suffix);
            fs::write(dir.path().join(&name), b"test").unwrap();
            serde_json::json!({"file":name,"size_bytes":4,"sha256":veg_common::identity::digest_hex(b"test")})
        }).collect();
        let manifest = serde_json::json!({"template_version":crate::workspace::TEMPLATE.trim_start_matches("ubuntu-26.04-"),"artifacts":artifacts});
        let save = |v: &serde_json::Value| {
            fs::write(dir.path().join("artifacts.json"), v.to_string()).unwrap();
        };
        save(&manifest);
        let mut staged = None;
        import_with(dir.path(), staging_root.path(), |args| {
            let copy = Path::new(args[2]);
            assert_eq!(
                copy.parent().unwrap().parent().unwrap(),
                staging_root.path()
            );
            assert_eq!(
                fs::metadata(copy.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(fs::read(copy).unwrap(), b"test");
            staged = Some(copy.to_owned());
            let original = dir
                .path()
                .join(format!("{}.metadata.tar.xz", crate::workspace::TEMPLATE));
            fs::write(&original, b"evil").unwrap();
            assert_eq!(fs::read(copy).unwrap(), b"test");
            fs::write(&original, b"test").unwrap();
            assert_eq!(&args[..2], &["image", "import"]);
            assert!(args[2].ends_with(".metadata.tar.xz"));
            assert_eq!(Path::new(args[3]).extension().unwrap(), "qcow2");
            assert_eq!(args[5], crate::workspace::TEMPLATE);
            assert_eq!(&args[6..], &["--force-local", "--project", "default"]);
            Ok(())
        })
        .unwrap();
        assert!(!staged.unwrap().exists());
        for (key, value) in [
            ("size_bytes", serde_json::json!(5)),
            ("sha256", serde_json::json!("0".repeat(64))),
            ("file", serde_json::json!("../escape")),
        ] {
            let mut bad = manifest.clone();
            bad["artifacts"][1][key] = value;
            save(&bad);
            assert!(
                import_with(dir.path(), staging_root.path(), |_| panic!(
                    "unverified import"
                ))
                .is_err()
            );
        }
        let mut bad = manifest.clone();
        bad["artifacts"]
            .as_array_mut()
            .unwrap()
            .push(artifacts[0].clone());
        save(&bad);
        assert!(
            import_with(dir.path(), staging_root.path(), |_| panic!(
                "three artifacts"
            ))
            .is_err()
        );
        bad["artifacts"] = serde_json::json!([artifacts[0], artifacts[0]]);
        save(&bad);
        assert!(
            import_with(dir.path(), staging_root.path(), |_| panic!(
                "duplicate name"
            ))
            .is_err()
        );
        save(&manifest);
        let disk = dir.path().join(artifacts[0]["file"].as_str().unwrap());
        fs::remove_file(&disk).unwrap();
        std::os::unix::fs::symlink(
            dir.path().join(artifacts[1]["file"].as_str().unwrap()),
            &disk,
        )
        .unwrap();
        assert!(
            import_with(dir.path(), staging_root.path(), |_| panic!(
                "symlink artifact"
            ))
            .is_err()
        );
        fs::remove_file(&disk).unwrap();
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            &disk,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        )
        .unwrap();
        assert_eq!(
            import_with(dir.path(), staging_root.path(), |_| panic!("FIFO artifact")),
            Err("template artifact size or type mismatch".into())
        );
        assert_eq!(fs::read_dir(staging_root.path()).unwrap().count(), 0);
        fs::remove_file(&disk).unwrap();
        fs::write(&disk, b"test").unwrap();
        let mut bad = manifest.clone();
        bad["template_version"] = serde_json::json!("0.0.0");
        save(&bad);
        assert!(
            import_with(dir.path(), staging_root.path(), |_| panic!(
                "unverified import"
            ))
            .is_err()
        );
        save(&manifest);
        fs::write(
            dir.path().join(artifacts[0]["file"].as_str().unwrap()),
            b"evil",
        )
        .unwrap();
        assert!(
            import_with(dir.path(), staging_root.path(), |_| panic!(
                "three artifacts"
            ))
            .is_err()
        );
    }
}
