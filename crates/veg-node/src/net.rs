//! Exact broker/proxy-only workspace fence; IPv6 remains denied.
use serde_json::{Value, json};
const TABLE: &str = "veg_workspace";
const BRIDGE: &str = "vegbr-ws";
#[allow(clippy::too_many_lines)] // Keep the complete declarative fence in one auditable generator.
fn objects_at(addresses: &[String]) -> Vec<Value> {
    let mut objects = Vec::new();
    for (family, chains) in [
        (
            "bridge",
            vec![
                ("prerouting", vec!["ibrname"]),
                ("input", vec!["ibrname"]),
                ("forward", vec!["ibrname", "obrname"]),
                ("output", vec!["obrname"]),
            ],
        ),
        (
            "inet",
            vec![
                ("input", vec!["iifname"]),
                ("forward", vec!["iifname", "oifname"]),
                ("output", vec!["oifname"]),
            ],
        ),
        (
            "arp",
            vec![("input", vec!["iifname"]), ("output", vec!["oifname"])],
        ),
    ] {
        objects.push(json!({"table":{"family":family,"name":TABLE}}));
        if family == "inet" {
            objects.push(json!({"set":{"family":family,"table":TABLE,"name":"egress_sources","type":"ipv4_addr","size":65535,"flags":["dynamic"]}}));
        }
        for (chain, keys) in chains {
            objects.push(json!({"chain":{"family":family,"table":TABLE,"name":chain,"type":"filter","hook":chain,"prio":if family == "inet" { 0 } else if family == "bridge" { -150 } else { -300 },"policy":"accept"}}));
            let mut matches: Vec<_> = keys
                .into_iter()
                .map(|key| (key, if family == "arp" { "ws-*" } else { BRIDGE }))
                .collect();
            if family == "inet" {
                // Reserved link-local MACs (notably LLDP) can bypass bridge
                // prerouting AND input, then arrive at inet INPUT on the tap.
                // Pin host_name before start, so this prefix rule exists before
                // any untrusted vCPU runs; no tap-discovery/install race.
                if chain != "output" {
                    matches.push(("iifname", "ws-*"));
                }
                if chain != "input" {
                    matches.push(("oifname", "ws-*"));
                }
            }
            // Admit only the two host endpoints, never forwarding. ARP permits
            // gateway resolution only. Every exception has its own counter.
            if chain != "forward" {
                let reply = chain == "output";
                let key = if family == "bridge" {
                    if reply { "obrname" } else { "ibrname" }
                } else if reply {
                    "oifname"
                } else {
                    "iifname"
                };
                let iface = if family == "arp" { "ws-*" } else { BRIDGE };
                let base = json!({"match":{"op":"==","left":{"meta":{"key":key}},"right":iface}});
                let payload = |protocol: &str, field: &str, right: Value| json!({"match":{"op":"==","left":{"payload":{"protocol":protocol,"field":field}},"right":right}});
                let mut emit = |mut expr: Vec<Value>| {
                    expr.push(json!({"counter":{"packets":0,"bytes":0}}));
                    expr.push(json!({"accept":null}));
                    objects.push(
                        json!({"rule":{"family":family,"table":TABLE,"chain":chain,"expr":expr}}),
                    );
                };
                if family == "arp" || family == "bridge" {
                    let mut arp = vec![base.clone()];
                    if family == "bridge" {
                        arp.push(payload("ether", "type", json!("arp")));
                    }
                    arp.extend(vec![
                        payload("arp", "operation", json!({"set":["request","reply"]})),
                        payload(
                            "arp",
                            if reply { "saddr ip" } else { "daddr ip" },
                            json!(veg_common::egress::HOST),
                        ),
                    ]);
                    emit(arp);
                }
                if family != "arp" {
                    let mut expr = vec![base];
                    // Explicit dependencies are canonicalised against nft listings.
                    if family == "bridge" {
                        expr.push(payload("ether", "type", json!("ip")));
                        expr.push(payload("ip", "protocol", json!("tcp")));
                    } else {
                        expr.push(json!({"match":{"op":"==","left":{"meta":{"key":"nfproto"}},"right":"ipv4"}}));
                        expr.push(json!({"match":{"op":"==","left":{"meta":{"key":"l4proto"}},"right":"tcp"}}));
                    }
                    expr.extend(vec![
                        payload(
                            "ip",
                            if reply { "saddr" } else { "daddr" },
                            json!(veg_common::egress::HOST),
                        ),
                        payload(
                            "tcp",
                            if reply { "sport" } else { "dport" },
                            json!({"set":[veg_common::egress::PROXY_PORT,veg_common::egress::BROKER_PORT]}),
                        ),
                    ]);
                    if reply {
                        expr.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"established"}}));
                    }
                    if family == "inet" && chain == "input" {
                        let mut limit = expr.clone();
                        limit.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"new"}}));
                        limit.push(json!({"set":{"op":"add","elem":{"payload":{"protocol":"ip","field":"saddr"}},"set":"@egress_sources","stmt":[{"ct count":{"val":64,"inv":true}}]}}));
                        limit.push(json!({"counter":{"packets":0,"bytes":0}}));
                        limit.push(json!({"drop":null}));
                        objects.push(json!({"rule":{"family":family,"table":TABLE,"chain":chain,"expr":limit}}));
                    }
                    // emit closure borrows objects; emit the TCP accept here.
                    expr.push(json!({"counter":{"packets":0,"bytes":0}}));
                    expr.push(json!({"accept":null}));
                    objects.push(
                        json!({"rule":{"family":family,"table":TABLE,"chain":chain,"expr":expr}}),
                    );
                }
            }
            // Bridge conntrack attaches at -200. Run at -150 so replies can be
            // checked here as well as inet INPUT. Never admit forwarded peers.
            if family != "arp" && chain != "forward" && !addresses.is_empty() {
                let outgoing = chain == "output";
                let key = if family == "bridge" {
                    if outgoing { "obrname" } else { "ibrname" }
                } else if outgoing {
                    "oifname"
                } else {
                    "iifname"
                };
                let mut expr = vec![
                    json!({"match":{"op":"==","left":{"meta":{"key":key}},"right":BRIDGE}}),
                    json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":if outgoing {"saddr"} else {"daddr"}}},"right":veg_common::egress::HOST}}),
                    json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":if outgoing {"daddr"} else {"saddr"}}},"right":{"set":addresses}}}),
                    json!({"match":{"op":"==","left":{"payload":{"protocol":"tcp","field":if outgoing {"dport"} else {"sport"}}},"right":22}}),
                ];
                if !outgoing {
                    expr.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"established"}}));
                }
                expr.push(json!({"counter":{"packets":0,"bytes":0}}));
                expr.push(json!({"accept":null}));
                objects.push(
                    json!({"rule":{"family":family,"table":TABLE,"chain":chain,"expr":expr}}),
                );
            }
            for (key, interface) in matches {
                objects.push(json!({"rule":{"family":family,"table":TABLE,"chain":chain,"expr":[
                    {"match":{"op":"==","left":{"meta":{"key":key}},"right":interface}}, {"counter":{"packets":0,"bytes":0}}, {"drop":null}
                ]}}));
            }
        }
    }
    objects
}
// Exact source and destination pairs; no conntrack-wide established shortcut.
#[allow(clippy::too_many_lines)] // One auditable exact firewall policy.
fn objects_connect(ssh: &[String], sources: &[String]) -> Vec<Value> {
    let mut objects = objects_at(ssh);
    // DNAT terminates edge TCP on the host relay, never in inet FORWARD.
    // Bridge prerouting runs before br_netfilter; input sees the DNAT host tuple.
    for source in sources {
        for network in ["198.41.192.0", "198.41.200.0", veg_common::egress::HOST] {
            let destination = if network == veg_common::egress::HOST {
                json!(network)
            } else {
                json!({"prefix":{"addr":network,"len":24}})
            };
            for family in ["bridge", "inet"] {
                if family == "inet" && network != veg_common::egress::HOST {
                    continue;
                }
                for chain in if family == "bridge" {
                    vec!["prerouting", "input", "output"]
                } else {
                    vec!["input", "output"]
                } {
                    let reply = chain == "output";
                    let iface = if family == "bridge" {
                        if reply { "obrname" } else { "ibrname" }
                    } else if reply {
                        "oifname"
                    } else {
                        "iifname"
                    };
                    let mut expr = vec![
                        json!({"match":{"op":"==","left":{"meta":{"key":iface}},"right":BRIDGE}}),
                        json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":if reply {"daddr"}else{"saddr"}}},"right":source}}),
                        json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":if reply {"saddr"}else{"daddr"}}},"right":destination}}),
                        json!({"match":{"op":"==","left":{"payload":{"protocol":"tcp","field":if reply {"sport"}else{"dport"}}},"right":7844}}),
                    ];
                    if family == "bridge" {
                        expr.insert(1,json!({"match":{"op":"==","left":{"payload":{"protocol":"ether","field":"type"}},"right":"ip"}}));
                        expr.insert(2,json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":"protocol"}},"right":"tcp"}}));
                    }
                    if network == veg_common::egress::HOST {
                        expr.push(json!({"match":{"op":"==","left":{"ct":{"key":"ip daddr","dir":"original"}},"right":{"set":[{"prefix":{"addr":"198.41.192.0","len":24}},{"prefix":{"addr":"198.41.200.0","len":24}}]}}}));
                    }
                    if reply {
                        expr.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"established"}}));
                    }
                    expr.extend([
                        json!({"counter":{"packets":0,"bytes":0}}),
                        json!({"accept":null}),
                    ]);
                    insert_exception(&mut objects, family, chain, &expr);
                }
            }
        }
        // Restricted host DNS service, UDP only, with stateful replies.
        for family in ["bridge", "inet"] {
            for chain in if family == "bridge" {
                vec!["prerouting", "input", "output"]
            } else {
                vec!["input", "output"]
            } {
                let reply = chain == "output";
                let iface = if family == "bridge" {
                    if reply { "obrname" } else { "ibrname" }
                } else if reply {
                    "oifname"
                } else {
                    "iifname"
                };
                let mut expr = vec![
                    json!({"match":{"op":"==","left":{"meta":{"key":iface}},"right":BRIDGE}}),
                    json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":if reply {"daddr"}else{"saddr"}}},"right":source}}),
                    json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":if reply {"saddr"}else{"daddr"}}},"right":veg_common::egress::HOST}}),
                    json!({"match":{"op":"==","left":{"payload":{"protocol":"udp","field":if reply {"sport"}else{"dport"}}},"right":5354}}),
                ];
                if family == "bridge" {
                    expr.insert(1,json!({"match":{"op":"==","left":{"payload":{"protocol":"ether","field":"type"}},"right":"ip"}}));
                    expr.insert(2,json!({"match":{"op":"==","left":{"payload":{"protocol":"ip","field":"protocol"}},"right":"udp"}}));
                }
                if reply {
                    expr.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"established"}}));
                }
                expr.extend([
                    json!({"counter":{"packets":0,"bytes":0}}),
                    json!({"accept":null}),
                ]);
                insert_exception(&mut objects, family, chain, &expr);
            }
        }
    }
    if !sources.is_empty() {
        objects.push(json!({"chain":{"family":"inet","table":TABLE,"name":"connect_nat","type":"nat","hook":"prerouting","prio":-100,"policy":"accept"}}));
        for source in sources {
            for network in ["198.41.192.0", "198.41.200.0"] {
                objects.push(json!({"rule":{"family":"inet","table":TABLE,"chain":"connect_nat","expr":[
                    {"match":{"op":"==","left":{"meta":{"key":"iifname"}},"right":BRIDGE}},
                    {"match":{"op":"==","left":{"payload":{"protocol":"ip","field":"saddr"}},"right":source}},
                    {"match":{"op":"==","left":{"payload":{"protocol":"ip","field":"daddr"}},"right":{"prefix":{"addr":network,"len":24}}}},
                    {"match":{"op":"==","left":{"payload":{"protocol":"tcp","field":"dport"}},"right":7844}},
                    {"counter":{"packets":0,"bytes":0}},{"dnat":{"family":"ip","addr":veg_common::egress::HOST}}
                ]}}));
            }
        }
    }
    objects
}
fn insert_exception(objects: &mut Vec<Value>, family: &str, chain: &str, expr: &[Value]) {
    let index = objects
        .iter()
        .position(|o| {
            o["rule"]["family"] == family
                && o["rule"]["chain"] == chain
                && o["rule"]["expr"]
                    .as_array()
                    .is_some_and(|e| e.iter().any(|v| v.get("drop").is_some()))
        })
        .unwrap_or(objects.len());
    objects.insert(
        index,
        json!({"rule":{"family":family,"table":TABLE,"chain":chain,"expr":expr}}),
    );
}
pub(crate) fn connect_policy(address: &str) -> Value {
    json!(objects_connect(&[], &[address.to_owned()]))
}
fn approved_workspace_objects(ssh: &[String]) -> Result<Vec<Value>, String> {
    let mut objects = objects_connect(ssh, &crate::t3_connect::addresses()?);
    for (address, grant) in crate::workspace_network::policies()? {
        network_objects(
            &mut objects,
            &address,
            grant.policy,
            &grant.control_addresses,
        );
    }
    objects.push(workspace_transit_guard());
    Ok(objects)
}
fn workspace_transit_guard() -> Value {
    // Enabling uplink forwarding for NAT replies must not make this appliance
    // a transit router for wired/Wi-Fi/LAN traffic unrelated to workspaces.
    json!({"rule":{"family":"inet","table":TABLE,"chain":"forward","expr":[
        {"match":{"op":"!=","left":{"meta":{"key":"iifname"}},"right":BRIDGE}},
        {"match":{"op":"!=","left":{"meta":{"key":"oifname"}},"right":BRIDGE}},
        {"match":{"op":"!=","left":{"meta":{"key":"iifname"}},"right":"ws-*"}},
        {"match":{"op":"!=","left":{"meta":{"key":"oifname"}},"right":"ws-*"}},
        {"drop":null}
    ]}})
}
pub(crate) fn check_network_candidate(
    address: &str,
    policy: crate::workspace_network::Policy,
    controls: &[std::net::Ipv4Addr],
) -> Result<(), String> {
    let objects = network_policy(address, policy, controls);
    let commands: Vec<_> = objects
        .as_array()
        .ok_or("invalid rules")?
        .iter()
        .map(|o| json!({"add":o}))
        .collect();
    // Parse/compile in an uncommitted checked transaction: flush only our tables in the
    // checked transaction, which nft -c never commits.
    let mut replacement = Vec::new();
    for family in ["bridge", "inet", "arp"] {
        replacement.push(json!({"add":{"table":{"family":family,"name":TABLE}}}));
        replacement.push(json!({"delete":{"table":{"family":family,"name":TABLE}}}));
    }
    replacement.extend(commands);
    crate::workspace::command(
        "/usr/sbin/nft",
        &["-c", "-j", "-f", "-"],
        Some(&json!({"nftables":replacement}).to_string()),
    )?;
    Ok(())
}
// All new permissions are IPv4 only. Host TCP/UDP exceptions stay fixed:
// host addresses on every interface remain behind the original exact fence.
enum Destination {
    Workspaces,
    LocalNetwork,
    Internet,
}
const CONTROL_PORTS: &[u16] = &[
    22, 2375, 2376, 4750, 4751, 4761, 4762, 5354, 7844, 8317, 8443, 8444, 9080, 9443, 20241,
];
fn prefix(address: &str, len: u8) -> Value {
    json!({"prefix":{"addr":address,"len":len}})
}
fn private_networks() -> Value {
    json!({"set":[prefix("10.0.0.0",8),prefix("172.16.0.0",12),prefix("192.168.0.0",16)]})
}
fn reserved_networks() -> Value {
    json!({"set":[prefix("0.0.0.0",8),prefix("10.0.0.0",8),prefix("100.64.0.0",10),prefix("127.0.0.0",8),prefix("169.254.0.0",16),prefix("172.16.0.0",12),prefix("192.0.0.0",24),prefix("192.168.0.0",16),prefix("198.18.0.0",15),prefix("224.0.0.0",3)]})
}
#[allow(clippy::too_many_lines)] // Keep the complete scoped IPv4 policy auditable together.
fn network_objects(
    objects: &mut Vec<Value>,
    address: &str,
    policy: crate::workspace_network::Policy,
    control_addresses: &[std::net::Ipv4Addr],
) {
    let payload = |field: &str, op: &str, right: Value| json!({"match":{"op":op,"left":{"payload":{"protocol":"ip","field":field}},"right":right}});
    for family in ["bridge", "inet"] {
        for chain in if family == "bridge" {
            vec!["prerouting", "input", "output"]
        } else {
            vec!["forward", "output"]
        } {
            // Bridge INPUT/OUTPUT must pass routed packets, but inet INPUT still
            // rejects local host delivery; inet OUTPUT still fences host traffic.
            for reply in [false, true] {
                for (enabled, destination) in [
                    (policy.other_workspaces, Destination::Workspaces),
                    (policy.local_network, Destination::LocalNetwork),
                    (policy.internet, Destination::Internet),
                ] {
                    if !enabled {
                        continue;
                    }
                    let peer = if reply { "saddr" } else { "daddr" };
                    let key = if family == "bridge" {
                        if chain == "output" {
                            "obrname"
                        } else {
                            "ibrname"
                        }
                    } else if reply {
                        "oifname"
                    } else {
                        "iifname"
                    };
                    let mut expr = vec![
                        json!({"match":{"op":"==","left":{"meta":{"key":key}},"right":BRIDGE}}),
                        payload(if reply { "daddr" } else { "saddr" }, "==", json!(address)),
                        payload(peer, "!=", json!(veg_common::egress::HOST)),
                    ];
                    match destination {
                        Destination::Workspaces => {
                            expr.push(payload(
                                peer,
                                "==",
                                json!({"range":["10.231.1.0","10.231.254.255"]}),
                            ));
                        }
                        Destination::LocalNetwork => {
                            expr.push(payload(peer, "==", private_networks()));
                            expr.push(payload(peer, "!=", prefix("10.231.0.0", 16)));
                        }
                        Destination::Internet => {
                            expr.push(payload(peer, "!=", reserved_networks()));
                        }
                    }
                    // Other guest classes are never part of the owner's LAN.
                    expr.push(payload(
                        peer,
                        "!=",
                        json!({"range":["10.232.0.0","10.234.255.255"]}),
                    ));
                    for control in control_addresses {
                        expr.push(payload(peer, "!=", json!(control)));
                    }
                    // Explicit transport guards: never interpret ICMP as ports.
                    for transport in ["tcp", "udp", "icmp"] {
                        // The host may emit only a related ICMP routing error,
                        // never a new listener/port path to a guest.
                        if family == "inet" && chain == "output" && (!reply || transport != "icmp")
                        {
                            continue;
                        }
                        let mut rule = expr.clone();
                        rule.push(json!({"match":{"op":"==","left":{"meta":{"key":"l4proto"}},"right":transport}}));
                        if reply {
                            rule.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"established" }}));
                        }
                        if transport != "icmp" {
                            rule.push(json!({"match":{"op":"!=","left":{"payload":{"protocol":transport,"field":if reply {"sport"} else {"dport"}}},"right":{"set":CONTROL_PORTS}}}));
                        }
                        if reply && transport == "icmp" {
                            let mut related = rule.clone();
                            for statement in &mut related {
                                if statement["match"]["left"]["payload"]
                                    == json!({"protocol":"ip","field":"saddr"})
                                {
                                    statement["match"]["left"] =
                                        json!({"ct":{"key":"ip daddr","dir":"original"}});
                                }
                                if statement["match"]["left"]["ct"]["key"] == "state" {
                                    statement["match"]["right"] = json!("related");
                                }
                            }
                            related.push(json!({"match":{"op":"==","left":{"payload":{"protocol":"icmp","field":"type"}},"right":{"set":["destination-unreachable","time-exceeded","parameter-problem"]}}}));
                            related.push(json!({"match":{"op":"==","left":{"ct":{"key":"ip saddr","dir":"original"}},"right":address}}));
                            related.extend([
                                json!({"counter":{"packets":0,"bytes":0}}),
                                json!({"accept":null}),
                            ]);
                            insert_exception(objects, family, chain, &related);
                        }
                        if family == "inet" && chain == "output" {
                            continue;
                        }
                        rule.extend([
                            json!({"counter":{"packets":0,"bytes":0}}),
                            json!({"accept":null}),
                        ]);
                        insert_exception(objects, family, chain, &rule);
                    }
                }
            }
        }
    }
    if policy.local_network || policy.internet {
        if !objects.iter().any(|o| o["chain"]["name"] == "network_nat") {
            objects.push(json!({"chain":{"family":"inet","table":TABLE,"name":"network_nat","type":"nat","hook":"postrouting","prio":100,"policy":"accept"}}));
        }
        objects.push(
            json!({"rule":{"family":"inet","table":TABLE,"chain":"network_nat","expr":[
                payload("saddr","==",json!(address)),
                {"match":{"op":"!=","left":{"meta":{"key":"oifname"}},"right":BRIDGE}},
                {"masquerade":null}
            ]}}),
        );
    }
}

