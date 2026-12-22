use super::*;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};
const CONFIG: &str = include_str!("../../../veg-common/tests/fixtures/vegos.toml");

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
    fixture_text(path, CONFIG)
}
fn fixture_text(path: &Path, text: &str) -> Partition {
    fixture_geometry(path, text, 40000, 2048)
}
fn fixture_geometry(path: &Path, text: &str, sectors: u64, start: u64) -> Partition {
    let mut f = File::create(path).unwrap();
    f.set_len(sectors * 512).unwrap();
    let mut table = vec![0; 128 * 128];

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
        (start * 512, fat::image(text).unwrap().to_vec()),
        (
            APPLICATION,
            format!("VEGETABLEOS INSTALLER {INSTALLER}{}", " ".repeat(105)).into_bytes(),
        ),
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
fn personalisation_is_deterministic_private_and_partition_only() {
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("generic.iso");
    let p = fixture(&iso);
    assert_eq!(locate(&mut File::open(&iso).unwrap()).unwrap(), p);
    let text = CONFIG.replace("veg-test", "veg-personal");
    let first = dir.path().join("first.iso");
    let second = dir.path().join("second.iso");
    personalize_text(&iso, &text, &first).unwrap();
    let mut progress = Vec::new();
    personalize_text_with_progress(&iso, &text, &second, |done, total| {
        progress.push((done, total));
    })
    .unwrap();
    assert!(
        progress
            .windows(2)
            .all(|pair| pair[0].0 <= pair[1].0 && pair[0].1 == pair[1].1)
    );
    let (done, total) = progress.last().copied().unwrap();
    assert_eq!(done, total);
    assert_eq!(total, fs::metadata(&iso).unwrap().len() * 2);
    assert_eq!(
        fs::metadata(&first).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
    let original = fs::read(&iso).unwrap();
    let changed = fs::read(&first).unwrap();
    assert_eq!(original.len(), changed.len());
    assert!(
        original
            .iter()
            .zip(&changed)
            .enumerate()
            .all(|(i, (a, b))| a == b || (p.offset..p.offset + p.size).contains(&(i as u64)))
    );
    assert_eq!(
        read_config(&mut File::open(&first).unwrap(), &p)
            .unwrap()
            .as_ref()
            .map(|s| s.as_str()),
        Some(text.as_str())
    );
    assert!(personalize_text(&iso, &text, &first).is_err());
    let link = dir.path().join("link.iso");
    symlink(&iso, &link).unwrap();
    assert!(personalize_text(&iso, &text, &link).is_err());
    let saved = dir.path().join("vegos.toml");
    save_config(&saved, &text).unwrap();
    assert_eq!(
        fs::metadata(saved).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
#[test]
fn invalid_config_and_gpt_leave_no_output() {
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("bad.iso");
    fixture(&iso);
    let out = dir.path().join("out.iso");
    assert!(personalize_text(&iso, "FAKE secret invalid config", &out).is_err());
    assert!(!out.exists());
    let mut f = fs::OpenOptions::new().write(true).open(&iso).unwrap();
    f.seek(SeekFrom::Start(512 + 16)).unwrap();
    f.write_all(&[0; 4]).unwrap();
    assert!(personalize_text(&iso, CONFIG, &out).is_err());
    assert!(!out.exists());
    fs::write(&iso, [0; 512]).unwrap();
    assert!(locate(&mut File::open(&iso).unwrap()).is_err());
}

#[test]
fn inspect_summary_redacts_all_secret_and_free_text_values() {
    let hub = format!(
        "{CONFIG}\n[network.wifi]\nssid = 'FAKE-SSID-DO-NOT-PRINT'\npassphrase = 'FAKE-WIFI-DO-NOT-PRINT'\n[cloudflare]\ntunnel_id = '00000000-0000-0000-0000-000000000000'\nssh_hostname = 'ssh.example.invalid'\naccess_team = 'fake-team'\naccess_aud = '{}'\ncredentials_json = '{{\"AccountTag\":\"{}\",\"TunnelID\":\"00000000-0000-0000-0000-000000000000\",\"TunnelSecret\":\"{}=\"}}'",
        "0".repeat(64),
        "0".repeat(32),
        "A".repeat(43)
    );
    let node = format!(
        "{}\n[adoption]\nhub = '192.0.2.1:443'\npairing_secret = 'FAKE-PAIRING-DO-NOT-PRINT'",
        CONFIG.replace("role = \"hub\"", "role = \"node\"")
    );
    for text in [hub, node] {
        let summary = summary(&InstallConfig::parse(&text).unwrap());
        assert!(summary.contains("Secrets redacted"));
        for forbidden in [
            "FAKE-SSID",
            "FAKE-WIFI",
            "TunnelSecret",
            "FAKE-PAIRING",
            "192.0.2.1",
            "FAKE-public-test-key",
        ] {
            assert!(!summary.contains(forbidden));
        }
    }
}

/// Shared with the future browser configurator: repair enclosing checksums so
/// each vector exercises the intended rejection, rather than an earlier guard.
#[test]
fn shared_gpt_rejection_vectors_leave_no_output() {
    const SECTORS: usize = 40000;
    const TABLE_BYTES: usize = 128 * 128;
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("rejected.iso");
    for text in [
        CONFIG,
        include_str!("../../../veg-common/tests/fixtures/fleet-v2.toml"),
    ] {
        fixture_text(&iso, text);
        let original = fs::read(&iso).unwrap();
        let vectors = include_str!("../../../veg-common/tests/fixtures/iso-rejections.v1.txt");
        for line in vectors
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
        {
            let fields: Vec<_> = line.split('|').collect();
            let [name, patches, repair, length, expected] = fields.as_slice() else {
                panic!("bad rejection vector")
            };
            let mut bytes = original.clone();
            if *patches != "-" {
                for patch in patches.split(',') {
                    let values: Vec<usize> = patch.split(':').map(|v| v.parse().unwrap()).collect();
                    put(
                        &mut bytes,
                        values[0],
                        u64::try_from(values[2]).unwrap(),
                        values[1],
                    );
                }
            }
            if repair.contains("tables") {
                for (header, table) in [(512, 1024), ((SECTORS - 1) * 512, (SECTORS - 33) * 512)] {
                    let crc = crc32fast::hash(&bytes[table..table + TABLE_BYTES]);
                    put(&mut bytes, header + 88, u64::from(crc), 4);
                }
            }
            if repair.contains("headers") {
                for header in [512, (SECTORS - 1) * 512] {
                    put(&mut bytes, header + 16, 0, 4);
                    let size = usize::try_from(number(&bytes, header + 12, 4))
                        .unwrap()
                        .min(512);
                    let crc = crc32fast::hash(&bytes[header..header + size]);
                    put(&mut bytes, header + 16, u64::from(crc), 4);
                }
            }
            let length: usize = length.parse().unwrap();
            if length != 0 {
                bytes.truncate(length);
            }
            fs::write(&iso, bytes).unwrap();
            let out = dir.path().join(format!("{name}.iso"));
            assert_eq!(
                locate(&mut File::open(&iso).unwrap()).unwrap_err(),
                *expected,
                "{name}"
            );
            assert_eq!(
                personalize_text(&iso, text, &out).unwrap_err(),
                *expected,
                "{name}"
            );
            assert!(!out.exists(), "{name} created output");
            assert_eq!(
                fs::read_dir(dir.path()).unwrap().count(),
                1,
                "{name} left a staging file"
            );
        }
    }
}

#[test]
fn v2_personalisation_scrub_and_corrupt_fat_contract() {
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("generic.iso");
    fixture(&iso);
    let out = dir.path().join("fleet.iso");
    let text = include_str!("../../../veg-common/tests/fixtures/fleet-v2.toml");
    let p = personalize_text(&iso, text, &out).unwrap();
    let image = fat::image(text).unwrap();
    assert_eq!(fat::config(&image).unwrap().unwrap().as_str(), text);
    let vectors = include_str!("../../../veg-common/tests/fixtures/fat-rejections.v2.txt");
    for line in vectors
        .lines()
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let fields: Vec<_> = line.split('|').collect();
        let [name, offset, value, expected] = fields.as_slice() else {
            panic!("bad FAT rejection vector");
        };
        let mut bytes = image.to_vec();
        bytes[offset.parse::<usize>().unwrap()] = value.parse().unwrap();
        assert_eq!(fat::config(&bytes).unwrap_err(), *expected, "{name}");
    }
    device::scrub(&out, false).unwrap();
    let mut scrubbed = File::open(&out).unwrap();
    assert!(read_config(&mut scrubbed, &p).unwrap().is_none());
    assert!(
        veg_common::media::read_at(&mut scrubbed, p.offset, fat::SIZE)
            .unwrap()
            .iter()
            .all(|b| *b == 0)
    );
}

#[test]
fn printed_saved_answers_command_passes_the_cli_parser() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let iso = dir.path().join("generic source's.iso");
    let saved = dir.path().join("saved answer's.toml");
    // Root/input preflight stops before any device can be inspected/written.
    fs::write(&saved, CONFIG).unwrap();
    let command = wizard::saved_device_command(&iso, &saved);
    assert!(!command.contains('\n'), "{command}");
    assert!(command.ends_with(" --device /dev/sdX"), "{command}");
    let absolute_iso = std::path::absolute(&iso).unwrap();
    let absolute_saved = std::path::absolute(&saved).unwrap();
    let output = std::process::Command::new("sh")
        .args(["-c", &format!("set -- {command}; printf '%s\\0' \"$@\"")])
        .output()
        .unwrap();
    assert!(output.status.success());
    let argv: Vec<String> = output
        .stdout
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8(s.to_vec()).unwrap())
        .collect();
    assert_eq!(
        argv,
        [
            "veg",
            "iso",
            "personalize",
            "--iso",
            absolute_iso.to_str().unwrap(),
            "--config",
            absolute_saved.to_str().unwrap(),
            "--device",
            "/dev/sdX"
        ]
    );
    let error = run(&argv[2..]).unwrap_err();
    let expected = if rustix::process::geteuid().is_root() {
        File::open(&iso).unwrap_err().to_string()
    } else {
        "Writing a stick needs root: rerun with sudo, or use --out <file> and write it with dd."
            .into()
    };
    assert_eq!(error, expected);
}

#[test]
fn setup_hub_block_import_round_trips_into_fleet_media() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("generic.iso");
    fixture(&source);
    let config = dir.path().join("profile.toml");
    let fixture = include_str!("../../../veg-common/tests/fixtures/fleet-v2.toml");
    let mut fleet = veg_common::install_config::fleet::FleetConfig::parse(fixture).unwrap();
    let hub = fleet.hub.take().unwrap();
    // With a recovery code of its own, nothing is added on the way to the stick.
    let code = veg_common::recovery::code().unwrap();
    fleet.fleet.recovery = Some(veg_common::recovery::public(&code).unwrap());
    let block = dir.path().join("hub.toml");
    fs::write(
        &block,
        format!(
            "fleet_id = {:?}\n[cloudflare]\n{}",
            fleet.fleet.id,
            toml::to_string(&hub).unwrap()
        ),
    )
    .unwrap();
    fs::write(&config, toml::to_string(&fleet).unwrap()).unwrap();
    let merged = load_config(&config, Some(&block)).unwrap();
    let MediaConfig::Fleet(imported) = MediaConfig::parse(&merged).unwrap() else {
        panic!("fleet expected");
    };
    assert_eq!(imported.fleet.id, fleet.fleet.id);
    let imported_hub = imported.hub.unwrap();
    assert_eq!(
        toml::to_string(&hub).unwrap(),
        toml::to_string(&imported_hub).unwrap()
    );
    let output = dir.path().join("fleet.iso");
    personalize(&source, &config, &output, true, Some(&block), false).unwrap();
    let mut file = File::open(output).unwrap();
    let partition = locate(&mut file).unwrap();
    assert_eq!(
        *read_config(&mut file, &partition).unwrap().unwrap(),
        *merged
    );
    let original_output = fs::read(dir.path().join("fleet.iso")).unwrap();
    let original_source = fs::read(&source).unwrap();
    let expected_id = fleet.fleet.id.clone();
    fleet.fleet.id = "00000000-0000-0000-0000-000000000099".into();
    fs::write(&config, toml::to_string(&fleet).unwrap()).unwrap();
    let error = personalize(
        &source,
        &config,
        &dir.path().join("fleet.iso"),
        true,
        Some(&block),
        false,
    )
    .unwrap_err();
    assert_eq!(
        error,
        format!(
            "This hub block was made for fleet {expected_id}, but the config file names fleet 00000000-0000-0000-0000-000000000099. Choose the hub block made for that fleet, or change the config file's fleet ID to {expected_id}."
        )
    );
    assert_eq!(fs::read(&source).unwrap(), original_source);
    assert_eq!(
        fs::read(dir.path().join("fleet.iso")).unwrap(),
        original_output
    );
    fs::write(&block, "credentials_json = 'FAKE-DO-NOT-ECHO'").unwrap();
    let error = load_config(&config, Some(&block)).unwrap_err();
    assert!(!error.contains("FAKE-DO-NOT-ECHO"));
}

