//! Host-only, consent-gated shadow client. No policy or execution interfaces.
use serde::Deserialize;
pub mod ipc;
mod service;
pub use service::serve;
use std::{fs, io::Read, os::unix::fs::MetadataExt, path::Path, time::Duration};
use veg_common::{
    identity::digest_hex,
    ledger::{Ledger, Payload, Trust},
    scoring::{Action, Observation, Profile, Reversibility, Score, Source},
};
pub const CONFIG: &str = "/etc/vegetableos/vej/config.json";
pub const CONSENT: &str = "/etc/vegetableos/vej/consent";
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    endpoint: String,
    #[serde(default)]
    routing: bool,
}
// Ancestors and files must be root-owned, regular and not group/other writable.
fn root_read(path: &Path) -> Option<Vec<u8>> {
    match root_read_checked(path) {
        Ok(bytes) => bytes,
        Err(reason) => {
            eprintln!("Vej disabled: {reason}");
            None
        }
    }
}
fn root_read_checked(path: &Path) -> Result<Option<Vec<u8>>, String> {
    checked_read(path, 0)
}
fn checked_read(path: &Path, owner: u32) -> Result<Option<Vec<u8>>, String> {
    for p in path.ancestors() {
        let m = match fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("cannot inspect {}: {e}", p.display())),
        };
        if m.uid() != owner && m.uid() != 0
            || m.mode() & 0o022 != 0
            || m.is_symlink()
            || p == path && (!m.is_file() || m.nlink() != 1 || m.len() > 4096)
        {
            return Err(format!("unsafe Vej input: {}", p.display()));
        }
    }
    fs::read(path)
        .map(Some)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))
}
// Missing inputs mean opt-out. Unreadable/unsafe inputs fail the unit visibly;
// systemd status and journal retain the reason, including after live replacement.
fn check_live_inputs() -> Result<(), String> {
    for path in [CONFIG, CONSENT] {
        root_read_checked(Path::new(path))?;
    }
    Ok(())
}
// systemd copies root-owned inputs into a private read-only credential directory.
fn credential_read(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("CREDENTIALS_DIRECTORY")?;
    let path = std::path::PathBuf::from(dir).join(name);
    let m = fs::symlink_metadata(&path).ok()?;
    if !m.is_file() || m.is_symlink() || m.len() > 4096 {
        return None;
    }
    fs::read(path).ok()
}
/// Host-local pseudonym key. Refuse unsafe files and never send the key.
pub const KEY: &str = "/etc/vegetableos/vej/key";
#[must_use]
pub fn key_at(path: &Path) -> Option<Vec<u8>> {
    key_at_owned(path, 0, Path::new("/"))
}
fn key_at_owned(path: &Path, owner: u32, boundary: &Path) -> Option<Vec<u8>> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let parent = path.parent()?;
    for p in parent.ancestors() {
        let m = fs::symlink_metadata(p).ok()?;
        if !m.is_dir()
            || m.is_symlink()
            || m.uid() != owner && m.uid() != 0
            || m.mode() & 0o022 != 0
        {
            return None;
        }
        if p == boundary {
            break;
        }
    }
    if !path.exists() {
        let mut bytes = [0; 32];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).ok()?;
        let mut nonce = [0; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce).ok()?;
        let temporary = parent.join(format!(".vej-key-{}", veg_common::identity::hex(&nonce)));
        let result = (|| -> std::io::Result<()> {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temporary)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            match rustix::fs::renameat_with(
                rustix::fs::CWD,
                &temporary,
                rustix::fs::CWD,
                path,
                rustix::fs::RenameFlags::NOREPLACE,
            )
            .map_err(std::io::Error::from)
            {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            if temporary.exists() {
                fs::remove_file(&temporary)?;
            }
            fs::File::open(parent)?.sync_all()
        })();
        let _ = fs::remove_file(temporary);
        result.ok()?;
    }
    read_key_owned(path, owner)
}
fn read_key_owned(path: &Path, owner: u32) -> Option<Vec<u8>> {
    let m = fs::symlink_metadata(path).ok()?;
    if !m.is_file()
        || m.is_symlink()
        || m.nlink() != 1
        || m.uid() != owner
        || m.mode() & 0o777 != 0o600
    {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() != 32 {
        eprintln!("Vej disabled: invalid key length; owner repair required");
        return None;
    }
    Some(bytes)
}
#[cfg(test)]
thread_local! { static TEST_ROOT: std::cell::RefCell<Option<tempfile::TempDir>> = const { std::cell::RefCell::new(None) }; }
fn keyed(key: &[u8], bytes: &[u8]) -> String {
    veg_common::identity::hex(
        ring::hmac::sign(&ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key), bytes).as_ref(),
    )
}
/// An unavailable key disables observation; there is no unkeyed fallback.
#[must_use]
pub fn identifier(bytes: &[u8]) -> String {
    #[cfg(test)]
    let key = TEST_ROOT.with(|root| {
        let mut root = root.borrow_mut();
        if root.is_none() {
            let dir = tempfile::tempdir().ok()?;
            key_at_owned(
                &dir.path().join("vej.key"),
                dir.path().metadata().ok()?.uid(),
                dir.path(),
            )?;
            *root = Some(dir);
        }
        let dir = root.as_ref()?;
        read_key_owned(
            &dir.path().join("vej.key"),
            dir.path().metadata().ok()?.uid(),
        )
    });
    #[cfg(not(test))]
    let key = credential_read("key").filter(|b| b.len() == 32);
    key.map_or_else(String::new, |key| keyed(&key, bytes))
}
/// Only canonical host pending operations enter this path, never request envelopes.
#[must_use]
pub fn operation(kind: &str, node: &str, target: &str, id: &[u8]) -> Observation {
    let (action, reversibility) = match kind {
        "egress" => (Action::RequestEgress, Reversibility::EnvelopeChange),
        "publish" => (Action::RequestPublish, Reversibility::ExternalEffect),
        "budget" | "budget-raise" => (Action::BudgetRaise, Reversibility::EnvelopeChange),
        "restore" => (Action::Restore, Reversibility::LocalDiskOnly),
        "change-set" => (Action::ChangeSet, Reversibility::ExternalEffect),
        _ => (Action::Approval, Reversibility::EnvelopeChange),
    };
    Observation {
        source: Source::Host,
        action,
        reversibility,
        profile: Profile::Unknown,
        task_scope_id: identifier(id),
        target_slug: identifier(&serde_json::to_vec(&(node, target)).unwrap_or_default()),
    }
}
/// Returns only an observation; no failure can authorize or reject an operation.
/// Routing is an explicit host opt-in in addition to founder consent.
pub fn observe(record: &Observation, ledger: &mut Ledger) -> (Score, bool) {
    observe_at(record, ledger, Path::new(CONFIG), Path::new(CONSENT))
}
fn observe_at(
    record: &Observation,
    ledger: &mut Ledger,
    config: &Path,
    consent: &Path,
) -> (Score, bool) {
    observe_files(record, ledger, config, consent, root_read, request)
}
fn observe_files(
    record: &Observation,
    ledger: &mut Ledger,
    config: &Path,
    consent: &Path,
    read: impl Fn(&Path) -> Option<Vec<u8>>,
    send: impl FnOnce(&str, &[u8]) -> Option<Vec<u8>>,
) -> (Score, bool) {
    let config_bytes = read(config);
    let expected = config_bytes.clone();
    observe_input(
        record,
        ledger,
        read(consent),
        config_bytes,
        |endpoint, body| {
            // Revalidate live files immediately before network I/O, after consent audit.
            if read(consent)?.as_slice() != b"vej-v1\n" || read(config) != expected {
                return None;
            }
            send(endpoint, body)
        },
    )
}

