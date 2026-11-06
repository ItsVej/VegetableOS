use serde_json::json;
use veg_common::workspace_access::Run;
#[test]
fn command_options_are_bounded_and_names_are_plain() {
    let parse = |value| serde_json::from_value::<Run>(value).unwrap();
    assert!(
        parse(json!({"target":"b","command":"pwd"}))
            .validate()
            .is_ok()
    );
    for value in [
        json!({"target":"node/b","command":"pwd"}),
        json!({"target":"../b","command":"pwd"}),
        json!({"target":"b","command":"pwd","timeout_seconds":901}),
        json!({"target":"b","command":"pwd","timeout_seconds":0}),
        json!({"target":"b","command":"pwd","cwd":"/workspace/../root"}),
        json!({"target":"b","command":"pwd","cwd":"relative"}),
        json!({"target":"b","command":""}),
        json!({"target":"b","command":"a".repeat(513)}),
    ] {
        assert!(parse(value).validate().is_err());
    }
    assert!(
        serde_json::from_value::<Run>(json!({"target":"b","command":"pwd","source":"a"})).is_err()
    );
}