pub(crate) fn network_policy(
    address: &str,
    policy: crate::workspace_network::Policy,
    controls: &[std::net::Ipv4Addr],
) -> Value {
    let mut objects = objects_at(&[]);
    network_objects(&mut objects, address, policy, controls);
    objects.push(workspace_transit_guard());
    json!(objects)
}
#[cfg(test)]
fn objects() -> Vec<Value> {
    objects_at(&[])
}
#[cfg(test)]
fn validate(live: &Value) -> Result<(), String> {
    validate_at(live, &[])
}
// nft removes only redundant payload dependencies on listing. Canonicalise
// those implications on both sides; never remove a standalone protocol guard.
fn normalize(mut object: Value) -> Value {
    if let Some(expr) = object
        .get_mut("rule")
        .and_then(|r| r.get_mut("expr"))
        .and_then(Value::as_array_mut)
    {
        let has = |protocol: &str| {
            expr.iter()
                .any(|e| e["match"]["left"]["payload"]["protocol"] == protocol)
        };
        let ip = has("ip");
        let tcp = has("tcp");
        let udp = has("udp");
        let icmp = has("icmp");
        let arp = has("arp");
        expr.retain(|e| {
            let m = &e["match"];
            !((ip
                && m["left"]["meta"]["key"] == "nfproto"
                && m["right"] == "ipv4"
                && m["op"] == "==")
                || (tcp
                    && m["left"]["meta"]["key"] == "l4proto"
                    && m["right"] == "tcp"
                    && m["op"] == "==")
                || (udp
                    && m["left"]["meta"]["key"] == "l4proto"
                    && m["right"] == "udp"
                    && m["op"] == "==")
                || (icmp
                    && m["left"]["meta"]["key"] == "l4proto"
                    && m["right"] == "icmp"
                    && m["op"] == "==")
                || ((ip || arp)
                    && m["left"]["payload"]["protocol"] == "ether"
                    && m["left"]["payload"]["field"] == "type"
                    && m["op"] == "=="
                    && (if arp {
                        m["right"] == "arp"
                    } else {
                        m["right"] == "ip"
                    })))
        });
        for e in expr {
            // Anonymous sets have no semantic order; nft may sort addresses.
            if e["match"]["left"]["payload"]["protocol"] == "ip"
                && let Some(set) = e
                    .get_mut("match")
                    .and_then(|m| m.get_mut("right"))
                    .and_then(|r| r.get_mut("set"))
                    .and_then(Value::as_array_mut)
            {
                set.sort_by_key(Value::to_string);
            }
            // nft folds a singleton anonymous address set to a scalar.
            if e["match"]["left"]["payload"]["protocol"] == "ip"
                && e["match"]["right"]["set"]
                    .as_array()
                    .is_some_and(|v| v.len() == 1)
            {
                e["match"]["right"] = e["match"]["right"]["set"][0].clone();
            }
            // A single state bit listed as 'in' is equivalent to equality.
            if e["match"]["left"] == json!({"ct":{"key":"state"}})
                && e["match"]["op"] == "in"
                && ["new", "established"].iter().any(|state| {
                    e["match"]["right"] == *state || e["match"]["right"] == json!({"set":[state]})
                })
            {
                e["match"]["op"] = json!("==");
                if let Some(state) = e["match"]["right"]["set"][0].as_str() {
                    e["match"]["right"] = json!(state);
                }
            }
        }
    }
    object
}
#[cfg(test)]
fn validate_at(live: &Value, addresses: &[String]) -> Result<(), String> {
    validate_fence(live, objects_at(addresses), TABLE)
}
fn validate_fence(live: &Value, objects: Vec<Value>, table: &str) -> Result<(), String> {
    let expected: Vec<_> = objects.into_iter().map(normalize).collect();
    let mut actual = Vec::new();
    for object in live["nftables"]
        .as_array()
        .ok_or("missing nftables rules")?
    {
        let mut object = object.clone();
        if object.get("metainfo").is_some() {
            continue;
        }
        let fields = object
            .as_object_mut()
            .and_then(|o| o.values_mut().next())
            .and_then(Value::as_object_mut)
            .ok_or("invalid nft object")?;
        if fields
            .get("table")
            .or_else(|| fields.get("name"))
            .and_then(Value::as_str)
            != Some(table)
        {
            continue;
        }
        fields.remove("handle");
        if fields.get("name").and_then(Value::as_str) == Some("egress_sources") {
            if let Some(count) = fields.remove("count")
                && !count.is_u64()
            {
                return Err("invalid dynamic set count".into());
            }
            if let Some(elements) = fields.remove("elem") {
                let elements = elements.as_array().ok_or("invalid dynamic source set")?;
                for entry in elements {
                    let expected = json!({"elem":{"val":entry["elem"]["val"],"ct count":{"val":64,"inv":true}}});
                    if *entry != expected
                        || entry["elem"]["val"]
                            .as_str()
                            .is_none_or(|ip| ip.parse::<std::net::Ipv4Addr>().is_err())
                    {
                        return Err("changed source connection limit".into());
                    }
                }
            }
        }

        // Counter values are live observations; their presence and position are
        // still part of the exact rule contract. Accept only unsigned counts.
        if let Some(expr) = fields.get_mut("expr").and_then(Value::as_array_mut) {
            for expression in expr {
                if let Some(counter) = expression.get_mut("counter") {
                    if !counter.as_object().is_some_and(|c| {
                        c.len() == 2
                            && c.get("packets").is_some_and(Value::is_u64)
                            && c.get("bytes").is_some_and(Value::is_u64)
                    }) {
                        return Err(format!("invalid {table} drop counter; refusing"));
                    }
                    *counter = json!({"packets":0,"bytes":0});
                }
            }
        }
        actual.push(normalize(object));
    }
    // nft lists declarations separately from rules. Preserve rule order within
    // each chain: membership alone would accept an accept-before-drop rewrite.
    for family in ["bridge", "inet", "arp"] {
        for chain in ["prerouting", "input", "forward", "output"] {
            let rules = |items: &[Value]| {
                items
                    .iter()
                    .filter(|o| o["rule"]["family"] == family && o["rule"]["chain"] == chain)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            if rules(&actual) != rules(&expected) {
                return Err(format!("{table} nftables rule order changed; refusing"));
            }
        }
    }
    if actual.len() != expected.len() || expected.iter().any(|e| !actual.contains(e)) {
        return Err(format!(
            "{table} deny-all nftables fence missing or changed; refusing"
        ));
    }
    Ok(())
}
fn bridge_config() -> Value {
    json!({"bridge.driver":"native", "ipv4.address":"10.231.0.1/16", "ipv6.address":"none",
        "ipv4.routing":"false", "ipv6.routing":"false", "ipv4.nat":"false", "ipv6.nat":"false", "ipv4.dhcp":"false", "ipv6.dhcp":"false",
        "ipv4.firewall":"false", "ipv6.firewall":"false", "dns.mode":"none"})
}
fn check_bridge() -> Result<(), String> {
    let bridge = crate::incus::api("GET", "/networks/vegbr-ws", None, false)?
        .ok_or("workspace bridge missing")?;
    validate_bridge_config(&bridge)?;
    let addresses: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/ip",
        &["-json", "address", "show", "dev", BRIDGE],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    if !addresses.as_array().is_some_and(|a| {
        a.len() == 1
            && a[0]["addr_info"].as_array().is_some_and(|info| {
                info.len() == 1
                    && info[0]["family"] == "inet"
                    && info[0]["local"] == veg_common::egress::HOST
                    && info[0]["prefixlen"] == 16
            })
    }) {
        return Err(
            "workspace bridge address differs from pinned IPv4-only address; refusing".into(),
        );
    }
    // all.forwarding may be enabled for unrelated operator networks. The
    // workspace bridge forwards only packets admitted by the exact fence.
    check_workspace_forwarding()?;
    Ok(())
}
fn validate_bridge_config(bridge: &Value) -> Result<(), String> {
    if bridge["type"] != "bridge" || bridge["managed"] != true {
        return Err("workspace bridge must be an Incus managed bridge".into());
    }
    let config = bridge["config"]
        .as_object()
        .ok_or("missing bridge config")?;
    let expected = bridge_config();
    if expected
        .as_object()
        .ok_or("bridge defaults")?
        .iter()
        .any(|(k, v)| config.get(k) != Some(v))
        || config.keys().any(|k| {
            !expected.as_object().is_some_and(|e| e.contains_key(k)) && !k.starts_with("volatile.")
        })
    {
        return Err("conflicting workspace bridge configuration; refusing".into());
    }
    Ok(())
}
const BRIDGE_NOT_READY: &str = "Bridge filtering is not ready; restart the machine";
fn bridge_filtering() -> Result<(), String> {
    bridge_filtering_with(&mut crate::workspace::command)
}
fn bridge_filtering_with(
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    for module in ["br_netfilter", "nf_conntrack_bridge"] {
        run(
            "/usr/bin/test",
            &["-d", &format!("/sys/module/{module}")],
            None,
        )
        .map_err(|_| BRIDGE_NOT_READY.to_owned())?;
    }
    for setting in ["bridge-nf-call-iptables", "bridge-nf-call-ip6tables"] {
        let value = run(
            "/usr/bin/cat",
            &[&format!("/proc/sys/net/bridge/{setting}")],
            None,
        )
        .map_err(|_| BRIDGE_NOT_READY.to_owned())?;
        if value.trim() != "1" {
            return Err(BRIDGE_NOT_READY.into());
        }
    }
    Ok(())
}
// Only the unsandboxed boot fence may load modules or write kernel tunables.
fn boot_kernel_with(
    exists: &impl Fn(&str) -> bool,
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    for module in ["br_netfilter", "nf_conntrack_bridge"] {
        run("/usr/sbin/modprobe", &[module], None)?;
    }
    for setting in [
        "net.bridge.bridge-nf-call-iptables=1",
        "net.bridge.bridge-nf-call-ip6tables=1",
        "net.ipv4.conf.default.forwarding=0",
    ] {
        run("/usr/sbin/sysctl", &["-w", setting], None)?;
    }
    for bridge in ["vegbr-ws", "vegbr-op", "vegbr-bot", "vegbr-ci"] {
        if exists(&format!("/proc/sys/net/ipv4/conf/{bridge}")) {
            run(
                "/usr/sbin/sysctl",
                &["-w", &format!("net.ipv4.conf.{bridge}.forwarding=0")],
                None,
            )?;
        }
    }
    Ok(())
}
pub fn check() -> Result<(), String> {
    bridge_filtering()?;
    check_bridge()?;
    let rules = crate::workspace::command("/usr/sbin/nft", &["-j", "list", "ruleset"], None)?;
    validate_fence(
        &serde_json::from_str(&rules).map_err(|e| e.to_string())?,
        approved_workspace_objects(&crate::t3_access::addresses()?)?,
        TABLE,
    )
}
fn check_workspace_forwarding() -> Result<(), String> {
    let value = std::fs::read_to_string("/proc/sys/net/ipv4/conf/vegbr-ws/forwarding")
        .map_err(|_| BRIDGE_NOT_READY.to_owned())?;
    let enabled = crate::workspace_network::policies()?
        .iter()
        .any(|(_, grant)| grant.policy != crate::workspace_network::Policy::default());
    if value.trim() != if enabled { "1" } else { "0" } {
        return Err(BRIDGE_NOT_READY.into());
    }
    Ok(())
}
fn check_forwarding(path: &std::path::Path) -> Result<(), String> {
    let value = std::fs::read_to_string(path).map_err(|_| BRIDGE_NOT_READY.to_owned())?;
    if value.trim() != "0" {
        return Err(BRIDGE_NOT_READY.into());
    }
    Ok(())
}
// No Incus API calls: this gate must run before the daemon can start a VM.
fn install_workspace_fence(addresses: &[String]) -> Result<(), String> {
    // Incus requires bridge netfilter for the per-NIC IPv4/IPv6 spoofing guard.
    // This runs on the node, never in the CLI or on the development bench.
    bridge_filtering()?;
    // Replacement resets egress_sources: the cap counts new connections since
    // this ensure(), not older connections still alive across replacement.
    // Atomic replacement touches ONLY our three tables. Reserved-MAC ARP can
    // bypass bridge hooks too; ARP INPUT must fence tap protocol delivery.
    // No ARP forwarding hook exists; ordinary L2 forwarding uses the bridge.
    let mut commands = Vec::new();
    for family in ["bridge", "inet", "arp"] {
        commands.push(json!({"add":{"table":{"family":family,"name":TABLE}}}));
        commands.push(json!({"delete":{"table":{"family":family,"name":TABLE}}}));
    }
    commands.extend(
        approved_workspace_objects(addresses)?
            .into_iter()
            .map(|o| json!({"add":o})),
    );
    crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "-f", "-"],
        Some(&json!({"nftables":commands}).to_string()),
    )?;
    let live: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "list", "ruleset"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    validate_fence(&live, approved_workspace_objects(addresses)?, TABLE)
}

