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
    if len < 4096 || !len.is_multiple_of(512) {
        return Err("invalid ISO size".into());
    }
    let sectors = len / 512;
    let h = header(file, 1, sectors)?;
    let backup = number(&h, 32, 8);
    if file.metadata().is_ok_and(|m| m.is_file()) && backup != sectors - 1 {
        return Err("GPT backup is not at end of ISO".into());
    }
    let entries = table(file, &h, sectors)?;
    let bh = header(file, backup, sectors)?;
    if number(&bh, 32, 8) != 1 || h[40..72] != bh[40..72] || entries != table(file, &bh, sectors)? {
        return Err("GPT primary and backup disagree".into());
    }
    let e = &entries[256..384];
    let (start, end) = (number(e, 32, 8), number(e, 40, 8));
    if e[..16] != BASIC_DATA
        || start < number(&h, 40, 8)
        || end > number(&h, 48, 8)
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
        if a > b || a < number(&h, 40, 8) || b > number(&h, 48, 8) || a <= end && b >= start {
            return Err("GPT config partition overlaps another partition or invalid extent".into());
        }
    }
    let p = Partition {
        offset: start * 512,
        size: (end - start + 1) * 512,
    };
    Ok(p)
}
/// Read at most the fixed 16 MiB partition and 1 MiB config.
/// # Errors
/// Rejects invalid filesystems, unexpected entries and oversized files.
pub fn read_config(file: &mut File, p: &Partition) -> Result<Option<Zeroizing<String>>, String> {
    if p.size != fat::SIZE as u64 {
        return Err("invalid config partition size".into());
    }
    fat::config(&Zeroizing::new(read_at(file, p.offset, fat::SIZE)?))
}
