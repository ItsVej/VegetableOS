//! Direct device writes: whole block devices only, no mounted descendants, with
//! exclusive kernel open and a second probe under the lock after confirmation.
use super::{check_interrupted, personalize_text_deferred};
use rustix::fs::{Mode, OFlags};
use serde::Deserialize;
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    process::Command,
};
use veg_common::media;
use zeroize::Zeroizing;
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Probe {
    blockdevices: Vec<Disk>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Disk {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    size: u64,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    tran: Option<String>,
    #[serde(default)]
    serial: Option<String>,
    #[serde(rename = "maj:min")]
    identity: String,
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Disk>,
}
fn mounted(d: &Disk) -> bool {
    d.mountpoints.iter().flatten().any(|s| !s.is_empty()) || d.children.iter().any(mounted)
}
pub(super) fn preflight(path: &Path, input: Option<&Path>) -> Result<(), String> {
    if cfg!(not(target_os = "linux")) {
        return Err("Writing a stick needs Linux or the in-browser configurator. On this computer, use --out <file>.".into());
    }
    if !rustix::process::geteuid().is_root() {
        return Err("Writing a stick needs root: rerun with sudo, or use --out <file> and write it with dd.".into());
    }
    let probe = probe()?;
    let disk = chosen(&probe, path)?;
    if let Some(input) = input {
        // Personalisation replaces the fixed-size VEGCONFIG partition in place;
        // the finished image has exactly the validated input ISO's byte length.
        let size = fs::metadata(input)
            .map_err(|_| "cannot inspect input ISO")?
            .len();
        if disk.size < size {
            return Err(format!(
                "{} is too small: the image needs {size} bytes.",
                path.display()
            ));
        }
    }
    Ok(())
}
fn probe() -> Result<Probe, String> {
    let out = Command::new("lsblk")
        .args([
            "--json",
            "--bytes",
            "--paths",
            "--tree",
            "--output",
            "NAME,TYPE,SIZE,MAJ:MIN,MOUNTPOINTS,MODEL,TRAN,SERIAL",
        ])
        .output()
        .map_err(|_| "Could not run lsblk to check the device.")?;
    if !out.status.success() {
        return Err("Could not run lsblk to check the device.".into());
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|_| "Could not parse the lsblk device safety check.".into())
}
fn chosen<'a>(probe: &'a Probe, path: &Path) -> Result<&'a Disk, String> {
    fn lookup<'a>(disks: &'a [Disk], path: &Path, matches: &mut Vec<&'a Disk>) {
        for disk in disks {
            if Path::new(&disk.name) == path {
                matches.push(disk);
            }
            lookup(&disk.children, path, matches);
        }
    }
    let name = path.display();
    let mut matches = Vec::new();
    lookup(&probe.blockdevices, path, &mut matches);
    let disk = match matches.as_slice() {
        [disk] => *disk,
        [] => {
            return Err(format!(
                "No disk named {name}. Check lsblk -o NAME,MODEL,SIZE,TRAN."
            ));
        }
        _ => {
            return Err(format!(
                "{name} appears more than once in lsblk. Resolve the ambiguous device before retrying."
            ));
        }
    };
    if disk.kind == "part" {
        return Err(format!(
            "{name} is a partition. Name the whole device, for example /dev/sdb."
        ));
    }
    if disk.kind != "disk" && disk.kind != "loop" {
        return Err(format!("{name} is not a whole disk."));
    }
    if mounted(disk) {
        fn mount_name(d: &Disk) -> Option<&str> {
            if d.mountpoints.iter().flatten().any(|s| !s.is_empty()) {
                Some(&d.name)
            } else {
                d.children.iter().find_map(mount_name)
            }
        }
        return Err(format!(
            "{name} has a mounted filesystem. Unmount it first: udisksctl unmount -b {}",
            mount_name(disk).unwrap_or(&disk.name)
        ));
    }
    Ok(disk)
}
#[allow(clippy::cast_precision_loss)]
fn gib(size: u64) -> String {
    format!("{:.1} GiB", size as f64 / 1024_f64.powi(3))
}
fn device_description(disk: &Disk) -> String {
    let clean = |s: &Option<String>| {
        s.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(super::wizard::terminal_text)
    };
    let model = clean(&disk.model);
    let bus = clean(&disk.tran).map(|s| s.to_ascii_uppercase());
    let serial = clean(&disk.serial);
    let mut fields = Vec::new();
    fields.extend(model.clone());
    fields.push(gib(disk.size));
    fields.extend(bus.clone());
    fields.extend(serial.as_ref().map(|s| format!("serial {s}")));
    let mut description = format!(
        "{}: {}",
        super::wizard::terminal_text(&disk.name),
        fields.join(", ")
    );
    if model.is_none() && bus.is_none() && serial.is_none() {
        description.push_str(". No model, bus or serial reported.");
    }
    if let Some(bus) = bus.filter(|s| s != "USB") {
        let _ = write!(description, "\nBus: {bus}. This is not a USB stick.");
    }
    description
}
fn open_device(
    path: &Path,
    confirmed: bool,
    scrub: Option<bool>,
    saved: Option<&Path>,
) -> Result<Option<(File, u64)>, String> {
    // Device discovery and cache bypass are Linux-specific; the macOS owner CLI never
    // writes raw devices (use the in-browser configurator or a Linux computer).
    if cfg!(not(target_os = "linux")) {
        return Err("Writing USB devices needs Linux or the in-browser configurator.".into());
    }
    let path = fs::canonicalize(path).map_err(|_| {
        format!(
            "No disk named {}. Check lsblk -o NAME,MODEL,SIZE,TRAN.",
            path.display()
        )
    })?;
    let before = probe()?;
    let disk = chosen(&before, &path)?;
    let description = device_description(disk);
    if !confirmed
        && !super::wizard::device_gate(&path.display().to_string(), &description, scrub, saved)
            .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let fd = rustix::fs::open(
        &path,
        OFlags::RDWR | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| {
        format!(
            "Cannot exclusively open {}. Unmount it first.",
            path.display()
        )
    })?;
    let file = File::from(fd);
    file.try_lock().map_err(|_| "Device is locked.")?;
    let meta = file
        .metadata()
        .map_err(|_| "Cannot read device identity.")?;
    let id = format!(
        "{}:{}",
        rustix::fs::major(meta.rdev() as _),
        rustix::fs::minor(meta.rdev() as _)
    );
    if !meta.file_type().is_block_device()
        || id != disk.identity
        || chosen(&probe()?, &path)? != disk
    {
        return Err(format!(
            "{} changed since the check. Unplug it, plug it back in and retry.",
            path.display()
        ));
    }
    Ok(Some((file, disk.size)))
}
pub fn prepare(
    input: &Path,
    text: &str,
) -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        Option<Zeroizing<String>>,
    ),
    String,