/// Install every guest-class fence before Incus can recover any instance.
pub fn incus_fence() -> Result<(), String> {
    if crate::init::effective_uid()?.trim() != "0" {
        return Err("Incus boot fence requires root".into());
    }
    incus_fence_with(
        &mut crate::workspace::command,
        bridge_filtering,
        approved_operator_objects,
    )
}

fn incus_fence_with(
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
    filtering: impl FnOnce() -> Result<(), String>,
    mut operator_objects: impl FnMut() -> Result<Vec<Value>, String>,
) -> Result<(), String> {
    boot_kernel_with(&|path| std::path::Path::new(path).exists(), run)?;
    filtering()?;
    // Evaluate operator approvals only after the workspace fence is validated.
    for table in [TABLE, "veg_operator", "veg_ci", "veg_bot"] {
        let objects = match table {
            TABLE => approved_workspace_objects(&[])?,
            "veg_operator" => operator_objects()?,
            "veg_ci" => runner_objects(),
            _ => bot_objects(&std::collections::BTreeSet::new()),
        };
        let mut commands = Vec::new();
        for family in ["bridge", "inet", "arp"] {
            commands.push(json!({"add":{"table":{"family":family,"name":table}}}));
            commands.push(json!({"delete":{"table":{"family":family,"name":table}}}));
        }
        commands.extend(objects.iter().map(|o| json!({"add":o})));
        run(
            "/usr/sbin/nft",
            &["-j", "-f", "-"],
            Some(&json!({"nftables":commands}).to_string()),
        )?;
        let live: Value =
            serde_json::from_str(&run("/usr/sbin/nft", &["-j", "list", "ruleset"], None)?)
                .map_err(|e| e.to_string())?;
        validate_fence(&live, objects, table)?;
    }
    Ok(())
}

