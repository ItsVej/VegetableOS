//! Bounded offline GPT/FAT media contract shared by personaliser and installer.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};
use zeroize::Zeroizing;
pub mod fat;
pub const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];

#[derive(Debug, PartialEq, Eq)]
pub struct Partition {
    pub offset: u64,
    pub size: u64,
}
#[must_use]
pub fn number(b: &[u8], at: usize, len: usize) -> u64 {
    b[at..at + len]
        .iter()
        .rev()
        .fold(0, |v, n| (v << 8) | u64::from(*n))
}
/// # Errors
/// Returns an I/O error if the bounded extent cannot be read.
pub fn read_at(file: &mut File, offset: u64, size: usize) -> Result<Vec<u8>, String> {
    if size > fat::SIZE {
        return Err("media read exceeds 16 MiB".into());
    }
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| e.to_string())?;
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}
fn header(file: &mut File, lba: u64, sectors: u64) -> Result<Vec<u8>, String> {
    let mut b = read_at(file, lba * 512, 512)?;
    let size = number(&b, 12, 4);
    if &b[..8] != b"EFI PART"
        || number(&b, 8, 4) != 0x0001_0000
        || !(92..=512).contains(&size)
        || number(&b, 24, 8) != lba
        || number(&b, 32, 8) >= sectors
        || number(&b, 40, 8) > number(&b, 48, 8)
        || number(&b, 48, 8) >= sectors
    {
        return Err("invalid GPT header".into());
    }
    let crc = number(&b, 16, 4);
    b[16..20].fill(0);
    if u64::from(crc32fast::hash(
        &b[..usize::try_from(size).map_err(|_| "GPT header size")?],
    )) != crc
    {
        return Err("GPT header checksum mismatch".into());
    }
    Ok(b)
}
fn table(file: &mut File, h: &[u8], sectors: u64) -> Result<Vec<u8>, String> {
    let (count, size, start) = (number(h, 80, 4), number(h, 84, 4), number(h, 72, 8));
    if !(3..=4096).contains(&count)
        || size != 128
        || start < 2
        || start >= sectors
        || count * size > (sectors - start) * 512
    {
        return Err("unsupported GPT partition table".into());
    }
    let bytes = read_at(
        file,
        start * 512,
        usize::try_from(count * size).map_err(|_| "GPT table size")?,
    )?;
    if u64::from(crc32fast::hash(&bytes)) != number(h, 88, 4) {
        return Err("GPT partition checksum mismatch".into());
    }
    Ok(bytes)
}
/// Locate config in a regular ISO file, requiring the backup GPT at EOF.
/// # Errors
/// Rejects invalid GPT or a missing FAT identity.
pub fn locate(file: &mut File) -> Result<Partition, String> {
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let p = locate_device(file, len)?;
    let boot = read_at(file, p.offset, 512)?;
    if &boot[43..54] != b"VEGCONFIG  " || &boot[510..512] != b"\x55\xaa" {
        return Err("partition 3 is not VEGCONFIG FAT16".into());
    }
    Ok(p)
}

