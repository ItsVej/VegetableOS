//! Local node operations use the fixed installed binary, never PATH or a shell.
use std::os::unix::process::CommandExt;
pub fn run(args: &[String]) -> Result<(), String> {
    if !matches!(args, [action,_] if matches!(action.as_str(), "create"|"start"|"stop"|"delete")) {
        return Err(
            "usage: veg workspace create|start|stop|delete <project> (run as root on the node)"
                .into(),
        );
    }
    Err(std::process::Command::new("/usr/bin/veg-node")
        .arg("workspace")
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin")
        .env("LC_ALL", "C")
        .exec()
        .to_string()
        + "; veg workspace is a Phase 2 node-local delegator: /usr/bin/veg-node must be installed (owner-side hub API arrives in Phase 4)")
}