pub fn incus_boot() -> Result<(), String> {
    let pool = std::path::Path::new("/var/lib/incus/storage-pools/workspaces");
    crate::init::safe_path(pool)?;
    if !pool.is_dir() {
        return Err("Incus boot refused: workspace pool is not configured".into());
    }
    if crate::init::effective_uid()?.trim() != "0" {
        return Err("Incus boot fence requires root".into());
    }
    incus_boot_with(
        &mut crate::workspace::command,
        bridge_filtering,
        approved_operator_objects,
        ensure,
    )
}

fn incus_boot_with(
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
    filtering: impl FnOnce() -> Result<(), String>,
    operator_objects: impl FnMut() -> Result<Vec<Value>, String>,
    ensure_network: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    incus_fence_with(run, filtering, operator_objects)
        .map_err(|e| format!("INCUS START REFUSED: fence validation failed: {e}"))?;
    run("/usr/bin/systemctl", &["start", "incus.service"], None)?;
    ensure_network()
}

#[cfg(test)]
mod boot_tests {
    #[test]
    fn boot_unit_orders_the_fenced_gate_before_every_incus_consumer() {
        let unit = include_str!(
            "../../../image/rootfs/usr/lib/systemd/system/vegetableos-incus-boot.service"
        );
        assert!(unit.contains("ExecStart=/usr/bin/veg-node incus-boot\n"));
        assert!(
            unit.contains("ConditionPathIsDirectory=/var/lib/incus/storage-pools/workspaces\n")
        );
        let before = unit
            .lines()
            .find_map(|line| line.strip_prefix("Before="))
            .unwrap();
        for consumer in [
            "vegetableos-monitoring.service",
            "vegetableos-snapshots.service",
            "veg-broker.service",
            "vegetableos-update-apply.service",
            "vegetableos-update-health.service",
        ] {
            assert!(before.split_whitespace().any(|name| name == consumer));
        }
    }
    #[test]
    fn boot_validates_every_fence_before_start_and_ensure() {
        use serde_json::{Value, json};
        use std::cell::RefCell;
        // Fail each install, invalid live rules, and each ruleset read.
        for failure in 0..=12 {
            let events = RefCell::new(Vec::new());
            let mut step = 0;
            let mut live = json!({});
            let result = super::incus_boot_with(
                &mut |program, args, input| {
                    if program.ends_with("modprobe") || program.ends_with("sysctl") {
                        return Ok(String::new());
                    }
                    if program.ends_with("systemctl") {
                        assert_eq!(args, ["start", "incus.service"]);
                        events.borrow_mut().push("start".to_string());
                        return Ok(String::new());
                    }
                    step += 1;
                    if args == ["-j", "-f", "-"] {
                        let batch: Value = serde_json::from_str(input.unwrap()).unwrap();
                        let table = batch["nftables"][0]["add"]["table"]["name"]
                            .as_str()
                            .unwrap();
                        events.borrow_mut().push(format!("install {table}"));
                        if step == failure {
                            return Err("install failed".into());
                        }
                        let objects: Vec<_> = batch["nftables"].as_array().unwrap()[6..]
                            .iter()
                            .map(|v| v["add"].clone())
                            .collect();
                        live = json!({"nftables":objects});
                    } else {
                        events.borrow_mut().push("validate".into());
                        if failure > 8 && step == (failure - 8) * 2 {
                            return Err("ruleset read failed".into());
                        }
                        if step == failure {
                            return Ok(json!({"nftables":[]}).to_string());
                        }
                    }
                    Ok(live.to_string())
                },
                || Ok(()),
                || Ok(super::operator_objects()),
                || {
                    events.borrow_mut().push("ensure".into());
                    Ok(())
                },
            );
            let events = events.into_inner();
            if failure == 0 {
                result.unwrap();
                assert_eq!(
                    events,
                    [
                        "install veg_workspace",
                        "validate",
                        "install veg_operator",
                        "validate",
                        "install veg_ci",
                        "validate",
                        "install veg_bot",
                        "validate",
                        "start",
                        "ensure"
                    ]
                );
            } else {
                assert!(result.is_err());
                assert!(!events.iter().any(|e| e == "start" || e == "ensure"));
                assert_eq!(
                    step,
                    if failure > 8 {
                        (failure - 8) * 2
                    } else {
                        failure
                    }
                );
            }
        }
    }
}

pub fn ensure() -> Result<(), String> {
    install_workspace_fence(&crate::t3_access::addresses()?)?;
    if crate::incus::api("GET", "/networks/vegbr-ws", None, true)?.is_none() {
        crate::incus::api(
            "POST",
            "/networks",
            Some(&json!({"name":BRIDGE,"type":"bridge","config":bridge_config()})),
            false,
        )?;
    }
    crate::workspace::command(
        "/usr/bin/systemctl",
        &["restart", "vegetableos-workspace-routing.service"],
        None,
    )?;
    check_workspace_forwarding()?;
    check()
}

/// Operator network uses the same audited L2/L3 fence, with no SSH exception.
/// The approved-change-set executor must call this before attaching a guest.
pub fn ensure_operator() -> Result<(), String> {
    let marker = crate::workspace::runtime_directory()?.join("operator-fence-boot");
    match std::fs::remove_file(&marker) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    bridge_filtering()?;
    let mut commands = Vec::new();
    for family in ["bridge", "inet", "arp"] {
        commands.push(json!({"add":{"table":{"family":family,"name":"veg_operator"}}}));
        commands.push(json!({"delete":{"table":{"family":family,"name":"veg_operator"}}}));
    }
    commands.extend(
        approved_operator_objects()?
            .into_iter()
            .map(|o| json!({"add":o})),
    );
    crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "-f", "-"],
        Some(&json!({"nftables":commands}).to_string()),
    )?;
    let mut config = bridge_config();
    config["ipv4.address"] = json!("10.232.0.1/30");
    if crate::incus::api("GET", "/networks/vegbr-op", None, true)?.is_none() {
        crate::incus::api(
            "POST",
            "/networks",
            Some(&json!({"name":"vegbr-op","type":"bridge","config":config})),
            false,
        )?;
    }
    check_forwarding(std::path::Path::new(
        "/proc/sys/net/ipv4/conf/vegbr-op/forwarding",
    ))?;
    validate_operator()?;
    let path = crate::workspace::runtime_directory()?.join("operator-fence-boot");
    std::fs::write(
        path,
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn validate_operator() -> Result<(), String> {
    bridge_filtering()?;
    let mut config = bridge_config();
    config["ipv4.address"] = json!("10.232.0.1/30");
    let live = crate::incus::api("GET", "/networks/vegbr-op", None, false)?
        .ok_or("operator bridge missing")?;
    let actual = live["config"]
        .as_object()
        .ok_or("operator bridge config missing")?;
    if live["type"] != "bridge"
        || live["managed"] != true
        || config
            .as_object()
            .ok_or("operator config")?
            .iter()
            .any(|(k, v)| actual.get(k) != Some(v))
        || actual
            .keys()
            .any(|k| config.get(k).is_none() && !k.starts_with("volatile."))
    {
        return Err("conflicting operator bridge configuration".into());
    }
    check_forwarding(std::path::Path::new(
        "/proc/sys/net/ipv4/conf/vegbr-op/forwarding",
    ))?;
    let addresses: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/ip",
        &["-json", "address", "show", "dev", "vegbr-op"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    if !addresses.as_array().is_some_and(|a| {
        a.len() == 1
            && a[0]["addr_info"].as_array().is_some_and(|info| {
                info.len() == 1
                    && info[0]["family"] == "inet"
                    && info[0]["local"] == "10.232.0.1"
                    && info[0]["prefixlen"] == 30
            })
    }) {
        return Err("operator bridge kernel addresses differ from pin".into());
    }
    let live: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "list", "ruleset"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    validate_fence(&live, approved_operator_objects()?, "veg_operator")
}

/// Recheck the live fence and require a successful validation in this boot.
pub fn check_operator() -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("operator-fence-check", Value::Null) {
        return result.map(|_| ());
    }

    let boot =
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())?;
    require_operator_boot(
        &crate::workspace::runtime_directory()?.join("operator-fence-boot"),
        &boot,
    )?;
    validate_operator()
}

fn require_operator_boot(path: &std::path::Path, boot: &str) -> Result<(), String> {
    let recorded = std::fs::read_to_string(path)
        .map_err(|_| "operator fence has not been validated in this boot")?;
    if boot != recorded {
        return Err("operator fence validation belongs to another boot".into());
    }
    Ok(())
}

/// Local executor helper only; approval remains the caller's responsibility.
pub fn start_operator() -> Result<(), String> {
    check_operator()?;
    let vm = crate::incus::api("GET", "/instances/op-operator", None, false)?
        .ok_or("operator VM missing")?;
    operator_contract(&vm)?;
    if vm["status_code"] == 103 {
        return Ok(());
    }
    crate::workspace::command("/usr/bin/incus", &["start", "op-operator"], None)?;
    Ok(())
}