> {
    // /tmp is often memory, too small for a whole installer.
    let dir = tempfile::tempdir_in("/var/tmp").map_err(|e| e.to_string())?;
    let image = dir.path().join("fleet.iso");
    let (_, next) = personalize_text_deferred(input, text, &image, |_, _| {})?;
    Ok((dir, image, next))
}
pub fn personalize(input: &Path, text: &str, device: &Path, confirmed: bool) -> Result<(), String> {
    let (_dir, image, next) = prepare(input, text)?;
    if write_image(&image, device, confirmed, None, |phase, done, total| {
        let interval = if phase == "Scanning for previous config" {
            256
        } else {
            16
        } * 1024
            * 1024;
        if done == 0 || done == total || done.is_multiple_of(interval) {
            eprintln!("{phase}: {done}/{total} bytes");
        }
    })? {
        if let Some(next) = next {
            println!("{}", next.as_str());
        }
        Ok(())
    } else {
        Err("Device write cancelled. Nothing was written.".into())
    }
}
pub fn write_image(
    image: &Path,
    device: &Path,
    confirmed: bool,
    saved: Option<&Path>,
    progress: impl FnMut(&str, u64, u64),
) -> Result<bool, String> {
    let mut source = File::open(image).map_err(|e| e.to_string())?;
    let partition = media::locate(&mut source)?;
    source.rewind().map_err(|_| "ISO seek failed")?;
    let Some((mut dest, size)) = open_device(device, confirmed, None, saved)? else {
        return Ok(false);
    };
    write_prepared(&mut source, &mut dest, size, device, &partition, progress)
}
// Keep the opened-device transaction together so interruption/failure tests use
// the same scan, pre-erasure, write and cleanup path as real block devices.
pub(super) fn write_prepared(
    source: &mut File,
    dest: &mut File,
    size: u64,
    device: &Path,
    partition: &media::Partition,
    mut progress: impl FnMut(&str, u64, u64),
) -> Result<bool, String> {
    let len = source.metadata().map_err(|e| e.to_string())?.len();
    if size < len {
        return Err(format!(
            "{} is too small: the image needs {}.",
            device.display(),
            gib(len)
        ));
    }
    // The old GPT must be inspected before the new image destroys its pointers.
    check_interrupted()?;
    erase_previous(dest, size, |done, total| {
        progress("Scanning for previous config", done, total);
        check_interrupted()
    })?;
    dest.rewind().map_err(|_| "Device seek failed")?;
    progress("Writing and verifying", 0, len * 2);
    let mut started = false;
    let result = (|| {
        let mut buffer = Zeroizing::new(vec![0; 1024 * 1024]);
        let mut done = 0;
        loop {
            check_interrupted()?;
            let n = source.read(&mut buffer).map_err(|_| "ISO read failed")?;
            if n == 0 {
                break;
            }
            started = true;
            dest.write_all(&buffer[..n])
                .map_err(|_| "Device write failed")?;
            done += n as u64;
            progress("Writing and verifying", done, len * 2);
        }
        dest.sync_all().map_err(|_| "Device sync failed")?;
        #[cfg(target_os = "linux")]
        rustix::fs::fadvise(&dest, 0, None, rustix::fs::Advice::DontNeed)
            .map_err(|_| "Device cache eviction failed")?;
        source.rewind().map_err(|_| "ISO seek failed")?;
        dest.rewind().map_err(|_| "Device seek failed")?;
        let mut readback = Zeroizing::new(vec![0; buffer.len()]);
        let mut remaining = len;
        while remaining > 0 {
            check_interrupted()?;
            let n =
                usize::try_from(remaining.min(buffer.len() as u64)).map_err(|_| "Device range")?;
            source
                .read_exact(&mut buffer[..n])
                .map_err(|_| "ISO verification read failed")?;
            dest.read_exact(&mut readback[..n])
                .map_err(|_| "Device verification read failed")?;
            if buffer[..n] != readback[..n] {
                return Err("Device verification failed".into());
            }
            remaining -= n as u64;
            progress("Writing and verifying", len * 2 - remaining, len * 2);
        }
        Ok(())
    })();
    if let Err(error) = result {
        if started {
            // Do not check the interrupt flag while erasing: finish this cleanup.
            let scrub = media::replace_verified(dest, partition, &vec![0; media::fat::SIZE]);
            return Err(format!(
                "Writing to {} failed: {error}. {}",
                device.display(),
                if scrub.is_ok() {
                    "VEGCONFIG was zeroed and verified. Other partial image data may remain."
                } else {
                    "VEGCONFIG cleanup failed. The device may hold secrets; run veg iso scrub before reuse."
                }
            ));
        }
        return Err(error);
    }
    Ok(true)
}
pub(super) fn erase_previous(
    file: &mut File,
    size: u64,
    progress: impl FnMut(u64, u64) -> Result<(), String>,
) -> Result<(), String> {
    // Complete the read-only scan before erasing any candidate.
    for old in media::previous_configs(file, size, progress)? {
        media::zero_verified(file, &old, |_, _| {})?;
    }
    Ok(())
}
pub fn scrub(path: &Path, full: bool) -> Result<(), String> {
    cliclack::intro("VegetableOS · Scrub installer").map_err(|e| e.to_string())?;
    let meta = fs::symlink_metadata(path).map_err(|_| "Could not inspect the scrub target.")?;
    let (mut file, len) = if meta.file_type().is_block_device() || meta.is_symlink() {
        let Some(opened) = open_device(path, false, Some(full), None)? else {
            cliclack::outro_cancel("Scrub cancelled. Nothing was written.")
                .map_err(|e| e.to_string())?;
            return Ok(());
        };
        opened
    } else if meta.is_file() {
        if full
            && !super::wizard::device_gate(
                &path.display().to_string(),
                "ISO file: erase and verify the entire file.",
                Some(true),
                None,
            )
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        let fd = rustix::fs::open(
            path,
            OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| "Could not open the ISO for scrub.")?;
        let file = File::from(fd);
        file.try_lock().map_err(|_| "The ISO is in use.")?;
        let len = file
            .metadata()
            .map_err(|_| "Could not read the ISO size.")?
            .len();
        (file, len)
    } else {
        return Err("Scrub needs a whole device or an ISO file.".into());
    };
    if full {
        media::zero_verified(
            &mut file,
            &media::Partition {
                offset: 0,
                size: len,
            },
            |done, total| {
                eprint!("\rErasing and verifying whole device: {done}/{total} bytes");
            },
        )?;
        eprintln!();
        cliclack::outro("Scrubbed. All logical sectors were zeroed and verified. Write a generic installer before booting it.")
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    let intact = media::locate_device(&mut file, len).is_ok();
    let partition = media::locate_for_scrub(&mut file, len)?;
    media::replace_verified(&mut file, &partition, &vec![0; media::fat::SIZE])?;
    file.seek(SeekFrom::Start(partition.offset))
        .map_err(|_| "Could not read back the scrubbed extent.")?;
    let message = if intact {
        format!(
            "Scrubbed. {} has its current settings zeroed and verified. Use veg iso scrub --full for older or unknown media history.",
            super::wizard::terminal_text(&path.display().to_string())
        )
    } else {
        format!(
            "Scrubbed. The settings on {} were zeroed and verified.\n   The installer on it is incomplete: write a generic installer\n   before booting it. Use veg iso scrub --full for older or unknown media history.",
            super::wizard::terminal_text(&path.display().to_string())
        )
    };
    cliclack::outro(message).map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn descriptions_omit_missing_fields_and_warn_on_non_usb_bus() {
        let mut disk: Disk = serde_json::from_str(r#"{"name":"/dev/loop0","type":"loop","size":1073741824,"maj:min":"7:0","mountpoints":[]}"#).unwrap();
        assert_eq!(
            device_description(&disk),
            "/dev/loop0: 1.0 GiB. No model, bus or serial reported."
        );
        disk.name = "/dev/sdb".into();
        disk.model = Some(" SanDisk Ultra ".into());
        disk.tran = Some("usb".into());
        disk.serial = Some("4C530001".into());
        assert_eq!(
            device_description(&disk),
            "/dev/sdb: SanDisk Ultra, 1.0 GiB, USB, serial 4C530001"
        );
        disk.tran = Some("sata".into());
        assert!(device_description(&disk).ends_with("Bus: SATA. This is not a USB stick."));
    }

    #[test]
    fn refuses_system_mounted_partition_and_ambiguous_devices() {
        let mut p: Probe = serde_json::from_str(r#"{"blockdevices":[{"name":"/dev/fake","type":"disk","size":4000000000,"maj:min":"8:0","mountpoints":[null],"children":[{"name":"/dev/fake1","type":"part","size":1000,"maj:min":"8:1","mountpoints":["/"]}]}]}"#).unwrap();
        assert!(chosen(&p, Path::new("/dev/fake")).is_err());
        p.blockdevices[0].children[0].mountpoints = vec![Some("/media/usb".into())];
        assert!(chosen(&p, Path::new("/dev/fake")).is_err());
        p.blockdevices[0].children.clear();
        assert!(chosen(&p, Path::new("/dev/fake")).is_ok());
        assert!(chosen(&p, Path::new("/dev/fake1")).is_err());
        p.blockdevices.push(p.blockdevices[0].clone());
        assert!(
            chosen(&p, Path::new("/dev/fake"))
                .unwrap_err()
                .contains("ambiguous")
        );
        p.blockdevices.pop();
        p.blockdevices[0].kind = "part".into();
        assert!(chosen(&p, Path::new("/dev/fake")).is_err());
    }
}