#[test]
fn personalize_force_wipe_sets_target_force_flag() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("generic.iso");
    fixture(&source);
    let config = dir.path().join("single.toml");
    let text = CONFIG.replace(
        "target = \"blank\"",
        "target = { version = 1, largest = \"internal-ssd\", wipe = true }",
    );
    fs::write(&config, text).unwrap();
    let output = dir.path().join("forced.iso");
    personalize(&source, &config, &output, false, None, true).unwrap();
    let mut file = File::open(output).unwrap();
    let partition = locate(&mut file).unwrap();
    let read_back = read_config(&mut file, &partition).unwrap().unwrap();
    let parsed = MediaConfig::parse(&read_back).unwrap();
    match parsed {
        MediaConfig::Single(c) => assert!(c.install.target.force()),
        MediaConfig::Fleet(_) => panic!("expected single config"),
    }
}

#[test]
fn reused_larger_media_erases_only_validated_old_config_before_smaller_rewrite() {
    use veg_common::media;
    for primary in ["intact", "bad-checksum", "missing", "bad-pointer"] {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.iso");
        let text = include_str!("../../../veg-common/tests/fixtures/fleet-v2.toml");
        let old_p = fixture_geometry(&old, text, 100_000, 60000);
        let mut file = File::options().read(true).write(true).open(&old).unwrap();
        file.set_len(120_000 * 512).unwrap(); // backup is not at device EOF
        if primary == "bad-pointer" {
            // Valid CRC, but alternate points at an unrelated sector. The
            // primary's own validated entries remain authoritative for erasure.
            let mut h = media::read_at(&mut file, 512, 512).unwrap();
            put(&mut h, 32, 42, 8);
            h[16..20].fill(0);
            let crc = crc32fast::hash(&h[..92]);
            put(&mut h, 16, u64::from(crc), 4);
            file.seek(SeekFrom::Start(512)).unwrap();
            file.write_all(&h).unwrap();
        } else if primary != "intact" {
            let at = match primary {
                "missing" => 512,
                _ => 512 + 16,
            };
            file.seek(SeekFrom::Start(at)).unwrap();
            file.write_all(&[0xff]).unwrap();
        }
        let before = fs::read(&old).unwrap();
        assert_eq!(
            media::previous_configs(&mut file, 120_000 * 512, |_, _| Ok(())).unwrap(),
            vec![Partition {
                offset: old_p.offset,
                size: old_p.size
            }]
        );
        device::erase_previous(&mut file, 120_000 * 512, |_, _| Ok(())).unwrap();
        let after = fs::read(&old).unwrap();
        let a = usize::try_from(old_p.offset).unwrap();
        let b = a + usize::try_from(old_p.size).unwrap();
        assert!(after[a..b].iter().all(|v| *v == 0));
        assert_eq!(&before[..a], &after[..a]);
        assert_eq!(&before[b..], &after[b..]);
        let small = dir.path().join("small.iso");
        let p = fixture_text(&small, text);
        file.rewind().unwrap();
        std::io::copy(&mut File::open(&small).unwrap(), &mut file).unwrap();
        // Same claimed bytes as the installer, followed by normal scrub.
        let fleet = veg_common::install_config::fleet::FleetConfig::parse(text).unwrap();
        let claimed = fleet
            .claimed_text(veg_common::install_config::fleet::Claim {
                dmi_uuid: None,
                serial: "FAKE-HUB".into(),
                claimed_at: 1,
                hub_public_key: "ab".repeat(32),
            })
            .unwrap();
        media::replace_verified(&mut file, &p, &fat::image(&claimed).unwrap()).unwrap();
        let scrub = media::locate_for_scrub(&mut file, 120_000 * 512).unwrap();
        media::replace_verified(&mut file, &scrub, &vec![0; fat::SIZE]).unwrap();
        let final_bytes = fs::read(&old).unwrap();
        assert!(final_bytes[a..b].iter().all(|v| *v == 0));
        assert_eq!(&before[40000 * 512..a], &final_bytes[40000 * 512..a]);
        assert_eq!(&before[b..], &final_bytes[b..]);
    }
}

