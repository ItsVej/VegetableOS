//! `veg iso add`: a stick for PCs that join a hub which is already running.
use super::{Media, wizard};
use crate::{
    owner::{SshTransport, SystemSshTransport},
    workspace::{classify_ssh_error, default_ssh_config, hub_alias},
};
use std::path::{Path, PathBuf};
use veg_common::install_config::{Network, Storage, Target, fleet::FleetConfig};
use zeroize::Zeroizing;

pub(super) const USAGE: &str =
    "usage: veg iso add [--iso <installer>] [--out <file>] [--ssh-config <file>] [--plain]";

/// The hub's settings, with a fresh join secret. The hub lets it in for seven days.
pub(crate) fn invitation(
    transport: &impl SshTransport,
    config: &Path,
    hub: &str,
) -> Result<FleetConfig, String> {
    let output = transport.execute(
        config,
        hub,
        &["/usr/bin/sudo", "-n", "/usr/bin/veg-node", "join-stick"],
        None,
    )?;
    let reply = Zeroizing::new(output.stdout);
    if !output.status.success() {
        return Err(classify_ssh_error(
            output.status,
            &output.stderr,
            "let a new PC join",
        ));
    }
    serde_json::from_slice(&reply).map_err(|_| {
        "Your hub gave an answer this veg does not understand. Update both to the same release."
            .into()
    })
}
pub(crate) fn settings(
    mut stick: FleetConfig,
    target: Target,
    network: Network,
    storage: Option<Storage>,
) -> Result<Zeroizing<String>, String> {
    if stick.hub.is_some() || stick.claim.is_none() {
        return Err("Refusing settings that would make a second hub.".into());
    }
    stick.fleet.install.target = target;
    if storage.is_some() {
        stick.fleet.install.storage = storage;
    }
    stick.fleet.network = network;
    stick.validate()?;
    toml::to_string_pretty(&stick)
        .map(Zeroizing::new)
        .map_err(|_| "Could not encode the settings.".into())
}
pub(super) fn run(args: &[String]) -> Result<(), String> {
    let (mut media, mut ssh_config, mut plain) = (Media::default(), None, false);
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        if flag == "--plain" {
            plain = true;
            continue;
        }
        let value = Path::new(iter.next().ok_or(USAGE)?);
        let place = match flag.as_str() {
            "--iso" => &mut media.iso,
            "--out" => &mut media.out,
            "--ssh-config" => &mut ssh_config,
            _ => return Err(USAGE.into()),
        };
        if value.as_os_str().is_empty() || place.replace(value).is_some() {
            return Err(USAGE.into());
        }
    }
    wizard::check_terminal()?;
    media.preflight()?;
    let ssh_config = default_ssh_config(ssh_config.map(PathBuf::from))?;
    let text = std::fs::read_to_string(&ssh_config)
        .map_err(|e| format!("cannot read {}: {e}", ssh_config.display()))?;
    let hub = hub_alias(&text)?;
    SystemSshTransport.preflight(&ssh_config, hub)?;
    let downloaded;
    let iso = if let Some(iso) = media.iso {
        iso
    } else {
        downloaded = crate::download::installer()?;
        &downloaded
    };
    super::install_interrupt_handler()?;
    wizard::add(iso, media.out, plain, |target, network| {
        let stick = invitation(&SystemSshTransport, &ssh_config, hub)?;
        let expires = stick.join.expires_at;
        settings(stick, target, network, None).map(|text| (text, expires))
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, os::unix::process::ExitStatusExt, process::Output};
    use veg_common::install_config::{Blank, fleet::MediaConfig};

    struct Hub {
        reply: Vec<u8>,
        status: i32,
        asked: RefCell<Vec<String>>,
    }
    impl SshTransport for Hub {
        fn preflight(&self, _: &Path, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn execute(
            &self,
            _: &Path,
            _: &str,
            remote: &[&str],
            stdin: Option<&[u8]>,
        ) -> Result<Output, String> {
            assert!(stdin.is_none());
            *self.asked.borrow_mut() = remote.iter().map(ToString::to_string).collect();
            Ok(Output {
                status: std::process::ExitStatus::from_raw(self.status << 8),
                stdout: self.reply.clone(),
                stderr: b"no route to host".to_vec(),
            })
        }
    }
    fn ask(reply: Vec<u8>, status: i32) -> Result<FleetConfig, String> {
        let hub = Hub {
            reply,
            status,
            asked: RefCell::default(),
        };
        let result = invitation(&hub, Path::new("config"), "veg-hub-x");
        assert_eq!(
            hub.asked.into_inner(),
            ["/usr/bin/sudo", "-n", "/usr/bin/veg-node", "join-stick"]
        );
        result
    }

    #[test]
    fn a_stick_for_a_running_hub_holds_no_hub_settings() {
        let mut fleet = FleetConfig::parse(include_str!(
            "../../../veg-common/tests/fixtures/fleet-v2.toml"
        ))
        .unwrap();
        let hub = fleet.hub.take();
        fleet.claim = Some(veg_common::install_config::fleet::Claim {
            dmi_uuid: None,
            serial: "HUB-DISK".into(),
            claimed_at: 1,
            hub_public_key: "ab".repeat(32),
        });
        let reply = serde_json::to_vec(&fleet).unwrap();
        let stick = ask(reply.clone(), 0).unwrap();
        let blank = || Target::Blank(Blank::Blank);
        let text = settings(stick, blank(), Network::default(), None).unwrap();
        let MediaConfig::Fleet(written) = MediaConfig::parse(&text).unwrap() else {
            panic!("fleet expected")
        };
        assert!(written.hub.is_none());
        assert_eq!(written.claim.unwrap().serial, "HUB-DISK");
        assert_eq!(written.join.secret.expose(), fleet.join.secret.expose());

        assert!(ask(reply, 1).unwrap_err().contains("unreachable"));
        assert!(
            ask(b"hello".to_vec(), 0)
                .unwrap_err()
                .contains("same release")
        );
        fleet.hub = hub;
        fleet.claim = None;
        assert!(settings(fleet, blank(), Network::default(), None).is_err());
    }
}
