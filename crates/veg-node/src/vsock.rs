//! Attribute `AF_VSOCK` listeners to systemd's actual Incus `MainPID`, not a port/name.
fn classify(listeners: &str, incus_pid: u32) -> Result<(), String> {
    if incus_pid == 0 {
        return Err("cannot identify Incus MainPID".into());
    }
    for line in listeners.lines().filter(|line| !line.trim().is_empty()) {
        let columns = line.split_whitespace().collect::<Vec<_>>();
        let listening = matches!(columns.as_slice(), ["LISTEN", ..] | ["v_str", "LISTEN", ..]);
        if !listening || !line.contains("users:((") || !line.contains("pid=") {
            return Err("AF_VSOCK listener could not be attributed; refusing workspace".into());
        }
        for owner in line.split("pid=").skip(1) {
            let pid = owner.split(',').next().and_then(|p| p.parse::<u32>().ok());
            if pid != Some(incus_pid) {
                return Err("non-Incus AF_VSOCK listener; refusing workspace".into());
            }
        }
    }
    Ok(())
}

fn diagnostic_visible(visible: bool) -> Result<(), String> {
    if !visible {
        return Err("AF_VSOCK diagnostics unavailable; refusing workspace".into());
    }
    Ok(())
}

pub fn check() -> Result<(), String> {
    let pid = crate::workspace::command(
        "/usr/bin/systemctl",
        &["show", "--value", "--property=MainPID", "incus.service"],
        None,
    )?;
    let pid: u32 = pid.trim().parse().map_err(|_| "invalid Incus MainPID")?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .map_err(|e| format!("Incus process identity: {e}"))?;
    if exe.file_name().is_none_or(|n| n != "incusd") {
        return Err("Incus MainPID is not incusd".into());
    }
    // ss uses NETLINK_SOCK_DIAG (vsock_diag); errors and missing owner info fail
    // closed. Root sees all owners. No port-number exemptions or comm-name trust.
    let listeners = crate::workspace::command(
        "/usr/bin/ss",
        &["--vsock", "--listen", "--processes", "--no-header"],
        None,
    )?;
    diagnostic_visible(std::path::Path::new("/sys/module/vsock_diag").is_dir())?;
    classify(&listeners, pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_actual_incus_process_may_listen() {
        assert!(diagnostic_visible(false).is_err());
        assert!(diagnostic_visible(true).is_ok());
        assert!(classify("", 123).is_ok());
        assert!(
            classify(
                "v_str LISTEN 0 0 2:59167 *:* users:((\"incusd\",pid=123,fd=23))",
                123
            )
            .is_ok()
        );
        assert!(
            classify(
                "LISTEN 0 4096 *:8443 *:* users:((\"incusd\",pid=123,fd=7))",
                123
            )
            .is_ok()
        );
        for line in [
            "LISTEN 0 4096 *:22 *:* users:((\"sshd\",pid=456,fd=3))",
            "LISTEN 0 4096 *:22 *:* users:((\"incusd\",pid=456,fd=3))",
            "LISTEN 0 4096 *:22 *:*",
            "LISTEN 0 4096 *:22 *:* users:((\"incusd\",pid=123,fd=3),(\"evil\",pid=456,fd=4))",
            "garbage",
            "LISTEN users:((pid=,fd=3))",
        ] {
            assert!(classify(line, 123).is_err(), "{line}");
        }
        assert!(classify("", 0).is_err());
    }
}
