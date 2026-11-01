//! Live clients remain gated on this synthetic, credential-free drill.
use std::process::Command;

pub fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return super::super::devvm::containment2_test();
    }
    if args == ["--node-fixture"] {
        // Bench convenience only. On an appliance copy the SHA-256-checked
        // shell/Python scripts and run sudo bash containment-2.sh --node-fixture.
        // No repository, cargo or toolchain belongs on the appliance.
        return super::execute(
            Command::new("bash")
                .arg(super::super::image::workspace_root().join("xtask/itest/containment-2.sh")),
        );
    }
    Err("usage (bench): cargo xtask itest containment-2; disposable node: sudo bash containment-2.sh --node-fixture".into())
}
