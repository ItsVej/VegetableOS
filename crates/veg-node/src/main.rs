//! Node bootstrap and (in later tasks) workspace management.
mod admission;
mod incus;
mod init;
mod pool;

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = if args.first().is_some_and(|s| s == "pool") {
        pool::run(&args[1..])
    } else {
        init::run(&args)
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("veg-node: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
