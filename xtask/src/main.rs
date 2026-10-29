//! Repository automation entrypoint: `cargo xtask <command>`.

mod image;
mod iso;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            println!(
                "usage: cargo xtask <command>\n\n  image [--tag <tag>]  Build and lint the bootc image (default: veg:dev)\n  iso [--image <image>] [--out <directory>]  Build the generic installer ISO"
            );
            ExitCode::SUCCESS
        }
        Some(command @ ("image" | "iso")) => match if command == "image" {
            image::run(&args[1..])
        } else {
            iso::run(&args[1..])
        } {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("xtask: {error}");
                ExitCode::FAILURE
            }
        },
        Some(other) => {
            eprintln!("xtask: unknown command `{other}`");
            ExitCode::FAILURE
        }
    }
}
