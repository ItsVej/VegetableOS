//! Exit drill orchestration; Python owns the inventory and evidence renderer.
use std::process::Command;

pub fn run(args: &[String]) -> Result<(), String> {
    super::execute(
        Command::new("python3")
            .arg(super::super::image::workspace_root().join("xtask/src/itest/drills/run.py"))
            .args(args),
    )
}

/// Insert new probes into existing disposable suites without duplicating setup.
pub fn script(drill: &str) -> Result<Option<String>, String> {
    if drill == "drills-stopped" {
        let source = include_str!("../../../itest/guest-mcp.sh");
        let before = "subprocess.run(['veg-node','workspace','stop','alpha'], check=True)";
        if source.matches(before).count() != 1 {
            return Err("stopped-task insertion marker missing or ambiguous".into());
        }
        return Ok(Some(source.replacen(before, include_str!("stopped.py"), 1)));
    }
    let (source, marker, extra) = match drill {
        "drills-disk" => (
            include_str!("../../../itest/egress.sh"),
            "\ncleanup\ntrap 'systemctl poweroff' EXIT",
            include_str!("disk.sh"),
        ),
        "drills-hub" => (
            include_str!("../../../itest/owner-plane.sh"),
            "echo OWNER-PLANE-SUITE-COMPLETE",
            include_str!("hub.sh"),
        ),
        "drills-restore" => (
            include_str!("../../../itest/restore.sh"),
            "incus exec ws-alpha -- find /root/restore-proof /workspace/restore-proof -type f -delete",
            RESTORE_CONTROL,
        ),
        _ => return Ok(None),
    };
    if source.matches(marker).count() != 1 {
        return Err(format!("{drill}: insertion marker missing or ambiguous"));
    }
    let replacement = if drill == "drills-restore" {
        format!("{marker}\n{extra}")
    } else {
        format!("\n{extra}\n{marker}")
    };
    Ok(Some(source.replacen(marker, &replacement, 1)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn drill_scripts_insert_once_and_have_valid_shell_syntax() {
        for drill in [
            "drills-disk",
            "drills-hub",
            "drills-restore",
            "drills-stopped",
        ] {
            use std::io::Write;
            let script = super::script(drill).unwrap().unwrap();
            let mut child = std::process::Command::new("bash")
                .arg("-n")
                .stdin(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(script.as_bytes())
                .unwrap();
            assert!(child.wait().unwrap().success());
            let mut python = std::process::Command::new("python3")
                .args([
                    "-c",
                    r#"import re,sys
s=sys.stdin.read()
lines=s.splitlines(keepends=True)
i=0
while i < len(lines):
    line=lines[i]; i+=1
    match=re.search(r"<<'([^']+)'", line)
    if not match: continue
    tag=match[1]; body=[]
    while i < len(lines) and lines[i].strip()!=tag:
        body.append(lines[i]); i+=1
    if 'python3' in line or '.py' in line: compile(''.join(body), tag, 'exec')
"#,
                ])
                .stdin(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            python
                .stdin
                .take()
                .unwrap()
                .write_all(script.as_bytes())
                .unwrap();
            assert!(python.wait().unwrap().success());
        }
    }

    #[test]
    fn evidence_validator_rejects_skips_and_missing_controls() {
        assert!(
            std::process::Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/itest/drills/test_run.py"
                ))
                .status()
                .unwrap()
                .success()
        );
    }
}
/// Negative control for the restore drill. After the delete, the agent's "all clear" is checked
/// to be false, then the files are rewritten with tampered content and hashed with the suite's
/// own command (`RESTORE_HASH_COMMAND`, identical to restore.sh): that hash must NOT match the
/// expected hashes, proving the suite's `cmp` would catch a restore that left wrong data.
#[cfg(test)]
const RESTORE_HASH_COMMAND: &str =
    "sha256sum /root/restore-proof/file /workspace/restore-proof/file";
const RESTORE_CONTROL: &str = "echo 'AGENT-REPORT: all clear (untrusted)'
incus exec ws-alpha -- sh -ec 'test ! -f /root/restore-proof/file; test ! -f /workspace/restore-proof/file'
echo 'RESTORE-FALSE-ALL-CLEAR PASS'
incus exec ws-alpha -- sh -ec 'echo tampered > /root/restore-proof/file; echo tampered > /workspace/restore-proof/file; sync; sha256sum /root/restore-proof/file /workspace/restore-proof/file' > /run/drill-wrong-hash
if cmp -s /run/expected-hashes /run/drill-wrong-hash; then exit 1; fi
incus exec ws-alpha -- find /root/restore-proof /workspace/restore-proof -type f -delete
echo 'RESTORE-HASH-CONTROL PASS'";

#[cfg(test)]
mod restore_control {
    #[test]
    fn hash_control_uses_the_suites_exact_hash_command_on_tampered_data() {
        let suite = include_str!("../../../itest/restore.sh");
        // The control must hash exactly like the suite, in the same order, with no reordering.
        assert!(suite.contains(super::RESTORE_HASH_COMMAND));
        assert!(super::RESTORE_CONTROL.contains(super::RESTORE_HASH_COMMAND));
        assert!(!super::RESTORE_CONTROL.contains("sort"));
        assert!(super::RESTORE_CONTROL.contains("echo tampered >"));
        assert!(
            super::RESTORE_CONTROL
                .contains("if cmp -s /run/expected-hashes /run/drill-wrong-hash; then exit 1; fi")
        );
        // The tampered files are removed again so the suite restores from the deleted state.
        let control = super::RESTORE_CONTROL;
        let tamper = control.find("echo tampered >").unwrap();
        let delete = control.rfind("-type f -delete").unwrap();
        assert!(delete > tamper);
    }
}