#[test]
fn invalid_backup_never_authorises_old_extent_erasure() {
    use veg_common::media;
    for damage in [
        "header-crc",
        "table-crc",
        "type",
        "size",
        "bounds",
        "overlap",
        "alternate",
        "my-lba",
        "table-at-header",
        "table-after-header",
        "first-usable",
        "last-usable",
        "table-overruns-header",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.iso");
        fixture_geometry(&path, CONFIG, 100_000, 60000);
        let mut bytes = fs::read(&path).unwrap();
        bytes.resize(120_000 * 512, 0); // candidate before physical EOF
        bytes[512..1024].fill(0);
        let h = 99_999 * 512;
        let t = 99_967 * 512;
        match damage {
            "header-crc" => bytes[h + 16] ^= 1,
            "table-crc" => bytes[t] ^= 1,
            "alternate"
            | "my-lba"
            | "table-at-header"
            | "table-after-header"
            | "first-usable"
            | "last-usable"
            | "table-overruns-header" => {
                let (at, value) = match damage {
                    "alternate" => (32, 2),
                    "my-lba" => (24, 99_998),
                    "table-at-header" => (72, 99_999),
                    "table-after-header" => (72, 100_000),
                    "first-usable" => (40, 33),
                    "last-usable" => (48, 99_967),
                    _ => (72, 99_998),
                };
                put(&mut bytes, h + at, value, 8);
                bytes[h + 16..h + 20].fill(0);
                let crc = crc32fast::hash(&bytes[h..h + 92]);
                put(&mut bytes, h + 16, u64::from(crc), 4);
            }
            _ => {
                match damage {
                    "type" => bytes[t + 256] ^= 1,
                    "size" => put(&mut bytes, t + 256 + 40, 90000, 8),
                    "bounds" => put(&mut bytes, t + 256 + 40, 100_001, 8),
                    _ => {
                        bytes[t..t + 16].copy_from_slice(&BASIC_DATA);
                        put(&mut bytes, t + 32, 60000, 8);
                        put(&mut bytes, t + 40, 60001, 8);
                    }
                }
                let crc = crc32fast::hash(&bytes[t..t + 16_384]);
                put(&mut bytes, h + 88, u64::from(crc), 4);
                bytes[h + 16..h + 20].fill(0);
                let crc = crc32fast::hash(&bytes[h..h + 92]);
                put(&mut bytes, h + 16, u64::from(crc), 4);
            }
        }
        fs::write(&path, &bytes).unwrap();
        let mut file = File::options().read(true).write(true).open(&path).unwrap();
        assert!(
            media::previous_configs(&mut file, bytes.len() as u64, |_, _| Ok(()))
                .unwrap()
                .is_empty(),
            "{damage}"
        );
        device::erase_previous(&mut file, bytes.len() as u64, |_, _| Ok(())).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes, "{damage}");
    }
}

