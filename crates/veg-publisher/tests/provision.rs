use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
};
use veg_publisher::provision::{initialize_staging, validate_staging};

#[test]
fn initializes_private_staging_idempotently_and_refuses_drift() {
    let directory = tempfile::tempdir().unwrap();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let repo = directory.path().join("staging.git");
    initialize_staging(&repo).unwrap();
    validate_staging(&repo).unwrap();
    for (path, mode) in [
        (&repo, 0o700),
        (&repo.join("config"), 0o600),
        (&repo.join("receive.lock"), 0o600),
    ] {
        let m = fs::symlink_metadata(path).unwrap();
        assert_eq!(m.mode() & 0o777, mode);
        assert_eq!(m.uid(), rustix::process::geteuid().as_raw());
        assert_eq!(m.gid(), rustix::process::getegid().as_raw());
    }
    assert_eq!(
        fs::read_to_string(repo.join("config")).unwrap(),
        "[core]\n\tbare = true\n\trepositoryformatversion = 0\n"
    );
    let config = fs::read(repo.join("config")).unwrap();
    initialize_staging(&repo).unwrap();
    assert_eq!(fs::read(repo.join("config")).unwrap(), config);
    fs::set_permissions(repo.join("receive.lock"), fs::Permissions::from_mode(0o644)).unwrap();
    assert!(initialize_staging(&repo).is_err());
    fs::set_permissions(repo.join("receive.lock"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(repo.join("config"), b"[include]\npath=/etc/gitconfig\n").unwrap();
    assert!(initialize_staging(&repo).is_err());
    assert_eq!(
        fs::read(repo.join("config")).unwrap(),
        b"[include]\npath=/etc/gitconfig\n"
    );
}

#[test]
fn refuses_existing_unexpected_state_without_repairing_it() {
    let directory = tempfile::tempdir().unwrap();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let repo = directory.path().join("staging.git");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("unexpected"), b"keep").unwrap();
    assert!(initialize_staging(&repo).is_err());
    assert_eq!(fs::read(repo.join("unexpected")).unwrap(), b"keep");
    assert!(!repo.join("config").exists());
}

#[test]
fn refuses_symlinks_and_alternates() {
    let directory = tempfile::tempdir().unwrap();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let repo = directory.path().join("staging.git");
    let alias = directory.path().join("alias");
    initialize_staging(&repo).unwrap();
    std::os::unix::fs::symlink(&repo, &alias).unwrap();
    assert!(initialize_staging(&alias).is_err());
    std::os::unix::fs::symlink("/nonexistent", repo.join("objects/info/alternates")).unwrap();
    assert!(validate_staging(&repo).is_err());
    assert!(initialize_staging(&repo).is_err());
}

#[test]
fn refuses_missing_head_hardlinked_lock_and_public_parent() {
    let directory = tempfile::tempdir().unwrap();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let repo = directory.path().join("staging.git");
    initialize_staging(&repo).unwrap();
    fs::remove_file(repo.join("HEAD")).unwrap();
    assert!(validate_staging(&repo).is_err());
    fs::write(repo.join("HEAD"), b"ref: refs/heads/master\n").unwrap();
    fs::set_permissions(repo.join("HEAD"), fs::Permissions::from_mode(0o600)).unwrap();
    validate_staging(&repo).unwrap();
    let alias = directory.path().join("lock-alias");
    fs::hard_link(repo.join("receive.lock"), &alias).unwrap();
    assert!(validate_staging(&repo).is_err());
    fs::remove_file(alias).unwrap();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(validate_staging(&repo).is_err());
}

#[test]
fn receiver_rejects_missing_lock_and_symlinked_objects_without_repair() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let p = d.path().join("staging.git");
    initialize_staging(&p).unwrap();
    fs::remove_file(p.join("receive.lock")).unwrap();
    assert!(initialize_staging(&p).is_err());
    assert!(!p.join("receive.lock").exists());
    fs::write(p.join("receive.lock"), b"").unwrap();
    fs::set_permissions(p.join("receive.lock"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::rename(p.join("objects"), p.join("old-objects")).unwrap();
    symlink("old-objects", p.join("objects")).unwrap();
    assert!(initialize_staging(&p).is_err());
    assert!(
        fs::symlink_metadata(p.join("objects"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn capacity_refuses_unbounded_volatile_missing_or_ambiguous_filesystems() {
    use serde_json::json;
    for (size, kind, ok) in [
        (4_294_967_296_u64, "ext4", true),
        (1, "xfs", true),
        (0, "ext4", false),
        (4_294_967_297, "ext4", false),
        (1024, "tmpfs", false),
    ] {
        let v = json!({"filesystems":[{"size":size,"fstype":kind}]});
        assert_eq!(
            veg_publisher::provision::validate_capacity(v.to_string().as_bytes(), None).is_ok(),
            ok
        );
    }
    for v in [
        json!({}),
        json!({"filesystems":[]}),
        json!({"filesystems":[{},{}]}),
    ] {
        assert!(
            veg_publisher::provision::validate_capacity(v.to_string().as_bytes(), None).is_err()
        );
    }
}

#[test]
fn capacity_rejects_planted_same_uuid_on_another_device() {
    use serde_json::json;
    use veg_publisher::provision::validate_capacity;
    for (device, ok) in [
        (json!("253:8"), true),
        (json!("253:9"), false),
        (json!(null), false),
    ] {
        let report = json!({"filesystems":[{"size":4_294_967_296_u64,"fstype":"ext4","uuid":"same-uuid","maj:min":device}]});
        assert_eq!(
            validate_capacity(report.to_string().as_bytes(), Some("253:8")).is_ok(),
            ok
        );
    }
}
