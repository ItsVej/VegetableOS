use super::*;

fn put(b: &mut [u8], at: usize, n: u64, len: usize) {
    b[at..at + len].copy_from_slice(&n.to_le_bytes()[..len]);
}
fn gpt(lba: u64, backup: u64, table: u64, sectors: u64, crc: u32) -> Vec<u8> {
    let mut h = vec![0; 512];
    h[..8].copy_from_slice(b"EFI PART");
    for (at, n, len) in [
        (8, 0x10000, 4),
        (12, 92, 4),
        (24, lba, 8),
        (32, backup, 8),
        (40, 34, 8),
        (48, sectors - 34, 8),
        (72, table, 8),
        (80, 128, 4),
        (84, 128, 4),
        (88, u64::from(crc), 4),
    ] {
        put(&mut h, at, n, len);
    }
    let crc = crc32fast::hash(&h[..92]);
    put(&mut h, 16, u64::from(crc), 4);
    h
}
fn fixture(path: &Path) -> Partition {
    use media::{BASIC_DATA, fat};
    let sectors = 40000;
    let mut f = File::create(path).unwrap();
    f.set_len(sectors * 512).unwrap();
    let mut table = vec![0; 128 * 128];
    let start = 2048;
    table[256..272].copy_from_slice(&BASIC_DATA);
    put(&mut table, 256 + 32, start, 8);
    put(&mut table, 256 + 40, start + fat::SIZE as u64 / 512 - 1, 8);
    let crc = crc32fast::hash(&table);
    for (at, bytes) in [
        (512, gpt(1, sectors - 1, 2, sectors, crc)),
        (
            (sectors - 1) * 512,
            gpt(sectors - 1, 1, sectors - 33, sectors, crc),
        ),
        (1024, table.clone()),
        ((sectors - 33) * 512, table),
        (start * 512, vec![7; fat::SIZE]),
    ] {
        f.seek(SeekFrom::Start(at)).unwrap();
        f.write_all(&bytes).unwrap();
    }
    Partition {
        offset: start * 512,
        size: fat::SIZE as u64,
    }
}

#[test]
fn bootc_var_symlink_is_resolved_only_inside_target() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let actual = root.path().join("state/os/default/var");
    fs::create_dir_all(&actual).unwrap();
    let deployment = root.path().join("state/deploy/boot-digest");
    fs::create_dir_all(&deployment).unwrap();
    symlink("../../os/default/var", deployment.join("var")).unwrap();
    let resolved = installed_var(root.path()).unwrap();
    assert_eq!(resolved, actual);
    let dest = resolved.join("lib/vegetableos/firstboot.toml");
    firstboot::private_write(&dest, "FAKE-config").unwrap();
    assert_eq!(fs::read_to_string(dest).unwrap(), "FAKE-config");
    fs::remove_file(deployment.join("var")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), deployment.join("var")).unwrap();
    assert!(installed_var(root.path()).unwrap_err().contains("escapes"));
}
#[test]
fn wipe_is_exact_and_verified() {
    let mut f = tempfile::tempfile().unwrap();
    f.write_all(&vec![7; media::fat::SIZE + 1024]).unwrap();
    let p = Partition {
        offset: 512,
        size: media::fat::SIZE as u64,
    };
    zero(&mut f, &p).unwrap();
    let mut bytes = Vec::new();
    f.rewind().unwrap();
    f.read_to_end(&mut bytes).unwrap();
    assert!(bytes[..512].iter().all(|b| *b == 7));
    assert!(bytes[512..512 + media::fat::SIZE].iter().all(|b| *b == 0));
    assert!(bytes[512 + media::fat::SIZE..].iter().all(|b| *b == 7));
}

#[test]
fn changed_gpt_extent_refuses_wipe_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.iso");
    let actual = fixture(&path);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let size = file.metadata().unwrap().len();
    let changed = Partition {
        offset: actual.offset + 512,
        size: actual.size,
    };
    assert_eq!(
        wipe_partition(&mut file, size, &changed).unwrap_err(),
        "boot medium GPT changed; refusing config wipe"
    );
    assert_eq!(
        media::read_at(&mut file, actual.offset, 512).unwrap(),
        vec![7; 512]
    );
}
#[test]
fn read_only_medium_uses_warning_path_and_other_open_errors_fail() {
    assert!(
        writable_medium(Err(std::io::Error::from_raw_os_error(30)))
            .unwrap()
            .is_none()
    );
    assert!(writable_medium(Err(std::io::Error::from_raw_os_error(13))).is_err());
}
#[test]
fn mock_readback_mismatch_fails_verification() {
    let p = Partition {
        offset: 512,
        size: 64 * 1024,
    };
    let mut bytes = vec![0; 512 + 64 * 1024];
    bytes[512 + 123] = 7;
    assert_eq!(
        media::verify_replacement(
            &mut std::io::Cursor::new(bytes),
            &p,
            &vec![0; usize::try_from(p.size).unwrap()]
        )
        .unwrap_err()
        .to_string(),
        "media verification failed; erasure or replacement is incomplete"
    );
}
#[test]
fn opened_device_must_match_lsblk_major_minor() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut boot = Snapshot::parse(include_str!("../fixtures/data.json"))
        .unwrap()
        .blockdevices
        .remove(0);
    boot.name = file.path().to_str().unwrap().into();
    boot.major_minor = Some("8:0".into());
    assert!(
        wipe(
            &boot,
            &Partition {
                offset: 512,
                size: media::fat::SIZE as u64
            }
        )
        .unwrap_err()
        .contains("major:minor changed")
    );
    assert_eq!(fs::metadata(file.path()).unwrap().len(), 0);
}

