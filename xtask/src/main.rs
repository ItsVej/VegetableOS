//! Repository automation entrypoint: `cargo xtask <command>`.

mod devvm;
mod image;
mod iso;
mod itest;
mod release;
mod template;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            println!(
                "usage: cargo xtask <command>\n\n  release keygen|cli|gate|manifest|sign|verify|publish  Owner-side signed releases\n  image [--tag <tag>]  Build and lint the bootc image (default: veg:dev)\n  iso [--image <image>] [--out <directory>]  Build the generic installer ISO\n  devvm up|down|status|ssh  Manage the local Docker/KVM bench\n  template [--manifest-only]  Build the pinned Ubuntu workspace VM\n  itest installer|smoke|pool|template|workspace|worktree|restore    Run explicit integration tests"
            );
            ExitCode::SUCCESS
        }
        Some(command @ ("image" | "iso" | "devvm" | "itest" | "template" | "release")) => {
            match match command {
                "release" => release::run(&args[1..]),
                "image" => image::run(&args[1..]),
                "iso" => iso::run(&args[1..]),
                "devvm" => devvm::run(&args[1..]),
                "template" => template::run(&args[1..]),
                _ => itest::run(&args[1..]),
            } {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("xtask: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(other) => {
            eprintln!("xtask: unknown command `{other}`");
            ExitCode::FAILURE
        }
    }
}
