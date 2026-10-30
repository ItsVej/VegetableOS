//! CLI-only restore until node-verified owner assertions arrive in P4.
use std::os::unix::process::CommandExt;
pub fn run(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err("usage: veg restore <project> <snapshot> (run as root on the node)".into());
    }
    let error = std::process::Command::new("/usr/bin/veg-node")
        .args(["workspace", "restore"])
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin")
        .env("LC_ALL", "C")
        .exec();
    println!("{}", veg_common::RESTORE_SCOPE);
    Err(error.to_string()
        + "; veg restore is a Phase 2 node-local delegator: /usr/bin/veg-node must be installed; owner passkey gating arrives in Phase 4")
}
