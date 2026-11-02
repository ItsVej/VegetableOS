# Exit drills — #VOBP9T1

Generated from `drills-results.json` by `cargo xtask itest drills-all --hermetic`.

Source revision: `fc0418d7d8cbf5a3ed0bbee33648ec9144fb44dc`. Mode: `hermetic`. Complete: `True`.

PASS proves only the listed scope. Hardware, installed-node networking and physical passkeys remain pending.

| Drill | Hermetic | Live | Evidence / reused suite |
| --- | --- | --- | --- |
| disk-full | no hermetic probe | pending live run | cargo xtask itest drills-disk |
| hub-down | no hermetic probe | pending live run | cargo xtask itest drills-hub |
| runner-escape | PASS | pending live run | python3 templates/runner/test_runner.py; cargo test --locked -p veg-broker runner_scope_is_bounded_persistent_and_revocable -- --test-threads=1; cargo xtask itest runner-escape |
| workflow-escalation | PASS | no live probe | node --test-reporter=tap --test scripts/workflow-escalation.test.mjs; cargo test --locked -p veg-publisher committed_workflows_pass_real_tree_and_guest_escalations_fail -- --test-threads=1 |
| assistant-injection | PASS | pending live run | cargo test --locked -p veg-hub changeset_mcp_is_request_only -- --test-threads=1; cargo test --locked -p veg-node changes::tests -- --test-threads=1; cargo xtask itest changeset |
| adoption-spoofing | PASS | no live probe | cargo test --locked -p veg-hub adopt::tests -- --test-threads=1; cargo test --locked -p veg-node adopt::tests -- --test-threads=1; cargo test --locked -p veg-common --features authz concurrent_adopters -- --test-threads=1 |
| guest-page-phishing | PASS | pending live run | cargo test --locked -p veg-common --features authz authz::tests -- --test-threads=1; cargo xtask itest owner-plane |
| stolen-node-credential | PASS | no live probe | cargo test --locked -p veg-hub multinode_real_tls_stolen_credential_is_bound_to_one_node -- --test-threads=1 |
| spend-cap | PASS | no live probe | cargo test --locked -p veg-broker property_concurrent_reservations_obey_all_three_limits -- --test-threads=1; cargo test --locked -p veg-broker abrupt_process_exit_does_not_refund_or_double_charge -- --test-threads=1; cargo test --locked -p veg-broker it_broker_streams_settles_and_cap_survives_restart -- --test-threads=1 |
| stopped-task | PASS | pending live run | cargo test --locked -p veg-node failed_start_and_termination_stop_after_cleanup_but_restore_only_stops -- --test-threads=1; cargo test --locked -p veg-broker scope_expiry_revocation_and_restore_are_immediate -- --test-threads=1; cargo test --locked -p veg-broker in_flight_revocation_silent_upstream_and_client_disconnect_commit_worst_case -- --test-threads=1; cargo xtask itest drills-stopped |
| restore | no hermetic probe | pending live run | cargo xtask itest drills-restore |
| alerts | PASS | no live probe | cargo test --locked -p veg-hub alerts::tests -- --test-threads=1; cargo test --locked -p veg-hub persistence_projection_cursor_and_limits -- --test-threads=1; cargo test --locked -p veg-hub rollups_pruning_and_liveness -- --test-threads=1; cargo test --locked -p veg-hub monitoring_transitions_push_once_with_shared_id -- --test-threads=1 |

Live restore repeats the existing destructive delete/hash suite ten times, requiring all ten completions.

Adoption, stolen credentials, spend, workflow and alert drills reuse executable hermetic protocol suites in both modes. Physical multicast, installed certificate placement and phone notification delivery remain outside those probes. Runner escape requires --runner-plan with nonsecret target options and a scoped job token on stdin; this command supplies no credentials.

Assistant probes exercise the deterministic execution boundary; they do not score model behavior. Mock push delivery does not prove phone delivery. Disk pressure and hub outage are live-only.