/// Transport failure is retryable; only a fetched VM can prove contract drift.
pub(crate) fn assistant_contract_valid() -> Result<bool, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("assistant-contract", Value::Null) {
        return result.map(|v| v == true);
    }
    let vm = crate::incus::api("GET", "/instances/op-operator", None, false)?;
    Ok(vm.is_some_and(|vm| operator_contract(&vm).is_ok()))
}
fn operator_contract(vm: &Value) -> Result<(), String> {
    let config = &vm["expanded_config"];
    let keys = config.as_object().ok_or("operator config missing")?;
    let devices = vm["expanded_devices"]
        .as_object()
        .ok_or("operator devices missing")?;
    if keys.keys().any(|key| key.starts_with("raw."))
        || config["boot.autostart"] != "false"
        || config["security.guestapi"] != "false"
        || !matches!(config["security.nesting"].as_str(), None | Some("false"))
        || devices.len() != 2
        || !devices.contains_key("root")
        || !devices.contains_key("eth0")
        || devices["root"]["type"] != "disk"
        || devices["root"]["path"] != "/"
        || devices["root"].get("source").is_some_and(|v| v != "")
        || devices["eth0"]["hwaddr"] != "00:16:3e:23:20:02"
        || devices["eth0"]["network"] != "vegbr-op"
        || devices["eth0"]["host_name"] != "op-operator"
        || devices["eth0"]["ipv4.address"] != "10.232.0.2"
        || devices["eth0"]["ipv6.address"] != "none"
        || [
            "security.mac_filtering",
            "security.ipv4_filtering",
            "security.ipv6_filtering",
        ]
        .iter()
        .any(|k| devices["eth0"][k] != "true")
    {
        return Err("operator VM violates the fenced install contract".into());
    }
    Ok(())
}

fn operator_objects() -> Vec<Value> {
    fn translate(value: &mut Value) {
        match value {
            Value::String(s) => {
                match s.as_str() {
                    "veg_workspace" => "veg_operator",
                    "vegbr-ws" => "vegbr-op",
                    "ws-*" => "op-*",
                    "10.231.0.1" => "10.232.0.1",
                    _ => return,
                }
                .clone_into(s);
            }
            Value::Array(a) => a.iter_mut().for_each(translate),
            Value::Object(o) => o.values_mut().for_each(translate),
            _ => (),
        }
    }
    let mut objects = objects_at(&[]);
    for object in &mut objects {
        translate(object);
        // Pin IP identity on every admitted IPv4/ARP frame in both directions.
        // Incus additionally pins the MAC and IP on the single operator NIC.
        if let Some(rule) = object.get_mut("rule") {
            let reply = rule["chain"] == "output";
            let Some(expr) = rule["expr"].as_array_mut() else {
                continue;
            };
            if expr.last().is_some_and(|e| e.get("accept").is_some()) {
                let arp = expr
                    .iter()
                    .any(|e| e["match"]["left"]["payload"]["protocol"] == "arp");
                expr.insert(1, json!({"match":{"op":"==","left":{"payload":{
                    "protocol":if arp {"arp"} else {"ip"},
                    "field":if arp {if reply {"daddr ip"} else {"saddr ip"}} else if reply {"daddr"} else {"saddr"}
                }},"right":"10.232.0.2"}}));
            }
        }
    }
    objects
}