/// Validate the hybrid GPT on a whole device, including optical drives. The
/// ISO's backup GPT may precede unused space at the end of a USB stick.
/// # Errors
/// Rejects corrupt, overlapping or out-of-device GPT extents.
pub fn locate_device(file: &mut File, len: u64) -> Result<Partition, String> {
    locate_gpt(file, len, true)
}
/// Locate a bounded config extent using the primary GPT only, for erasure of
/// interrupted device writes. Never used to install or personalise media.
/// # Errors
/// Rejects invalid primary checksums, bounds and overlaps.
pub fn locate_for_scrub(file: &mut File, len: u64) -> Result<Partition, String> {
    locate_gpt(file, len, false)
}
fn locate_gpt(file: &mut File, len: u64, backup_required: bool) -> Result<Partition, String> {
    if len < 4096 || !len.is_multiple_of(512) {
        return Err("invalid ISO size".into());
    }
    let sectors = len / 512;
    let h = header(file, 1, sectors)?;
    let backup = number(&h, 32, 8);
    if backup_required && file.metadata().is_ok_and(|m| m.is_file()) && backup != sectors - 1 {
        return Err("GPT backup is not at end of ISO".into());
    }
    let entries = table(file, &h, sectors)?;
    if backup_required {
        let bh = header(file, backup, sectors)?;
        if number(&bh, 32, 8) != 1
            || h[40..72] != bh[40..72]
            || entries != table(file, &bh, sectors)?
        {
            return Err("GPT primary and backup disagree".into());
        }
    }
    config_extent(&h, &entries)
}
fn config_extent(h: &[u8], entries: &[u8]) -> Result<Partition, String> {
    let e = &entries[256..384];
    let (start, end) = (number(e, 32, 8), number(e, 40, 8));
    if e[..16] != BASIC_DATA
        || start < number(h, 40, 8)
        || end > number(h, 48, 8)
        || end < start
        || end - start + 1 != (fat::SIZE as u64) / 512
    {
        return Err("expected 16 MiB basic-data GPT partition 3".into());
    }
    for (i, other) in entries.as_chunks::<128>().0.iter().enumerate() {
        if i == 2 || other[..16] == [0; 16] {
            continue;
        }
        let (a, b) = (number(other, 32, 8), number(other, 40, 8));
        if a > b || a < number(h, 40, 8) || b > number(h, 48, 8) || a <= end && b >= start {
            return Err("GPT config partition overlaps another partition or invalid extent".into());
        }
    }
    let p = Partition {
        offset: start * 512,
        size: (end - start + 1) * 512,
    };
    Ok(p)
}
/// Find old config extents before replacing a device image. A valid primary is
/// authoritative. If it is lost, scan every sector-aligned header: an old ISO's
/// backup can be anywhere before the physical end of a larger USB stick.
/// Signatures are candidates only; header/table CRCs, reciprocal primary pointer,
/// table placement, config type/size/bounds and partition overlaps must validate.
/// # Errors
/// Read errors or cancellation from the per-MiB progress callback abort before any
/// write; malformed candidates never authorise erasure.
pub fn previous_configs(
    file: &mut File,
    len: u64,
    mut progress: impl FnMut(u64, u64) -> Result<(), String>,
) -> Result<Vec<Partition>, String> {
    if len < 4096 || !len.is_multiple_of(512) {
        return Err("invalid device size".into());
    }
    if let Ok(p) = locate_for_scrub(file, len) {
        return Ok(vec![p]);
    }
    progress(0, len)?;
    let mut found = Vec::new();
    let mut offset = 0;
    while offset < len {
        let n =
            usize::try_from((len - offset).min(1024 * 1024)).map_err(|_| "device scan range")?;
        let bytes = Zeroizing::new(read_at(file, offset, n)?);
        for (i, sector) in bytes.as_chunks::<512>().0.iter().enumerate() {
            if &sector[..8] != b"EFI PART" {
                continue;
            }
            let lba = offset / 512 + i as u64;
            if let Ok(p) = backup_config(file, lba, len / 512)
                && !found.contains(&p)
            {
                found.push(p);
            }
        }
        offset += n as u64;
        progress(offset, len)?;
    }
    Ok(found)
}
fn backup_config(file: &mut File, lba: u64, sectors: u64) -> Result<Partition, String> {
    let h = header(file, lba, sectors)?;
    let table_start = number(&h, 72, 8);
    let table_sectors = (number(&h, 80, 4) * number(&h, 84, 4)).div_ceil(512);
    if lba <= 1
        || number(&h, 32, 8) != 1
        || number(&h, 40, 8) < 34
        || number(&h, 48, 8) >= table_start
        || table_start >= lba
        || table_sectors > lba - table_start
    {
        return Err("invalid backup GPT placement".into());
    }
    let entries = table(file, &h, sectors)?;
    config_extent(&h, &entries)
}

