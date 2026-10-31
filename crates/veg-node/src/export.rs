//! Daily host-side ledger export. No guest access or transport is provided here.
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use veg_common::ledger::{DEFAULT_PATH, Ledger, Record};

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    run_with(
        args,
        &crate::init::effective_uid()?,
        crate::init::safe_path,
        || Ledger::open_read_only(Path::new(DEFAULT_PATH)),
    )
}

fn run_with(
    args: &[String],
    uid: &str,
    check_path: impl FnOnce(&Path) -> Result<(), String>,
    open: impl FnOnce() -> Result<Ledger, String>,
) -> Result<(), String> {
    let [command, day, output] = args else {
        return Err(
            "usage: veg-node ledger export <UTC-day-since-1970-01-01> <absolute-output.jsonl>"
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
    let records = open()?.records_for_day(day)?;
    write_records(output, &records)
}

fn write_records(path: &Path, records: &[Record]) -> Result<(), String> {
    // Refuse overwrite and symlinks. A failed export is removed so it can be retried.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    let result = (|| {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn export_round_trip_and_determinism() {
        let dir = tempfile::tempdir().unwrap();
        let records: Vec<Record> = serde_json::from_str(r#"[{"id":1,"timestamp_utc":86400,"node":"n","actor":"node","trust":"trusted","corrects":null,"kind":"task","payload":{"task":"t","workspace":"w","template":"rust","state":"started"}}]"#).unwrap();
        let first = dir.path().join("one.jsonl");
        let second = dir.path().join("two.jsonl");
        write_records(&first, &records).unwrap();
        write_records(&second, &records).unwrap();
        let bytes = fs::read(&first).unwrap();
        assert_eq!(bytes, fs::read(&second).unwrap());
        let parsed: Vec<Record> = String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(parsed, records);
        assert!(write_records(&first, &[]).is_err());
        assert_eq!(first.metadata().unwrap().mode() & 0o777, 0o600);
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
        run_with(&args, "0", |_| Ok(()), || Ok(ledger)).unwrap();
        let parsed: Vec<Record> = fs::read_to_string(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(parsed, records);
        assert!(run(&[]).is_err());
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