// A separate /30 overlaps only the allocator's excluded host range. It supplies
// a more-specific route to .2; workspace reservations start at 10.231.1.1.
fn bot_objects(ports: &std::collections::BTreeSet<u16>) -> Vec<Value> {
    fn translate(value: &mut Value) {
        match value {
            Value::String(s) => {
                let replacement = match s.as_str() {
                    "veg_operator" => "veg_bot",
                    "vegbr-op" => "vegbr-bot",
                    "op-*" => "bot-*",
                    "10.232.0.1" => "10.231.0.1",
                    "10.232.0.2" => "10.231.0.2",
                    _ => return,
                };
                replacement.clone_into(s);
            }
            Value::Array(a) => a.iter_mut().for_each(translate),
            Value::Object(o) => o.values_mut().for_each(translate),
            _ => (),
        }
    }
    let mut objects = operator_objects();
    for object in &mut objects {
        translate(object);
    }
    scoped_ingress(objects, ports, false)
}
fn scoped_ingress(
    objects: Vec<Value>,
    ports: &std::collections::BTreeSet<u16>,
    operator: bool,
) -> Vec<Value> {
    if ports.is_empty() {
        return objects;
    }
    let (bridge, table, host, guest) = if operator {
        ("vegbr-op", "veg_operator", "10.232.0.1", "10.232.0.2")
    } else {
        ("vegbr-bot", "veg_bot", "10.231.0.1", "10.231.0.2")
    };
    let mut result = Vec::new();
    for object in objects {
        let rule = &object["rule"];
        // Insert once before the first drop in each chain. No forwarding exception.
        if rule["expr"][0]["match"]["right"] == bridge
            && rule["expr"][2].get("drop").is_some()
            && rule["chain"] != "forward"
            && rule["family"] != "arp"
        {
            let outgoing = rule["chain"] == "output";
            let key = if rule["family"] == "bridge" {
                if outgoing { "obrname" } else { "ibrname" }
            } else if outgoing {
                "oifname"
            } else {
                "iifname"
            };
            let payload = |protocol: &str, field: &str, right: Value| json!({"match":{"op":"==","left":{"payload":{"protocol":protocol,"field":field}},"right":right}});
            let mut expr = vec![
                json!({"match":{"op":"==","left":{"meta":{"key":key}},"right":bridge}}),
                payload("ip", "saddr", json!(if outgoing { host } else { guest })),
                payload("ip", "daddr", json!(if outgoing { guest } else { host })),
                payload(
                    "tcp",
                    if outgoing { "dport" } else { "sport" },
                    json!({"set":ports}),
                ),
            ];
            if !outgoing {
                expr.push(json!({"match":{"op":"==","left":{"ct":{"key":"state"}},"right":"established"}}));
            }
            expr.push(json!({"counter":{"packets":0,"bytes":0}}));
            expr.push(json!({"accept":null}));
            result.push(json!({"rule":{"family":rule["family"],"table":table,"chain":rule["chain"],"expr":expr}}));
        }
        result.push(object);
    }
    result
}
pub(crate) fn ensure_bot(ports: &std::collections::BTreeSet<u16>) -> Result<(), String> {
    bridge_filtering()?;
    let mut commands = Vec::new();
    for family in ["bridge", "inet", "arp"] {
        commands.push(json!({"add":{"table":{"family":family,"name":"veg_bot"}}}));
        commands.push(json!({"delete":{"table":{"family":family,"name":"veg_bot"}}}));
    }
    commands.extend(bot_objects(ports).into_iter().map(|o| json!({"add":o})));
    crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "-f", "-"],
        Some(&json!({"nftables":commands}).to_string()),
    )?;
    let mut config = bridge_config();
    config["ipv4.address"] = json!("10.231.0.1/30");
    if crate::incus::api("GET", "/networks/vegbr-bot", None, true)?.is_none() {
        crate::incus::api(
            "POST",
            "/networks",
            Some(&json!({"name":"vegbr-bot","type":"bridge","config":config})),
            false,
        )?;
    }
    check_forwarding(std::path::Path::new(
        "/proc/sys/net/ipv4/conf/vegbr-bot/forwarding",
    ))?;
    check_bot(ports)
}
pub(crate) fn check_bot(ports: &std::collections::BTreeSet<u16>) -> Result<(), String> {
    bridge_filtering()?;
    let mut config = bridge_config();
    config["ipv4.address"] = json!("10.231.0.1/30");
    let live = crate::incus::api("GET", "/networks/vegbr-bot", None, false)?
        .ok_or("bot bridge missing")?;
    let actual = live["config"]
        .as_object()
        .ok_or("bot bridge config missing")?;
    if live["type"] != "bridge"
        || live["managed"] != true
        || config
            .as_object()
            .ok_or("bot config")?
            .iter()
            .any(|(k, v)| actual.get(k) != Some(v))
        || actual
            .keys()
            .any(|k| config.get(k).is_none() && !k.starts_with("volatile."))
    {
        return Err("conflicting bot bridge configuration".into());
    }
    check_forwarding(std::path::Path::new(
        "/proc/sys/net/ipv4/conf/vegbr-bot/forwarding",
    ))?;
    let addresses: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/ip",
        &["-json", "address", "show", "dev", "vegbr-bot"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    if !addresses.as_array().is_some_and(|a| {
        a.len() == 1
            && a[0]["addr_info"].as_array().is_some_and(|i| {
                i.len() == 1
                    && i[0]["family"] == "inet"
                    && i[0]["local"] == "10.231.0.1"
                    && i[0]["prefixlen"] == 30
            })
    }) {
        return Err("bot bridge kernel addresses differ from pin".into());
    }
    let live: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "list", "ruleset"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    validate_fence(&live, bot_objects(ports), "veg_bot")
}

#[cfg(test)]
mod operator_tests {
    use super::*;
    #[test]
    fn operator_start_never_reaches_incus_without_validated_fence() {
        crate::panic::EFFECT.with(|effect| {
            *effect.borrow_mut() = Some(Box::new(|name, _| {
                assert_eq!(name, "operator-fence-check");
                Err("operator fence has not been validated in this boot".into())
            }));
        });
        assert_eq!(
            start_operator().unwrap_err(),
            "operator fence has not been validated in this boot"
        );
        crate::panic::EFFECT.with(|effect| *effect.borrow_mut() = None);
    }

    #[test]
    fn operator_boot_record_refuses_missing_and_stale() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("operator-fence-boot");
        assert_eq!(
            require_operator_boot(&path, "current").unwrap_err(),
            "operator fence has not been validated in this boot"
        );
        std::fs::write(&path, "previous").unwrap();
        assert_eq!(
            require_operator_boot(&path, "current").unwrap_err(),
            "operator fence validation belongs to another boot"
        );
        std::fs::write(&path, "current").unwrap();
        assert!(require_operator_boot(&path, "current").is_ok());
    }

    #[test]
    fn operator_start_refuses_unsafe_expanded_contract() {
        let vm = json!({"expanded_config":{"boot.autostart":"false", "security.guestapi":"false"},
            "expanded_devices":{"root":{"type":"disk", "path":"/", "pool":"workspaces"},
            "eth0":{"type":"nic", "network":"vegbr-op", "host_name":"op-operator", "hwaddr":"00:16:3e:23:20:02",
                "ipv4.address":"10.232.0.2", "ipv6.address":"none", "security.mac_filtering":"true",
                "security.ipv4_filtering":"true", "security.ipv6_filtering":"true"}}});
        assert!(operator_contract(&vm).is_ok());
        for key in ["boot.autostart", "security.guestapi", "security.nesting"] {
            let mut bad = vm.clone();
            bad["expanded_config"][key] = json!("true");
            assert!(operator_contract(&bad).is_err());
        }
        for key in [
            "raw.qemu",
            "raw.qemu.conf",
            "raw.apparmor",
            "raw.lxc",
            "raw.idmap",
            "raw.future",
        ] {
            let mut bad = vm.clone();
            bad["expanded_config"][key] = json!("");
            assert!(operator_contract(&bad).is_err(), "{key}");
        }
        for mac in [json!("00:16:3e:23:20:03"), Value::Null] {
            let mut bad = vm.clone();
            bad["expanded_devices"]["eth0"]["hwaddr"] = mac;
            assert!(operator_contract(&bad).is_err());
        }
        let mut extra = vm.clone();
        extra["expanded_devices"]["host"] = json!({"type":"proxy"});
        assert!(operator_contract(&extra).is_err());
        let mut missing = vm.clone();
        missing["expanded_config"]
            .as_object_mut()
            .unwrap()
            .remove("boot.autostart");
        assert!(operator_contract(&missing).is_err());
    }

    #[test]
    fn operator_fence_is_exact_and_independent() {
        let objects = operator_objects();
        let live: Value = serde_json::from_str(include_str!("../tests/operator-nft.json")).unwrap();
        assert_eq!(live["nftables"], json!(objects));
        assert!(validate_fence(&live, objects.clone(), "veg_operator").is_ok());
        for i in 0..objects.len() {
            let mut bad = live.clone();
            bad["nftables"].as_array_mut().unwrap().remove(i);
            assert!(validate_fence(&bad, operator_objects(), "veg_operator").is_err());
        }
        for (i, object) in objects.iter().enumerate() {
            if object["rule"]["expr"]
                .as_array()
                .is_some_and(|e| e.last().is_some_and(|v| v.get("accept").is_some()))
            {
                let mut bad = live.clone();
                bad["nftables"][i]["rule"]["expr"]
                    .as_array_mut()
                    .unwrap()
                    .remove(1);
                assert!(validate_fence(&bad, operator_objects(), "veg_operator").is_err());
            }
        }
        for object in &objects {
            let rule = &object["rule"];
            let Some(expr) = rule["expr"].as_array() else {
                continue;
            };
            if !expr.iter().any(|e| e.get("accept").is_some()) {
                continue;
            }
            let reply = rule["chain"] == "output";
            let arp = expr
                .iter()
                .any(|e| e["match"]["left"]["payload"]["protocol"] == "arp");
            let pin = |protocol, field, value| json!({"match":{"op":"==","left":{"payload":{"protocol":protocol,"field":field}},"right":value}});
            assert!(expr.contains(&pin(
                if arp { "arp" } else { "ip" },
                if arp {
                    if reply { "daddr ip" } else { "saddr ip" }
                } else if reply {
                    "daddr"
                } else {
                    "saddr"
                },
                json!("10.232.0.2")
            )));
            assert!(expr.contains(&pin(
                if arp { "arp" } else { "ip" },
                if arp {
                    if reply { "saddr ip" } else { "daddr ip" }
                } else if reply {
                    "saddr"
                } else {
                    "daddr"
                },
                json!("10.232.0.1")
            )));
            if !arp {
                assert!(expr.contains(&pin(
                    "tcp",
                    if reply { "sport" } else { "dport" },
                    json!({"set":[4750,8444]})
                )));
            }
        }
        let text = live.to_string();
        assert!(!text.contains("ws-*"));
        assert!(text.contains("op-*"));
        assert!(!text.contains("vegbr-ws"));
        assert!(!text.contains("10.231.0.1"));
        assert!(!text.contains("\"right\":22"));
        if let Ok(path) = std::env::var("VEG_OPERATOR_NFT_DUMP") {
            let commands: Vec<_> = objects.into_iter().map(|o| json!({"add":o})).collect();
            std::fs::write(path, json!({"nftables":commands}).to_string()).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kernel_listing_fixture() {
        if let Ok(path) = std::env::var("VEG_NFT_DUMP") {
            let commands: Vec<_> = objects().into_iter().map(|o| json!({"add":o})).collect();
            std::fs::write(path, json!({"nftables":commands}).to_string()).unwrap();
            return;
        }
        let live: Value = serde_json::from_str(include_str!("../tests/egress-nft.json")).unwrap();
        assert!(validate(&live).is_ok());
        let mut membership = live.clone();
        for object in membership["nftables"].as_array_mut().unwrap() {
            if object.get("rule").is_none() {
                continue;
            }
            if let Some(expressions) = object["rule"]["expr"].as_array_mut() {
                for e in expressions {
                    if e["match"]["left"] == json!({"ct":{"key":"state"}}) {
                        e["match"]["op"] = json!("in");
                        let state = e["match"]["right"].clone();
                        e["match"]["right"] = json!({"set":[state]});
                    }
                }
            }
        }
        assert!(validate(&membership).is_ok());
        let mut populated = live.clone();
        let set = populated["nftables"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|o| o["set"]["name"] == "egress_sources")
            .unwrap();
        set["set"]["count"] = json!(1);
        set["set"]["elem"] =
            json!([{"elem":{"val":"10.231.1.2","ct count":{"val":64,"inv":true}}}]);
        assert!(validate(&populated).is_ok());
        let set = populated["nftables"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|o| o["set"]["name"] == "egress_sources")
            .unwrap();
        set["set"]["elem"][0]["elem"]["ct count"]["val"] = json!(128);
        assert!(validate(&populated).is_err());
    }
    #[test]
    fn missing_bridge_tcp_protocol_is_rejected() {
        let mut live: Value =
            serde_json::from_str(include_str!("../tests/egress-nft.json")).unwrap();
        assert!(validate(&live).is_ok());
        let rule = live["nftables"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|o| {
                o["rule"]["family"] == "bridge"
                    && o["rule"]["expr"].as_array().is_some_and(|expr| {
                        expr.iter().any(|e| {
                            e["match"]["left"]["payload"]
                                == json!({"protocol":"ip","field":"protocol"})
                        })
                    })
            })
            .unwrap();
        rule["rule"]["expr"].as_array_mut().unwrap().retain(|e| {
            e["match"]["left"]["payload"] != json!({"protocol":"ip","field":"protocol"})
        });
        assert!(validate(&live).is_err());
    }
    #[test]
    fn runtime_forwarding_check_never_repairs_inherited_value() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "1\n").unwrap();
        assert_eq!(check_forwarding(file.path()).unwrap_err(), BRIDGE_NOT_READY);
        assert_eq!(std::fs::read_to_string(file.path()).unwrap(), "1\n");
        std::fs::write(file.path(), "0").unwrap();
        check_forwarding(file.path()).unwrap();
        assert!(check_forwarding(&file.path().join("missing")).is_err());
    }
    #[test]
    fn only_host_tcp_and_gateway_arp_are_exceptions() {
        for object in objects() {
            if object["chain"]["family"] == "inet" {
                assert_eq!(
                    object["chain"]["prio"], 0,
                    "reply matching must follow conntrack"
                );
            }
            let rule = &object["rule"];
            let Some(expr) = rule["expr"].as_array() else {
                continue;
            };
            if expr.last() != Some(&json!({"accept":null})) {
                continue;
            }
            assert_ne!(rule["chain"], "forward");
            let text = expr.iter().map(Value::to_string).collect::<String>();
            assert!(!text.contains("ip6"));
            assert!(text.contains("10.231.0.1"));
            if !text.contains("arp") {
                assert!(text.contains("8444") && text.contains("4750"));
                if rule["chain"] == "output" {
                    assert!(text.contains("established"));
                }
            }
        }
    }
    #[test]
    fn deny_all_covers_host_peer_and_routed_frames_in_both_directions() {
        let rules = objects();
        for (family, hook, key) in [
            ("bridge", "prerouting", "ibrname"),
            ("bridge", "input", "ibrname"),
            ("bridge", "forward", "ibrname"),
            ("bridge", "forward", "obrname"),
            ("bridge", "output", "obrname"),
            ("inet", "input", "iifname"),
            ("inet", "forward", "iifname"),
            ("inet", "forward", "oifname"),
            ("inet", "output", "oifname"),
        ] {
            assert!(rules.iter().any(|r| r["rule"]["family"] == family && r["rule"]["chain"] == hook
                && r["rule"]["expr"] == serde_json::json!([
                    {"match":{"op":"==","left":{"meta":{"key":key}},"right":"vegbr-ws"}}, {"counter":{"packets":0,"bytes":0}}, {"drop":null}
                ])), "{family} {hook} {key}");
        }
        assert!(rules.iter().any(|r| r["rule"]["family"] == "inet"
            && r["rule"]["chain"] == "input"
            && r["rule"]["expr"][0]["match"]["right"] == "ws-*"));
        assert!(rules.iter().any(|r| r["rule"]["family"] == "arp"
            && r["rule"]["chain"] == "input"
            && r["rule"]["expr"]
                == json!([
                    {"match":{"op":"==","left":{"meta":{"key":"iifname"}},"right":"ws-*"}},
                    {"counter":{"packets":0,"bytes":0}}, {"drop":null}
                ])));
        let live = serde_json::json!({"nftables":rules});
        assert!(validate(&live).is_ok());
        assert!(validate(&serde_json::json!({"nftables":[]})).is_err());
        let mut reordered = live.clone();
        let entries = reordered["nftables"].as_array_mut().unwrap();
        let indices: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, r)| r["rule"]["family"] == "bridge" && r["rule"]["chain"] == "input")
            .map(|(i, _)| i)
            .collect();
        entries.swap(indices[0], indices[1]);
        assert!(validate(&reordered).is_err());
        let mut weakened = live.clone();
        weakened["nftables"].as_array_mut().unwrap().pop();
        assert!(validate(&weakened).is_err());
        let mut counted = live.clone();
        for rule in counted["nftables"].as_array_mut().unwrap() {
            if rule.get("rule").is_some() {
                for expr in rule["rule"]["expr"].as_array_mut().unwrap() {
                    if expr.get("counter").is_some() {
                        expr["counter"] = json!({"packets":42,"bytes":2048});
                    }
                }
            }
        }
        assert!(validate(&counted).is_ok());
        let counter_rule = counted["nftables"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r.get("rule").is_some())
            .unwrap();
        let invalid = counter_rule["rule"]["expr"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|e| e.get("counter").is_some())
            .unwrap();
        invalid["counter"]["packets"] = json!(-1);
        assert!(validate(&counted).is_err());
        let mut missing_counter = live.clone();
        for rule in missing_counter["nftables"].as_array_mut().unwrap() {
            if rule.get("rule").is_some() {
                rule["rule"]["expr"].as_array_mut().unwrap().remove(1);
            }
        }
        assert!(validate(&missing_counter).is_err());
        let mut accept = live;
        for r in accept["nftables"].as_array_mut().unwrap() {
            if r.get("rule").is_some() {
                r["rule"]["expr"][2] = serde_json::json!({"accept":null});
            }
        }
        assert!(validate(&accept).is_err());
    }
}

#[cfg(test)]
mod t3_tests {
    use super::*;
    #[test]
    fn ssh_exception_is_exact_and_every_mutation_is_rejected() {
        let addresses = vec!["10.231.2.3".into(), "10.231.4.5".into()];
        let live = json!({"nftables":objects_at(&addresses)});
        assert!(validate_at(&live, &addresses).is_ok());
        assert!(validate_at(&live, &[]).is_err());
        let mut reordered = live.clone();
        for rule in reordered["nftables"].as_array_mut().unwrap() {
            if let Some(expr) = rule
                .get_mut("rule")
                .and_then(|r| r.get_mut("expr"))
                .and_then(Value::as_array_mut)
            {
                for e in expr {
                    if e["match"]["left"]["payload"]["protocol"] == "ip"
                        && let Some(set) = e
                            .get_mut("match")
                            .and_then(|m| m.get_mut("right"))
                            .and_then(|r| r.get_mut("set"))
                            .and_then(Value::as_array_mut)
                    {
                        set.reverse();
                    }
                }
            }
        }
        assert!(validate_at(&reordered, &addresses).is_ok());

        for (i, object) in live["nftables"].as_array().unwrap().iter().enumerate() {
            let Some(expr) = object["rule"]["expr"].as_array() else {
                continue;
            };
            if !expr.iter().any(|e| e["match"]["right"] == 22) {
                continue;
            }
            // Every SSH guard is necessary: source, destination, interface,
            // port and reply state. Removing even one must fail validation.
            for j in 0..expr.len() {
                let mut bad = live.clone();
                bad["nftables"][i]["rule"]["expr"]
                    .as_array_mut()
                    .unwrap()
                    .remove(j);
                assert!(validate_at(&bad, &addresses).is_err());
            }
        }
        for replacement in ["192.168.1.1", "10.231.0.0/16"] {
            let bad: Value =
                serde_json::from_str(&live.to_string().replace("10.231.2.3", replacement)).unwrap();
            assert!(validate_at(&bad, &addresses).is_err());
        }
    }
}

