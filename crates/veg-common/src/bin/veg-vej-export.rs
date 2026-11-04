//! Root-only journal exporter; no scoring dependencies or guest interface.
fn main() {
    if let Err(e) = veg_common::termination::install() {
        eprintln!("signal handler: {e}");
        std::process::exit(1);
    }
    let args: Vec<_> = std::env::args().collect();
    let prepare = args.get(1).is_some_and(|s| s == "prepare");
    let instance = args.get(if prepare { 2 } else { 1 }).map(String::as_str);
    let source = match instance {
        Some("node") => veg_common::ledger::DEFAULT_PATH,
        Some("broker") => "/var/lib/vegetableos/broker/ledger.sqlite",
        _ => {
            eprintln!("expected [prepare] node or broker");
            std::process::exit(1);
        }
    };
    let result = if prepare {
        veg_common::ledger::spool::prepare_sidecars(std::path::Path::new(source))
    } else {
        veg_common::ledger::spool::export(
            std::path::Path::new(source),
            &std::path::PathBuf::from("/var/lib/vegetableos-vej-spool")
                .join(instance.unwrap_or_default()),
        )
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
