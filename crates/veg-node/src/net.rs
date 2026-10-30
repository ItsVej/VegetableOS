//! Workspace bridge fence. Phase 3 adds only broker/proxy exceptions here.
use serde_json::{Value, json};
const TABLE: &str = "veg_workspace";
const BRIDGE: &str = "vegbr-ws";
fn objects() -> Vec<Value> {
    let mut objects = Vec::new();
    for (family, chains) in [
        (
            "bridge",
            vec![
                ("prerouting", vec!["ibrname"]),
                ("input", vec!["ibrname"]),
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
        for (chain, keys) in chains {
            objects.push(json!({"chain":{"family":family,"table":TABLE,"name":chain,"type":"filter","hook":chain,"prio":-300,"policy":"accept"}}));
            let mut matches: Vec<_> = keys
                .into_iter()
                .map(|key| (key, if family == "arp" { "ws-*" } else { BRIDGE }))
                .collect();
            if family == "inet" && chain == "input" {
                // Reserved link-local MACs (notably LLDP) can bypass bridge
                // prerouting AND input, then arrive at inet INPUT on the tap.
                // Pin host_name before start, so this prefix rule exists before
                // any untrusted vCPU runs; no tap-discovery/install race.
                matches.push(("iifname", "ws-*"));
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
fn validate(live: &Value) -> Result<(), String> {
    let expected = objects();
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
            != Some(TABLE)
        {
            continue;
        }
        fields.remove("handle");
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
                        return Err("invalid workspace drop counter; refusing".into());
                    }
                    *counter = json!({"packets":0,"bytes":0});
                }
            }
        }
        actual.push(object);
    }
    if actual.len() != expected.len() || expected.iter().any(|e| !actual.contains(e)) {
        return Err("workspace deny-all nftables fence missing or changed; refusing".into());
    }
    Ok(())
}
fn bridge_config() -> Value {
    json!({"bridge.driver":"native", "ipv4.address":"none", "ipv6.address":"none",
        "ipv4.nat":"false", "ipv6.nat":"false", "ipv4.dhcp":"false", "ipv6.dhcp":"false",
        "ipv4.firewall":"false", "ipv6.firewall":"false", "dns.mode":"none"})
}
fn check_bridge() -> Result<(), String> {
    let bridge = crate::incus::api("GET", "/networks/vegbr-ws", None, false)?
        .ok_or("workspace bridge missing")?;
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
    let addresses: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/ip",
        &["-json", "address", "show", "dev", BRIDGE],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    if !addresses
        .as_array()
        .is_some_and(|a| a.len() == 1 && a[0]["addr_info"].as_array().is_some_and(Vec::is_empty))
    {
        return Err("workspace bridge has a host IP address; refusing".into());
    }
    Ok(())
}
fn bridge_filtering() -> Result<(), String> {
    for setting in ["bridge-nf-call-iptables", "bridge-nf-call-ip6tables"] {
        let value = std::fs::read_to_string(format!("/proc/sys/net/bridge/{setting}"))
            .map_err(|e| format!("bridge netfilter {setting}: {e}"))?;
        if value.trim() != "1" {
            return Err(format!(
                "bridge netfilter {setting} must be 1 for Incus spoofing filters"
            ));
        }
    }
    Ok(())
}
pub fn check() -> Result<(), String> {
    bridge_filtering()?;
    check_bridge()?;
    let rules = crate::workspace::command("/usr/sbin/nft", &["-j", "list", "ruleset"], None)?;
    validate(&serde_json::from_str(&rules).map_err(|e| e.to_string())?)
}
pub fn ensure() -> Result<(), String> {
    // Incus requires bridge netfilter for the per-NIC IPv4/IPv6 spoofing guard.
    // This runs on the node, never in the CLI or on the development bench.
    crate::workspace::command("/usr/sbin/modprobe", &["br_netfilter"], None)?;
    bridge_filtering()?;
    // Atomic replacement touches ONLY our three tables. Reserved-MAC ARP can
    // bypass bridge hooks too; ARP INPUT must fence tap protocol delivery.
    // No ARP forwarding hook exists; ordinary L2 forwarding uses the bridge.
    let mut commands = Vec::new();
    for family in ["bridge", "inet", "arp"] {
        commands.push(json!({"add":{"table":{"family":family,"name":TABLE}}}));
        commands.push(json!({"delete":{"table":{"family":family,"name":TABLE}}}));
    }
    commands.extend(objects().into_iter().map(|o| json!({"add":o})));
    crate::workspace::command(
        "/usr/sbin/nft",
        &["-j", "-f", "-"],
        Some(&json!({"nftables":commands}).to_string()),
    )?;
    if crate::incus::api("GET", "/networks/vegbr-ws", None, true)?.is_none() {
        crate::incus::api(
            "POST",
            "/networks",
            Some(&json!({"name":BRIDGE,"type":"bridge","config":bridge_config()})),
            false,
        )?;
    }
    check()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deny_all_covers_host_peer_and_routed_frames_in_both_directions() {
        let rules = objects();
        for (family, hook, key) in [
            ("bridge", "prerouting", "ibrname"),
            ("bridge", "input", "ibrname"),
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
        let mut weakened = live.clone();
        weakened["nftables"].as_array_mut().unwrap().pop();
        assert!(validate(&weakened).is_err());
        let mut counted = live.clone();
        for rule in counted["nftables"].as_array_mut().unwrap() {
            if rule.get("rule").is_some() {
                rule["rule"]["expr"][1]["counter"] = json!({"packets":42,"bytes":2048});
            }
        }
        assert!(validate(&counted).is_ok());
        let counter_rule = counted["nftables"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r.get("rule").is_some())
            .unwrap();
        counter_rule["rule"]["expr"][1]["counter"]["packets"] = json!(-1);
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
