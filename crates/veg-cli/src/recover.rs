//! Bring back a hub whose disk died, from the locked copy that every other machine keeps.
use crate::{
    iso,
    owner::{SshTransport, SystemSshTransport},
    workspace::{classify_ssh_error, default_ssh_config, hub_alias},
};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
};
use veg_common::{
    install_config::{SerialTarget, Target, fleet::JoinCredential},
    recovery,
};
use zeroize::Zeroizing;

const USAGE: &str = "usage: veg recover code [--config <ssh config>]
       veg recover stick --from <copy | user@machine> [--iso <installer>] (--out <personal> | --device <disk> [--erase ERASE]) [--wipe-disk <serial>]

  code   Give your hub a new recovery code. Copies made from then on open with that code only.
  stick  Make an install stick that turns any machine into your old hub again. It downloads the
         newest installer and asks for the recovery code. The copy comes from another machine in the fleet, or from Canopy.";
/// Other machines that need a reinstall can join from the same stick for a week.
const JOIN_SECONDS: u64 = 7 * 86400;

pub fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("code") => code(&SystemSshTransport, &args[1..]),
        Some("stick") => stick(&args[1..]),
        _ => Err(USAGE.into()),
    }
}
/// What to tell the owner about a code, the only time it is shown.
pub(crate) fn keep(code: &str) -> String {
    format!(
        "Your recovery code: {code}\nWrite it down and keep it away from the hub. If the hub's disk dies, it brings your fleet back. It is shown once."
    )
}
fn code(transport: &impl SshTransport, args: &[String]) -> Result<(), String> {
    let config = match args {
        [] => None,
        [flag, path] if flag == "--config" => Some(PathBuf::from(path)),
        _ => return Err(USAGE.into()),
    };
    let config = default_ssh_config(config)?;
    let text = std::fs::read_to_string(&config)
        .map_err(|e| format!("cannot read {}: {e}", config.display()))?;
    let hub = hub_alias(&text)?;
    transport.preflight(&config, hub)?;
    let code = recovery::code()?;
    // First, so that losing the connection cannot leave a code in use that nobody has seen.
    println!("{}", keep(&code));
    let output = transport.execute(
        &config,
        hub,
        &[
            "/usr/bin/sudo",
            "-n",
            "/usr/bin/veg-node",
            "recovery-key",
            &recovery::public(&code)?,
        ],
        None,
    )?;
    if !output.status.success() {
        return Err(format!(
            "{}\nThis code may not be in use. Run the command again for another one.",
            classify_ssh_error(output.status, &output.stderr, "save the recovery key")
        ));
    }
    println!(
        "The hub makes its first copy with it within a few minutes. Canopy's Safety page shows which machines keep one."
    );
    Ok(())
}
/// A file, or the copy that a machine in the fleet keeps.
fn fetch(from: &str) -> Result<Vec<u8>, String> {
    if Path::new(from).is_file() {
        return std::fs::read(from).map_err(|e| format!("cannot read {from}: {e}"));
    }
    if from.starts_with('-') || from.contains('/') || from.chars().any(char::is_whitespace) {
        return Err(format!("{from} is not a file"));
    }
    let output = std::process::Command::new("ssh")
        .args(identity(from))
        .args([
            from,
            "sudo",
            "-n",
            "cat",
            "/var/lib/vegetableos/recovery-copy",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run ssh: {e}"))?;
    if output.status.code() == Some(255) {
        // Its reason is already on the screen. The machine may well have a copy.
        return Err(format!(
            "cannot sign in to {from}. With sudo, ssh does not use your own keys: write to a file with --out instead, or save the copy to a file first and give that file to --from."
        ));
    }
    if !output.status.success() || output.stdout.is_empty() {
        return Err(format!(
            "{from} has no recovery copy. Try another machine in the fleet."
        ));
    }
    Ok(output.stdout)
}
/// The setup wizard names the owner's key for the hub only; a machine's address needs the same one.
fn identity(from: &str) -> Vec<String> {
    let read = || {
        let config = default_ssh_config(None).ok()?;
        let text = std::fs::read_to_string(&config).ok()?;
        crate::owner::hub_identity(&config, hub_alias(&text).ok()?).ok()
    };
    let address = from.contains('@') || from.parse::<std::net::IpAddr>().is_ok();
    address.then(read).flatten().unwrap_or_default()
}
fn stick(args: &[String]) -> Result<(), String> {
    let (mut from, mut media, mut wipe, mut iter) = (None, Vec::new(), None, args.iter());
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--wipe-disk" => wipe = Some(iter.next().ok_or(USAGE)?),
            "--from" => from = iter.next(),
            "--iso" | "--out" | "--device" | "--erase" => {
                media.push((flag.as_str(), iter.next().ok_or(USAGE)?.as_str()));
            }
            _ => return Err(USAGE.into()),
        }
    }
    let media = iso::Media::parse(&media)?;
    media.preflight()?;
    let locked = fetch(from.ok_or(USAGE)?)?;
    eprint!("Recovery code: ");
    std::io::stderr().flush().map_err(|e| e.to_string())?;
    let mut code = Zeroizing::new(String::new());
    std::io::stdin()
        .lock()
        .read_line(&mut code)
        .map_err(|e| e.to_string())?;
    let mut copy = recovery::unlock(&code, &locked)?;
    println!(
        "This copy of {} was made on {}. Machines that joined later ask to come back: let them in from Canopy. Remove a machine again if you removed it later. A passkey that you replaced later signs in again: run veg owner recover once more.",
        copy.restore.hostname,
        iso::utc_date(copy.restore.created)
    );
    println!(
        "{}",
        copy.fleet.network.wifi.as_ref().map_or_else(
            || "It has no Wi-Fi settings: connect the new hub with a network cable.".into(),
            |wifi| format!(
                "The new hub will use the Wi-Fi network {:?}, or a network cable.",
                wifi.ssid
            ),
        )
    );
    let hostname = copy.hub.ssh_hostname.clone();
    // Only the owner knows which disk of the new hub holds nothing they still want.
    if let Some(serial) = wipe {
        copy.fleet.install.target = Target::Serial(SerialTarget {
            serial: serial.clone(),
            force: true,
        });
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "invalid clock")?
        .as_secs();
    let config = copy.stick(JoinCredential {
        secret: veg_common::identity::random_hex(32)?.to_string().into(),
        expires_at: now + JOIN_SECONDS,
        use_cap: 16,
    })?;
    let text = Zeroizing::new(toml::to_string(&config).map_err(|_| "cannot encode the stick")?);
    media.write(&text)?;
    println!(
        "Next: boot the new hub from this stick. The other machines, their workspaces and your passkey keep working; sign in to your models again.\nIts SSH key is new, so ssh will warn you once. Run this first: ssh-keygen -R {hostname}\nNever start the old hub again: there can be only one."
    );
    Ok(())
}