fn approved_operator_objects() -> Result<Vec<Value>, String> {
    let path = std::path::Path::new("/var/lib/vegetableos/operator-ingress.json");
    crate::init::safe_path(path)?;
    let ports = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::collections::BTreeSet::new(),
        Err(e) => return Err(e.to_string()),
    };
    Ok(scoped_ingress(operator_objects(), &ports, true))
}

#[cfg(test)]
mod bot_tests {
    use super::*;
    #[test]
    fn bot_fence_is_exact_and_independent() {
        let ports = [8080].into_iter().collect();
        let expected = bot_objects(&ports);
        let live: Value = serde_json::from_str(include_str!("../tests/bot-nft.json")).unwrap();
        assert_eq!(live["nftables"], json!(expected));
        assert!(validate_fence(&live, expected.clone(), "veg_bot").is_ok());
        assert!(validate_fence(&live, operator_objects(), "veg_operator").is_err());
        for (i, object) in expected.iter().enumerate() {
            if let Some(expr) = object["rule"]["expr"].as_array() {
                for j in 0..expr.len() {
                    let mut bad = live.clone();
                    bad["nftables"][i]["rule"]["expr"]
                        .as_array_mut()
                        .unwrap()
                        .remove(j);
                    if normalize(bad["nftables"][i].clone()) != normalize(object.clone()) {
                        assert!(validate_fence(&bad, expected.clone(), "veg_bot").is_err());
                    }
                }
                if object["rule"]["chain"] == "forward" {
                    assert!(expr.iter().all(|e| e.get("accept").is_none()));
                }
            }
        }
        for (from, to) in [
            ("10.231.0.1", "192.168.1.200"),
            ("10.231.0.2", "10.231.1.2"),
            ("8080", "8081"),
            ("vegbr-bot", "vegbr-ws"),
            ("established", "new"),
        ] {
            let bad: Value = serde_json::from_str(&live.to_string().replace(from, to)).unwrap();
            assert!(validate_fence(&bad, expected.clone(), "veg_bot").is_err());
        }
        let op = scoped_ingress(operator_objects(), &ports, true);
        let text = serde_json::to_string(&op).unwrap();
        assert!(!text.contains("10.231."));
        assert!(text.contains("8080"));
    }
}

/// Runner network uses the same audited L2/L3 fence, with no SSH exception.
/// The host runner lifecycle must call this before attaching a guest.
pub fn ensure_runner() -> Result<(), String> {
    bridge_filtering()?;
    let mut commands = Vec::new();
    for family in ["bridge", "inet", "arp"] {
        commands.push(json!({"add":{"table":{"family":family,"name":"veg_ci"}}}));
        commands.push(json!({"delete":{"table":{"family":family,"name":"veg_ci"}}}));
    }
    commands.extend(runner_objects().into_iter().map(|o| json!({"add":o})));
    crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "-f", "-"],
        Some(&json!({"nftables":commands}).to_string()),
    )?;
    let mut config = bridge_config();
    config["ipv4.address"] = json!("10.233.0.1/24");
    if crate::incus::api("GET", "/networks/vegbr-ci", None, true)?.is_none() {
        crate::incus::api(
            "POST",
            "/networks",
            Some(&json!({"name":"vegbr-ci","type":"bridge","config":config})),
            false,
        )?;
    }
    let live = crate::incus::api("GET", "/networks/vegbr-ci", None, false)?
        .ok_or("runner bridge missing")?;
    let actual = live["config"]
        .as_object()
        .ok_or("runner bridge config missing")?;
    if live["type"] != "bridge"
        || live["managed"] != true
        || config
            .as_object()
            .ok_or("runner config")?
            .iter()
            .any(|(k, v)| actual.get(k) != Some(v))
        || actual
            .keys()
            .any(|k| config.get(k).is_none() && !k.starts_with("volatile."))
    {
        return Err("conflicting runner bridge configuration".into());
    }
    check_forwarding(std::path::Path::new(
        "/proc/sys/net/ipv4/conf/vegbr-ci/forwarding",
    ))?;
    let addresses: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/ip",
        &["-json", "address", "show", "dev", "vegbr-ci"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    if !addresses.as_array().is_some_and(|a| {
        a.len() == 1
            && a[0]["addr_info"].as_array().is_some_and(|info| {
                info.len() == 1
                    && info[0]["family"] == "inet"
                    && info[0]["local"] == "10.233.0.1"
                    && info[0]["prefixlen"] == 24
            })
    }) {
        return Err("runner bridge kernel addresses differ from pin".into());
    }
    let live: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "list", "ruleset"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    validate_fence(&live, runner_objects(), "veg_ci")
}

fn runner_objects() -> Vec<Value> {
    fn translate(value: &mut Value) {
        match value {
            Value::String(s) => {
                match s.as_str() {
                    "veg_workspace" => "veg_ci",
                    "vegbr-ws" => "vegbr-ci",
                    "ws-*" => "ci-*",
                    "10.231.0.1" => "10.233.0.1",
                    _ => return,
                }
                .clone_into(s);
            }
            Value::Array(a) => a.iter_mut().for_each(translate),
            Value::Object(o) => o.values_mut().for_each(translate),
            _ => (),
        }
    }
    let mut objects = objects_at(&[]);
    for object in &mut objects {
        translate(object);
        // Pin IP identity on every admitted IPv4/ARP frame in both directions.
        // Incus additionally pins the MAC and IP on the single runner NIC.
        if let Some(rule) = object.get_mut("rule") {
            let reply = rule["chain"] == "output";
            let Some(expr) = rule["expr"].as_array_mut() else {
                continue;
            };
            if expr.last().is_some_and(|e| e.get("accept").is_some()) {
                let arp = expr
                    .iter()
                    .any(|e| e["match"]["left"]["payload"]["protocol"] == "arp");
                expr.insert(1, json!({"match":{"op":"==","left":{"payload":{
                    "protocol":if arp {"arp"} else {"ip"},
                    "field":if arp {if reply {"daddr ip"} else {"saddr ip"}} else if reply {"daddr"} else {"saddr"}
                }},"right":{"prefix":{"addr":"10.233.0.0","len":24}}}}));
            }
        }
    }
    objects
}

#[cfg(test)]
mod runner_tests {
    use super::*;
    #[test]
    fn fixed_runner_contract() {
        let expected: Value =
            serde_json::from_str(include_str!("../tests/runner-nft.json")).unwrap();
        assert!(validate_fence(&expected, runner_objects(), "veg_ci").is_ok());
        let mut extra = expected.clone();
        extra["nftables"]
            .as_array_mut()
            .unwrap()
            .push(json!({"rule": {
                "family": "inet", "table": "veg_ci", "chain": "input",
                "expr": [{"accept": null}]
            }}));
        assert!(validate_fence(&extra, runner_objects(), "veg_ci").is_err());
        for (i, object) in expected["nftables"].as_array().unwrap().iter().enumerate() {
            if object.get("rule").is_none() {
                continue;
            }
            let mut bad = expected.clone();
            bad["nftables"].as_array_mut().unwrap().remove(i);
            assert!(validate_fence(&bad, runner_objects(), "veg_ci").is_err());
            for j in 0..object["rule"]["expr"].as_array().unwrap().len() {
                let mut bad = expected.clone();
                bad["nftables"][i]["rule"]["expr"]
                    .as_array_mut()
                    .unwrap()
                    .remove(j);
                assert!(validate_fence(&bad, runner_objects(), "veg_ci").is_err());
            }
        }
    }
}

#[cfg(test)]
mod adoption_tests {
    use super::*;
    #[test]
    fn adoption_port_is_never_a_guest_exception() {
        for objects in [objects_at(&[]), runner_objects()] {
            let text = serde_json::to_string(&objects).unwrap();
            assert!(!text.contains("4761"));
            assert!(!text.contains("4762"));
            // All accepted TCP host traffic is pinned to broker/proxy; the
            // existing exact fence contract tests reject added accept rules.
            for object in objects {
                let rule = &object["rule"];
                if rule["chain"] != "input" {
                    continue;
                }
                if let Some(expr) = rule["expr"].as_array()
                    && expr.iter().any(|e| e.get("accept").is_some())
                    && expr
                        .iter()
                        .any(|e| e["match"]["left"]["payload"]["protocol"] == "tcp")
                {
                    assert!(expr.iter().any(|e| e["match"]["right"]==json!({"set":[veg_common::egress::PROXY_PORT,veg_common::egress::BROKER_PORT]})));
                }
            }
        }
    }
}

#[cfg(test)]
mod kernel_readiness_tests {
    use super::*;
    #[test]
    fn runtime_checks_are_read_only_and_fail_closed_at_each_missing_prerequisite() {
        for failure in 0..=4 {
            let mut calls = 0;
            let result = bridge_filtering_with(&mut |program, args, input| {
                assert!(input.is_none());
                assert!(matches!(program, "/usr/bin/test" | "/usr/bin/cat"));
                calls += 1;
                if calls == failure {
                    return Err("sandbox or missing prerequisite".into());
                }
                Ok(if args[0] == "-d" { "" } else { "1\n" }.into())
            });
            if failure == 0 {
                assert!(result.is_ok());
                assert_eq!(calls, 4);
            } else {
                assert_eq!(result.unwrap_err(), BRIDGE_NOT_READY);
                assert_eq!(calls, failure);
            }
        }
        assert_eq!(
            bridge_filtering_with(&mut |_, _, _| Ok("0".into())).unwrap_err(),
            BRIDGE_NOT_READY
        );
    }
    #[test]
    fn boot_stops_at_every_failed_kernel_write() {
        for failure in 1..=9 {
            let mut calls = 0;
            let result = boot_kernel_with(&|_| true, &mut |_, _, _| {
                calls += 1;
                if calls == failure {
                    Err("write failed".into())
                } else {
                    Ok(String::new())
                }
            });
            assert_eq!(result.unwrap_err(), "write failed");
            assert_eq!(calls, failure);
        }
        let mut calls = 0;
        boot_kernel_with(&|_| false, &mut |_, _, _| {
            calls += 1;
            Ok(String::new())
        })
        .unwrap();
        assert_eq!(calls, 5);
    }
    #[test]
    fn boot_runner_loads_modules_and_sets_required_sysctls() {
        let mut calls = Vec::new();
        boot_kernel_with(&|_| true, &mut |p, a, _| {
            calls.push((p.to_owned(), a.join(" ")));
            Ok(String::new())
        })
        .unwrap();
        assert_eq!(calls[0].1, "br_netfilter");
        assert_eq!(calls[1].1, "nf_conntrack_bridge");
        for setting in [
            "net.bridge.bridge-nf-call-iptables=1",
            "net.bridge.bridge-nf-call-ip6tables=1",
            "net.ipv4.conf.default.forwarding=0",
            "net.ipv4.conf.vegbr-ws.forwarding=0",
            "net.ipv4.conf.vegbr-op.forwarding=0",
            "net.ipv4.conf.vegbr-bot.forwarding=0",
            "net.ipv4.conf.vegbr-ci.forwarding=0",
        ] {
            assert!(
                calls
                    .iter()
                    .any(|(p, a)| p == "/usr/sbin/sysctl" && a == &format!("-w {setting}"))
            );
        }
    }
}

