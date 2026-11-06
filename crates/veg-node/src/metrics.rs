//! Local node entry point: no listener is exposed to guests.
use serde_json::{Value, json};
fn counter(state: &Value, pointer: &str) -> Result<u64, String> {
    state
        .pointer(pointer)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing Incus counter {pointer}"))
}
fn usage(state: &Value) -> Result<Value, String> {
    let sum = |field: &str, pointer: &str| -> Result<u64, String> {
        state[field]
            .as_object()
            .ok_or("missing Incus resources")?
            .values()
            .try_fold(0u64, |n, v| {
                n.checked_add(counter(v, pointer)?)
                    .ok_or_else(|| "counter overflow".into())
            })
    };
    Ok(
        json!({"cpu_nanoseconds":counter(state,"/cpu/usage")?,"memory_bytes":counter(state,"/memory/usage")?,"disk_bytes":sum("disk","/usage")?,"network_received_bytes":sum("network","/counters/bytes_received")?,"network_sent_bytes":sum("network","/counters/bytes_sent")?}),
    )
}
pub fn run(args: &[String]) -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("node tenant operations require root".into());
    }
    let value = dispatch(&args.join(" "))?;
    println!("{value}");
    Ok(())
}
fn parse(request: &str) -> Result<(&str, Option<&str>), String> {
    if request == "identity" {
        return Ok(("identity", None));
    }
    let (action, workspace) = request.split_once(' ').ok_or("invalid tenant verb")?;
    if !matches!(action, "metrics" | "checkpoint") {
        return Err("invalid tenant verb".into());
    }
    crate::workspace::validate_name(workspace)?;
    Ok((action, Some(workspace)))
}
fn dispatch(request: &str) -> Result<Value, String> {
    if let Some(body) = request.strip_prefix("workspace-run ") {
        let (source, body) = body.split_once(' ').ok_or("source required")?;
        return crate::workspace_access::run(
            source,
            &serde_json::from_str(body).map_err(|e| e.to_string())?,
        );
    }
    if let Some(source) = request.strip_prefix("workspace-peers ") {
        return crate::workspace_access::peers(source);
    }
    let (action, workspace) = parse(request)?;
    if action == "identity" {
        let path = std::path::Path::new("/var/lib/vegetableos/tls/local.json");
        let node = match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::env::var("VEG_TENANT_DEV_NODE").map_err(|_| "node unenrolled")?
            }
            _ => crate::approve::node_identity(path)?,
        };
        if !veg_common::validation::valid_team(&node) {
            return Err("invalid node identity".into());
        }
        return Ok(json!({"node_id":node}));
    }
    let workspace = workspace.ok_or("workspace required")?;
    match action {
        "metrics" => {
            crate::workspace::checked_instance(workspace)?;
            let state = crate::incus::api(
                "GET",
                &format!("{}/state", crate::workspace::instance_path(workspace)),
                None,
                false,
            )?
            .ok_or("missing state")?;
            usage(&state)
        }
        "checkpoint" => {
            // Reuse the workspace lock and snapshot recovery guards.
            crate::workspace::run(&["tenant-checkpoint".into(), workspace.into()])?;
            crate::snapshot::latest_tenant(workspace)
        }
        _ => Err("unsupported tenant operation".into()),
    }
}
pub fn serve() -> Result<(), String> {
    use std::io::{Read, Write};
    let fd = rustix::io::dup(std::io::stdin()).map_err(|e| e.to_string())?;
    let mut socket = std::os::unix::net::UnixStream::from(fd);
    let cred = rustix::net::sockopt::socket_peercred(&socket).map_err(|e| e.to_string())?;
    if cred.uid.as_raw() != 0 {
        return Err("tenant socket requires broker uid 0".into());
    }
    socket
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let mut bytes = Vec::new();
        (&mut socket)
            .take(4097)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 4096 {
            return Err("tenant request too large".into());
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| "invalid tenant request")?;
        dispatch(text.strip_suffix('\n').ok_or("newline required")?)
    })();
    let value = result.unwrap_or_else(|_| json!({"error":"node request refused"}));
    writeln!(socket, "{value}").map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    #[test]
    fn fixed_verbs_refuse_extra_arguments_and_paths() {
        assert!(super::parse("identity").is_ok());
        for request in [
            "identity alpha",
            "metrics alpha beta",
            "metrics ../alpha",
            "checkpoint alpha\n",
            "restore alpha",
            "metrics ",
        ] {
            assert!(super::parse(request).is_err(), "{request}");
        }
        assert!(super::parse("checkpoint alpha").is_ok());
    }
    #[test]
    fn projects_only_usage_without_host_or_instance_metadata() {
        let s = serde_json::json!({"cpu":{"usage":12},"memory":{"usage":34},"disk":{"root":{"usage":56}},"network":{"eth0":{"counters":{"bytes_received":78,"bytes_sent":90}}},"pid":999});
        let v = super::usage(&s).unwrap();
        assert_eq!(v["cpu_nanoseconds"], 12);
        assert_eq!(v["disk_bytes"], 56);
        assert_eq!(v.as_object().unwrap().len(), 5);
        assert!(super::usage(&serde_json::json!({})).is_err());
    }
}
