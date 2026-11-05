//! Daily host-side ledger export. No guest access or transport is provided here.
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::MetadataExt,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use veg_common::ledger::{DEFAULT_PATH, Ledger, Record};

#[derive(Serialize)]
struct ExportRecord {
    source_ledger: PathBuf,
    #[serde(flatten)]
    record: Record,
}

const FIXED_SOURCES: [&str; 3] = [
    DEFAULT_PATH,
    "/var/lib/vegetableos/broker/ledger.sqlite",
    "/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum CoverageStatus {
    Present,
    Missing,
    NotApplicableForRole,
}

#[derive(Debug, Serialize)]
struct Coverage {
    source_ledger: PathBuf,
    status: CoverageStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    if let [command, day] = args
        && command == "hub-read"
    {
        let owner = hub_owner()?;
        if rustix::process::geteuid().as_raw() != owner.0
            || rustix::process::getegid().as_raw() != owner.1
            || owner.0 == 0
        {
            return Err("hub ledger read requires veg-hub".into());
        }
        let records = read_records(
            Path::new(FIXED_SOURCES[2]),
            owner,
            day.parse().map_err(|_| "invalid UTC day")?,
        )?;
        return serde_json::to_writer(std::io::stdout(), &records).map_err(|e| e.to_string());
    }
    if let [command, day] = args
        && command == "read"
    {
        return read_with(
            day,
            &crate::init::effective_uid()?,
            || {
                authoritative_ledgers(
                    &FIXED_SOURCES.map(PathBuf::from),
                    Path::new("/etc/vegetableos/publisher-receivers"),
                    crate::init::safe_path,
                )
            },
            std::io::stdout(),
        );
    }
    run_with(
        args,
        &crate::init::effective_uid()?,
        crate::init::safe_path,
        || {
            authoritative_ledgers(
                &FIXED_SOURCES.map(PathBuf::from),
                Path::new("/etc/vegetableos/publisher-receivers"),
                crate::init::safe_path,
            )
        },
    )
}

fn collect_day(
    day: u64,
    sources: (Vec<PathBuf>, Vec<Coverage>),
) -> Result<(Vec<ExportRecord>, Vec<Coverage>), String> {
    let is_hub = fs::read_to_string("/etc/vegetableos/role").is_ok_and(|role| role.trim() == "hub");
    merge(
        day,
        sources.0,
        sources.1,
        is_hub,
        export_records,
        |message| {
            eprintln!("{message}");
        },
    )
}
fn read_with(
    day: &str,
    uid: &str,
    sources: impl FnOnce() -> Result<(Vec<PathBuf>, Vec<Coverage>), String>,
    output: impl Write,
) -> Result<(), String> {
    if uid.trim() != "0" {
        return Err("ledger read requires root".into());
    }
    let day = day.parse().map_err(|_| "invalid UTC day")?;
    let (records, coverage) = collect_day(day, sources()?)?;
    serde_json::to_writer(
        output,
        &serde_json::json!({"records":records,"coverage":coverage}),
    )
    .map_err(|e| e.to_string())
}

fn run_with(
    args: &[String],
    uid: &str,
    check_path: impl FnOnce(&Path) -> Result<(), String>,
    sources: impl FnOnce() -> Result<(Vec<PathBuf>, Vec<Coverage>), String>,
) -> Result<(), String> {
    let [command, day, output] = args else {
        return Err(
            "usage: veg-node ledger read <UTC-day-since-1970-01-01>; export <UTC-day-since-1970-01-01> <absolute-output.jsonl>"
                .into(),
        );
    };
    if command != "export" {
        return Err("expected ledger export".into());
    }
    if uid.trim() != "0" {
        return Err("ledger export requires root".into());
    }
    let day = day.parse::<u64>().map_err(|_| "invalid UTC day")?;
    let output = Path::new(output);
    if !output.is_absolute() {
        return Err("export path must be absolute".into());
    }
    check_path(output)?;
    if output.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let (records, coverage) = collect_day(day, sources()?)?;
    write_records(output, &records, &coverage)
}

