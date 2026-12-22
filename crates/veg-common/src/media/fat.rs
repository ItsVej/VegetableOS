//! Byte-exact version 1 FAT16 writer. See docs/personalised-install-reference.md for the
//! browser implementation contract. fatfs is an independent reader/verifier.
use std::io::{Cursor, Read};
use zeroize::Zeroizing;

pub const SIZE: usize = 16 * 1024 * 1024;
const SECTOR: usize = 512;
const FAT_SECTORS: usize = 32;
const ROOT: usize = (1 + 2 * FAT_SECTORS) * SECTOR;
const DATA: usize = ROOT + 32 * SECTOR;
const CLUSTER: usize = 4 * SECTOR;

fn word(b: &mut [u8], at: usize, n: u16) {
    b[at..at + 2].copy_from_slice(&n.to_le_bytes());
}

fn is_v2(text: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Version {
        version: u32,
    }
    toml::from_str::<Version>(text).is_ok_and(|v| v.version == 2)
}

/// # Errors
/// Rejects configs exceeding 1 MiB.
pub fn image(text: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    if text.len() > 1024 * 1024 {
        return Err("vegos.toml exceeds 1 MiB".into());
    }
    let mut b = Zeroizing::new(vec![0; SIZE]);
    b[..3].copy_from_slice(&[0xeb, 0x3c, 0x90]);
    let v2 = is_v2(text);
    b[3..11].copy_from_slice(if v2 { b"VEGOS2  " } else { b"VEGOS1  " });
    if v2 {
        b[62..94]
            .copy_from_slice(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref());
    }
    word(&mut b, 11, 512);
    b[13] = 4;
    word(&mut b, 14, 1);
    b[16] = 2;
    word(&mut b, 17, 512);
    word(&mut b, 19, 32768);
    b[21] = 0xf8;
    word(&mut b, 22, 32);
    word(&mut b, 24, 32);
    word(&mut b, 26, 64);
    b[36] = 0x80;
    b[38] = 0x29;
    b[39..43].copy_from_slice(&0x5645_4731u32.to_le_bytes());
    b[43..54].copy_from_slice(b"VEGCONFIG  ");
    b[54..62].copy_from_slice(b"FAT16   ");
    b[510..512].copy_from_slice(&[0x55, 0xaa]);
    let clusters = text.len().div_ceil(CLUSTER);
    for start in [SECTOR, (1 + FAT_SECTORS) * SECTOR] {
        word(&mut b, start, 0xfff8);
        word(&mut b, start + 2, 0xffff);
        for i in 0..clusters {
            let next = if i + 1 == clusters {
                0xffff
            } else {
                u16::try_from(i + 3).map_err(|_| "config too large")?
            };
            word(&mut b, start + (i + 2) * 2, next);
        }
    }
    b[ROOT..ROOT + 11].copy_from_slice(b"VEGCONFIG  ");
    b[ROOT + 11] = 8; // volume label
    // One long-name entry followed by its 8.3 alias.
    let alias = b"VEGOS~1 TOM";
    let checksum = alias
        .iter()
        .fold(0u8, |sum, c| sum.rotate_right(1).wrapping_add(*c));
    let lfn = ROOT + 32;
    b[lfn] = 0x41;
    b[lfn + 11] = 0x0f;
    b[lfn + 13] = checksum;
    let chars = "vegos.toml".encode_utf16().chain([0, 0xffff, 0xffff]);
    for (at, c) in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30]
        .into_iter()
        .zip(chars)
    {
        word(&mut b, lfn + at, c);
    }
    let entry = ROOT + 64;
    b[entry..entry + 11].copy_from_slice(alias);
    b[entry + 11] = 0x20;
    // 1980-01-01 00:00:00; zero subsecond, timezone-independent.
    for at in [16, 18, 24] {
        word(&mut b, entry + at, 0x21);
    }
    word(&mut b, entry + 26, if clusters == 0 { 0 } else { 2 });
    let len = u32::try_from(text.len()).map_err(|_| "config too large")?;
    b[entry + 28..entry + 32].copy_from_slice(&len.to_le_bytes());
    b[DATA..DATA + text.len()].copy_from_slice(text.as_bytes());
    Ok(b)
}

