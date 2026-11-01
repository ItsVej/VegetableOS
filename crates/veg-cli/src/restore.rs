//! Root-local restore delegator; the node verifies owner assertions.
use std::os::unix::process::CommandExt;
pub fn run(args: &[String]) -> Result<(), String> {
    if !matches!(args, [_,_,flag,_] if flag == "--approval")
        && !matches!(args, [_,_,flag] if flag == "--break-glass" || flag == "--prepare")
    {
        return Err("usage: veg restore <project> <snapshot> --prepare|--approval <file>|--break-glass (run as root on the node)".into());
    }
    let error = std::process::Command::new("/usr/bin/veg-node")
        .args(["workspace", "restore"])
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin")
        .env("LC_ALL", "C")
        .exec();
    println!("{}", veg_common::RESTORE_SCOPE);
    Err(error.to_string() + "; /usr/bin/veg-node must be installed on the node")
}
