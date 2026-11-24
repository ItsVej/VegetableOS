//! Per-instance, owner-visible credentials and Windows first-boot media.
use crate::{incus::api, workspace};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub(crate) const VERSION: &str = "desktop-v1";
pub(crate) const CONFIG: &str = "user.vegetableos.windows-setup";
pub(crate) const COMPLETE: &str = "user.vegetableos.windows-setup-complete";
pub(crate) const LICENSE_REVIEWED: &str = "user.vegetableos.windows-license-reviewed";
pub(crate) const DEVICE: &str = "setup";
const ANSWER: &str = include_str!("../../../templates/windows-11/desktop-unattend.xml");
const NETWORK: &str = include_str!("../../../templates/windows-11/configure-network.ps1");
const FINISH: &str = include_str!("../../../templates/windows-11/finish-setup.ps1");
/// Windows OpenSSH's host key name. The pair travels only on this one-time disc.
const HOST_KEY: &str = "ssh_host_ed25519_key";

pub(crate) fn identity(instance: &Value) -> Result<&str, String> {
    instance["config"]["volatile.uuid"]
        .as_str()
        .filter(|id| veg_common::validation::valid_uuid(id))
        .ok_or_else(|| "Windows workspace ID is unavailable".into())
}

pub(crate) fn enabled(instance: &Value) -> bool {
    instance["config"][CONFIG] == VERSION
}

pub(crate) fn completed(instance: &Value) -> Result<bool, String> {
    match instance["config"][COMPLETE].as_str() {
        None if instance["config"][COMPLETE].is_null() => Ok(false),
        Some(id) if enabled(instance) && id == identity(instance)? => Ok(true),
        _ => Err("Windows setup completion does not match the workspace identity".into()),
    }
}

fn volume(id: &str) -> String {
    format!("win-setup-{id}")
}

pub(crate) fn device(instance: &Value) -> Result<Value, String> {
    let source = volume(identity(instance)?);
    Ok(json!({"type":"disk","pool":"workspaces","source":source,"io.bus":"usb","readonly":"true"}))
}

const CREDENTIALS: &str = "/var/lib/vegetableos/windows-credentials";

fn credential_file(id: &str) -> PathBuf {
    Path::new(CREDENTIALS).join(id)
}

pub(crate) fn ensure_credentials_directory() -> Result<(), String> {
    let dir = Path::new(CREDENTIALS);
    crate::init::safe_path(dir)?;
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.to_string()),
    }
    let metadata = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o777 != 0o700 {
        return Err("insecure Windows credentials directory".into());
    }
    Ok(())
}

