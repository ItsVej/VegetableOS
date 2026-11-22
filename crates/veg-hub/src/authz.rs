//! The complete route × listener × principal matrix. Default deny.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Node,
    #[allow(dead_code)] // Owner authentication is introduced by P4T2/P4T3.
    Owner,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Principal {
    Anonymous,
    Node(String),
    #[allow(dead_code)] // Owner authentication is introduced by P4T2/P4T3.
    Owner,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route<'a> {
    Telemetry(&'a str),
    Metrics(&'a str),
    Models(&'a str),
    PendingRequest(&'a str),
    OwnerStatus,
    OwnerRead,
    RelayAssertion,
    DismissApproval,
    PrepareOperation,
    Panic,
    Unknown,
}

/// No principal here can approve an envelope expansion. That requires a
/// node-verified passkey assertion, implemented separately in P4T2.
pub fn permitted(listener: Listener, principal: &Principal, route: Route<'_>) -> bool {
    match (listener, principal, route) {
        (
            Listener::Node,
            Principal::Node(id),
            Route::Telemetry(target)
            | Route::Metrics(target)
            | Route::PendingRequest(target)
            | Route::Models(target),
        ) => id == target,
        (
            Listener::Owner,
            Principal::Owner,
            Route::OwnerStatus
            | Route::OwnerRead
            | Route::RelayAssertion
            | Route::DismissApproval
            | Route::PrepareOperation
            | Route::Panic,
        ) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhaustive_matrix() {
        for listener in [Listener::Node, Listener::Owner] {
            for principal in [
                Principal::Anonymous,
                Principal::Node("a".into()),
                Principal::Node("b".into()),
                Principal::Owner,
            ] {
                for target in ["a", "b"] {
                    assert_eq!(
                        permitted(listener, &principal, Route::Metrics(target)),
                        listener == Listener::Node && principal == Principal::Node(target.into())
                    );
                    assert_eq!(
                        permitted(listener, &principal, Route::Models(target)),
                        listener == Listener::Node && principal == Principal::Node(target.into())
                    );
                }
            }
        }
        let principals = [
            Principal::Anonymous,
            Principal::Node("a".into()),
            Principal::Node("b".into()),
            Principal::Owner,
        ];
        let routes = [
            Route::Telemetry("a"),
            Route::Telemetry("b"),
            Route::PendingRequest("a"),
            Route::PendingRequest("b"),
            Route::OwnerStatus,
            Route::OwnerRead,
            Route::RelayAssertion,
            Route::DismissApproval,
            Route::PrepareOperation,
            Route::Panic,
            Route::Unknown,
        ];
        // Rows: anonymous, node a, node b, owner. Columns: routes above.
        let node = [
            [false; 11],
            [
                true, false, true, false, false, false, false, false, false, false, false,
            ],
            [
                false, true, false, true, false, false, false, false, false, false, false,
            ],
            [false; 11],
        ];
        let owner = [
            [false; 11],
            [false; 11],
            [false; 11],
            [
                false, false, false, false, true, true, true, true, true, true, false,
            ],
        ];
        for (listener, expected) in [(Listener::Node, node), (Listener::Owner, owner)] {
            for (p, principal) in principals.iter().enumerate() {
                for (r, route) in routes.iter().enumerate() {
                    assert_eq!(
                        permitted(listener, principal, *route),
                        expected[p][r],
                        "{listener:?} {principal:?} {route:?}"
                    );
                }
            }
        }
    }
}
