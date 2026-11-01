//! Advisory rules only. These never invoke a control operation.
use veg_common::monitoring::Sample;
pub const OFFLINE_SECONDS: i64 = 180;
pub const STUCK_SECONDS: i64 = 300;
/// Fixed rule identifiers are also the notification hook's payload: no guest text.
pub fn rules(sample: &Sample) -> Vec<(String, &'static str)> {
    let mut alerts = Vec::new();
    let at = |key: &str, threshold| sample.host.get(key).is_some_and(|v| *v >= threshold);
    if at("pool_data_percent", 80.0) || at("pool_metadata_percent", 80.0) {
        alerts.push((String::new(), "pool"));
    }
    if at("memory_psi", 10.0) {
        alerts.push((String::new(), "memory_pressure"));
    }
    if at("spend_percent", 90.0) {
        alerts.push((String::new(), "spend_near_ceiling"));
    }
    alerts
}
/// Monitoring persists transition IDs; Web Push and the owner UI share these IDs.
#[derive(Debug, serde::Serialize)]
pub struct Notification {
    pub id: i64,
    pub node: String,
    pub workspace: String,
    pub rule: String,
    pub observed_at: i64,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_thresholds() {
        for (key, threshold, rule) in [
            ("pool_data_percent", 80.0, "pool"),
            ("pool_metadata_percent", 80.0, "pool"),
            ("memory_psi", 10.0, "memory_pressure"),
            ("spend_percent", 90.0, "spend_near_ceiling"),
        ] {
            let mut s = Sample::default();
            s.host.insert(key.into(), threshold - 0.01);
            assert!(rules(&s).is_empty());
            s.host.insert(key.into(), threshold);
            assert_eq!(rules(&s)[0].1, rule);
        }
    }
}