/// Expects the partition exactly as it was written.
/// # Errors
/// Rejects malformed filesystems, unexpected entries and oversized configs.
pub fn config(bytes: &[u8]) -> Result<Option<Zeroizing<String>>, String> {
    read(bytes, true)
}
/// The same after a computer may have mounted the stick: macOS and Windows add folders of their
/// own, and Linux marks the partition as in use. A fleet's `vegos.toml` must still have the
/// checksum it was written with.
/// # Errors
/// Rejects malformed filesystems, a changed fleet config and oversized configs.
pub fn mounted_config(bytes: &[u8]) -> Result<Option<Zeroizing<String>>, String> {
    read(bytes, false)
}
fn read(bytes: &[u8], exact: bool) -> Result<Option<Zeroizing<String>>, String> {
    if bytes.len() != SIZE {
        return Err("invalid VEGCONFIG partition size".into());
    }
    if bytes.iter().all(|b| *b == 0) {
        return Ok(None);
    }
    let mut copy = Zeroizing::new(bytes.to_vec());
    let fs = fatfs::FileSystem::new(Cursor::new(copy.as_mut_slice()), fatfs::FsOptions::new())
        .map_err(|_| "invalid VEGCONFIG FAT filesystem")?;
    if fs.volume_label() != "VEGCONFIG" {
        return Err("config partition is not labelled VEGCONFIG".into());
    }
    let v2 = &bytes[3..11] == b"VEGOS2  ";
    let root = fs.root_dir();
    for entry in root.iter() {
        let entry = entry.map_err(|_| "cannot read VEGCONFIG directory")?;
        let name = entry.file_name();
        if !exact && (v2 || name.starts_with('.') || name == "System Volume Information") {
            continue;
        }
        if !entry.is_file()
            || !["vegos.toml", "readme.txt"]
                .iter()
                .any(|n| name.eq_ignore_ascii_case(n))
        {
            return Err("unexpected entry in VEGCONFIG".into());
        }
    }
    let mut file = match root.open_file("vegos.toml") {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return if v2 {
                Err("incomplete or corrupt fleet VEGCONFIG".into())
            } else {
                Ok(None)
            };
        }
        Err(_) => return Err("cannot read vegos.toml".into()),
    };
    let mut text = Zeroizing::new(String::new());
    (&mut file)
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "cannot read vegos.toml as UTF-8")?;
    if text.len() > 1024 * 1024 {
        return Err("vegos.toml exceeds 1 MiB".into());
    }
    let as_written = || -> Result<bool, String> {
        if exact {
            return Ok(image(&text)?.as_slice() == bytes);
        }
        let sha256 = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
        Ok(v2 && bytes[62..94] == *sha256.as_ref())
    };
    if (v2 || is_v2(&text)) && !(is_v2(&text) && as_written()?) {
        return Err("incomplete or corrupt fleet VEGCONFIG".into());
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    const VECTOR: &str = include_str!("../../tests/fixtures/vegos.toml");
    #[test]
    fn vector_is_readable_and_byte_exact() {
        let bytes = image(VECTOR).unwrap();
        assert_eq!(
            config(&bytes).unwrap().as_ref().map(|s| s.as_str()),
            Some(VECTOR)
        );
        assert_eq!(bytes, image(VECTOR).unwrap());
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes.as_slice())),
            include_str!("../../tests/fixtures/vegos-fat16.sha256").trim()
        );
    }
    #[test]
    fn fleet_vector_is_byte_exact() {
        let text = include_str!("../../tests/fixtures/fleet-v2.toml");
        let bytes = image(text).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes.as_slice())),
            include_str!("../../tests/fixtures/fleet-fat16.sha256").trim()
        );
        assert_eq!(config(&bytes).unwrap().unwrap().as_str(), text);
    }
    /// The installer suite does the same with a real mount (S12 and S12f).
    #[test]
    fn a_computer_may_mount_the_stick_but_not_change_the_settings() {
        use std::io::Write;
        let text = include_str!("../../tests/fixtures/fleet-v2.toml");
        let mut bytes = image(text).unwrap();
        {
            let fs =
                fatfs::FileSystem::new(Cursor::new(bytes.as_mut_slice()), fatfs::FsOptions::new())
                    .unwrap();
            let folder = fs.root_dir().create_dir(".fseventsd").unwrap();
            folder
                .create_file("fseventsd-uuid")
                .unwrap()
                .write_all(b"mac")
                .unwrap();
        }
        bytes[37] |= 1; // Linux: in use, not ejected.
        assert_eq!(mounted_config(&bytes).unwrap().unwrap().as_str(), text);
        assert!(config(&bytes).is_err(), "a read-back stays exact");
        let mut changed = bytes.clone();
        changed[DATA + text.find("blank").unwrap()] ^= 1;
        assert!(mounted_config(&changed).is_err());
        let mut other = bytes.clone();
        other[62] ^= 1;
        assert!(mounted_config(&other).is_err());
        // Without its mark, a fleet config has no checksum to trust.
        other.copy_from_slice(&bytes);
        other[3..11].copy_from_slice(b"VEGOS1  ");
        assert!(mounted_config(&other).is_err());
    }
    #[test]
    fn multi_cluster_roundtrip_and_bounds() {
        let text = "a".repeat(1024 * 1024);
        assert_eq!(
            config(&image(&text).unwrap()).unwrap(),
            Some(Zeroizing::new(text.clone()))
        );
        assert!(image(&(text + "a")).is_err());
        assert!(config(&[0; 512]).is_err());
    }
}

