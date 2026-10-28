//! Node bootstrap and (in later tasks) workspace management.
mod init;

fn main() -> std::process::ExitCode {
    match init::run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("veg-node: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