fn request(endpoint: &str, body: &[u8]) -> Option<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_millis(200)))
        .build()
        .into();
    let mut response = agent
        .post(endpoint)
        .header("Content-Type", "application/json")
        .send(body)
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(1025)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}
fn observe_input(
    record: &Observation,
    ledger: &mut Ledger,
    consent: Option<Vec<u8>>,
    config: Option<Vec<u8>>,
    send: impl FnOnce(&str, &[u8]) -> Option<Vec<u8>>,
) -> (Score, bool) {
    let started = std::time::Instant::now();
    let mut routing = false;
    let active = consent.as_deref() == Some(b"vej-v1\n");
    let digest = config
        .as_ref()
        .map_or_else(|| digest_hex(b"revoked"), |b| digest_hex(b));
    let previous = ledger
        .records_for_actor("scoring-consent")
        .ok()
        .and_then(|r| r.last().cloned());
    let unchanged = previous.as_ref().is_some_and(|r| matches!(&r.data,
        Payload::ScoringConsent { config_digest, active: a } if config_digest == &digest && *a == active));
    if !unchanged
        && (active || previous.is_some())
        && ledger
            .append(
                "local",
                "scoring-consent",
                Trust::Trusted,
                Payload::ScoringConsent {
                    config_digest: digest,
                    active,
                },
                None,
            )
            .is_err()
    {
        return (Score::Abstain {}, false);
    }
    let score = (|| {
        if !record.valid() || consent?.as_slice() != b"vej-v1\n" {
            return None;
        }
        let bytes = config?;
        let config: Config = serde_json::from_slice(&bytes).ok()?;
        // URL credentials, fragments and redirects are forbidden. No default endpoint.
        let uri = config.endpoint.strip_prefix("https://")?;
        if uri.is_empty() || uri.contains(['@', '#', '?']) {
            return None;
        }
        let body = serde_json::to_vec(&serde_json::json!({"version":1,"record":record})).ok()?;
        let bytes = send(&config.endpoint, &body)?;
        if bytes.len() > 1024 {
            return None;
        }
        let score: Score = serde_json::from_slice(&bytes).ok()?;
        if !score.valid() {
            return None;
        }
        routing = config.routing;
        Some(score)
    })()
    .unwrap_or(Score::Abstain {});
    // A failed audit write disables the score. Scoring remains fail-open for callers.
    if ledger
        .append(
            "local",
            "scoring",
            Trust::Untrusted,
            Payload::ShadowObservation {
                source: record.source,
                latency_micros: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
                record: record.clone(),
                score,
            },
            None,
        )
        .is_err()
    {
        return (Score::Abstain {}, false);
    }
    (score, routing)
}
/// Current routing consent/configuration identity, for revoking cached rankings.
#[must_use]
pub fn routing_config_digest() -> Option<String> {
    if root_read(Path::new(CONSENT))?.as_slice() != b"vej-v1\n" {
        return None;
    }
    let bytes = root_read(Path::new(CONFIG))?;
    let config: Config = serde_json::from_slice(&bytes).ok()?;
    (config.routing && config.endpoint.starts_with("https://")).then(|| digest_hex(&bytes))
}