#[test]
fn full_zero_covers_last_partial_chunk_and_reports_verified_progress() {
    use veg_common::media;
    let mut file = tempfile::tempfile().unwrap();
    let len = fat::SIZE + 512;
    file.write_all(&vec![7; len]).unwrap();
    let mut progress = Vec::new();
    media::zero_verified(
        &mut file,
        &Partition {
            offset: 0,
            size: len as u64,
        },
        |done, total| progress.push((done, total)),
    )
    .unwrap();
    assert_eq!(
        progress,
        vec![
            (0, len as u64),
            (fat::SIZE as u64, len as u64),
            (len as u64, len as u64)
        ]
    );
    assert!(
        media::read_at(&mut file, 0, fat::SIZE)
            .unwrap()
            .iter()
            .all(|v| *v == 0)
    );
    assert_eq!(
        media::read_at(&mut file, fat::SIZE as u64, 512).unwrap(),
        vec![0; 512]
    );
}

#[test]
fn smaller_to_larger_pre_erasure_preserves_all_unrelated_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old.iso");
    let p = fixture(&old);
    let mut file = File::options().read(true).write(true).open(&old).unwrap();
    let size = 160_000 * 512;
    file.set_len(size).unwrap();
    let before = fs::read(&old).unwrap();
    device::erase_previous(&mut file, size, |_, _| Ok(())).unwrap();
    let after = fs::read(&old).unwrap();
    let a = usize::try_from(p.offset).unwrap();
    let b = a + fat::SIZE;
    assert!(after[a..b].iter().all(|v| *v == 0));
    assert_eq!(&before[..a], &after[..a]);
    assert_eq!(&before[b..], &after[b..]);
}

