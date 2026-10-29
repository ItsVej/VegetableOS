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
        (start * 512, fat::image(text).unwrap().to_vec()),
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
    device::scrub(&out).unwrap();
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
    // A missing input stops execution before any device can be inspected/written.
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
    assert_eq!(error, File::open(&iso).unwrap_err().to_string());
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
    personalize(&source, &config, &output, true, Some(&block)).unwrap();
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