/// Required deferrals and their host-local owner-visible identifiers. Never sent to Pea.
/// # Errors
/// Returns ledger access, schema or invalid-label errors.
#[allow(clippy::cast_precision_loss)] // Coverage is a ratio; ledger row counts fit f64 in practice.
pub fn pending_labels(path: &Path) -> Result<serde_json::Value, String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let ledger = Ledger::open_read_only_owned(path, (m.uid(), m.gid()))?;
    let labels = ledger.records_for_actor("attention-label")?;
    let mut events = std::collections::BTreeMap::new();
    for row in ledger.records_for_actor("attention")? {
        if let Payload::AttentionComparison {
            event_digest,
            description,
            model_now,
            rules_urgent_deferred,
            ..
        } = row.data
            && (rules_urgent_deferred || model_now == Some(false))
        {
            events.insert(event_digest, description);
        }
    }
    let required = events.len();
    for row in labels {
        if let Payload::AttentionOutcome { event_digest, .. } = row.data {
            events.remove(&event_digest);
        }
    }
    Ok(
        serde_json::json!({"required": required, "labelled": required-events.len(),
        "coverage": if required == 0 { 1.0 } else { (required-events.len()) as f64 / required as f64 },
        "pending": events.into_iter().map(|(digest, description)| serde_json::json!({"event_digest":digest,"description":description})).collect::<Vec<_>>() }),
    )
}

