//! Advisory rules only. These never invoke a control operation.
use veg_common::monitoring::Sample;
pub const OFFLINE_SECONDS: i64 = 180;
pub const STUCK_SECONDS: i64 = 300;
/// Samples of five minutes, so an hour.
pub const QUIET_SAMPLES: i64 = 12;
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
    if at("snapshot_tick_age_seconds", 7200.0) {
        alerts.push((String::new(), "snapshots_stale"));
    }
    let on_battery = sample.host.get("on_battery") == Some(&1.0);
    if on_battery {
        alerts.push((String::new(), "on_battery"));
    }
    if sample
        .host
        .get("battery_percent")
        .is_some_and(|v| *v <= if on_battery { 20.0 } else { 10.0 })
    {
        alerts.push((String::new(), "battery_low"));
    }
    for (name, metrics) in &sample.workspaces {
        if metrics.contains_key("stays_off") {
            alerts.push((name.clone(), "workspace_off"));
        }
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
            ("snapshot_tick_age_seconds", 7200.0, "snapshots_stale"),
        ] {
            let mut s = Sample::default();
            s.host.insert(key.into(), threshold - 0.01);
            assert!(rules(&s).is_empty());
            s.host.insert(key.into(), threshold);
            assert_eq!(rules(&s)[0].1, rule);
        }
        let mut s = Sample::default();
        s.workspaces.insert("ws-runs".into(), [].into());
        s.workspaces
            .insert("ws-off".into(), [("stays_off".into(), 1.0)].into());
        assert_eq!(rules(&s), [("ws-off".to_owned(), "workspace_off")]);
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;
    #[test]
    fn inclusive_battery_thresholds() {
        for (power, percent, low) in [
            (1.0, 20.01, false),
            (1.0, 20.0, true),
            (0.0, 10.01, false),
            (0.0, 10.0, true),
            (0.0, 1.0, true),
        ] {
            let sample = Sample {
                host: [
                    ("on_battery".into(), power),
                    ("battery_percent".into(), percent),
                ]
                .into(),
                ..Default::default()
            };
            let alerts = rules(&sample);
            assert_eq!(alerts.iter().any(|(_, r)| *r == "on_battery"), power > 0.0);
            assert_eq!(alerts.iter().any(|(_, r)| *r == "battery_low"), low);
        }
        assert!(rules(&Sample::default()).is_empty());
    }
}