#[cfg(test)]
mod connect_tests {
    use super::*;
    #[test]
    fn boot_refuses_reservation_drift_before_installing_fence() {
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| {
                assert_eq!(name, "t3-addresses");
                Err("T3 Connect reservation drift".into())
            }));
        });
        let mut wrote_fence = false;
        let result = incus_fence_with(
            &mut |_, args, _| {
                if args.contains(&"nft") || args.contains(&"-j") {
                    wrote_fence = true;
                }
                Ok(String::new())
            },
            || Ok(()),
            || panic!("operator evaluated after drift"),
        );
        assert_eq!(result.unwrap_err(), "T3 Connect reservation drift");
        assert!(!wrote_fence);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn connect_rules_round_trip_through_isolated_kernel_when_available() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        // No host firewall changes: all nft operations occur in a fresh user/net namespace.
        if !Command::new("unshare")
            .args(["-Urn", "/usr/bin/nft", "-j", "list", "ruleset"])
            .output()
            .is_ok_and(|v| v.status.success())
        {
            assert_ne!(
                std::env::var("VEG_REQUIRE_NETNS").as_deref(),
                Ok("1"),
                "required isolated nft unavailable"
            );
            writeln!(
                std::io::stderr(),
                "SKIPPED: isolated nft unavailable; bench kernel validation required"
            )
            .unwrap();
            return;
        }
        for sources in [vec![], vec!["10.231.2.3".into()]] {
            let objects = objects_connect(&[], &sources);
            let commands: Vec<_> = objects.iter().map(|o| json!({"add":o})).collect();
            let mut child = Command::new("unshare")
                .args([
                    "-Urn",
                    "/bin/sh",
                    "-ec",
                    "/usr/bin/nft -j -f -\n/usr/bin/nft -j list ruleset",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(json!({"nftables":commands}).to_string().as_bytes())
                .unwrap();
            let result = child.wait_with_output().unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let live: Value = serde_json::from_slice(&result.stdout).unwrap();
            validate_fence(&live, objects.clone(), TABLE).unwrap();
            {
                let fixture = concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../deploy/smokescreen/t3-edge-network-check.py"
                );
                let mut child = Command::new("unshare")
                    .args(["-Urn", "python3", fixture])
                    .arg(std::fs::read_link("/proc/self/ns/net").unwrap())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(
                        json!({"nftables":objects,"revoked":objects_at(&[])})
                            .to_string()
                            .as_bytes(),
                    )
                    .unwrap();
                let result = child.wait_with_output().unwrap();
                eprintln!("{}", String::from_utf8_lossy(&result.stdout));
                assert!(
                    result.status.success(),
                    "{}\n{}",
                    String::from_utf8_lossy(&result.stdout),
                    String::from_utf8_lossy(&result.stderr)
                );
            }
        }
    }
    #[test]
    fn original_bridge_and_fence_still_validate_without_connect() {
        // Literal pre-T51 config, including Incus's routing=false.
        let bridge = json!({"type":"bridge","managed":true,"config":{
            "bridge.driver":"native", "ipv4.address":"10.231.0.1/16", "ipv6.address":"none",
            "ipv4.routing":"false", "ipv6.routing":"false", "ipv4.nat":"false", "ipv6.nat":"false",
            "ipv4.dhcp":"false", "ipv6.dhcp":"false", "ipv4.firewall":"false", "ipv6.firewall":"false", "dns.mode":"none"
        }});
        validate_bridge_config(&bridge).unwrap();
        assert_eq!(bridge["config"], bridge_config());
        let ssh = vec!["10.231.2.3".into()];
        assert_eq!(objects_connect(&ssh, &[]), objects_at(&ssh));
        validate_fence(
            &json!({"nftables":objects_at(&ssh)}),
            objects_connect(&ssh, &[]),
            TABLE,
        )
        .unwrap();
        let forwarding = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(forwarding.path(), "0\n").unwrap();
        check_forwarding(forwarding.path()).unwrap();
        let mut drift = bridge;
        drift["config"]["ipv4.routing"] = json!("true");
        assert!(validate_bridge_config(&drift).is_err());
    }
    #[test]
    fn connect_never_allows_forwarding_or_masquerading() {
        for sources in [vec![], vec!["10.231.2.3".into()]] {
            let objects = objects_connect(&[], &sources);
            for object in &objects {
                let rule = &object["rule"];
                if rule["chain"] == "forward" {
                    assert!(!rule.to_string().contains("accept"));
                }
            }
            assert!(!objects.iter().any(|o| o.to_string().contains("masquerade")));
            let nat: Vec<_> = objects
                .iter()
                .filter(|o| o["rule"]["chain"] == "connect_nat")
                .collect();
            assert_eq!(nat.len(), 2 * sources.len());
            for rule in nat {
                let text = rule.to_string();
                for expected in ["vegbr-ws", "10.231.2.3", "7844", "dnat", "10.231.0.1"] {
                    assert!(text.contains(expected));
                }
            }
        }
    }
    #[test]
    fn connect_exact_rules_and_removal() {
        let addresses = vec!["10.231.2.3".into()];
        let expected = objects_connect(&[], &addresses);
        let live = json!({"nftables":expected});
        assert!(validate_fence(&live, objects_connect(&[], &addresses), TABLE).is_ok());
        assert!(validate_fence(&live, objects_connect(&[], &[]), TABLE).is_err());
        for (from, to) in [
            ("7844", "443"),
            ("tcp", "udp"),
            ("198.41.192.0", "198.41.193.0"),
            ("10.231.2.3", "10.231.2.4"),
        ] {
            let bad: Value = serde_json::from_str(&live.to_string().replace(from, to)).unwrap();
            assert!(validate_fence(&bad, objects_connect(&[], &addresses), TABLE).is_err());
        }
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;
    #[test]
    fn all_eight_combinations_preserve_host_fence_and_transport_exclusions() {
        for bits in 0..8 {
            let policy = crate::workspace_network::Policy {
                other_workspaces: bits & 1 != 0,
                local_network: bits & 2 != 0,
                internet: bits & 4 != 0,
            };
            let mut objects = objects_at(&[]);
            let base = objects.clone();
            network_objects(
                &mut objects,
                "10.231.2.3",
                policy,
                &["192.168.1.2".parse().unwrap()],
            );
            if bits == 0 {
                assert_eq!(objects, base);
            }
            for family in ["inet", "arp"] {
                for chain in ["input", "output"] {
                    let rules = |items: &[Value]| {
                        items
                            .iter()
                            .filter(|o| {
                                o["rule"]["family"] == family && o["rule"]["chain"] == chain
                            })
                            .cloned()
                            .collect::<Vec<_>>()
                    };
                    if family == "inet" && chain == "output" {
                        for extra in rules(&objects).into_iter().filter(|o| !base.contains(o)) {
                            assert!(extra.to_string().contains("related"));
                            assert!(extra.to_string().contains("ip saddr"));
                            assert!(!extra.to_string().contains("tcp"));
                            assert!(!extra.to_string().contains("udp"));
                        }
                    } else {
                        assert_eq!(rules(&objects), rules(&base), "host exceptions widened");
                    }
                }
            }
            for object in objects.iter().filter(|o| !base.contains(o)) {
                let rule = &object["rule"];
                let Some(expr) = rule["expr"].as_array() else {
                    continue;
                };
                if !expr.iter().any(|e| e.get("accept").is_some()) {
                    continue;
                }
                assert!(expr.iter().any(|e| e["match"]["right"] == "10.231.2.3"));
                if expr.iter().any(|e| e["match"]["right"] == "related") {
                    assert!(expr.iter().any(|e| e["match"]["left"]["payload"] == json!({"protocol":"icmp","field":"type"}) && e["match"]["right"] == json!({"set":["destination-unreachable","time-exceeded","parameter-problem"]})));
                }
                if bits == 1 {
                    assert!(expr.iter().any(|e| e["match"]["op"] == "=="
                        && e["match"]["right"]
                            == json!({"range":["10.231.1.0","10.231.254.255"]})));
                }

                assert!(
                    expr.iter()
                        .any(|e| e["match"]["op"] == "!=" && e["match"]["right"] == "192.168.1.2")
                );
                assert!(
                    expr.iter().any(|e| e["match"]["op"] == "!="
                        && e["match"]["right"] == veg_common::egress::HOST)
                );
                for transport in ["tcp", "udp"] {
                    if expr.iter().any(|e| e["match"]["right"] == transport) {
                        assert!(expr.iter().any(|e| e["match"]["op"] == "!="
                            && e["match"]["right"] == json!({"set":CONTROL_PORTS})));
                    }
                }
            }
            assert_eq!(
                objects.iter().any(|o| o["rule"]["chain"] == "network_nat"),
                policy.local_network || policy.internet
            );
            validate_fence(&json!({"nftables":objects}), objects.clone(), TABLE).unwrap();
        }
    }
}

#[test]
fn routed_peer_packets_cross_both_bridge_directions() {
    let mut objects = objects_at(&[]);
    network_objects(
        &mut objects,
        "10.231.2.3",
        crate::workspace_network::Policy {
            other_workspaces: true,
            local_network: false,
            internet: false,
        },
        &["192.168.1.2".parse().unwrap()],
    );
    for (chain, key) in [
        ("prerouting", "ibrname"),
        ("input", "ibrname"),
        ("output", "obrname"),
    ] {
        let rules: Vec<_> = objects
            .iter()
            .filter(|o| {
                o["rule"]["family"] == "bridge"
                    && o["rule"]["chain"] == chain
                    && o.to_string().contains("10.231.2.3")
            })
            .collect();
        assert!(!rules.is_empty());
        for rule in rules {
            assert_eq!(rule["rule"]["expr"][0]["match"]["left"]["meta"]["key"], key);
        }
    }
}

#[test]
fn network_rules_round_trip_through_isolated_kernel_when_available() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    if !Command::new("unshare")
        .args(["-rn", "nft", "-j", "list", "ruleset"])
        .output()
        .is_ok_and(|v| v.status.success())
    {
        assert_ne!(
            std::env::var("VEG_REQUIRE_NETNS").as_deref(),
            Ok("1"),
            "required isolated nft unavailable"
        );
        eprintln!("SKIPPED: isolated nft unavailable");
        return;
    }
    for bits in 0..8 {
        let policy = crate::workspace_network::Policy {
            other_workspaces: bits & 1 != 0,
            local_network: bits & 2 != 0,
            internet: bits & 4 != 0,
        };
        let objects = network_policy(
            "10.231.2.3",
            policy,
            &[
                "10.231.0.1".parse().unwrap(),
                "10.232.0.1".parse().unwrap(),
                "192.168.1.2".parse().unwrap(),
                "93.184.216.34".parse().unwrap(),
            ],
        );
        let objects: Vec<Value> = serde_json::from_value(objects).unwrap();
        let commands: Vec<_> = objects.iter().map(|o| json!({"add":o})).collect();
        let mut child = Command::new("unshare")
            .args(["-rn", "sh", "-ec", "nft -j -f -\nnft -j list ruleset"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(json!({"nftables":commands}).to_string().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "combination {bits}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let live: Value = serde_json::from_slice(&output.stdout).unwrap();
        validate_fence(&live, objects, TABLE)
            .unwrap_or_else(|error| panic!("combination {bits}: {error}"));
    }
}