#[test]
fn failed_started_larger_write_leaves_old_config_zero_and_unrelated_bytes_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old.iso");
    let old_p = fixture(&old);
    let new = dir.path().join("new.iso");
    let new_p = fixture_geometry(&new, CONFIG, 160_000, 100_000);
    let size = 180_000 * 512;
    let mut dest = File::options().read(true).write(true).open(&old).unwrap();
    dest.set_len(size).unwrap();
    // Nonzero unrelated bytes also test the tail beyond both images.
    dest.seek(SeekFrom::Start(size - 512)).unwrap();
    dest.write_all(&[7; 512]).unwrap();
    let before = fs::read(&old).unwrap();
    let mut source = File::open(&new).unwrap();
    let truncate = File::options().write(true).open(&new).unwrap();
    let mut failed = false;
    let error = device::write_prepared(
        &mut source,
        &mut dest,
        size,
        &old,
        &new_p,
        |phase, done, _| {
            if phase == "Writing and verifying" && done == 1024 * 1024 && !failed {
                // The next source read fails verification after the write started.
                truncate.set_len(done).unwrap();
                failed = true;
            }
        },
    )
    .unwrap_err();
    assert!(
        failed && error.contains("ISO verification read failed"),
        "{error}"
    );
    assert!(error.contains("VEGCONFIG was zeroed and verified"));
    let after = fs::read(&old).unwrap();
    let old_range = old_p.offset..old_p.offset + old_p.size;
    let cleanup = new_p.offset..new_p.offset + new_p.size;
    for (i, (&a, &b)) in before.iter().zip(&after).enumerate() {
        let at = i as u64;
        if old_range.contains(&at) || cleanup.contains(&at) {
            assert_eq!(b, 0);
        } else if at >= 1024 * 1024 {
            assert_eq!(a, b, "unrelated byte at {at}");
        }
    }
}

