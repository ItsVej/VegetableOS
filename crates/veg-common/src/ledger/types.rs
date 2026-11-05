//! Closed payload schemas: never store credentials, assertions or raw model output.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    Trusted,
    Untrusted,
}
macro_rules! states {
    ($name:ident: $($variant:ident),+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }
    };
}
states!(ComparisonPhase: Score, Route);
states!(TaskState: Started, Completed, Stopped, Failed);
states!(DecisionOutcome: Allow, Deny);
states!(RuleCode: WithinPolicy, UsageOverrun, BudgetExceeded, InvalidRequest, TaskRevoked, ApprovalRequired, ReplayRejected, PolicyDenied, BreakGlassRestore, LegacyRecord);
states!(OperationKind: Egress, Publish, Budget, Restore, Thaw, Legacy);
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservationRoute {
    #[default]
    Subscription,
    Metered,
}

pub(super) fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn repository(s: &str) -> bool {
    let parts: Vec<_> = s.split('/').collect();
    parts.len() == 2
        && parts
            .iter()
            .all(|p| identifier(p) && !matches!(*p, "." | ".."))
}

// git check-ref-format --branch rules, bounded to 255 bytes for ledger storage.
#[allow(clippy::case_sensitive_file_extension_comparisons)] // Git refs are case-sensitive.
fn branch(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && s != "@"
        && !s.starts_with('-')
        && !s.ends_with('.')
        && !s.contains("..")
        && !s.contains("@{")
        && !s
            .bytes()
            .any(|b| b <= 32 || b == 127 || b"~^:?*[\\".contains(&b))
        && s.split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.') && !p.ends_with(".lock"))
}
states!(ReservationState: Reserved, Committed, Released);
states!(ApprovalState: Pending, Verified, Rejected, Expired, Consumed);
states!(SnapshotKind: Clean, Crash);
states!(SnapshotEvent: Created, Pruned, RestoreStarted, Restored, RestoreFailed);

/// Append-only observations and decisions. Reservation and budget variants remain
/// solely for historical records; decision 64 removed spending admission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "payload",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Payload {
    WorkPrompt {
        workspace: String,
        prompt_hex: String,
    },
    Usage {
        workspace: String,
        request: String,
        tokens: Option<u64>,
    },
    TenantRequest {
        task: String,
        request_digest: String,
        body_hex: String,
        truncated: bool,
    },
    Task {
        task: String,
        workspace: String,
        template: String,
        state: TaskState,
    },
    Decision {
        task: String,
        outcome: DecisionOutcome,
        rule: RuleCode,
        detail: Option<String>,
        reservation: Option<String>,
        request: String,
        operation_digest: Option<String>,
    },
    Reservation {
        task: String,
        reservation: String,
        route: ReservationRoute,
        utc_day: u64,
        state: ReservationState,
        dollars_micros: u64,
        tokens: u64,
        requests: u64,
    },
    Approval {
        task: String,
        operation: OperationKind,
        expires_utc: u64,
        operation_digest: String,
        state: ApprovalState,
    },
    PublishBinding {
        task: String,
        repo: String,
        branch: String,
        expected_head_sha: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_head: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request: Option<String>,
        payload_digest: String,
    },
    Snapshot {
        workspace: String,
        snapshot_kind: SnapshotKind,
        pair_name: String,
        created_utc: u64,
        expires_utc: u64,
        event: SnapshotEvent,
    },
    AttentionOutcome {
        event_digest: String,
        owner_urgent: bool,
        rule_missed_urgent: bool,
        model_missed_urgent: bool,
    },
    AttentionComparison {
        phase: ComparisonPhase,
        event_digest: String,
        description: String,
        rule_now: bool,
        model_now: Option<bool>,
        chosen_now: bool,
        rules_urgent_deferred: bool,
    },
    ScoringConsent {
        config_digest: String,
        active: bool,
    },
    ShadowObservation {
        source: crate::scoring::Source,
        latency_micros: u64,
        record: crate::scoring::Observation,
        score: crate::scoring::Score,
    },
    VejScore {
        task: String,
        operation_digest: String,
        score_basis_points: Option<u16>,
        shadow_only: bool,
    },
}