fn valid_password(password: &str) -> bool {
    password
        .strip_prefix("Vg!")
        .is_some_and(|suffix| suffix.len() == 40 && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn read_password(file: &Path) -> Result<Option<Zeroizing<String>>, String> {
    crate::init::safe_path(file)?;
    match fs::symlink_metadata(file) {
        Ok(metadata)
            if metadata.is_file()
                && metadata.len() == 43
                && metadata.uid() == 0
                && metadata.mode() & 0o777 == 0o600 =>
        {
            let password = Zeroizing::new(fs::read_to_string(file).map_err(|e| e.to_string())?);
            if !valid_password(&password) {
                return Err("invalid Windows initial password".into());
            }
            Ok(Some(password))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err("insecure Windows credentials file".into()),
    }
}

fn saved_or_new_password(id: &str) -> Result<Zeroizing<String>, String> {
    ensure_credentials_directory()?;
    let file = credential_file(id);
    if let Some(password) = read_password(&file)? {
        return Ok(password);
    }
    let random = veg_common::identity::random_hex(20)?;
    let password = Zeroizing::new(format!("Vg!{}", random.as_str()));
    // The caller holds the workspace lock. Persist the secret before creating
    // media so retries keep the same password.
    crate::init::write_changed(&file, &password, 0o600, false)?;
    Ok(password)
}

fn render_answer(password: &str, license_reviewed: bool) -> Result<Zeroizing<String>, String> {
    if !valid_password(password) {
        return Err("invalid Windows initial password".into());
    }
    Ok(Zeroizing::new(
        ANSWER
            .replace("VEGETABLEOS_GENERATED_PASSWORD", password)
            .replace(
                "VEGETABLEOS_LICENSE_REVIEWED",
                if license_reviewed { "true" } else { "false" },
            ),
    ))
}

pub(crate) fn private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|e| e.to_string())
}

/// Called before first start under the workspace lock.
pub(crate) fn ensure_media(instance: &Value, address: &str) -> Result<(), String> {
    let id = identity(instance)?;
    let name = volume(id);
    let path = format!("/storage-pools/workspaces/volumes/custom/{name}");
    if let Some(existing) = api("GET", &path, None, true)? {
        if existing["content_type"] != "iso" {
            return Err("Windows setup volume must be an ISO".into());
        }
        return Ok(());
    }
    let password = saved_or_new_password(id)?;

    let dir = tempfile::Builder::new()
        .prefix("windows-setup-")
        .tempdir_in(workspace::runtime_directory()?)
        .map_err(|e| e.to_string())?;
    let disc = dir.path().join("disc");
    fs::create_dir(&disc).map_err(|e| e.to_string())?;
    private_file(
        &disc.join("Autounattend.xml"),
        render_answer(&password, instance["config"][LICENSE_REVIEWED] == "true")?.as_bytes(),
    )?;
    private_file(&disc.join("configure-network.ps1"), NETWORK.as_bytes())?;
    private_file(&disc.join("finish-setup.ps1"), FINISH.as_bytes())?;
    host_key(instance, dir.path(), &disc)?;
    private_file(
        &disc.join("network.json"),
        json!({"address":address,"id":id}).to_string().as_bytes(),
    )?;
    let iso = dir.path().join("setup.iso");
    private_file(&iso, b"")?;
    let iso = iso.to_str().ok_or("invalid setup disc path")?;
    let args = [
        "-as",
        "mkisofs",
        "-quiet",
        "-V",
        "VEGSETUP",
        "-J",
        "-R",
        "-o",
        iso,
        disc.to_str().ok_or("invalid path")?,
    ];
    workspace::command_status("/usr/bin/xorriso", &args, None)
        .map_err(|_| "could not build Windows setup disc")?;
    workspace::command_status(
        "/usr/bin/incus",
        &[
            "storage",
            "volume",
            "import",
            "workspaces",
            iso,
            &name,
            "--type=iso",
            "--quiet",
        ],
        None,
    )
    .map_err(|_| "could not import Windows setup disc")?;
    Ok(())
}

/// Generates the guest's SSH host key on the node and pins its public half before
/// the disc exists, so Canopy verifies the first connection without a guest report.
fn host_key(instance: &Value, work: &Path, disc: &Path) -> Result<(), String> {
    fn failed<E>(_: E) -> &'static str {
        "could not generate the Windows SSH host key"
    }
    let keys = work.join("host-key");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&keys)
        .map_err(failed)?;
    let private = keys.join(HOST_KEY);
    workspace::command_status(
        "/usr/bin/ssh-keygen",
        &[
            "-q",
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            "",
            "-f",
            private.to_str().ok_or("invalid Windows host key path")?,
        ],
        None,
    )
    .map_err(failed)?;
    let secret = Zeroizing::new(fs::read(&private).map_err(failed)?);
    let public = fs::read_to_string(private.with_extension("pub")).map_err(failed)?;
    let public = crate::windows_context::pin_host_key(instance, &public)?;
    private_file(&disc.join(HOST_KEY), &secret)?;
    private_file(&disc.join(format!("{HOST_KEY}.pub")), public.as_bytes())
}

pub(crate) fn discard_finished_media(name: &str, instance: &Value) -> Result<bool, String> {
    if !enabled(instance) {
        return Ok(false);
    }
    let id = identity(instance)?;
    let actual = &instance["expanded_devices"][DEVICE];
    let already_complete = completed(instance)?;
    if !actual.is_null() {
        if actual != &device(instance)? {
            return Err("Windows setup disc does not match the workspace identity".into());
        }
        if !already_complete {
            let log =
                workspace::command_status("/usr/bin/incus", &["console", name, "--show-log"], None)
                    .unwrap_or_default();
            if !has_completion(&log, id) {
                return Ok(false);
            }
            api(
                "PATCH",
                &format!("/instances/{name}"),
                Some(&json!({"config":{(COMPLETE):id}})),
                false,
            )?;
        }
        // PATCH merges device maps. Use Incus's device removal operation so the
        // setup disc actually disappears, even when Windows is running.
        workspace::command_status(
            "/usr/bin/incus",
            &["config", "device", "remove", name, DEVICE],
            None,
        )?;
    } else if !already_complete {
        return Ok(false);
    }
    let path = setup_volume_path(id);
    if let Some(media) = api("GET", &path, None, true)?
        && media["content_type"] == "iso"
        && media["used_by"].as_array().is_some_and(Vec::is_empty)
    {
        api("DELETE", &path, None, false)?;
    }
    Ok(true)
}

fn setup_volume_path(id: &str) -> String {
    format!("/storage-pools/workspaces/volumes/custom/{}", volume(id))
}