/// Read at most the fixed 16 MiB partition and 1 MiB config.
/// # Errors
/// Rejects invalid filesystems, unexpected entries and oversized files.
pub fn read_config(file: &mut File, p: &Partition) -> Result<Option<Zeroizing<String>>, String> {
    fat::config(&config_bytes(file, p)?)
}
fn config_bytes(file: &mut File, p: &Partition) -> Result<Zeroizing<Vec<u8>>, String> {
    if p.size != fat::SIZE as u64 {
        return Err("invalid config partition size".into());
    }
    read_at(file, p.offset, fat::SIZE).map(Zeroizing::new)
}

/// The same from a stick that another computer may have mounted, see [`fat::mounted_config`].
/// # Errors
/// As for [`read_config`], but an operating system's own additions are accepted.
pub fn read_mounted_config(
    file: &mut File,
    p: &Partition,
) -> Result<Option<Zeroizing<String>>, String> {
    fat::mounted_config(&config_bytes(file, p)?)
}

/// Replace the entire fixed partition with one write, fsync, evict cache, and
/// compare every byte. A short write aborts; it is never retried as a claim.
/// # Errors
/// Any write, flush, cache eviction or read-back failure aborts.
pub fn replace_verified(file: &mut File, p: &Partition, bytes: &[u8]) -> Result<(), String> {
    if p.size != fat::SIZE as u64 || bytes.len() != fat::SIZE {
        return Err("invalid replacement extent".into());
    }
    replace_range(file, p, bytes)
}

/// Zero and verify a sector-aligned extent, with bounded memory and progress.
/// Callers must authorise the extent (validated config or confirmed whole device).
/// # Errors
/// Any write, sync or direct read-back failure aborts.
pub fn zero_verified(
    file: &mut File,
    p: &Partition,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    if !p.offset.is_multiple_of(512)
        || !p.size.is_multiple_of(512)
        || p.offset.checked_add(p.size).is_none()
    {
        return Err("invalid zero extent".into());
    }
    let zeros = vec![0; fat::SIZE];
    let mut done = 0;
    progress(0, p.size);
    while done < p.size {
        let n = (p.size - done).min(zeros.len() as u64);
        replace_range(
            file,
            &Partition {
                offset: p.offset + done,
                size: n,
            },
            &zeros[..usize::try_from(n).map_err(|_| "zero range")?],
        )?;
        done += n;
        progress(done, p.size);
    }
    Ok(())
}
/// Off Linux a page-cache bypass cannot be guaranteed: only regular image files
/// may be changed there, and devices are refused before anything is written.
#[cfg(any(test, not(target_os = "linux")))]
fn buffered_only(regular: bool) -> Result<(), String> {
    if regular {
        Ok(())
    } else {
        Err("writing install media needs Linux or the in-browser configurator".into())
    }
}
fn replace_range(file: &mut File, p: &Partition, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    // Block devices must bypass the page cache. Regular files may live on a
    // filesystem without O_DIRECT; they can use buffered verification instead.
    let regular = file
        .metadata()
        .map_err(|_| "config readback metadata")?
        .is_file();
    #[cfg(not(target_os = "linux"))]
    buffered_only(regular)?;
    file.seek(SeekFrom::Start(p.offset))
        .map_err(|_| "config replacement seek failed")?;
    if file.write(bytes).map_err(|_| "config replacement failed")? != bytes.len() {
        return Err("short media write; erasure or replacement is incomplete".into());
    }
    file.sync_all()
        .map_err(|_| "config replacement sync failed")?;
    #[cfg(target_os = "linux")]
    {
        rustix::fs::fadvise(&*file, 0, None, rustix::fs::Advice::DontNeed)
            .map_err(|_| "config replacement cache eviction failed")?;
        direct_readback(file, p, bytes, regular, |file, flags| {
            rustix::fs::fcntl_setfl(file, flags)
        })
    }
    // Other systems (the macOS owner CLI): devices were refused above; files verify buffered.
    #[cfg(not(target_os = "linux"))]
    {
        verify_replacement(file, p, bytes).map_err(|e| e.to_string())
    }
}
#[cfg(target_os = "linux")]
fn direct_readback(
    file: &mut File,
    p: &Partition,
    bytes: &[u8],
    regular: bool,
    set_direct: impl FnOnce(&File, rustix::fs::OFlags) -> Result<(), rustix::io::Errno>,
) -> Result<(), String> {
    let flags = rustix::fs::fcntl_getfl(&*file).map_err(|_| "config readback flags")?;
    match set_direct(file, flags | rustix::fs::OFlags::DIRECT) {
        Ok(()) => {}
        Err(e)
            if regular && matches!(e, rustix::io::Errno::INVAL | rustix::io::Errno::OPNOTSUPP) =>
        {
            return verify_replacement(file, p, bytes).map_err(|e| e.to_string());
        }
        Err(_) => return Err("config direct readback unavailable".into()),
    }
    let result = verify_replacement(file, p, bytes);
    rustix::fs::fcntl_setfl(&*file, flags).map_err(|_| "config readback flag restore")?;
    let result = if regular
        && matches!(&result, Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported))
    {
        verify_replacement(file, p, bytes)
    } else {
        result
    };
    result.map_err(|e| e.to_string())
}

