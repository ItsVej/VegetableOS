//! Host publisher entrypoint. No owner approval endpoint exists in Phase 3.
use std::os::{fd::AsFd, unix::fs::MetadataExt};
use std::{
    fs, io,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
};
use veg_publisher::{Binding, Config};
fn relay(input: &mut impl io::Read, output: &mut impl io::Write) -> io::Result<()> {
    let mut buffer = [0u8; 8192];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        output.write_all(&buffer[..n])?;
        output.flush()?;
    }
}
fn configuration_file(path: &Path, serve: bool) -> Result<(), String> {
    if serve {
        let m = fs::symlink_metadata(path).map_err(|_| "missing config")?;
        if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("insecure config".into());
        }
        for ancestor in path.ancestors().skip(1) {
            let m = fs::symlink_metadata(ancestor).map_err(|_| "config ancestor")?;
            if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
                return Err("insecure config ancestor".into());
            }
        }
    } else {
        veg_publisher::private_file(path)?;
    }
    Ok(())
}
fn initialize(path: &str) -> Result<(), String> {
    configuration_file(Path::new(path), true)?;
    let c: Config = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|_| "invalid config")?;
    veg_publisher::production_destination(&c)?;
    veg_publisher::receiver_workspace(&c.workspace)?;
    let state = std::path::PathBuf::from(format!(
        "/var/lib/private/vegetableos-publisher-{}",
        c.workspace
    ));
    if c.staging
        != Path::new(&format!(
            "/var/lib/vegetableos-publisher-{}/staging.git",
            c.workspace
        ))
        || c.ledger != state.join("ledger/events.sqlite")
    {
        return Err("receiver namespace path drift".into());
    }
    let parent = state.as_path();
    // A dedicated persistent filesystem is the capacity quota. Refuse the host root
    // filesystem and unbounded state; no guessed DynamicUser numeric ownership.
    let output = std::process::Command::new("/usr/bin/findmnt")
        .args([
            "--json",
            "--bytes",
            "--output",
            "SIZE,FSTYPE,MAJ:MIN",
            "--mountpoint",
        ])
        .arg(parent)
        .output()
        .map_err(|_| "quota query failed")?;
    if !output.status.success() {
        return Err("quota query failed".into());
    }
    let expected = c
        .storage_device
        .as_ref()
        .map(|device| {
            if device
                != &Path::new("/dev/veg-workspaces").join(format!("veg-publisher-{}", c.workspace))
            {
                return Err("receiver device path drift".into());
            }
            veg_publisher::provision::block_device_number(device)
        })
        .transpose()?;
    veg_publisher::provision::validate_capacity(&output.stdout, expected.as_deref())?;
    veg_publisher::provision::initialize_staging(&state.join("staging.git"))?;
    let owner = fs::metadata(parent).map_err(|e| e.to_string())?;
    veg_common::ledger::Ledger::open_owned(&c.ledger, (owner.uid(), owner.gid()))?;
    Ok(())
}
fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if let [_, action, socket] = args.as_slice()
        && action == "connect"
    {
        let mut stream = UnixStream::connect(socket).map_err(|e| e.to_string())?;
        let mut write = stream.try_clone().map_err(|e| e.to_string())?;
        let mut input = fs::File::from(
            io::stdin()
                .as_fd()
                .try_clone_to_owned()
                .map_err(|e| e.to_string())?,
        );
        std::thread::spawn(move || {
            let _ = relay(&mut input, &mut write);
            let _ = write.shutdown(std::net::Shutdown::Write);
        });
        relay(
            &mut stream,
            &mut fs::File::from(
                io::stdout()
                    .as_fd()
                    .try_clone_to_owned()
                    .map_err(|e| e.to_string())?,
            ),
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    if let [_, action, path] = args.as_slice()
        && action == "initialize"
    {
        initialize(path)?;
        return Ok(());
    }
    if args.get(1).is_some_and(|a| a == "publish") && !rustix::process::geteuid().is_root() {
        return Err("publisher requires root".into());
    }
    if args.len() != 4 {
        return Err(
            "usage: veg-publisher serve CONFIG SOCKET | publish CONFIG BINDING; connect SOCKET"
                .into(),
        );
    }
    configuration_file(Path::new(&args[2]), args[1] == "serve")?;
    let c: Config = serde_json::from_slice(&fs::read(&args[2]).map_err(|e| e.to_string())?)
        .map_err(|_| "invalid publisher config")?;
    if args[1] == "publish" {
        veg_publisher::private_file(&c.key)?;
        veg_publisher::publication_repository(&c.publish_repo)?;
    }
    veg_publisher::production_destination(&c)?;
    let m = fs::symlink_metadata(&c.staging)
        .map_err(|_| "provision a private bare staging repo first")?;
    if !m.is_dir()
        || (args[1] != "publish" && m.uid() != rustix::process::geteuid().as_raw())
        || m.mode() & 0o777 != 0o700
    {
        return Err("staging must be process-owned 0700".into());
    }
    if args[1] == "serve" {
        veg_publisher::receiver_workspace(&c.workspace)?;
        let m = fs::symlink_metadata(c.staging.join("config")).map_err(|_| "staging config")?;
        if !m.is_file() || m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o077 != 0 {
            return Err("insecure staging config".into());
        }
        configuration_file(&c.receive_hooks.join("update"), true)?;
    }
    let owner = fs::metadata(&c.staging).map_err(|_| "staging owner")?;
    let mut ledger = if args[1] == "publish" {
        veg_common::ledger::Ledger::open(&c.ledger)?
    } else {
        veg_common::ledger::Ledger::open_owned(&c.ledger, (owner.uid(), owner.gid()))?
    };
    match args[1].as_str() {
        "publish" => {
            let b: Binding =
                serde_json::from_slice(&fs::read(&args[3]).map_err(|_| "binding read failed")?)
                    .map_err(|_| "invalid binding")?;
            veg_publisher::publish(&c, &mut ledger, &b)
        }
        "serve" => {
            let socket = Path::new(&args[3]);
            let parent = socket.parent().ok_or("socket parent")?;
            let m = fs::symlink_metadata(parent).map_err(|_| "provision socket directory")?;
            if !m.is_dir()
                || (args[1] != "publish" && m.uid() != rustix::process::geteuid().as_raw())
                || m.mode() & 0o777 != 0o700
            {
                return Err("socket directory must be process-owned private".into());
            }
            let listener=UnixListener::bind(socket).map_err(|_|"socket bind failed; remove stale socket only after confirming service is stopped")?;
            fs::set_permissions(socket, fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
            veg_publisher::serve(&c, &mut ledger, &listener)
        }
        _ => Err("unknown publisher command".into()),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("publisher: {e}");
        std::process::exit(1);
    }
}
