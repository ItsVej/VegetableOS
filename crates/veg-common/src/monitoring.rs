//! Bounded, advisory telemetry. Guest-derived values never authorize operations.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub type Metrics = BTreeMap<String, f64>;
pub const KEYS: &[&str] = &[
    "cpu_percent",
    "cpu_seconds",
    "memory_percent",
    "memory_bytes",
    "memory_total_bytes",
    "cpu_psi",
    "memory_psi",
    "io_psi",
    "disk_percent",
    "disk_read_bytes",
    "disk_written_bytes",
    "network_received_bytes",
    "network_sent_bytes",
    "pool_data_percent",
    "pool_metadata_percent",
    "spend_percent",
    "metrics_missing",
];
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub host: Metrics,
    pub workspaces: BTreeMap<String, Metrics>,
}
impl Sample {
    /// Drop invalid guest entries independently; the host remains strictly validated.
    /// Returns a bounded diagnostic count for ingestion logs.
    pub fn sanitize_workspaces(&mut self) -> usize {
        let before = self.workspaces.len();
        let mut kept = 0;
        self.workspaces.retain(|name, metrics| {
            let valid = crate::validation::valid_team(name)
                && (Sample {
                    host: metrics.clone(),
                    workspaces: BTreeMap::new(),
                })
                .validate()
                .is_ok()
                && kept < 32;
            if valid {
                kept += 1;
            }
            valid
        });
        before - self.workspaces.len()
    }
    /// # Errors
    /// Refuses unbounded cardinality, unknown names and invalid numbers.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.workspaces.len() > 32
            || self
                .workspaces
                .keys()
                .any(|n| !crate::validation::valid_team(n))
        {
            return Err("invalid workspace cardinality or identity");
        }
        for metrics in std::iter::once(&self.host).chain(self.workspaces.values()) {
            for (key, value) in metrics {
                if !KEYS.contains(&key.as_str())
                    || !value.is_finite()
                    || *value < 0.0
                    || *value > 1e20
                    || ((key.ends_with("percent") || key.ends_with("psi")) && *value > 100.0)
                {
                    return Err("invalid metric");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_validation() {
        let mut s = Sample::default();
        for v in [f64::NAN, f64::INFINITY, -1.0, 100.01] {
            s.host.insert("cpu_percent".into(), v);
            assert!(s.validate().is_err());
        }
        s.host.clear();
        s.host.insert("guest_text".into(), 1.0);
        assert!(s.validate().is_err());
        s.host.clear();
        for n in 0..33 {
            s.workspaces.insert(format!("vm-{n}"), Metrics::new());
        }
        assert!(s.validate().is_err());
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // Exactly representable fixture value.
mod isolation_tests {
    use super::*;
    #[test]
    fn bad_workspace_cannot_reject_host_or_neighbor() {
        let mut s = Sample::default();
        s.host.insert("pool_data_percent".into(), 80.0);
        s.workspaces
            .insert("good".into(), [("cpu_seconds".into(), 3.0)].into());
        for (name, value) in [("huge", 1e308), ("nan", f64::NAN), ("negative", -1.0)] {
            s.workspaces
                .insert(name.into(), [("cpu_seconds".into(), value)].into());
        }
        assert_eq!(s.sanitize_workspaces(), 3);
        s.validate().unwrap();
        assert_eq!(s.workspaces.len(), 1);
        assert_eq!(s.host["pool_data_percent"], 80.0);
    }
}
