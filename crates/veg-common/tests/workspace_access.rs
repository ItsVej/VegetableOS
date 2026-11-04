use veg_common::workspace_access::{Pair, Policy};
#[test]
fn policy_is_directed_and_workspace_only() {
    let pair: Pair = serde_json::from_value(serde_json::json!({"source":"ws-a","target":"ws-b","timeout_seconds":60,"output_bytes":8192,"calls_per_minute":5,"concurrency":1})).unwrap();
    let policy = Policy {
        pairs: vec![pair.clone()],
    };
    assert!(policy.validate().is_ok());
    assert!(policy.peer("ws-a", "ws-b").is_some());
    assert!(policy.peer("ws-b", "ws-a").is_none());
    for target in ["host", "op-operator", "bot", "b", "ws-../b"] {
        let mut bad = pair.clone();
        bad.target = target.into();
        assert!(Policy { pairs: vec![bad] }.validate().is_err());
    }
}
#[test]
fn widening_limits_is_not_revocation_and_options_are_bounded() {
    let pair: Pair = serde_json::from_value(serde_json::json!({"source":"ws-a","target":"ws-b","timeout_seconds":60,"output_bytes":8192,"calls_per_minute":5,"concurrency":1})).unwrap();
    let old = Policy {
        pairs: vec![pair.clone()],
    };
    assert!(Policy::default().narrows(&old));
    let mut widened = pair.clone();
    widened.timeout_seconds = 61;
    assert!(
        !Policy {
            pairs: vec![widened]
        }
        .narrows(&old)
    );
    let mut reverse = pair.clone();
    reverse.source = "ws-b".into();
    reverse.target = "ws-a".into();
    assert!(
        !Policy {
            pairs: vec![reverse]
        }
        .narrows(&old)
    );
    let mut invalid = pair;
    invalid.concurrency = 2;
    assert!(
        Policy {
            pairs: vec![invalid]
        }
        .validate()
        .is_err()
    );
    for request in [
        serde_json::json!({"target":"host","command":"pwd"}),
        serde_json::json!({"target":"ws-b","command":"pwd","timeout_seconds":901}),
        serde_json::json!({"target":"ws-b","command":"pwd","cwd":"/workspace/../root"}),
    ] {
        assert!(
            serde_json::from_value::<veg_common::workspace_access::Run>(request)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
