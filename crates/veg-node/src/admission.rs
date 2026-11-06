//! Storage admission uses the larger of live thin-pool data and metadata usage.
//! Missing/invalid metrics fail closed. The 15% below exhaustion is reserved for
//! existing VMs and recovery; alerting starts five percentage points earlier.
#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Ready,
    Alert,
    Refused,
}

pub fn evaluate(data: f64, metadata: f64) -> Result<Admission, String> {
    if ![data, metadata]
        .iter()
        .all(|v| v.is_finite() && (0.0..=100.0).contains(v))
    {
        return Err(
            "pool usage must contain finite data and metadata percentages in 0..=100".into(),
        );
    }
    let usage = data.max(metadata);
    Ok(if usage >= 85.0 {
        Admission::Refused
    } else if usage >= 80.0 {
        Admission::Alert
    } else {
        Admission::Ready
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_metrics_at_and_around_each_boundary() {
        for (usage, expected) in [
            (0.0, Admission::Ready),
            (79.99, Admission::Ready),
            (80.0, Admission::Alert),
            (80.01, Admission::Alert),
            (84.99, Admission::Alert),
            (85.0, Admission::Refused),
            (85.01, Admission::Refused),
            (100.0, Admission::Refused),
        ] {
            assert_eq!(evaluate(usage, 0.0).unwrap(), expected);
            assert_eq!(evaluate(0.0, usage).unwrap(), expected);
        }
        assert_eq!(evaluate(80.0, 85.0).unwrap(), Admission::Refused);
    }

    #[test]
    fn invalid_metrics_cannot_admit() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01, 100.01] {
            assert!(evaluate(value, 0.0).is_err());
            assert!(evaluate(0.0, value).is_err());
        }
    }
}

/// Conservative memory gate: reserve configured VM commitments even before boot.
/// Missing metrics never become zero. Overflow queues instead of wrapping.
pub fn runner_memory(
    available: u64,
    total: u64,
    committed: u64,
    requested: u64,
    reserve: u64,
) -> bool {
    requested > 0
        && available <= total
        && requested.checked_add(reserve).is_some_and(|need| {
            available >= need && committed.checked_add(need).is_some_and(|sum| total >= sum)
        })
}

/// Lower priority numbers are fallback nodes. Identity is owner configuration.
pub fn runner_priority(node: &str, preferred: Option<&str>) -> u32 {
    if preferred == Some(node) { 10 } else { 1 }
}

#[cfg(test)]
mod runner_tests {
    use super::*;
    #[test]
    fn memory_queues_and_preference_is_configured() {
        let gib = 1024_u64.pow(3);
        // 16GiB hub: 4GiB existing commitments + 4GiB reserve + 4GiB runner.
        assert!(runner_memory(8 * gib, 16 * gib, 4 * gib, 4 * gib, 4 * gib));
        assert!(!runner_memory(7 * gib, 16 * gib, 4 * gib, 4 * gib, 4 * gib));
        assert!(runner_memory(8 * gib, 16 * gib, 4 * gib, 4 * gib, 4 * gib));
        assert!(!runner_memory(7, 16, 4, 4, 4));
        assert!(!runner_memory(
            12 * gib,
            16 * gib,
            9 * gib,
            4 * gib,
            4 * gib
        ));
        assert!(!runner_memory(16, 16, 0, u64::MAX, 1));
        assert!(!runner_memory(17, 16, 0, 1, 1));
        assert_eq!(runner_priority("future-node", Some("future-node")), 10);
        assert_eq!(runner_priority("current-node", Some("future-node")), 1);
        assert_eq!(runner_priority("future-node", None), 1);
    }
}