pub(crate) fn forget(name: &str, instance: &Value) -> Result<(), String> {
    if !enabled(instance) {
        return Ok(());
    }
    let id = identity(instance)?;
    let actual = &instance["expanded_devices"][DEVICE];
    if !actual.is_null() {
        if actual != &device(instance)? || actual != &instance["devices"][DEVICE] {
            return Err("Windows setup disc does not match the workspace identity".into());
        }
        workspace::command_status(
            "/usr/bin/incus",
            &["config", "device", "remove", name, DEVICE],
            None,
        )?;
    }
    let path = setup_volume_path(id);
    if let Some(media) = api("GET", &path, None, true)? {
        if media["content_type"] != "iso" || media["used_by"] != json!([]) {
            return Err("Windows setup disc is still in use or has changed".into());
        }
        api("DELETE", &path, None, false)?;
    }
    let file = credential_file(id);
    crate::init::safe_path(&file)?;
    match fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn has_completion(log: &str, id: &str) -> bool {
    let marker = format!("VEGETABLEOS_SETUP_COMPLETE:{id}");
    log.lines().any(|line| line == marker)
}

pub(crate) fn watch(name: &str) -> Result<(), String> {
    use std::{thread::sleep, time::Duration};
    workspace::validate_name(name)?;
    if name.starts_with("ws-") || crate::init::effective_uid()? != "0" {
        return Err("Windows setup watcher requires root and a Windows workspace".into());
    }
    // Windows Setup restarts the VM, so only a sustained stop ends the watch.
    let mut stopped = 0;
    for _ in 0..720 {
        if let Ok(_lock) = workspace::operation_lock() {
            let Some(instance) = api("GET", &format!("/instances/{name}"), None, true)? else {
                return Ok(());
            };
            if !crate::windows_workspace::is_pilot(&instance)
                || !enabled(&instance)
                || discard_finished_media(name, &instance)?
            {
                return Ok(());
            }
            stopped = if instance["status_code"] == 102 {
                stopped + 1
            } else {
                0
            };
            if stopped >= 12 {
                return Ok(());
            }
        }
        sleep(Duration::from_secs(5));
    }
    Err("Windows first sign-in has not been confirmed".into())
}

pub(crate) fn reveal(name: &str) -> Result<Value, String> {
    workspace::validate_name(name)?;
    let instance = api("GET", &format!("/instances/{name}"), None, true)?
        .filter(crate::windows_workspace::is_pilot)
        .filter(|instance| instance["name"] == name && !name.starts_with("ws-"))
        .filter(enabled)
        .ok_or("Windows initial password is unavailable")?;
    let password = read_password(&credential_file(identity(&instance)?))?
        .ok_or("Start this workspace to generate its initial password")?;
    Ok(json!({"username":"veg","password":password.as_str()}))
}

#[test]
fn answer_contains_only_the_generated_password_and_never_interpolates_xml() {
    let password = "Vg!0123456789abcdef0123456789abcdef01234567";
    assert_eq!(
        render_answer(password, false)
            .unwrap()
            .matches(password)
            .count(),
        2
    );
    assert!(render_answer("<malicious/>", true).is_err());
    for reviewed in [false, true] {
        let answer = render_answer(password, reviewed).unwrap();
        assert!(answer.contains(&format!("<HideEULAPage>{reviewed}</HideEULAPage>")));
        assert!(!answer.contains("VEGETABLEOS_LICENSE_REVIEWED"));
    }
}

#[test]
fn completion_requires_the_exact_workspace_identity() {
    let id = "7b705918-ad23-4c37-8641-eaed91091a96";
    assert!(has_completion(
        &format!("other log\r\nVEGETABLEOS_SETUP_COMPLETE:{id}\r\n"),
        id
    ));
    assert!(!has_completion(
        &format!("prefix VEGETABLEOS_SETUP_COMPLETE:{id}"),
        id
    ));
    assert!(!has_completion(
        "VEGETABLEOS_SETUP_COMPLETE:another-workspace",
        id
    ));
}

#[test]
fn a_completed_workspace_detaches_its_disc_before_deleting_the_volume() {
    use std::{cell::Cell, rc::Rc};

    let id = "7b705918-ad23-4c37-8641-eaed91091a96";
    let mut instance = json!({"config":{(CONFIG):VERSION,(COMPLETE):id,"volatile.uuid":id}});
    instance["expanded_devices"][DEVICE] = device(&instance).unwrap();
    let step = Rc::new(Cell::new(0));
    crate::panic::EFFECT.with(|slot| {
        let step = step.clone();
        *slot.borrow_mut() = Some(Box::new(move |effect, args| {
            assert_eq!(effect, "workspace-command");
            assert_eq!(
                args,
                json!([
                    "/usr/bin/incus",
                    ["config", "device", "remove", "win-test", "setup"]
                ])
            );
            assert_eq!(step.replace(1), 0);
            Ok(json!({"success":true}))
        }));
    });
    crate::incus::TEST_API.with(|slot| {
        let step = step.clone();
        *slot.borrow_mut() = Some(Box::new(move |method, path| {
            assert_eq!(
                path,
                format!("/storage-pools/workspaces/volumes/custom/{}", volume(id))
            );
            match method {
                "GET" => {
                    assert_eq!(step.replace(2), 1);
                    Ok(Some(json!({"content_type":"iso","used_by":[]})))
                }
                "DELETE" => {
                    assert_eq!(step.replace(3), 2);
                    Ok(None)
                }
                _ => panic!("unexpected Incus request: {method}"),
            }
        }));
    });
    assert!(discard_finished_media("win-test", &instance).unwrap());
    assert_eq!(step.get(), 3);
    crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    crate::panic::EFFECT.with(|slot| *slot.borrow_mut() = None);
}
