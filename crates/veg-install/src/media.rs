//! Live-only transport. Filesystem contents are never mounted or logged.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    process::Command,
};
use veg_common::{
    install_config::fleet::MediaConfig,
    media::{self, Partition},
};
use veg_install::{
    Device, Snapshot,
    firstboot::{self, PENDING},
};
use zeroize::Zeroizing;

pub struct Config {
    pub text: Zeroizing<String>,
    pub parsed: MediaConfig,
    pub partition: Partition,
}
pub fn read(boot: &Device) -> Result<Option<Config>, String> {
    let mut file = File::open(&boot.name).map_err(|_| "cannot open whole boot device")?;
    let partition = media::locate_device(&mut file, boot.size)?;
    let Some(text) = media::read_config(&mut file, &partition)? else {
        return Ok(None);
    };
    let parsed = MediaConfig::parse(&text)?;
    Ok(Some(Config {
        text,
        parsed,
        partition,
    }))
}

fn command(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|_| format!("{program} could not start"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed during config handoff"))
    }
}

// bootc to-disk finalizes and unmounts its target. Reopen the one ext4 root
// partition it created; never guess another disk or search by a global label.
pub fn carry(disk: &Device, snapshot: &Snapshot, text: &str) -> Result<(), String> {
    let disks: Vec<_> = snapshot
        .blockdevices
        .iter()
        .filter(|d| d.name == disk.name && d.serial == disk.serial && d.size == disk.size)
        .collect();
    let [target] = disks.as_slice() else {
        return Err("installed target identity changed".into());
    };
    let roots: Vec<_> = target
        .children
        .iter()
        .filter(|d| d.kind == "part" && d.fstype.as_deref() == Some("ext4"))
        .collect();
    let [root] = roots.as_slice() else {
        return Err("cannot uniquely identify installed ext4 root".into());
    };
    let mount = Path::new("/run/vegetableos-target");
    fs::create_dir_all(mount).map_err(|_| "cannot create handoff mount")?;
    command(
        "mount",
        &["--", &root.name, mount.to_str().ok_or("handoff mount")?],
    )?;
    let result = (|| {
        let var = installed_var(mount)?;
        // bootc must supply var/lib. Only vegetableos/ and the private file
        // below it may be created here, and both are labelled below.
        if !var.join("lib").is_dir()
            || fs::symlink_metadata(var.join("lib")).is_ok_and(|m| m.is_symlink())
        {
            return Err("installed stateroot var/lib must exist as a directory".into());
        }
        let dest = var.join(PENDING.strip_prefix("var/").ok_or("handoff path")?);
        firstboot::private_write(&dest, text)
            .map_err(|_| "cannot persist private firstboot config")?;
        // Label for the logical /var/lib/vegetableos path, not its temporary
        // mounted sysroot path. Fedora's file_contexts maps it to var_lib_t.
        command(
            "chcon",
            &[
                "-t",
                "var_lib_t",
                dest.parent().and_then(Path::to_str).ok_or("handoff path")?,
                dest.to_str().ok_or("handoff path")?,
            ],
        )?;
        File::open(&var)
            .and_then(|f| f.sync_all())
            .map_err(|_| "cannot sync handoff")?;
        Ok(())
    })();
    let unmounted = command("umount", &[mount.to_str().ok_or("handoff mount")?]);
    result.and(unmounted)
}

// Composefs deployment/var is a relative link into state/os/<stateroot>/var.
// Resolve it beneath this mounted target before the private writer's link check.
fn installed_var(mount: &Path) -> Result<std::path::PathBuf, String> {
    let root = fs::canonicalize(mount).map_err(|_| "cannot resolve installed root")?;
    let mut vars = std::collections::BTreeSet::new();
    let mut consider = |path: &Path| -> Result<(), String> {
        if !path.is_dir() {
            return Ok(());
        }
        let real = fs::canonicalize(path).map_err(|_| "cannot resolve deployment var")?;
        if !real.starts_with(&root) {
            return Err("deployment var escapes installed root".into());
        }
        vars.insert(real);
        Ok(())
    };
    for prefix in [root.join("state/deploy"), root.join("ostree/deploy")] {
        if let Ok(entries) = fs::read_dir(prefix) {
            for entry in entries {
                consider(
                    &entry
                        .map_err(|_| "cannot inspect deployment")?
                        .path()
                        .join("var"),
                )?;
            }
        }
    }
    consider(&root.join("var"))?;
    if vars.len() != 1 {
        return Err("cannot uniquely identify installed deployment var".into());
    }
    vars.into_iter()
        .next()
        .ok_or_else(|| "missing installed var".into())
}

