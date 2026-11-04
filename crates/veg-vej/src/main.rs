//! Offline labelling and independent host journal collector.
use std::path::Path;
fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    match args
        .iter()
        .skip(1)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["init-key"] => veg_vej::key_at(Path::new(veg_vej::KEY))
            .map(|_| ())
            .ok_or("key initialization failed".into()),
        ["serve"] => veg_vej::serve(
            Path::new("/var/lib/vegetableos-vej"),
            Path::new(veg_vej::ipc::SOCKET),
            std::fs::read_to_string("/etc/passwd")
                .map_err(|e| e.to_string())?
                .lines()
                .find_map(|line| {
                    let fields: Vec<_> = line.split(':').collect();
                    (fields.first() == Some(&"veg-hub"))
                        .then(|| fields.get(2)?.parse::<u32>().ok())
                        .flatten()
                })
                .ok_or("veg-hub uid unavailable")?,
        ),
        _ => Err("usage: veg-vej init-key | serve".into()),
    }
}
fn main() {
    if let Err(e) = veg_common::termination::install() {
        eprintln!("signal handler: {e}");
        std::process::exit(1);
    }
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
