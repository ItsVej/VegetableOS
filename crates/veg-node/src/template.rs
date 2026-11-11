//! Explicit local root import. `ensure` installs the hub's copy when this machine has none.
//! The manifest is integrity evidence, not a release signature.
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
    import_with(
        directory,
        Path::new("/var/tmp"),
        Some(Path::new(store_path())),
        |args| {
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
                Err(
                    "local Incus image import failed; inspect the image store before retrying"
                        .into(),
                )
            }
        },
    )
}
fn import_with(
    directory: &Path,
    staging_root: &Path,
    publish: Option<&Path>,
    mut runner: impl FnMut(&[&str]) -> Result<(), String>,
) -> Result<(), String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "invalid template directory")?;
    let manifest_bytes =
        fs::read(directory.join("artifacts.json")).map_err(|_| "cannot read artifacts.json")?;
    let manifest: Manifest =
        serde_json::from_slice(&manifest_bytes).map_err(|_| "invalid artifacts.json")?;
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
    if let Some(store) = publish.filter(|store| !same_dir(store, &directory)) {
        publish_store(store, &manifest_bytes, &paths)?;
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

fn same_dir(store: &Path, directory: &Path) -> bool {
    matches!((store.canonicalize(), directory.canonicalize()), (Ok(a), Ok(b)) if a == b)
}
fn store_path() -> &'static str {
    if hub_role() {
        veg_common::template_store::HUB_STORE
    } else {
        veg_common::template_store::NODE_STORE
    }
}
fn hub_role() -> bool {
    fs::read_to_string("/etc/vegetableos/role").is_ok_and(|role| role.trim() == "hub")
}
fn open_nofollow(path: &Path) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK)
                .bits()
                .cast_signed(),
        )
        .open(path)
        .map_err(|_| "cannot open template artifact".to_owned())
}
fn regular_len(path: &Path) -> Option<u64> {
    let file = open_nofollow(path).ok()?;
    let meta = file.metadata().ok()?;
    meta.is_file().then_some(meta.len())
}
fn store_valid(dir: &Path) -> bool {
    let Ok(bytes) = fs::read(dir.join("artifacts.json")) else {
        return false;
    };
    let Ok(index) = veg_common::template_store::parse(&bytes) else {
        return false;
    };
    index.artifacts.iter().all(|artifact| {
        regular_len(&dir.join(&artifact.file)).is_some_and(|len| len == artifact.size_bytes)
    })
}
fn hash_file(path: &Path) -> Result<(u64, String), String> {
    let mut file = open_nofollow(path)?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut size = 0u64;
    let mut buffer = [0; 8192];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|_| "cannot read template artifact")?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > veg_common::template_store::MAX_DISK {
            return Err("template artifact size or hash is invalid".into());
        }
        digest.update(&buffer[..n]);
    }
    Ok((size, veg_common::identity::hex(digest.finish().as_ref())))
}
fn prepare_dir(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|_| "cannot replace template store")?;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "cannot create template store")?;
    }
    fs::create_dir(path).map_err(|_| "cannot create template store")?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|_| "cannot protect template store".to_owned())
}
fn hub_gid() -> Option<u32> {
    fs::read_to_string("/etc/group")
        .ok()?
        .lines()
        .find_map(|line| {
            let mut parts = line.split(':');
            (parts.next() == Some("veg-hub"))
                .then(|| parts.nth(1))
                .flatten()
                .and_then(|gid| gid.parse().ok())
        })
}
fn share_with_hub(store: &Path) -> Result<(), String> {
    let Some(gid) = hub_gid() else {
        return Ok(());
    };
    let chown = |path: &Path| {
        std::os::unix::fs::chown(path, Some(0), Some(gid))
            .map_err(|_| "cannot share template store".to_owned())
    };
    fs::set_permissions(store, fs::Permissions::from_mode(0o750))
        .map_err(|_| "cannot protect template store")?;
    chown(store)?;
    for name in ["artifacts.json", "metadata", "disk"] {
        let path = if name == "artifacts.json" {
            store.join(name)
        } else {
            store.join(veg_common::template_store::part_file(name).ok_or("unknown template part")?)
        };
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))
            .map_err(|_| "cannot protect template store")?;
        chown(&path)?;
    }
    Ok(())
}
fn swap_in(store: &Path, partial: &Path) -> Result<(), String> {
    let backup = store.with_file_name("workspace-template.backup");
    if backup.exists() {
        fs::remove_dir_all(&backup).map_err(|_| "cannot replace template store")?;
    }
    if store.exists() {
        fs::rename(store, &backup).map_err(|_| "cannot replace template store")?;
    }
    if fs::rename(partial, store).is_err() {
        if backup.exists() {
            let _ = fs::rename(&backup, store);
        }
        return Err("cannot replace template store".into());
    }
    if store == Path::new(veg_common::template_store::HUB_STORE) {
        share_with_hub(store)?;
    }
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}
fn publish_store(store: &Path, manifest: &[u8], staged: &[String]) -> Result<(), String> {
    let partial = store.with_file_name("workspace-template.partial");
    prepare_dir(&partial)?;
    fs::write(partial.join("artifacts.json"), manifest)
        .map_err(|_| "cannot stage template store")?;
    for path in staged {
        let source = Path::new(path);
        let name = source.file_name().ok_or("invalid template directory")?;
        let mut input = open_nofollow(source)?;
        let mut output =
            fs::File::create(partial.join(name)).map_err(|_| "cannot stage template store")?;
        std::io::copy(&mut input, &mut output).map_err(|_| "cannot stage template store")?;
        output
            .sync_all()
            .map_err(|_| "cannot stage template store")?;
    }
    if !store_valid(&partial) {
        return Err("template artifact sha256 mismatch".into());
    }
    swap_in(store, &partial)
}
fn export_alias(store: &Path) -> Result<(), String> {
    let partial = store.with_file_name("workspace-template.partial");
    prepare_dir(&partial)?;
    let recorded = record_export(store, &partial);
    if recorded.is_err() {
        let _ = fs::remove_dir_all(&partial);
    }
    recorded
}
fn record_export(store: &Path, partial: &Path) -> Result<(), String> {
    let dir = partial
        .to_str()
        .ok_or("invalid template directory")?
        .to_owned();
    let mut command = std::process::Command::new("/usr/bin/timeout");
    command.env_clear();
    let status = crate::workspace::incus_environment(&mut command)
        .args(["--signal=KILL", "900", "/usr/bin/incus", "image", "export"])
        .arg(crate::workspace::TEMPLATE)
        .arg(&dir)
        .args(["--vm", "--force-local", "--project", "default", "--quiet"])
        .env("PATH", "/usr/sbin:/usr/bin")
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|_| "cannot export the local workspace template")?;
    if !status.success() {
        return Err("versioned template is not imported".into());
    }
    let mut artifacts = Vec::new();
    for part in ["metadata", "disk"] {
        let name = veg_common::template_store::part_file(part).ok_or("unknown template part")?;
        let (size_bytes, sha256) = hash_file(&partial.join(&name))?;
        artifacts
            .push(serde_json::json!({"file": name, "size_bytes": size_bytes, "sha256": sha256}));
    }
    let manifest = serde_json::to_vec(&serde_json::json!({
        "template_version": crate::workspace::TEMPLATE.trim_start_matches("ubuntu-26.04-"),
        "artifacts": artifacts
    }))
    .map_err(|_| "cannot record template store")?;
    veg_common::template_store::parse(&manifest)?;
    fs::write(partial.join("artifacts.json"), &manifest)
        .map_err(|_| "cannot record template store")?;
    swap_in(store, partial)
}
fn download_store(store: &Path) -> Result<(), String> {
    let partial = store.with_file_name("workspace-template.partial");
    prepare_dir(&partial)?;
    let saved = save_download(store, &partial);
    if saved.is_err() {
        let _ = fs::remove_dir_all(&partial);
    }
    saved
}
fn save_download(store: &Path, partial: &Path) -> Result<(), String> {
    let index = crate::telemetry::get("workspace-template", 16 * 1024)?;
    let parsed = veg_common::template_store::parse(&index)?;
    fs::write(partial.join("artifacts.json"), &index).map_err(|_| "cannot stage template store")?;
    for part in ["metadata", "disk"] {
        let name = veg_common::template_store::part_file(part).ok_or("unknown template part")?;
        let artifact = parsed
            .artifacts
            .iter()
            .find(|item| item.file == name)
            .ok_or("missing template artifact")?;
        crate::telemetry::get_file(
            &format!("workspace-template/{part}"),
            &partial.join(&name),
            artifact.size_bytes,
            &artifact.sha256,
        )?;
    }
    if !store_valid(partial) {
        return Err("workspace template is not available from the hub".into());
    }
    swap_in(store, partial)
}
fn ensure_with(
    alias_present: bool,
    store: &Path,
    hub: bool,
    export: impl FnOnce(&Path) -> Result<(), String>,
    download: impl FnOnce(&Path) -> Result<(), String>,
    import_dir: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if hub && !store_valid(store) {
        export(store)?;
    }
    if alias_present {
        return Ok(());
    }
    if store_valid(store) {
        return import_dir(store);
    }
    if hub {
        return Err("versioned template is not imported".into());
    }
    download(store)?;
    if !store_valid(store) {
        return Err("workspace template is not available from the hub".into());
    }
    import_dir(store)
}
fn lock_install() -> Result<fs::File, String> {
    let dir = Path::new("/run/vegetableos");
    fs::create_dir_all(dir).map_err(|_| "cannot lock template install")?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("template-ensure.lock"))
        .map_err(|_| "cannot lock template install")?;
    rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive)
        .map_err(|_| "template install already running")?;
    Ok(file)
}
pub(crate) fn ensure() -> Result<(), String> {
    if crate::init::effective_uid()?.trim() != "0" {
        return Err("template import requires root".into());
    }
    let _lock = lock_install()?;
    let store = Path::new(store_path());
    let hub = hub_role();
    let present = crate::workspace::template_fingerprint().is_ok();
    ensure_with(present, store, hub, export_alias, download_store, import)?;
    if hub && store_valid(store) {
        share_with_hub(store)?;
    }
    Ok(())
}
const TEMPLATE_UNIT: &str = "vegetableos-workspace-template.service";
#[cfg_attr(test, allow(dead_code))]
fn systemctl_state() -> String {
    std::process::Command::new("/usr/bin/systemctl")
        .args(["is-active", TEMPLATE_UNIT])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|state| state.trim().to_owned())
        .unwrap_or_default()
}
#[cfg_attr(test, allow(dead_code))]
fn stamp_recent() -> bool {
    let path = Path::new("/run/vegetableos/template-ensure.stamp");
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age.as_secs() < 60))
}
/// Start the installer when Canopy asks and the alias is missing. Returns whether it is running.
pub(crate) fn kick() -> bool {
    #[cfg(test)]
    {
        false
    }
    #[cfg(not(test))]
    {
        if systemctl_state() == "activating" {
            return true;
        }
        if stamp_recent() {
            return false;
        }
        let _ = fs::create_dir_all("/run/vegetableos");
        let _ = fs::File::create("/run/vegetableos/template-ensure.stamp");
        let _ = std::process::Command::new("/usr/bin/systemctl")
            .args(["reset-failed", TEMPLATE_UNIT])
            .status();
        std::process::Command::new("/usr/bin/systemctl")
            .args(["start", "--no-block", TEMPLATE_UNIT])
            .status()
            .is_ok_and(|status| status.success())
    }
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
        import_with(dir.path(), staging_root.path(), None, |args| {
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
                import_with(dir.path(), staging_root.path(), None, |_| panic!(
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
            import_with(dir.path(), staging_root.path(), None, |_| panic!(
                "three artifacts"
            ))
            .is_err()
        );
        bad["artifacts"] = serde_json::json!([artifacts[0], artifacts[0]]);
        save(&bad);
        assert!(
            import_with(dir.path(), staging_root.path(), None, |_| panic!(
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
            import_with(dir.path(), staging_root.path(), None, |_| panic!(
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
            import_with(dir.path(), staging_root.path(), None, |_| panic!(
                "FIFO artifact"
            )),
            Err("template artifact size or type mismatch".into())
        );
        assert_eq!(fs::read_dir(staging_root.path()).unwrap().count(), 0);
        fs::remove_file(&disk).unwrap();
        fs::write(&disk, b"test").unwrap();
        let mut bad = manifest.clone();
        bad["template_version"] = serde_json::json!("0.0.0");
        save(&bad);
        assert!(
            import_with(dir.path(), staging_root.path(), None, |_| panic!(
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
            import_with(dir.path(), staging_root.path(), None, |_| panic!(
                "three artifacts"
            ))
            .is_err()
        );
    }
    fn write_store(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        for (suffix, bytes) in [("metadata.tar.xz", &b"meta"[..]), ("qcow2", &b"disk"[..])] {
            fs::write(
                dir.join(format!("{}.{}", crate::workspace::TEMPLATE, suffix)),
                bytes,
            )
            .unwrap();
        }
        let artifacts: Vec<_> = [("metadata.tar.xz", &b"meta"[..]), ("qcow2", &b"disk"[..])]
            .into_iter()
            .map(|(suffix, bytes)| {
                serde_json::json!({
                    "file": format!("{}.{}", crate::workspace::TEMPLATE, suffix),
                    "size_bytes": bytes.len(),
                    "sha256": veg_common::identity::digest_hex(bytes)
                })
            })
            .collect();
        fs::write(
            dir.join("artifacts.json"),
            serde_json::json!({"template_version":"3.6.1","artifacts":artifacts}).to_string(),
        )
        .unwrap();
    }
    #[test]
    fn ensure_uses_the_local_store_before_asking_the_hub() {
        let root = tempfile::tempdir().unwrap();
        let store = root.path().join("workspace-template");
        assert_eq!(
            ensure_with(
                false,
                &store,
                true,
                |_| Err("versioned template is not imported".into()),
                |_| panic!("hub download"),
                |_| panic!("import")
            ),
            Err("versioned template is not imported".into())
        );
        assert!(
            ensure_with(
                true,
                &store,
                false,
                |_| panic!("export"),
                |_| panic!("download"),
                |_| panic!("import")
            )
            .is_ok()
        );
        write_store(&store);
        let mut imported = false;
        ensure_with(
            false,
            &store,
            true,
            |_| panic!("export"),
            |_| panic!("download"),
            |_| {
                imported = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(imported);
        fs::remove_dir_all(&store).unwrap();
        let mut exported = false;
        ensure_with(
            true,
            &store,
            true,
            |path| {
                exported = true;
                write_store(path);
                Ok(())
            },
            |_| panic!("download"),
            |_| panic!("import"),
        )
        .unwrap();
        assert!(exported && store_valid(&store));
        fs::remove_dir_all(&store).unwrap();
        ensure_with(
            false,
            &store,
            false,
            |_| panic!("export"),
            |path| {
                write_store(path);
                Ok(())
            },
            |path| {
                assert!(store_valid(path));
                Ok(())
            },
        )
        .unwrap();
        assert!(!kick());
    }
    #[test]
    fn import_publishes_the_store_before_incus_runs() {
        let dir = tempfile::tempdir().unwrap();
        let staging_root = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let published = store.path().join("published");
        write_store(dir.path());
        import_with(
            dir.path(),
            staging_root.path(),
            Some(&published),
            |_| Ok(()),
        )
        .unwrap();
        assert!(store_valid(&published));
        fs::write(published.join("marker"), b"keep").unwrap();
        import_with(
            published.as_path(),
            staging_root.path(),
            Some(&published),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(fs::read(published.join("marker")).unwrap(), b"keep");
    }
}