#[test]
fn valid_primary_skips_scan_progress() {
    use veg_common::media;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("primary.iso");
    fixture_text(&path, CONFIG);
    let mut file = File::open(&path).unwrap();
    let len = file.metadata().unwrap().len();
    let expected = media::locate_for_scrub(&mut file, len).unwrap();
    assert_eq!(
        media::previous_configs(&mut file, len, |_, _| {
            panic!("valid primary must not display a scan bar")
        })
        .unwrap(),
        vec![expected]
    );
}

#[test]
fn interrupted_scan_reports_each_mib_and_writes_nothing_even_after_finding_an_extent() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old.iso");
    fixture(&old);
    let mut file = File::options().read(true).write(true).open(&old).unwrap();
    file.set_len(60 * 1024 * 1024).unwrap();
    file.seek(SeekFrom::Start(512)).unwrap();
    file.write_all(&[0; 512]).unwrap(); // scan past the valid backup at ~20 MiB
    let before = fs::read(&old).unwrap();
    let mut progress = Vec::new();
    let error = device::erase_previous(&mut file, before.len() as u64, |done, total| {
        progress.push((done, total));
        if done == 21 * 1024 * 1024 {
            Err("test interrupt".into())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error, "test interrupt");
    assert_eq!(progress.len(), 22);
    for (i, &(done, total)) in progress.iter().enumerate() {
        assert_eq!(done, i as u64 * 1024 * 1024);
        assert_eq!(total, before.len() as u64);
    }
    assert_eq!(fs::read(&old).unwrap(), before);
}

#[test]
fn personalize_next_steps_are_one_short_block() {
    let text = next_steps("vegos.example.com", "ABCD-EFGH-IJKL");
    assert_eq!(
        text,
        "Next: boot this stick on your machine. When it's done, open https://vegos.example.com and enter your setup code: ABCD-EFGH-IJKL\nThis code is shown once. Keep it until you have signed in (expires in 14 days)."
    );
    assert!(!text.contains("First login"));
}

#[test]
fn personalized_image_contains_only_bootstrap_hash_and_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("generic.iso");
    fixture(&input);
    let output = dir.path().join("personal.iso");
    let mut config = InstallConfig::parse(CONFIG).unwrap();
    // Use the same validated Cloudflare fixture as the installer drills.
    let fixture = include_str!("../../../../xtask/itest/installer/fixture-s9.toml");
    let fleet = MediaConfig::parse(fixture).unwrap();
    let mut cf = match fleet {
        MediaConfig::Fleet(c) => c.hub.unwrap(),
        MediaConfig::Single(c) => c.cloudflare.unwrap(),
    };
    cf.owner_access = Some(veg_common::install_config::OwnerAccess {
        hostname: "owner.example.test".into(),
        team: cf.access_team.clone(),
        audience: cf.access_aud.clone(),
        email: "owner@example.test".into(),
    });
    config.cloudflare = Some(cf);
    let text = toml::to_string(&config).unwrap();
    let (partition, next) = personalize_text_deferred(&input, &text, &output, |_, _| {}).unwrap();
    let next = next.unwrap();
    let code = next
        .split("setup code: ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let bytes = fs::read(&output).unwrap();
    assert!(!bytes.windows(code.len()).any(|b| b == code.as_bytes()));
    let canonical = code.replace('-', "");
    assert!(
        !bytes
            .windows(canonical.len())
            .any(|b| b == canonical.as_bytes())
    );
    let text = read_config(&mut File::open(&output).unwrap(), &partition)
        .unwrap()
        .unwrap();
    let config = InstallConfig::parse(&text).unwrap();
    let bootstrap = config.cloudflare.unwrap().owner_bootstrap.unwrap();
    assert_eq!(bootstrap.hash, veg_common::bootstrap::hash(code).unwrap());
    assert!(
        bootstrap.expires
            > std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
    );
}

#[test]
fn a_new_fleet_gets_a_recovery_code_once_and_the_stick_never_holds_it() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("generic.iso");
    fixture(&input);
    let text = include_str!("../../../veg-common/tests/fixtures/fleet-v2.toml");
    let output = dir.path().join("fleet.iso");
    let (partition, next) = personalize_text_deferred(&input, text, &output, |_, _| {}).unwrap();
    let next = next.unwrap();
    let code = next.split("recovery code: ").nth(1).unwrap();
    let code = code.split_whitespace().next().unwrap();
    let written = read_config(&mut File::open(&output).unwrap(), &partition)
        .unwrap()
        .unwrap();
    assert!(!written.contains(code));
    let MediaConfig::Fleet(config) = MediaConfig::parse(&written).unwrap() else {
        panic!("fleet media");
    };
    assert_eq!(
        config.fleet.recovery,
        Some(veg_common::recovery::public(code).unwrap())
    );
    // Written again for another stick, the fleet keeps the code its owner already has.
    let again = dir.path().join("again.iso");
    let (_, next) = personalize_text_deferred(&input, &written, &again, |_, _| {}).unwrap();
    assert!(next.is_none_or(|n| !n.contains("recovery code")));
}
#[test]
fn device_without_root_returns_actionable_hint_before_local_or_remote_work() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let args = [
        "personalize",
        "--device",
        "/dev/nonexistent",
        "--iso",
        "missing.iso",
        "--config",
        "missing.toml",
    ]
    .map(str::to_owned);
    assert_eq!(
        run_inner(&args).unwrap_err(),
        "Writing a stick needs root: rerun with sudo, or use --out <file> and write it with dd."
    );
}