/// Returns false only when opening a read-only medium is impossible. Every
/// writable-medium write/verification error aborts with a secret-free reason.
pub fn wipe(boot: &Device, expected: &Partition) -> Result<bool, String> {
    let name = Path::new(&boot.name)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid boot device")?;
    if fs::read_to_string(format!("/sys/class/block/{name}/ro")).is_ok_and(|s| s.trim() == "1") {
        return Ok(false);
    }
    let Some(mut file) =
        writable_medium(OpenOptions::new().read(true).write(true).open(&boot.name))?
    else {
        return Ok(false);
    };
    let meta = file
        .metadata()
        .map_err(|_| "cannot identify opened boot medium")?;
    let identity = format!(
        "{}:{}",
        rustix::fs::major(meta.rdev()),
        rustix::fs::minor(meta.rdev())
    );
    if !meta.file_type().is_block_device() || boot.major_minor.as_deref() != Some(&identity) {
        return Err("opened boot medium major:minor changed; refusing config wipe".into());
    }
    wipe_partition(&mut file, boot.size, expected)?;
    Ok(true)
}
fn writable_medium(opened: std::io::Result<File>) -> Result<Option<File>, String> {
    match opened {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.raw_os_error() == Some(30) => Ok(None), // EROFS (optical): warning path
        Err(_) => Err("cannot open boot medium to erase VEGCONFIG".into()),
    }
}
fn wipe_partition(file: &mut File, size: u64, expected: &Partition) -> Result<(), String> {
    if media::locate_device(file, size)? != *expected {
        return Err("boot medium GPT changed; refusing config wipe".into());
    }
    zero(file, expected)
}
fn zero(file: &mut File, partition: &Partition) -> Result<(), String> {
    file.seek(SeekFrom::Start(partition.offset))
        .map_err(|_| "config wipe seek failed")?;
    let buffer = vec![0u8; 64 * 1024];
    for _ in 0..partition.size / buffer.len() as u64 {
        file.write_all(&buffer).map_err(|_| "config wipe failed")?;
    }
    file.sync_all().map_err(|_| "config wipe sync failed")?;
    // Evict clean cached pages only after fsync: the subsequent read must
    // observe the medium, not our just-written page cache. GPT extents are
    // sector-aligned; advise the whole device to cover partial boundary pages.
    rustix::fs::fadvise(&*file, 0, None, rustix::fs::Advice::DontNeed)
        .map_err(|_| "config wipe cache eviction failed")?;
    verify_zero(file, partition)
}
fn verify_zero(file: &mut (impl Read + Seek), partition: &Partition) -> Result<(), String> {
    file.seek(SeekFrom::Start(partition.offset))
        .map_err(|_| "config verify seek failed")?;
    let mut read = Zeroizing::new(vec![0; 64 * 1024]);
    for _ in 0..partition.size / read.len() as u64 {
        file.read_exact(&mut read)
            .map_err(|_| "config wipe readback failed")?;
        if read.iter().any(|b| *b != 0) {
            return Err("config wipe verification failed".into());
        }
    }
    Ok(())
}
#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;

/// Hold this open, exclusively locked handle through claim and installation.
/// Revalidate both GPT and original text under the lock before consuming secrets.
pub fn claim_lock(boot: &Device, config: &Config) -> Result<File, String> {
    // The live ISO partition is mounted. Claim only the unmounted config
    // partition, with a kernel-enforced exclusive open (not just flock).
    let partition = boot
        .children
        .iter()
        .find(|d| {
            d.kind == "part"
                && d.name
                    .strip_prefix(&boot.name)
                    .is_some_and(|v| v == "3" || v == "p3")
        })
        .ok_or("cannot identify config partition device")?;
    let fd = rustix::fs::open(
        &partition.name,
        rustix::fs::OFlags::RDWR | rustix::fs::OFlags::EXCL | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|_| "fleet hub requires writable exclusive media; refusing hub role")?;
    let mut file = File::from(fd);
    file.try_lock()
        .map_err(|_| "boot medium is locked by another installer; refusing claim")?;
    let meta = file
        .metadata()
        .map_err(|_| "cannot identify claim medium")?;
    let identity = format!(
        "{}:{}",
        rustix::fs::major(meta.rdev()),
        rustix::fs::minor(meta.rdev())
    );
    if !meta.file_type().is_block_device() || partition.major_minor.as_deref() != Some(&identity) {
        return Err("opened claim medium major:minor changed".into());
    }
    validate_claim_source(
        &mut File::open(&boot.name).map_err(|_| "cannot reopen boot medium")?,
        boot.size,
        config,
    )?;
    if media::read_config(
        &mut file,
        &Partition {
            offset: 0,
            size: config.partition.size,
        },
    )?
    .as_deref()
    .map(String::as_str)
        != Some(config.text.as_str())
    {
        return Err("config partition changed before claim".into());
    }
    Ok(file)
}
fn validate_claim_source(file: &mut File, size: u64, config: &Config) -> Result<(), String> {
    if media::locate_device(file, size)? != config.partition
        || media::read_config(file, &config.partition)?
            .as_deref()
            .map(String::as_str)
            != Some(config.text.as_str())
    {
        return Err("claim medium changed; abort and reboot".into());
    }
    Ok(())
}
/// No intermediate erase state: the full partition is replaced in ONE write.
pub fn claim(
    file: &mut File,
    config: &Config,
    marker: veg_common::install_config::fleet::Claim,
    before_write: impl FnOnce(),
) -> Result<(), String> {
    let MediaConfig::Fleet(fleet) = &config.parsed else {
        return Err("not fleet media".into());
    };
    let claimed = fleet.claimed_text(marker)?;
    let bytes = media::fat::image(&claimed)?;
    let partition = Partition {
        offset: if file
            .metadata()
            .map_err(|_| "claim metadata")?
            .file_type()
            .is_block_device()
        {
            0
        } else {
            config.partition.offset
        },
        size: config.partition.size,
    };
    before_write();
    media::replace_verified(file, &partition, &bytes)?;
    if media::read_config(file, &partition)?
        .as_deref()
        .map(String::as_str)
        != Some(claimed.as_str())
    {
        return Err("claim metadata readback failed; personalise again".into());
    }
    Ok(())
}