#[cfg(test)]
mod read_tests {
    use super::*;
    fn volume() -> Vec<u8> {
        let mut bytes = vec![0; SIZE];
        fatfs::format_volume(
            Cursor::new(&mut bytes),
            fatfs::FormatVolumeOptions::new().volume_label(*b"VEGCONFIG  "),
        )
        .unwrap();
        bytes
    }
    #[test]
    fn empty_and_readme_are_generic_but_present_invalid_config_is_not() {
        assert!(config(&vec![0; SIZE]).unwrap().is_none());
        let mut bytes = volume();
        assert!(config(&bytes).unwrap().is_none());
        {
            use std::io::Write;
            let fs =
                fatfs::FileSystem::new(Cursor::new(&mut bytes), fatfs::FsOptions::new()).unwrap();
            fs.root_dir()
                .create_file("README.txt")
                .unwrap()
                .write_all(b"Generic media")
                .unwrap();
        }
        assert!(config(&bytes).unwrap().is_none());
        {
            use std::io::Write;
            let fs =
                fatfs::FileSystem::new(Cursor::new(&mut bytes), fatfs::FsOptions::new()).unwrap();
            fs.root_dir()
                .create_file("vegos.toml")
                .unwrap()
                .write_all(b"FAKE-invalid-secret-config")
                .unwrap();
        }
        let text = config(&bytes).unwrap().unwrap();
        let error = crate::install_config::InstallConfig::parse(&text).unwrap_err();
        assert_eq!(error, "invalid vegos.toml syntax or schema");
        assert!(!error.contains("FAKE"));
    }
    #[test]
    fn oversized_file_and_unknown_entries_abort() {
        use std::io::Write;
        let mut bytes = volume();
        {
            let fs =
                fatfs::FileSystem::new(Cursor::new(&mut bytes), fatfs::FsOptions::new()).unwrap();
            fs.root_dir()
                .create_file("vegos.toml")
                .unwrap()
                .write_all(&vec![b'x'; 1024 * 1024 + 1])
                .unwrap();
        }
        assert_eq!(config(&bytes).unwrap_err(), "vegos.toml exceeds 1 MiB");
        let mut bytes = volume();
        {
            let fs =
                fatfs::FileSystem::new(Cursor::new(&mut bytes), fatfs::FsOptions::new()).unwrap();
            fs.root_dir().create_file("vegos.bak").unwrap();
        }
        assert_eq!(config(&bytes).unwrap_err(), "unexpected entry in VEGCONFIG");
    }
}