fn read_records(source: &Path, owner: (u32, u32), day: u64) -> Result<Vec<Record>, String> {
    Ledger::open_read_only_owned(source, owner)?.records_for_day(day)
}
fn export_records(source: &Path, owner: (u32, u32), day: u64) -> Result<Vec<Record>, String> {
    if source != Path::new(FIXED_SOURCES[2]) {
        return read_records(source, owner, day);
    }
    // Drop credentials before SQLite opens anything in the hub's directory.
    // clear-groups prevents inheriting root's supplementary groups.
    let output = std::process::Command::new("/usr/bin/setpriv")
        .args([
            format!("--reuid={}", owner.0),
            format!("--regid={}", owner.1),
        ])
        .args([
            "--clear-groups",
            "/usr/bin/veg-node",
            "ledger",
            "hub-read",
            &day.to_string(),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
}

fn write_records(
    path: &Path,
    records: &[ExportRecord],
    coverage: &[Coverage],
) -> Result<(), String> {
    // Refuse overwrite and symlinks. A failed export is removed so it can be retried.
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path);
    let mut file = match file {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let result = (|| {
        serde_json::to_writer(&mut file, &serde_json::json!({"coverage": coverage}))
            .map_err(|e| e.to_string())?;
        file.write_all(b"\n").map_err(|e| e.to_string())?;
        for record in records {
            serde_json::to_writer(&mut file, record).map_err(|e| e.to_string())?;
            file.write_all(b"\n").map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        fs::File::open(path.parent().ok_or("export requires parent directory")?)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

/// Single inventory of authoritative event ledgers. Publication shares the node
/// ledger (`approval_actions` enforces this); receiver paths come from the same
/// root-owned configs that veg-publisher@ uses. See docs/operations/ledger.md.
fn authoritative_ledgers(
    fixed: &[PathBuf],
    config_dir: &Path,
    check_path: impl Fn(&Path) -> Result<(), String>,
) -> Result<(Vec<PathBuf>, Vec<Coverage>), String> {
    let mut sources = fixed.to_vec();
    // A bad publisher config costs only that receiver's coverage, never the whole export.
    let mut gaps = Vec::new();
    for source in &sources {
        // This one fixed source belongs to the hub. The read-only ledger opener
        // checks every ancestor, database and sidecar against its explicit owner.
        if source != Path::new(FIXED_SOURCES[2]) {
            check_path(source)?;
        }
    }
    check_path(config_dir)?;
    match fs::read_dir(config_dir) {
        Ok(entries) => {
            for entry in entries {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.extension().is_some_and(|ext| ext == "json") {
                    let config = check_path(&path).and_then(|()| {
                        serde_json::from_slice::<veg_publisher::Config>(
                            &fs::read(&path).map_err(|e| e.to_string())?,
                        )
                        .map_err(|e| e.to_string())
                    });
                    match config {
                        Ok(config) if config.ledger.is_absolute() => sources.push(config.ledger),
                        Ok(config) => gaps.push(Coverage {
                            source_ledger: path,
                            status: CoverageStatus::Missing,
                            error: Some(format!(
                                "publisher config names a relative ledger path: {}",
                                config.ledger.display()
                            )),
                        }),
                        Err(error) => gaps.push(Coverage {
                            source_ledger: path,
                            status: CoverageStatus::Missing,
                            error: Some(format!("unreadable publisher config: {error}")),
                        }),
                    }
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => eprintln!(
            "ledger export: publisher config directory absent: {}",
            config_dir.display()
        ),
        Err(e) => return Err(e.to_string()),
    }
    sources.sort();
    sources.dedup();
    gaps.sort_by(|a, b| a.source_ledger.cmp(&b.source_ledger));
    Ok((sources, gaps))
}

fn hub_owner() -> Result<(u32, u32), String> {
    let id = |flag| {
        let output = std::process::Command::new("/usr/bin/id")
            .args([flag, "veg-hub"])
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("hub account missing".into());
        }
        std::str::from_utf8(&output.stdout)
            .map_err(|e| e.to_string())?
            .trim()
            .parse::<u32>()
            .map_err(|e| e.to_string())
    };
    Ok((id("-u")?, id("-g")?))
}
fn source_owner(
    source: &Path,
    metadata: &fs::Metadata,
    hub: impl FnOnce() -> Result<(u32, u32), String>,
) -> Result<(u32, u32), String> {
    if source == Path::new(FIXED_SOURCES[2]) {
        return hub();
    }
    Ok(if FIXED_SOURCES.iter().any(|p| source == Path::new(p)) {
        (0, 0)
    } else {
        (metadata.uid(), metadata.gid())
    })
}

fn merge(
    day: u64,
    sources: Vec<PathBuf>,
    gaps: Vec<Coverage>,
    is_hub: bool,
    read: impl Fn(&Path, (u32, u32), u64) -> Result<Vec<Record>, String>,
    mut report: impl FnMut(String),
) -> Result<(Vec<ExportRecord>, Vec<Coverage>), String> {
    day.checked_mul(86400)
        .and_then(|start| start.checked_add(86400))
        .filter(|end| *end <= i64::MAX.cast_unsigned())
        .ok_or("day overflow")?;
    let mut records = Vec::new();
    let mut coverage = Vec::new();
    for gap in gaps {
        report(format!(
            "ledger export: authoritative ledger source unknown: {}: {}",
            gap.source_ledger.display(),
            gap.error.as_deref().unwrap_or("")
        ));
        coverage.push(gap);
    }
    for source in sources {
        if !source.is_absolute() {
            return Err("authoritative ledger path must be absolute".into());
        }
        if source == Path::new(FIXED_SOURCES[2]) && !is_hub {
            coverage.push(Coverage {
                source_ledger: source,
                status: CoverageStatus::NotApplicableForRole,
                error: None,
            });
            continue;
        }
        let result = (|| {
            let metadata = fs::symlink_metadata(&source).map_err(|e| e.to_string())?;
            // Only fleet MCP has an explicit non-root fixed owner.
            let owner = source_owner(&source, &metadata, hub_owner)?;
            read(&source, owner, day)
        })();
        match result {
            Ok(rows) => {
                coverage.push(Coverage {
                    source_ledger: source.clone(),
                    status: CoverageStatus::Present,
                    error: None,
                });
                records.extend(rows.into_iter().map(|record| ExportRecord {
                    source_ledger: source.clone(),
                    record,
                }));
            }
            Err(error) => {
                report(format!(
                    "ledger export: missing or unreadable authoritative ledger: {}: {error}",
                    source.display()
                ));
                coverage.push(Coverage {
                    source_ledger: source,
                    status: CoverageStatus::Missing,
                    error: Some(error),
                });
            }
        }
    }
    records.sort_by(|a, b| {
        (a.record.timestamp_utc, &a.source_ledger, a.record.id).cmp(&(
            b.record.timestamp_utc,
            &b.source_ledger,
            b.record.id,
        ))
    });
    Ok((records, coverage))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::os::unix::fs::MetadataExt;
    fn decode_row(line: &str) -> Record {
        let mut row: serde_json::Value = serde_json::from_str(line).unwrap();
        row.as_object_mut().unwrap().remove("source_ledger");
        serde_json::from_value(row).unwrap()
    }
    #[test]
    fn old_ledger_export_reports_migration_without_writing_source() {
        let (_dir, path, owner) = crate::ledger::old_ledger();
        assert_eq!(
            read_records(&path, owner, 0).unwrap_err(),
            veg_common::ledger::MIGRATION_REQUIRED
        );
        let conn = rusqlite::Connection::open(path).unwrap();
        assert_eq!(
            conn.pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))
                .unwrap(),
            6
        );
    }
    #[test]
    fn export_round_trip_and_determinism() {
        let dir = tempfile::tempdir().unwrap();
        let original: Vec<Record> = serde_json::from_str(r#"[{"id":1,"timestamp_utc":86400,"node":"n","actor":"node","trust":"trusted","corrects":null,"kind":"task","payload":{"task":"t","workspace":"w","template":"rust","state":"started"}}]"#).unwrap();
        let records: Vec<_> = original
            .clone()
            .into_iter()
            .map(|record| ExportRecord {
                source_ledger: DEFAULT_PATH.into(),
                record,
            })
            .collect();
        let first = dir.path().join("one.jsonl");
        let second = dir.path().join("two.jsonl");
        write_records(&first, &records, &[]).unwrap();
        write_records(&second, &records, &[]).unwrap();
        let bytes = fs::read(&first).unwrap();
        assert_eq!(bytes, fs::read(&second).unwrap());
        let parsed: Vec<Record> = String::from_utf8(bytes)
            .unwrap()
            .lines()
            .skip(1)
            .map(decode_row)
            .collect();
        assert_eq!(parsed, original);
        write_records(&first, &[], &[]).unwrap();
        assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
        let row = fs::read_to_string(&first).unwrap();
        assert!(serde_json::from_str::<Record>(row.lines().nth(1).unwrap()).is_err());
        assert_eq!(first.metadata().unwrap().mode() & 0o777, 0o600);
    }
    #[test]
    fn read_command_is_root_only_and_leaves_ledger_bytes_unchanged() {
        use std::os::unix::fs::PermissionsExt;
        use veg_common::ledger::{Payload, TaskState, Trust};
        assert!(
            read_with(
                "0",
                "1000",
                || panic!("inventory must not be read"),
                Vec::new()
            )
            .is_err()
        );
        let dir = secure_test_dir();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let metadata = dir.path().metadata().unwrap();
        let path = dir.path().join("ledger.sqlite");
        let mut ledger = Ledger::open_owned(&path, (metadata.uid(), metadata.gid())).unwrap();
        ledger
            .append(
                "node",
                "node",
                Trust::Trusted,
                Payload::Task {
                    task: "demo".into(),
                    workspace: "demo".into(),
                    template: "rust".into(),
                    state: TaskState::Started,
                },
                None,
            )
            .unwrap();
        drop(ledger);
        let before = fs::read(&path).unwrap();
        let day = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 86400)
            .to_string();
        let mut output = Vec::new();
        read_with(&day, "0", || Ok((vec![path.clone()], vec![])), &mut output).unwrap();
        let result: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(result["records"].as_array().unwrap().len(), 1);
        assert_eq!(result["coverage"][0]["status"], "present");
        assert_eq!(fs::read(path).unwrap(), before);
    }
    #[test]
    fn command_round_trip_root_and_path_checks() {
        use veg_common::ledger::{Payload, TaskState, Trust};
        let dir = secure_test_dir();
        let m = dir.path().metadata().unwrap();
        let path = dir.path().join("private/ledger.sqlite");
        let mut ledger = Ledger::open_owned(&path, (m.uid(), m.gid())).unwrap();
        ledger
            .append(
                "node",
                "node",
                Trust::Trusted,
                Payload::Task {
                    task: "t".into(),
                    workspace: "w".into(),
                    template: "rust".into(),
                    state: TaskState::Started,
                },
                None,
            )
            .unwrap();
        let day = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 86400;
        let records = ledger.records_for_day(day).unwrap();
        let output = dir.path().join("export.jsonl");
        let args = vec![
            "export".into(),
            day.to_string(),
            output.display().to_string(),
        ];
        assert!(
            run_with(
                &args,
                "1000",
                |_| panic!("root first"),
                || panic!("root first")
            )
            .is_err()
        );
        assert!(
            run_with(
                &args,
                "0",
                |_| Err("unsafe path".into()),
                || panic!("path first")
            )
            .is_err()
        );
        // Production safe_path rejects this non-root-owned path.
        assert!(crate::init::safe_path(&output).is_err());
        run_with(&args, "0", |_| Ok(()), || Ok((vec![path.clone()], vec![]))).unwrap();
        run_with(
            &args,
            "0",
            |_| Ok(()),
            || panic!("existing file skips inventory"),
        )
        .unwrap();
        let parsed: Vec<Record> = fs::read_to_string(output)
            .unwrap()
            .lines()
            .skip(1)
            .map(decode_row)
            .collect();
        assert_eq!(parsed, records);
        assert!(run(&[]).is_err());
    }

    #[test]
    fn authoritative_inventory_configs_dedup_and_absent_directory() {
        let dir = tempfile::tempdir().unwrap();
        let fixed = FIXED_SOURCES.map(PathBuf::from);
        assert_eq!(
            fixed,
            [
                PathBuf::from("/var/lib/vegetableos/ledger.sqlite"),
                PathBuf::from("/var/lib/vegetableos/broker/ledger.sqlite"),
                PathBuf::from("/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite"),
            ]
        );
        let absent = dir.path().join("absent");
        let mut expected = fixed.to_vec();
        expected.sort();
        assert_eq!(
            authoritative_ledgers(&fixed, &absent, |_| Ok(()))
                .unwrap()
                .0,
            expected
        );
        let receiver = dir.path().join("receiver/ledger.sqlite");
        for (name, ledger) in [
            ("root", Path::new(DEFAULT_PATH)),
            ("receiver", receiver.as_path()),
        ] {
            let config = serde_json::json!({
                "node":"node", "task":"task", "workspace":"workspace",
                "repo":"owner/repo", "default_branch":"main", "staging":"/staging",
                "publish_repo":"/publish", "receive_hooks":"/hooks", "ledger": ledger,
                "remote":"origin", "api_base":"https://api.github.com",
                "app_id":1, "installation_id":2, "key":"/key"
            });
            fs::write(dir.path().join(format!("{name}.json")), config.to_string()).unwrap();
        }
        fs::write(dir.path().join("ignored.txt"), "invalid").unwrap();
        expected.push(receiver);
        expected.sort();
        assert_eq!(
            authoritative_ledgers(&fixed, dir.path(), |_| Ok(()))
                .unwrap()
                .0,
            expected
        );
        // A malformed config becomes a coverage gap; every other source is still exported.
        fs::write(dir.path().join("broken.json"), "{}").unwrap();
        let (sources, gaps) = authoritative_ledgers(&fixed, dir.path(), |_| Ok(())).unwrap();
        assert_eq!(sources, expected);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].source_ledger, dir.path().join("broken.json"));
        assert!(matches!(gaps[0].status, CoverageStatus::Missing));
        assert!(
            gaps[0]
                .error
                .as_deref()
                .unwrap()
                .starts_with("unreadable publisher config")
        );
        // A parseable config naming a relative ledger path is also only a gap, and gaps are sorted.
        let relative = serde_json::json!({
            "node":"node", "task":"task", "workspace":"workspace",
            "repo":"owner/repo", "default_branch":"main", "staging":"/staging",
            "publish_repo":"/publish", "receive_hooks":"/hooks", "ledger": "ledger.sqlite",
            "remote":"origin", "api_base":"https://api.github.com",
            "app_id":1, "installation_id":2, "key":"/key"
        });
        fs::write(dir.path().join("relative.json"), relative.to_string()).unwrap();
        let (sources, gaps) = authoritative_ledgers(&fixed, dir.path(), |_| Ok(())).unwrap();
        assert_eq!(sources, expected);
        assert_eq!(
            gaps.iter()
                .map(|g| g.source_ledger.clone())
                .collect::<Vec<_>>(),
            vec![
                dir.path().join("broken.json"),
                dir.path().join("relative.json")
            ]
        );
        assert!(
            gaps[1]
                .error
                .as_deref()
                .unwrap()
                .contains("relative ledger path")
        );
        // A gap passed into merge is reported and lands in the coverage header as missing.
        let mut reported = Vec::new();
        let (_, coverage) = merge(
            1,
            vec![],
            gaps,
            true,
            |_, _, _| Err("unused".into()),
            |m| reported.push(m),
        )
        .unwrap();
        assert_eq!(coverage.len(), 2);
        assert!(
            coverage
                .iter()
                .all(|c| matches!(c.status, CoverageStatus::Missing))
        );
        assert_eq!(coverage[0].source_ledger, dir.path().join("broken.json"));
        assert_eq!(reported.len(), 2);
    }

    #[test]
    fn fixed_sources_require_root_and_fleet_mcp_is_hub_only() {
        let dir = secure_test_dir();
        let (_, coverage) = merge(
            1,
            vec![FIXED_SOURCES[2].into()],
            vec![],
            false,
            |_, _, _| panic!("absent or not applicable"),
            |_| {},
        )
        .unwrap();
        assert!(matches!(
            coverage[0].status,
            CoverageStatus::NotApplicableForRole
        ));
        let (_, hub_coverage) = merge(
            1,
            vec![FIXED_SOURCES[2].into()],
            vec![],
            true,
            |_, _, _| Err("unavailable in test".into()),
            |_| {},
        )
        .unwrap();
        assert!(matches!(hub_coverage[0].status, CoverageStatus::Missing));
        let metadata = dir.path().metadata().unwrap();
        assert_eq!(
            source_owner(Path::new(FIXED_SOURCES[2]), &metadata, || Ok((123, 456))).unwrap(),
            (123, 456)
        );
        assert!(
            source_owner(Path::new(FIXED_SOURCES[2]), &metadata, || Err(
                "missing account".into()
            ))
            .is_err()
        );
        for source in &FIXED_SOURCES[..2] {
            assert_eq!(
                source_owner(Path::new(source), &metadata, || panic!("root source")).unwrap(),
                (0, 0)
            );
        }
        assert_eq!(
            source_owner(&dir.path().join("receiver.sqlite"), &metadata, || panic!(
                "receiver"
            ))
            .unwrap(),
            (metadata.uid(), metadata.gid())
        );
    }

    #[test]
    fn hub_ledger_read_only_owner_and_symlink_checks() {
        let dir = secure_test_dir();
        let m = dir.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let path = dir.path().join("fleet-mcp/ledger.sqlite");
        let writer = Ledger::open_owned(&path, owner).unwrap();
        drop(writer);
        let before = fs::read(&path).unwrap();
        let explicit = source_owner(Path::new(FIXED_SOURCES[2]), &m, || Ok(owner)).unwrap();
        Ledger::open_read_only_owned(&path, explicit).unwrap();
        assert_eq!(before, fs::read(&path).unwrap());
        assert!(Ledger::open_read_only_owned(&path, (owner.0.wrapping_add(1), owner.1)).is_err());
        let link = dir.path().join("alias");
        std::os::unix::fs::symlink(path.parent().unwrap(), &link).unwrap();
        assert!(Ledger::open_read_only_owned(&link.join("ledger.sqlite"), explicit).is_err());
        fs::rename(&path, path.with_extension("real")).unwrap();
        std::os::unix::fs::symlink(path.with_extension("real"), &path).unwrap();
        assert!(Ledger::open_read_only_owned(&path, explicit).is_err());
    }
    #[test]
    fn closed_writer_read_only_directory_reports_gap_and_exports_other_sources() {
        use std::os::unix::fs::PermissionsExt;
        let dir = secure_test_dir();
        let m = dir.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let closed = dir.path().join("closed/ledger.sqlite");
        let healthy = dir.path().join("healthy/ledger.sqlite");
        for path in [&closed, &healthy] {
            let mut writer = Ledger::open_owned(path, owner).unwrap();
            writer
                .append(
                    "node",
                    "node",
                    veg_common::ledger::Trust::Trusted,
                    source_payload(0),
                    None,
                )
                .unwrap();
            drop(writer);
            assert!(!PathBuf::from(format!("{}-wal", path.display())).exists());
        }
        // The export cannot create sidecars in this view. This may fail at the
        // private-directory check before SQLite; either way coverage must survive.
        fs::set_permissions(closed.parent().unwrap(), fs::Permissions::from_mode(0o500)).unwrap();
        let day = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 86400;
        let (rows, coverage) = merge(
            day,
            vec![closed.clone(), healthy.clone()],
            vec![],
            true,
            read_records,
            |_| {},
        )
        .unwrap();
        fs::set_permissions(closed.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_ledger, healthy);
        assert!(matches!(coverage[0].status, CoverageStatus::Missing));
        assert!(matches!(coverage[1].status, CoverageStatus::Present));
        let output = dir.path().join("export.jsonl");
        write_records(&output, &rows, &coverage).unwrap();
        let text = fs::read_to_string(output).unwrap();
        let header: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(header["coverage"][0]["status"], "missing");
        assert_eq!(
            header["coverage"][0]["source_ledger"],
            closed.to_str().unwrap()
        );
        assert_eq!(text.lines().count(), 2);
    }

    fn source_payload(i: usize) -> veg_common::ledger::Payload {
        use veg_common::ledger::Payload;
        if i == 2 {
            Payload::TenantRequest {
                task: "task".into(),
                request_digest: "a".repeat(64),
                body_hex: "ab".repeat(1024),
                truncated: true,
            }
        } else if i == 0 {
            Payload::Approval {
                task: "task".into(),
                operation: veg_common::ledger::OperationKind::Egress,
                expires_utc: 999_999,
                operation_digest: "a".repeat(64),
                state: veg_common::ledger::ApprovalState::Verified,
            }
        } else if i == 1 {
            Payload::Reservation {
                task: "task".into(),
                reservation: "res".into(),
                route: veg_common::ledger::ReservationRoute::Subscription,
                utc_day: 1,
                state: veg_common::ledger::ReservationState::Committed,
                dollars_micros: 0,
                tokens: 10,
                requests: 1,
            }
        } else if i == 3 {
            Payload::PublishBinding {
                task: "task".into(),
                repo: "owner/repo".into(),
                branch: "main".into(),
                expected_head_sha: "a".repeat(40),
                new_head: Some("b".repeat(40)),
                request: Some("req".into()),
                payload_digest: "a".repeat(64),
            }
        } else {
            serde_json::from_value(serde_json::json!({"kind":"decision","payload":{
                "task":"task","outcome":"allow","rule":"within_policy","detail":null,
                "reservation":null,"request":"req","operation_digest":null
            }}))
            .unwrap()
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // one end-to-end fixture across every source kind
    fn merges_all_sources_by_time_preserves_trust_and_reports_missing() {
        use veg_common::ledger::{Payload, Trust};
        let dir = secure_test_dir();
        let m = dir.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let mut sources = Vec::new();
        for (i, name) in ["node", "broker", "publisher-receive", "publication", "hub"]
            .iter()
            .enumerate()
        {
            let path = dir.path().join(name).join("ledger.sqlite");
            let mut ledger = Ledger::open_owned(&path, owner).unwrap();
            let trust = if i == 2 {
                Trust::Untrusted
            } else {
                Trust::Trusted
            };
            let payload = source_payload(i);
            ledger.append("node", name, trust, payload, None).unwrap();
            // Insert an earlier historical event through SQLite, respecting its
            // append-only trigger, to prove clock order wins over source/id order.
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute(
                "INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload)
                SELECT ?1,node,actor,trust,kind,payload FROM records WHERE id=1",
                [86400 + i64::try_from(4 - i).unwrap()],
            )
            .unwrap();
            sources.push(path);
        }
        assert!(merge(u64::MAX, vec![], vec![], true, read_records, |_| {}).is_err());
        assert!(
            merge(
                1,
                vec!["relative.sqlite".into()],
                vec![],
                true,
                read_records,
                |_| {}
            )
            .is_err()
        );
        let missing = dir.path().join("missing/ledger.sqlite");
        sources.push(missing.clone());
        let mut reports = Vec::new();
        let (records, coverage) = merge(1, sources.clone(), vec![], true, read_records, |m| {
            reports.push(m);
        })
        .unwrap();
        assert_eq!(records.len(), 5);
        assert_eq!(reports.len(), 1);
        assert!(reports[0].contains(missing.to_str().unwrap()));
        assert!(!missing.exists());
        for (i, row) in records.iter().enumerate() {
            assert_eq!(row.source_ledger, sources[4 - i]);
            assert_eq!(row.record.timestamp_utc, 86400 + u64::try_from(i).unwrap());
        }
        let guest = &records[2].record;
        assert_eq!(guest.trust, Trust::Untrusted);
        if let Payload::TenantRequest {
            body_hex,
            truncated,
            ..
        } = &guest.data
        {
            assert_eq!(body_hex.len(), 2048);
            assert!(truncated);
        } else {
            panic!("missing bounded guest text");
        }
        let output = dir.path().join("merged.jsonl");
        write_records(&output, &records, &coverage).unwrap();
        for (line, row) in fs::read_to_string(output)
            .unwrap()
            .lines()
            .skip(1)
            .zip(&records)
        {
            let mut value: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(value["source_ledger"], row.source_ledger.to_str().unwrap());
            assert_eq!(decode_row(line), row.record);
            value.as_object_mut().unwrap().remove("source_ledger");
            assert_eq!(value, serde_json::to_value(&row.record).unwrap());
        }
        let (rows, coverage) = merge(
            1,
            vec![dir.path().to_owned()],
            vec![],
            true,
            read_records,
            |_| {},
        )
        .unwrap();
        assert!(rows.is_empty());
        assert!(matches!(coverage[0].status, CoverageStatus::Missing));
    }

    /// The ledger refuses group/world-writable ancestors: use the checkout if it
    /// qualifies (umask 022), else $HOME.
    fn secure_test_dir() -> tempfile::TempDir {
        use std::os::unix::fs::MetadataExt;
        let safe = |base: &Path| {
            // Same predicate as the ledger: real directories (no symlinks) owned by
            // this user or root, without group/world write.
            let uid = fs::metadata("/proc/self").map_or(u32::MAX, |m| m.uid());
            base.ancestors().all(|a| {
                fs::symlink_metadata(a).is_ok_and(|m| {
                    m.is_dir() && (m.uid() == uid || m.uid() == 0) && m.mode() & 0o022 == 0
                })
            })
        };
        let base = [
            std::env::current_dir()
                .ok()
                .and_then(|d| fs::canonicalize(d).ok()),
            std::env::var_os("HOME").and_then(|h| fs::canonicalize(h).ok()),
        ]
        .into_iter()
        .flatten()
        .find(|base| safe(base))
        .expect("export tests need a checkout or $HOME without group/world-writable ancestors");
        tempfile::tempdir_in(base).unwrap()
    }
}