/// # Errors
/// Rejects any mismatch (including erased content with missing claim metadata).
pub fn verify_replacement(
    file: &mut (impl Read + Seek),
    p: &Partition,
    expected: &[u8],
) -> std::io::Result<()> {
    #[repr(align(4096))]
    #[derive(zeroize::Zeroize)]
    struct Block([u8; 4096]);
    file.seek(SeekFrom::Start(p.offset))
        .map_err(|_| std::io::Error::other("config readback seek failed"))?;
    let mut block = Zeroizing::new(Block([0; 4096]));
    for expected in expected.chunks(4096) {
        let read = &mut block.0[..expected.len()];
        file.read_exact(read).map_err(|e| {
            if matches!(
                e.kind(),
                std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported
            ) {
                std::io::Error::new(e.kind(), "config readback unsupported")
            } else {
                std::io::Error::other("config replacement readback failed")
            }
        })?;
        if read != expected {
            return Err(std::io::Error::other(
                "media verification failed; erasure or replacement is incomplete",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn non_linux_writes_refuse_devices_before_writing() {
        buffered_only(true).unwrap();
        assert_eq!(
            buffered_only(false).unwrap_err(),
            "writing install media needs Linux or the in-browser configurator"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn direct_readback_is_uncached_restores_flags_and_fails_closed() {
        // /tmp may be tmpfs, which accepts O_DIRECT without enforcing alignment.
        let mut file = tempfile::tempfile_in(std::env::current_dir().unwrap()).unwrap();
        file.write_all(&vec![0; 8192]).unwrap();
        file.sync_all().unwrap();
        let flags = rustix::fs::fcntl_getfl(&file).unwrap();
        let p = Partition {
            offset: 0,
            size: 4096,
        };
        let direct = |file: &File, flags: rustix::fs::OFlags| {
            assert!(flags.contains(rustix::fs::OFlags::DIRECT));
            rustix::fs::fcntl_setfl(file, flags)
        };
        direct_readback(&mut file, &p, &[0; 4096], false, direct).unwrap();
        assert_eq!(rustix::fs::fcntl_getfl(&file).unwrap(), flags);
        let unsupported = |_: &File, _: rustix::fs::OFlags| Err(rustix::io::Errno::OPNOTSUPP);
        assert_eq!(
            direct_readback(&mut file, &p, &[0; 4096], false, unsupported).unwrap_err(),
            "config direct readback unavailable"
        );
        direct_readback(&mut file, &p, &[0; 4096], true, unsupported).unwrap();
        assert!(direct_readback(&mut file, &p, &[1; 4096], false, direct).is_err());
        assert_eq!(rustix::fs::fcntl_getfl(&file).unwrap(), flags);
    }
}
