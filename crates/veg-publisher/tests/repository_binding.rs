use serde_json::json;
use veg_publisher::repository_binding::{Plan, Repository};

#[test]
fn binding_uses_discovery_and_binds_both_exact_configs() {
    let rows =
        json!([{"id":9,"repositories":[{"id":42,"name":"owner/repo","default_branch":"main"}]}]);
    let repository = Repository::discovered(&rows, "owner/repo").unwrap();
    assert_eq!(repository.id, 42);
    assert_eq!(repository.installation_id, 9);
    let plan = Plan::new("node-01", "workspace-01", "task-01", 7, repository).unwrap();
    let parameters = plan.parameters().unwrap();
    assert_eq!(parameters["repository_id"], "42");
    assert_eq!(parameters["installation_id"], "9");
    assert_eq!(parameters["default_branch"], "main");
    assert_ne!(
        parameters["receiver_digest"],
        parameters["publication_digest"]
    );
    let receiver: serde_json::Value = serde_json::from_str(&parameters["receiver_config"]).unwrap();
    let publication: serde_json::Value =
        serde_json::from_str(&parameters["publication_config"]).unwrap();
    assert_eq!(
        receiver["ledger"],
        "/var/lib/private/vegetableos-publisher-workspace-01/ledger/events.sqlite"
    );
    assert_eq!(
        publication["key"],
        "/etc/vegetableos/github/publisher-app.pem"
    );
    assert_eq!(publication["ledger"], veg_common::ledger::DEFAULT_PATH);
    assert_eq!(receiver["task"], "task-01");
    let mut changed = rows.clone();
    changed[0]["id"] = json!(10);
    let fresh = Plan::new(
        "node-01",
        "workspace-01",
        "task-01",
        7,
        Repository::discovered(&changed, "owner/repo").unwrap(),
    )
    .unwrap();
    assert!(plan.require_fresh(&fresh).is_err());
    changed = rows.clone();
    changed[0]["repositories"][0]["id"] = json!(43);
    let fresh = Plan::new(
        "node-01",
        "workspace-01",
        "task-01",
        7,
        Repository::discovered(&changed, "owner/repo").unwrap(),
    )
    .unwrap();
    assert!(plan.require_fresh(&fresh).is_err());
    plan.require_fresh(&plan).unwrap();
}

#[test]
fn unavailable_ambiguous_and_invalid_discovery_cannot_bind() {
    for rows in [
        json!(null),
        json!([]),
        json!([{"id":9,"repositories":[]}]),
        json!([{"id":9,"repositories":[{"name":"owner/repo","default_branch":"main"}]}]),
        json!([{"id":9,"repositories":[{"id":42,"name":"owner/repo","default_branch":"-bad"}]}]),
        json!([{"id":9,"repositories":[{"id":42,"name":"owner/repo","default_branch":"main"},{"id":43,"name":"owner/repo","default_branch":"main"}]}]),
    ] {
        assert!(Repository::discovered(&rows, "owner/repo").is_err());
    }
}

#[test]
fn canonical_operation_digest_changes_for_every_binding_identity() {
    fn plan(
        node: &str,
        workspace: &str,
        task: &str,
        app: u64,
        id: u64,
        installation: u64,
        branch: &str,
    ) -> Plan {
        let rows = json!([{"id":installation,"repositories":[{"id":id,"name":"owner/repo","default_branch":branch}]}]);
        Plan::new(
            node,
            workspace,
            task,
            app,
            Repository::discovered(&rows, "owner/repo").unwrap(),
        )
        .unwrap()
    }
    let original = plan("node-01", "ws", "task", 7, 42, 9, "main");
    let operation = veg_common::authz::Operation {
        kind: "github-bind".into(),
        node: "node-01".into(),
        target: "ws".into(),
        parameters: original.parameters().unwrap(),
        id: [1; 32],
        expires: 100,
    };
    for changed in [
        plan("node-02", "ws", "task", 7, 42, 9, "main"),
        plan("node-01", "ws-2", "task", 7, 42, 9, "main"),
        plan("node-01", "ws", "task-2", 7, 42, 9, "main"),
        plan("node-01", "ws", "task", 8, 42, 9, "main"),
        plan("node-01", "ws", "task", 7, 43, 9, "main"),
        plan("node-01", "ws", "task", 7, 42, 10, "main"),
        plan("node-01", "ws", "task", 7, 42, 9, "next"),
    ] {
        let mut changed_operation = operation.clone();
        changed_operation.parameters = changed.parameters().unwrap();
        assert_ne!(operation.digest(), changed_operation.digest());
        assert!(original.require_fresh(&changed).is_err());
    }
}
