//! Explicit local root import. `ensure` installs the copy shipped in the OS image, or the
//! hub's copy on older images, then removes superseded template versions no workspace uses.
//! The manifest is integrity evidence, not a release signature.
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Duration,
};
use veg_common::template_store::IMAGE_STORE;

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
    // The image copy is already the one this machine serves; never duplicate it under /var.
    let publish = (!store_valid(Path::new(IMAGE_STORE))).then(|| Path::new(store_path()));
    import_with(directory, Path::new("/var/tmp"), publish, |args| {
        // An interrupted earlier import can leave the image without its alias; Incus then
        // refuses the same fingerprint again. Re-alias that exact image instead.
        if let [_, _, metadata, disk, ..] = args {
            let fingerprint = incus_fingerprint(Path::new(metadata), Path::new(disk))?;
            if crate::incus::api("GET", &format!("/images/{fingerprint}"), None, true)?.is_some() {
                let alias =
                    serde_json::json!({"name": crate::workspace::TEMPLATE, "target": fingerprint});
                return crate::incus::api("POST", "/images/aliases", Some(&alias), false)
                    .map(|_| ());
            }
        }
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
/// Incus fingerprints a split image as SHA-256 over the metadata archive, then the disk.
fn incus_fingerprint(metadata: &Path, disk: &Path) -> Result<String, String> {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0; 1 << 20];
    for path in [metadata, disk] {
        let mut file = open_nofollow(path)?;
        loop {
            let n = file
                .read(&mut buffer)
                .map_err(|_| "cannot read template artifact")?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
        }
    }
    Ok(veg_common::identity::hex(digest.finish().as_ref()))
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
fn store_valid(dir: &Path) -> bool {
    store_check(dir).is_ok()
}
fn store_check(dir: &Path) -> Result<(), String> {
    let bytes = fs::read(dir.join("artifacts.json"))
        .map_err(|error| format!("cannot read artifacts.json: {error}"))?;
    let index = veg_common::template_store::parse(&bytes)?;
    for artifact in &index.artifacts {
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK)
                    .bits()
                    .cast_signed(),
            )
            .open(dir.join(&artifact.file))
            .map_err(|error| format!("cannot open {}: {error}", artifact.file))?;
        let meta = file
            .metadata()
            .map_err(|error| format!("cannot inspect {}: {error}", artifact.file))?;
        if !meta.is_file() || meta.len() != artifact.size_bytes {
            return Err(format!("{} has length {}", artifact.file, meta.len()));
        }
    }
    Ok(())
}
/// At first boot the shipped copy's first check has failed once and passed moments
/// later. Retry briefly and log each failure, so a transient never sends the machine
/// to the hub for a second copy.
fn settle_image_copy(image: &Path) {
    for attempt in 1..=5 {
        match store_check(image) {
            Ok(()) => return,
            Err(_) if !image.join("artifacts.json").exists() => return,
            Err(error) => eprintln!("TEMPLATE-IMAGE-COPY-RETRY {attempt}: {error}"),
        }
        std::thread::sleep(Duration::from_secs(1));
    }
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
    // Incus names exports by fingerprint; the store uses the closed alias names.
    name_export(partial)?;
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
/// Rename Incus's `meta-<fp>.tar.xz` and `<fp>.qcow2` export to the alias file names.
fn name_export(dir: &Path) -> Result<(), String> {
    let mut metadata = None;
    let mut disk = None;
    for entry in fs::read_dir(dir).map_err(|_| "cannot read template export")? {
        let entry = entry.map_err(|_| "cannot read template export")?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let slot = if name.starts_with("meta-") && name.ends_with(".tar.xz") {
            &mut metadata
        } else if Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("qcow2"))
        {
            &mut disk
        } else {
            return Err("unexpected file in template export".into());
        };
        if slot.replace(entry.path()).is_some() {
            return Err("unexpected file in template export".into());
        }
    }
    for (part, source) in [("metadata", metadata), ("disk", disk)] {
        let source = source.ok_or("incomplete template export")?;
        let name = veg_common::template_store::part_file(part).ok_or("unknown template part")?;
        fs::rename(source, dir.join(name)).map_err(|_| "cannot name template export")?;
    }
    Ok(())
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
    image: &Path,
    hub: bool,
    export: impl FnOnce(&Path) -> Result<(), String>,
    download: impl FnOnce(&Path) -> Result<(), String>,
    import_dir: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let check = store_check(image);
    let bundled = check.is_ok();
    // A shipped copy that fails its check is reported, never replaced by a second /var copy.
    let shipped = bundled || image.join("artifacts.json").exists();
    if let (Err(error), true) = (&check, shipped) {
        eprintln!("TEMPLATE-IMAGE-COPY-UNUSABLE: {error}");
    }
    if hub && !shipped && !store_valid(store) {
        export(store)?;
    }
    if alias_present {
        return Ok(());
    }
    if bundled {
        return import_dir(image);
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
    let image = Path::new(IMAGE_STORE);
    settle_image_copy(image);
    let hub = hub_role();
    // A power cut can leave the last one behind.
    if unpacking()? {
        crate::incus::api("DELETE", UNPACKER, None, true)?;
    }
    let present = crate::workspace::template_fingerprint().is_ok();
    ensure_with(
        present,
        store,
        image,
        hub,
        export_alias,
        download_store,
        import,
    )?;
    if store_valid(image) {
        // One copy per machine: the image copy replaces an earlier download. The hub keeps
        // its /var store, which a rolled-back OS without the image copy still serves.
        if !hub && store.exists() {
            fs::remove_dir_all(store).map_err(|_| "cannot remove the superseded template store")?;
        }
    } else if hub && store_valid(store) {
        share_with_hub(store)?;
    }
    let current = crate::workspace::template_fingerprint()?;
    for removed in prune(&current, |method, path| {
        crate::incus::api(method, path, None, false)
    })? {
        println!("TEMPLATE-PRUNED: {removed}");
    }
    // Only speed is lost without this, so it never fails the template.
    if let Err(error) = unpack(&current, |method, path, body| {
        crate::incus::api_within(Duration::from_hours(1), method, path, body, true)
    }) {
        eprintln!("TEMPLATE-NOT-UNPACKED: {error}");
    }
    Ok(())
}
/// The name is not a workspace's, so nothing lists it, starts it or counts its size.
const UNPACKER: &str = "/instances/template-unpacker";
pub(crate) fn unpacking() -> Result<bool, String> {
    Ok(crate::incus::api("GET", UNPACKER, None, true)?.is_some())
}
/// Incus unpacks an image into the pool for the first machine made from it: minutes on a slow
/// disk, while the owner waits. Make that machine now and delete it; the unpacked copy stays.
/// Canopy shows the template as being installed meanwhile.
fn unpack(
    current: &str,
    mut api: impl FnMut(
        &str,
        &str,
        Option<&serde_json::Value>,
    ) -> Result<Option<serde_json::Value>, String>,
) -> Result<(), String> {
    let unpacked = format!("/storage-pools/workspaces/volumes/image/{current}");
    if api("GET", &unpacked, None)?.is_some() {
        return Ok(());
    }
    // On a machine that has workspaces the space may be theirs. The next create asks for it.
    if api("GET", "/instances", None)?.is_none_or(|all| all != serde_json::json!([])) {
        return Ok(());
    }
    let made = api(
        "POST",
        "/instances",
        Some(&serde_json::json!({
            "name": "template-unpacker", "type": "virtual-machine", "profiles": [],
            "config": {"security.secureboot": "false", "boot.autostart": "false", "limits.cpu": "1", "limits.memory": "1GiB"},
            "devices": {"root": {"type": "disk", "path": "/", "pool": "workspaces", "size": "15GiB"}},
            "source": {"type": "image", "fingerprint": current}
        })),
    );
    let removed = api("DELETE", UNPACKER, None);
    made?;
    removed?;
    println!("TEMPLATE-UNPACKED: {current}");
    Ok(())
}
/// Delete older VegetableOS template versions that no workspace is based on.
/// Only toolkit images whose every alias is a strictly older `ubuntu-26.04-*` version are
/// candidates; the current and any newer (staged) version always stay.
fn prune(
    current: &str,
    mut api: impl FnMut(&str, &str) -> Result<Option<serde_json::Value>, String>,
) -> Result<Vec<String>, String> {
    let instances = api("GET", "/instances?recursion=1&all-projects=true")?
        .ok_or("workspace inventory missing")?;
    let instances = instances.as_array().ok_or("invalid workspace inventory")?;
    let in_use = |fingerprint: &str| {
        instances.iter().any(|instance| {
            instance["config"]["volatile.base_image"] == fingerprint
                || instance["expanded_config"]["volatile.base_image"] == fingerprint
        })
    };
    let images = api("GET", "/images?recursion=1")?.ok_or("image inventory missing")?;
    let mut removed = Vec::new();
    for image in images.as_array().ok_or("invalid image inventory")? {
        let Some(fingerprint) = image["fingerprint"].as_str() else {
            continue;
        };
        let aliases: Vec<&str> = image["aliases"]
            .as_array()
            .map(|list| list.iter().filter_map(|a| a["name"].as_str()).collect())
            .unwrap_or_default();
        let ours = image["properties"]["variant"] == "vegetableos-toolkit"
            && !aliases.is_empty()
            && aliases.iter().all(|alias| {
                crate::workspace::upgrade_direction(alias).is_ok_and(|d| d == "upgrade")
            });
        if fingerprint == current
            || fingerprint.len() != 64
            || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit())
            || !ours
            || in_use(fingerprint)
        {
            continue;
        }
        api("DELETE", &format!("/images/{fingerprint}"))?;
        removed.push(aliases.join(","));
    }
    Ok(removed)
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
            serde_json::json!({"template_version":"3.6.2","artifacts":artifacts}).to_string(),
        )
        .unwrap();
    }
    #[test]
    fn ensure_uses_the_local_store_before_asking_the_hub() {
        let root = tempfile::tempdir().unwrap();
        let store = root.path().join("workspace-template");
        let image = root.path().join("image");
        assert_eq!(
            ensure_with(
                false,
                &store,
                &image,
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
                &image,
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
            &image,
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
            &image,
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
            &image,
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
    fn ensure_prefers_the_image_copy_over_export_and_download() {
        let root = tempfile::tempdir().unwrap();
        let store = root.path().join("workspace-template");
        let image = root.path().join("image");
        write_store(&image);
        for hub in [true, false] {
            let mut imported = None;
            ensure_with(
                false,
                &store,
                &image,
                hub,
                |_| panic!("export"),
                |_| panic!("download"),
                |path| {
                    imported = Some(path.to_owned());
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(imported.unwrap(), image);
        }
        // The hub with an image copy never exports a second copy to /var.
        ensure_with(
            true,
            &store,
            &image,
            true,
            |_| panic!("export"),
            |_| panic!("download"),
            |_| panic!("import"),
        )
        .unwrap();
        assert!(!store.exists());
    }
    #[test]
    fn export_is_renamed_to_alias_files() {
        let dir = tempfile::tempdir().unwrap();
        let fp = "a".repeat(64);
        fs::write(dir.path().join(format!("meta-{fp}.tar.xz")), b"meta").unwrap();
        fs::write(dir.path().join(format!("{fp}.qcow2")), b"disk").unwrap();
        name_export(dir.path()).unwrap();
        for part in ["metadata", "disk"] {
            let name = veg_common::template_store::part_file(part).unwrap();
            assert!(dir.path().join(name).is_file());
        }
        fs::write(dir.path().join("extra"), b"x").unwrap();
        assert!(name_export(dir.path()).is_err());
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(
            name_export(empty.path()),
            Err("incomplete template export".into())
        );
    }
    #[test]
    fn the_template_is_unpacked_once_before_an_owner_waits_for_it() {
        let run = |unpacked: bool, others: serde_json::Value| {
            let mut calls = Vec::new();
            unpack("abc", |method, path, _| {
                calls.push(format!("{method} {path}"));
                if (method, path) == ("GET", "/instances") {
                    return Ok(Some(others.clone()));
                }
                Ok((method == "GET" && unpacked).then(|| serde_json::json!({})))
            })
            .unwrap();
            calls.retain(|call| !call.starts_with("GET"));
            calls
        };
        let none = || serde_json::json!([]);
        assert_eq!(
            run(false, none()),
            ["POST /instances", "DELETE /instances/template-unpacker"]
        );
        assert!(run(true, none()).is_empty());
        assert!(run(false, serde_json::json!(["/1.0/instances/ws-demo"])).is_empty());
    }
    #[test]
    fn prune_keeps_current_used_and_foreign_images() {
        let fp = |c: char| c.to_string().repeat(64);
        let image = |c: char, alias: &str, variant: &str| {
            serde_json::json!({
                "fingerprint": fp(c),
                "aliases": [{"name": alias}],
                "properties": {"variant": variant}
            })
        };
        let images = serde_json::json!([
            image('a', crate::workspace::TEMPLATE, "vegetableos-toolkit"),
            image('b', "ubuntu-26.04-3.6.0", "vegetableos-toolkit"),
            image('c', "ubuntu-26.04-3.2.0", "vegetableos-toolkit"),
            image('d', "ubuntu-26.04-custom", "other"),
            {"fingerprint": fp('e'), "aliases": [], "properties": {"variant": "vegetableos-toolkit"}},
            image('f', "ubuntu-26.04-3.1.0", "vegetableos-toolkit"),
            image('g', "ubuntu-26.04-3.7.0", "vegetableos-toolkit"),
            image('h', "ubuntu-26.04-03.1.0", "vegetableos-toolkit"),
        ]);
        let instances = serde_json::json!([
            {"name": "ws-a", "config": {"volatile.base_image": fp('b')}},
            {"name": "ws-b", "config": {}, "expanded_config": {"volatile.base_image": fp('f')}}
        ]);
        let mut deleted = Vec::new();
        let removed = prune(&fp('z'), |method, path| match (method, path) {
            ("GET", "/instances?recursion=1&all-projects=true") => Ok(Some(instances.clone())),
            ("GET", "/images?recursion=1") => Ok(Some(images.clone())),
            ("DELETE", path) => {
                deleted.push(path.to_owned());
                Ok(None)
            }
            other => panic!("unexpected {other:?}"),
        })
        .unwrap();
        assert_eq!(deleted, [format!("/images/{}", fp('c'))]);
        assert_eq!(removed, ["ubuntu-26.04-3.2.0"]);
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