/// Host-only owner adjudication. No API, approval, or execution side effects.
/// Labels both counterfactual routes against the same owner urgency label.
/// # Errors
/// Returns ledger access, schema or invalid-label errors.
pub fn label_attention(path: &Path, event: &str, urgent: bool) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let mut ledger = Ledger::open_owned(path, (metadata.uid(), metadata.gid()))?;
    let rows = ledger.records_for_actor("attention")?;
    let (rule, chosen) = rows
        .iter()
        .rev()
        .find_map(|r| match &r.data {
            Payload::AttentionComparison {
                event_digest,
                rule_now,
                chosen_now,
                ..
            } if event_digest == event => Some((*rule_now, *chosen_now)),
            _ => None,
        })
        .ok_or("unknown attention event")?;
    if ledger.records_for_actor("attention-label")?.iter().any(|r| matches!(&r.data, Payload::AttentionOutcome { event_digest, .. } if event_digest == event)) { return Err("event already labelled".into()); }
    ledger.append(
        "local",
        "attention-label",
        Trust::Trusted,
        Payload::AttentionOutcome {
            event_digest: event.into(),
            owner_urgent: urgent,
            rule_missed_urgent: urgent && !rule,
            model_missed_urgent: urgent && !chosen,
        },
        None,
    )?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn vej_shadow_input_errors_are_distinct_from_absence() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let path = d.path().join("config");
        let owner = d.path().metadata().unwrap().uid();
        assert!(checked_read(&path, owner).unwrap().is_none());
        fs::create_dir(&path).unwrap();
        assert!(
            checked_read(&path, owner)
                .unwrap_err()
                .contains("unsafe Vej input")
        );
        fs::remove_dir(&path).unwrap();
        fs::write(&path, b"config").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if owner != 0 {
            assert!(
                checked_read(&path, owner)
                    .unwrap_err()
                    .contains("cannot read")
            );
        }
    }
    #[test]
    fn vej_shadow_live_revocation_and_config_replacement() {
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let mut ledger =
            Ledger::open_owned(&d.path().join("journal/ledger.sqlite"), (m.uid(), m.gid()))
                .unwrap();
        let config = d.path().join("config");
        let consent = d.path().join("consent");
        let bytes = br#"{"endpoint":"https://service.invalid/score","routing":false}"#;
        let record = operation("restore", "node", "target", b"id");
        fs::write(&config, bytes).unwrap();
        fs::write(&consent, b"vej-v1\n").unwrap();
        let sent = std::cell::Cell::new(false);
        assert_eq!(
            observe_files(
                &record,
                &mut ledger,
                &config,
                &consent,
                |p| fs::read(p).ok(),
                |_, _| {
                    sent.set(true);
                    Some(br#"{"status":"abstain"}"#.to_vec())
                }
            ),
            (Score::Abstain {}, false)
        );
        assert!(sent.get(), "shadow mode must still send with live consent");
        for mutation in [
            "delete-consent",
            "revoke",
            "delete-config",
            "replace-config",
        ] {
            fs::write(&config, bytes).unwrap();
            fs::write(&consent, b"vej-v1\n").unwrap();
            let reads = std::cell::Cell::new(0);
            let result = observe_files(
                &record,
                &mut ledger,
                &config,
                &consent,
                |path| {
                    reads.set(reads.get() + 1);
                    // Change live files after initial snapshots, before the send guard.
                    if reads.get() == 3 {
                        match mutation {
                            "delete-consent" => fs::remove_file(&consent).unwrap(),
                            "revoke" => fs::write(&consent, b"revoked\n").unwrap(),
                            "delete-config" => fs::remove_file(&config).unwrap(),
                            _ => fs::write(&config, b"{}").unwrap(),
                        }
                    }
                    fs::read(path).ok()
                },
                |_, _| panic!("revoked/changed inputs must never send"),
            );
            assert_eq!(result, (Score::Abstain {}, false));
        }
    }
    #[test]
    fn vej_shadow_required_labels_include_model_deferrals_agreeing_with_rules() {
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let path = d.path().join("journal/ledger.sqlite");
        let mut ledger = Ledger::open_owned(&path, (m.uid(), m.gid())).unwrap();
        for (id, model_now) in [("a", Some(false)), ("a", Some(true)), ("b", None)] {
            ledger
                .append(
                    "local",
                    "attention",
                    Trust::Untrusted,
                    Payload::AttentionComparison {
                        phase: veg_common::ledger::ComparisonPhase::Route,
                        event_digest: id.repeat(64),
                        description: "Alert spend 4".into(),
                        rule_now: false,
                        model_now,
                        chosen_now: model_now.unwrap_or(false),
                        rules_urgent_deferred: false,
                    },
                    None,
                )
                .unwrap();
        }
        let queue = pending_labels(&path).unwrap();
        assert_eq!(queue["required"], 1);
        assert_eq!(queue["coverage"], 0.0);
        assert_eq!(queue["pending"][0]["event_digest"], "a".repeat(64));
        assert_eq!(queue["pending"][0]["description"], "Alert spend 4");
        label_attention(&path, &"a".repeat(64), false).unwrap();
        assert_eq!(pending_labels(&path).unwrap()["coverage"], 1.0);
    }
    #[test]
    fn vej_shadow_runtime_key_removal_never_recreates() {
        assert!(!identifier(b"event").is_empty());
        TEST_ROOT.with(|root| {
            fs::remove_file(root.borrow().as_ref().unwrap().path().join("vej.key")).unwrap();
        });
        assert!(identifier(b"event").is_empty());
        assert!(identifier(b"event").is_empty());
        TEST_ROOT.with(|root| {
            assert!(
                !root
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .path()
                    .join("vej.key")
                    .exists()
            );
            *root.borrow_mut() = None;
        });
    }
    #[test]
    fn vej_shadow_atomic_key_success_concurrent_and_truncated() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let owner = d.path().metadata().unwrap().uid();
        let path = d.path().join("vej.key");
        let boundary = d.path().to_path_buf();
        let workers: Vec<_> = (0..16)
            .map(|_| {
                let path = path.clone();
                let boundary = boundary.clone();
                std::thread::spawn(move || key_at_owned(&path, owner, &boundary).unwrap())
            })
            .collect();
        let keys: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        assert!(keys.iter().all(|k| k.len() == 32 && k == &keys[0]));
        assert_eq!(key_at_owned(&path, owner, &boundary), Some(keys[0].clone()));
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        fs::write(&path, [1, 2, 3]).unwrap();
        assert!(key_at_owned(&path, owner, &boundary).is_none());
        assert_eq!(fs::read(&path).unwrap(), [1, 2, 3]);
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o777)).unwrap();
        assert!(key_at_owned(&path, owner, &boundary).is_none());
    }
    #[test]
    fn vej_shadow_hmac_known_vector_and_unsafe_key_path() {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            keyed(&[0x0b; 20], b"Hi There"),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o777)).unwrap();
        let path = d.path().join("key");
        assert!(key_at(&path).is_none());
        assert!(!path.exists());
    }
    #[test]
    #[allow(clippy::too_many_lines)] // Full consent and label lifecycle.
    fn vej_shadow_consent_precedes_request_and_down_service_abstains() {
        use serde_json::json;
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let path = d.path().join("journal/ledger.sqlite");
        let mut ledger = Ledger::open_owned(&path, (m.uid(), m.gid())).unwrap();
        let record = Observation {
            source: Source::Host,
            action: Action::RequestPublish,
            reversibility: Reversibility::ExternalEffect,
            profile: Profile::Unknown,
            task_scope_id: "a".repeat(64),
            target_slug: "b".repeat(64),
        };
        let config = json!({"endpoint":"https://service.invalid/score","routing":true})
            .to_string()
            .into_bytes();
        assert_eq!(
            observe_input(
                &record,
                &mut ledger,
                None,
                Some(config.clone()),
                |_, _| panic!("must not send without consent")
            ),
            (Score::Abstain {}, false)
        );
        let score = Score::Scored {
            scope_basis_points: 9000,
            urgency_basis_points: 7000,
        };
        assert_eq!(
            observe_input(
                &record,
                &mut ledger,
                Some(b"vej-v1\n".to_vec()),
                Some(config.clone()),
                |endpoint, body| {
                    assert_eq!(endpoint, "https://service.invalid/score");
                    let body: serde_json::Value = serde_json::from_slice(body).unwrap();
                    assert_eq!(body["record"], serde_json::to_value(&record).unwrap());
                    Some(serde_json::to_vec(&score).unwrap())
                }
            ),
            (score, true)
        );
        let consent = ledger.records_for_actor("scoring-consent").unwrap();
        let scores = ledger.records_for_actor("scoring").unwrap();
        assert_eq!(consent.len(), 1);
        assert!(consent[0].id < scores[1].id);
        for response in [None, Some(b"malformed".to_vec()), Some(vec![b'x'; 1025])] {
            assert_eq!(
                observe_input(
                    &record,
                    &mut ledger,
                    Some(b"vej-v1\n".to_vec()),
                    Some(config.clone()),
                    |_, _| response
                ),
                (Score::Abstain {}, false)
            );
        }
        observe_input(&record, &mut ledger, None, Some(config.clone()), |_, _| {
            panic!("revoked")
        });
        observe_input(
            &record,
            &mut ledger,
            Some(b"vej-v1\n".to_vec()),
            Some(config),
            |_, _| None,
        );
        let transitions = ledger.records_for_actor("scoring-consent").unwrap();
        assert_eq!(transitions.len(), 3);
        assert!(matches!(
            transitions[1].data,
            Payload::ScoringConsent { active: false, .. }
        ));
        assert!(matches!(
            transitions[2].data,
            Payload::ScoringConsent { active: true, .. }
        ));
        let event = "e".repeat(64);
        ledger
            .append(
                "local",
                "attention",
                Trust::Untrusted,
                Payload::AttentionComparison {
                    phase: veg_common::ledger::ComparisonPhase::Route,
                    event_digest: event.clone(),
                    description: "approval test".into(),
                    rule_now: true,
                    model_now: Some(false),
                    chosen_now: false,
                    rules_urgent_deferred: true,
                },
                None,
            )
            .unwrap();
        assert_eq!(
            pending_labels(&path).unwrap()["pending"][0]["event_digest"],
            event
        );
        assert_eq!(pending_labels(&path).unwrap()["coverage"], 0.0);
        label_attention(&path, &event, true).unwrap();
        assert_eq!(pending_labels(&path).unwrap()["coverage"], 1.0);
        assert!(label_attention(&path, &event, true).is_err());
        assert!(matches!(
            &ledger.records_for_actor("attention-label").unwrap()[0].data,
            Payload::AttentionOutcome {
                owner_urgent: true,
                rule_missed_urgent: false,
                model_missed_urgent: true,
                ..
            }
        ));
    }
    #[test]
    fn vej_shadow_minimization_and_no_consent_abstains() {
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let mut ledger =
            Ledger::open_owned(&d.path().join("journal/ledger.sqlite"), (m.uid(), m.gid()))
                .unwrap();
        for kind in ["egress", "publish", "budget", "restore", "change-set"] {
            let record = operation(kind, "node", "workspace", &[4; 32]);
            assert_eq!(record.task_scope_id, identifier(&[4; 32]));
            assert_ne!(record.task_scope_id, digest_hex(&[4; 32]));
            let bytes = serde_json::to_string(&record).unwrap();
            assert!(
                !bytes.contains("SECRET")
                    && !bytes.contains("workspace")
                    && !bytes.contains("command")
            );
            assert_eq!(
                serde_json::to_value(&record)
                    .unwrap()
                    .as_object()
                    .unwrap()
                    .len(),
                6
            );
            assert_eq!(
                observe_at(
                    &record,
                    &mut ledger,
                    &d.path().join("absent"),
                    &d.path().join("no-consent")
                ),
                (Score::Abstain {}, false)
            );
        }
        let rows = ledger.records_for_actor("scoring").unwrap();
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|r| r.trust == Trust::Untrusted));
        assert!(
            !serde_json::from_str::<Score>(
                r#"{"status":"scored","scope_basis_points":10001,"urgency_basis_points":2}"#
            )
            .unwrap()
            .valid()
        );
        assert!(
            serde_json::from_str::<Score>(r#"{"status":"abstain","command":"secret"}"#).is_err()
        );
    }
}