#[test]
fn config_at_limit_fails_before_setup_adds_hub_and_bootstrap() {
    let base = CONFIG.split("[cloudflare]").next().unwrap();
    let mut text = base.to_owned();
    text.push_str("\n#");
    text.push_str(&"x".repeat(1024 * 1024 - text.len()));
    assert_eq!(text.len(), 1024 * 1024);
    assert!(fat::image(&text).is_ok());
    let error = setup_missing_hub(&text, false, |_| panic!("size must fail before setup"))
        .err()
        .unwrap();
    assert!(error.contains("exceeds 1 MiB"), "{error}");
}

#[test]
fn maximum_hub_block_reserves_escaped_assistant_identity() {
    for key in ["hub", "cloudflare"] {
        let block = maximum_hub_block(key).unwrap();
        let parsed: toml::Value = toml::from_str(&block).unwrap();
        let identity = &parsed[key]["operator_access"];
        assert_eq!(
            identity["access_client_secret"].as_str().unwrap(),
            "\"".repeat(512)
        );
        assert_eq!(identity["access_client_id"].as_str().unwrap().len(), 256);
        assert_eq!(
            identity["access"]["email"].as_str().unwrap(),
            "\u{7f}".repeat(254)
        );
        let mut without = parsed.clone();
        without[key]
            .as_table_mut()
            .unwrap()
            .remove("operator_access");
        assert!(block.len() > toml::to_string(&without).unwrap().len() + 2000);
    }
}
#[test]
fn an_installer_that_does_not_know_these_settings_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("old.iso");
    fixture(&iso);
    validate_input(&iso).unwrap();
    // Earlier installers had no name here.
    let mut file = File::options().write(true).open(&iso).unwrap();
    file.seek(SeekFrom::Start(APPLICATION)).unwrap();
    file.write_all(&[b' '; 128]).unwrap();
    assert!(validate_input(&iso).unwrap_err().contains("older"));
}
