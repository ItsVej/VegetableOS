//! Record shapes of the retired Vej scoring service. Older ledgers hold these rows, so export
//! must still decode them. Never an authorization input.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    RequestEgress,
    RequestPublish,
    BudgetRaise,
    Restore,
    ChangeSet,
    Approval,
    Alert,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reversibility {
    LocalDiskOnly,
    ExternalEffect,
    EnvelopeChange,
    Notification,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Unknown,
}
/// Provenance of the input, independent of the untrusted model output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Host,
    Tenant,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub source: Source,
    pub action: Action,
    pub reversibility: Reversibility,
    pub profile: Profile,
    pub task_scope_id: String,
    pub target_slug: String,
}
impl Observation {
    #[must_use]
    pub fn valid(&self) -> bool {
        [&self.task_scope_id, &self.target_slug].iter().all(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Score {
    Abstain {},
    Scored {
        scope_basis_points: u16,
        urgency_basis_points: u16,
    },
}
impl Score {
    #[must_use]
    pub fn valid(self) -> bool {
        match self {
            Self::Abstain {} => true,
            Self::Scored {
                scope_basis_points,
                urgency_basis_points,
            } => scope_basis_points <= 10000 && urgency_basis_points <= 10000,
        }
    }
}
