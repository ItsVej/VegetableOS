//! The veg command-line interface.
mod cloudflare;
mod download;
mod fat;
mod instructions;
mod iso;
mod lost_passkey;
mod machine;
mod owner;
mod recover;
mod restore;
mod update;
mod workspace;
mod workspace_runtime;

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args == ["--version"] {
        println!("{}", veg_common::banner("veg"));
    } else if args == ["--licenses"] {
        println!(
            "TLS root certificate data (webpki-roots):\n{}",
            include_str!("../../../docs/licenses/webpki-roots.txt")
        );
    } else if args.first().map(String::as_str) == Some("update") {
        if let Err(e) = update::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("cloudflare") {
        // Cloudflare setup renders its own diagnostics and closes the wizard frame.
        if cloudflare::run(&args[1..]).is_err() {
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("recover") {
        if let Err(e) = recover::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("machine") {
        if let Err(e) = machine::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("restore") {
        if let Err(e) = restore::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("workspace") {
        if let Err(e) = workspace::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("owner") {
        if let Err(e) = owner::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else if args.first().map(String::as_str) == Some("iso") {
        if let Err(e) = iso::run(&args[1..]) {
            eprintln!("veg: {e}");
            std::process::exit(1);
        }
    } else {
        eprintln!("{}", iso::USAGE);
        std::process::exit(1);
    }
}