impl Payload {
    /// Check semantic constraints as well as the closed serde field schema.
    /// # Errors
    /// Rejects invalid digests, ranges, strings or trusted/non-shadow Vej scores.
    #[allow(clippy::too_many_lines)] // Closed payload validation stays together.
    pub fn validate(&self, trust: Trust) -> Result<(), String> {
        if matches!(self, Self::AttentionComparison { .. }) && trust != Trust::Untrusted {
            return Err("attention comparisons are untrusted observations".into());
        }
        if let Self::AttentionComparison {
            rule_now,
            model_now,
            chosen_now,
            rules_urgent_deferred,
            ..
        } = self
            && (*chosen_now != model_now.unwrap_or(*rule_now)
                || *rules_urgent_deferred != (*rule_now && !*chosen_now))
        {
            return Err("invalid attention comparison".into());
        }
        if let Self::ShadowObservation {
            record,
            score,
            source,
            ..
        } = self
            && (trust != Trust::Untrusted
                || !record.valid()
                || !score.valid()
                || source != &record.source)
        {
            return Err("invalid shadow observation".into());
        }
        if matches!(
            self,
            Self::ScoringConsent { .. } | Self::AttentionOutcome { .. }
        ) && trust != Trust::Trusted
        {
            return Err("consent must be host recorded".into());
        }
        let digest = |s: &str, n| {
            s.len() == n
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        match self {
            Self::AttentionComparison { event_digest, .. }
            | Self::AttentionOutcome { event_digest, .. }
                if !digest(event_digest, 64) =>
            {
                return Err("invalid attention digest".into());
            }
            Self::ScoringConsent { config_digest, .. } if !digest(config_digest, 64) => {
                return Err("invalid consent digest".into());
            }
            _ => {}
        }
        if let Self::Decision {
            operation_digest: Some(d),
            ..
        } = self
            && !digest(d, 64)
        {
            return Err("invalid operation digest".into());
        }
        if let Self::Approval {
            state: ApprovalState::Verified | ApprovalState::Consumed,
            ..
        } = self
            && trust != Trust::Trusted
        {
            return Err("verified/consumed approvals must be trusted".into());
        }
        if let Self::PublishBinding {
            request: Some(request),
            ..
        } = self
            && !identifier(request)
        {
            return Err("invalid publish request".into());
        }
        match self {
            Self::PublishBinding {
                expected_head_sha,
                new_head,
                payload_digest,
                ..
            } if !digest(expected_head_sha, 40)
                || new_head.as_ref().is_some_and(|h| !digest(h, 40))
                || !digest(payload_digest, 64) =>
            {
                return Err(
                    "publish binding requires SHA-1 head and SHA-256 payload digests".into(),
                );
            }
            Self::Approval {
                operation_digest, ..
            }
            | Self::VejScore {
                operation_digest, ..
            } if !digest(operation_digest, 64) => return Err("invalid operation digest".into()),
            Self::Snapshot {
                created_utc,
                expires_utc,
                ..
            } if expires_utc <= created_utc => {
                return Err("snapshot expiry must follow creation".into());
            }
            _ => {}
        }
        if let Self::VejScore {
            score_basis_points,
            shadow_only,
            ..
        } = self
            && (trust != Trust::Untrusted
                || !shadow_only
                || score_basis_points.is_some_and(|s| s > 10000))
        {
            return Err("Vej scores are untrusted shadow observations only".into());
        }
        if let Self::TenantRequest {
            request_digest,
            body_hex,
            ..
        } = self
            && (trust != Trust::Untrusted || !digest(request_digest, 64) || !tenant_body(body_hex))
        {
            return Err("invalid untrusted tenant request".into());
        }
        if let Self::WorkPrompt { prompt_hex, .. } = self
            && (trust != Trust::Untrusted
                || prompt_hex.len() > 16384
                || !prompt_hex.len().is_multiple_of(2)
                || !prompt_hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        {
            return Err("invalid untrusted work prompt".into());
        }
        let value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        for (key, value) in value["payload"].as_object().ok_or("invalid payload")? {
            if let Some(s) = value.as_str() {
                let valid = match key.as_str() {
                    "description" => {
                        !s.is_empty()
                            && s.len() <= 512
                            && s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
                    }
                    "body_hex" | "prompt_hex" => true, // Validated above with a separate bounded hex grammar.
                    "repo" => repository(s),
                    "branch" => branch(s),
                    _ => identifier(s),
                };
                if !valid {
                    return Err(format!("invalid payload field: {key}"));
                }
            }
            if let Some(n) = value.as_u64()
                && n > i64::MAX.cast_unsigned()
            {
                return Err("numeric value exceeds ledger range".into());
            }
        }
        Ok(())
    }
}

/// UTC timestamps are Unix seconds; `utc_day` is Unix seconds divided by 86400.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: i64,
    pub timestamp_utc: u64,
    pub node: String,
    pub actor: String,
    pub trust: Trust,
    pub corrects: Option<i64>,
    #[serde(flatten)]
    pub data: Payload,
}

fn tenant_body(body: &str) -> bool {
    body.len() <= 2048
        && body.len().is_multiple_of(2)
        && body
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