fn fleet_fixture() -> (tempfile::TempDir, std::path::PathBuf, Config) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fleet.iso");
    let partition = fixture(&path);
    let text = include_str!("../../veg-common/tests/fixtures/fleet-v2.toml");
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.seek(SeekFrom::Start(partition.offset)).unwrap();
    file.write_all(&media::fat::image(text).unwrap()).unwrap();
    let parsed = MediaConfig::parse(text).unwrap();
    (
        dir,
        path,
        Config {
            text: Zeroizing::new(text.into()),
            parsed,
            partition,
        },
    )
}
#[test]
fn fleet_claim_is_one_replacement_uncached_and_removes_all_hub_bytes() {
    let (_dir, path, config) = fleet_fixture();
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.try_lock().unwrap();
    validate_claim_source(&mut file, 40000 * 512, &config).unwrap();
    let marker = veg_common::install_config::fleet::Claim {
        dmi_uuid: None,
        serial: "FAKE-A".into(),
        claimed_at: 1,
        hub_public_key: "ab".repeat(32),
    };
    claim(&mut file, &config, marker, || {}).unwrap();
    let bytes = Zeroizing::new(
        media::read_at(&mut file, config.partition.offset, media::fat::SIZE).unwrap(),
    );
    assert!(
        !bytes
            .windows(b"TunnelSecret".len())
            .any(|s| s == b"TunnelSecret")
    );
    let text = media::read_config(&mut file, &config.partition)
        .unwrap()
        .unwrap();
    let fleet = veg_common::install_config::fleet::FleetConfig::parse(&text).unwrap();
    assert!(fleet.hub.is_none());
    assert_eq!(fleet.claim.unwrap().serial, "FAKE-A");
    assert_eq!(fleet.join.use_cap, 2);
    // A competing installer that read the old config cannot consume it again.
    assert!(validate_claim_source(&mut file, 40000 * 512, &config).is_err());
    let contender = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    assert!(contender.try_lock().is_err());
}
#[test]
fn read_only_claim_refuses_and_readback_failure_is_fatal() {
    let (_dir, path, config) = fleet_fixture();
    let mut file = File::open(path).unwrap();
    let marker = veg_common::install_config::fleet::Claim {
        dmi_uuid: None,
        serial: "FAKE-A".into(),
        claimed_at: 1,
        hub_public_key: "ab".repeat(32),
    };
    assert!(claim(&mut file, &config, marker, || {}).is_err());
    assert!(
        media::read_config(&mut file, &config.partition)
            .unwrap()
            .unwrap()
            .contains("[hub]")
    );
    let expected = media::fat::image(include_str!(
        "../../veg-common/tests/fixtures/fleet-v2.toml"
    ))
    .unwrap();
    let partition = Partition {
        offset: 0,
        size: expected.len() as u64,
    };
    // An erased partition with missing metadata cannot pass the read-back.
    assert!(
        media::verify_replacement(
            &mut std::io::Cursor::new(vec![0; expected.len()]),
            &partition,
            &expected
        )
        .is_err()
    );
    // Lost power partway through the one replacement leaves no usable claim.
    let mut torn = expected.to_vec();
    torn[50000..].fill(0);
    assert!(media::fat::config(&torn).is_err());
    assert!(media::fat::mounted_config(&torn).is_err());
    let mut failed_read = std::io::Cursor::new(vec![0; 32]);
    assert!(media::verify_replacement(&mut failed_read, &partition, &expected).is_err());
}

#[test]
fn claim_lock_open_failure_refuses_before_any_write() {
    let (_dir, _path, config) = fleet_fixture();
    let mut boot = Snapshot::parse(include_str!("../fixtures/data.json"))
        .unwrap()
        .blockdevices
        .remove(0);
    boot.children = vec![boot.clone()];
    boot.children[0].kind = "part".into();
    boot.children[0].name = format!("{}3", boot.name);
    assert!(
        claim_lock(&boot, &config)
            .unwrap_err()
            .contains("refusing hub role")
    );
}

#[test]
fn scrub_accepts_valid_primary_gpt_when_backup_was_never_written() {
    let (_dir, path, config) = fleet_fixture();
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    file.seek(SeekFrom::Start((40000 - 33) * 512)).unwrap();
    file.write_all(&vec![0; 33 * 512]).unwrap();
    assert!(media::locate_device(&mut file, 40000 * 512).is_err());
    let extent = media::locate_for_scrub(&mut file, 40000 * 512).unwrap();
    assert_eq!(extent, config.partition);
    media::replace_verified(&mut file, &extent, &vec![0; media::fat::SIZE]).unwrap();
    assert!(
        media::read_at(&mut file, extent.offset, media::fat::SIZE)
            .unwrap()
            .iter()
            .all(|b| *b == 0)
    );
}

#[test]
fn regular_file_readback_falls_back_when_direct_io_rejects_alignment() {
    let mut file = tempfile::tempfile().unwrap();
    // An unaligned regular-file extent forces O_DIRECT read to return EINVAL
    // on Linux filesystems with direct-I/O alignment requirements.
    let partition = Partition {
        offset: 1,
        size: media::fat::SIZE as u64,
    };
    let expected = vec![0x5a; media::fat::SIZE];
    media::replace_verified(&mut file, &partition, &expected).unwrap();
    assert!(
        !rustix::fs::fcntl_getfl(&file)
            .unwrap()
            .contains(rustix::fs::OFlags::DIRECT)
    );
    media::verify_replacement(&mut file, &partition, &expected).unwrap();
    let wrong = vec![0; media::fat::SIZE];
    assert!(
        media::verify_replacement(&mut file, &partition, &wrong)
            .unwrap_err()
            .to_string()
            .contains("verification failed")
    );
}
