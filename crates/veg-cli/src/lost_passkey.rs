//! `veg owner recover`: trust a new passkey everywhere, with the owner's own SSH key as authority.
use crate::{
    owner::SshTransport,
    workspace::{classify_ssh_error, default_ssh_config, hub_alias},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use veg_common::install_config::fleet::valid_hex;

const USAGE: &str =
    "usage: veg owner recover [--finish] [--machine <user@address>]... [--config <ssh config>]

  Lost your passkey? This makes a new one and tells every machine to trust it instead.
  --finish   Only tell the machines that were off the last time.
  --machine  Where to find a machine that the hub cannot locate.";

#[derive(Deserialize)]
struct Fleet {
    owner: Value,
    /// The last code ran out unused.
    #[serde(default)]
    unfinished: bool,
    username: String,
    machines: Vec<Machine>,
}
#[derive(Deserialize)]
struct Machine {
    node: String,
    name: Option<String>,
    address: Option<std::net::IpAddr>,
}
impl Machine {
    fn name(&self) -> String {
        plain(self.name.as_deref().unwrap_or_default(), &self.node)
    }
    /// The hub's web process keeps the list, so it is read like anything else from the network.
    fn is_real(&self) -> bool {
        self.node
            .strip_prefix("node-")
            .is_some_and(|id| valid_hex(id, 29))
    }
}
/// Text from another machine, without anything that a terminal would act on.
fn plain(text: &str, otherwise: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    if text.is_empty() {
        otherwise.into()
    } else {
        text
    }
}
struct Link<'a, T> {
    transport: &'a T,
    config: &'a Path,
    identity: Vec<String>,
}
impl<T: SshTransport> Link<'_, T> {
    /// Run root's `veg-node approve` on a machine. Its answer is the last line.
    fn approve(&self, machine: &str, args: &[&str], input: Option<&[u8]>) -> Result<Value, String> {
        let mut command = vec!["/usr/bin/sudo", "-n", "/usr/bin/veg-node", "approve"];
        command.extend(args);
        let output =
            self.transport
                .execute_as(self.config, machine, &self.identity, &command, input)?;
        if !output.status.success() {
            // What the machine itself said, if it was reached.
            if let Some(reason) = String::from_utf8_lossy(&output.stderr)
                .lines()
                .find_map(|line| line.strip_prefix("veg-node: "))
            {
                return Err(plain(reason, "it refused"));
            }
            // In a terminal ssh shows what the machine says, so there is nothing to read here.
            // 255 is ssh's own: it did not get through.
            if machine.contains('@') {
                return Err(if output.status.code() == Some(255) {
                    format!("no answer over SSH from {machine}")
                } else {
                    "it answered but refused; see its message above".into()
                });
            }
            return Err(classify_ssh_error(
                output.status,
                &output.stderr,
                "replace the passkey",
            ));
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .last()
            .and_then(|line| serde_json::from_str(line).ok())
            .ok_or_else(|| "unexpected answer; is this machine up to date?".into())
    }
    /// The passkey that the hub trusts, once the code was used or without one.
    fn wait(&self, hub: &str, finish: bool) -> Result<Fleet, String> {
        let answer = self.approve(hub, &["recover-wait"], None);
        let answer = answer.map_err(|error| {
            if finish {
                return error;
            }
            format!(
                "{error}\nIf you already made your new passkey, run: veg owner recover --finish"
            )
        })?;
        let fleet: Fleet =
            serde_json::from_value(answer).map_err(|_| "unexpected answer from the hub")?;
        if !finish && fleet.unfinished {
            return Err(
                "the setup code expired before a new passkey was made; run veg owner recover"
                    .into(),
            );
        }
        Ok(fleet)
    }
    /// Pin this passkey on one of these machines and say which one it was. An address can belong
    /// to another machine by now; that one refuses and stays as it is.
    fn pin(&self, destination: &str, nodes: &[&str], owner: &Value) -> Result<String, String> {
        // Never as arguments: a shell on the other side reads those.
        let sent = json!({"owner":owner,"nodes":nodes}).to_string();
        let args = ["recover-owner", "/dev/stdin"];
        let answer = self.approve(destination, &args, Some(sent.as_bytes()))?;
        answer["node"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "unexpected answer".into())
    }
}

pub(crate) fn run(transport: &impl SshTransport, args: &[String]) -> Result<(), String> {
    recover(transport, args, &|line| println!("{line}"))
}
fn recover(
    transport: &impl SshTransport,
    args: &[String],
    say: &dyn Fn(String),
) -> Result<(), String> {
    let (mut finish, mut found, mut config) = (false, Vec::new(), None);
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--finish" => finish = true,
            "--machine" => {
                let destination = iter.next().ok_or(USAGE)?;
                // Never let a destination become an option of ssh.
                if destination.starts_with('-') || !destination.contains('@') {
                    return Err(USAGE.into());
                }
                found.push(destination);
            }
            "--config" => config = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            _ => return Err(USAGE.into()),
        }
    }
    let config = default_ssh_config(config)?;
    let text = std::fs::read_to_string(&config)
        .map_err(|e| format!("cannot read {}: {e}", config.display()))?;
    let hub = hub_alias(&text)?;
    transport.preflight(&config, hub)?;
    let link = Link {
        transport,
        config: &config,
        identity: transport.identity(&config, hub)?,
    };
    if !finish {
        let code = veg_common::bootstrap::code()?;
        let hash = veg_common::identity::hex(&veg_common::bootstrap::hash(&code)?);
        let started = link.approve(hub, &["recover-start", &hash], None)?;
        let url = started["url"].as_str().ok_or("unexpected answer")?;
        say(format!(
            "Open {url}\nand enter this code to make your new passkey:\n\n  {}\n\nIt works once, for 15 minutes. Waiting for your new passkey…",
            code.as_str()
        ));
    }
    let mut fleet = link.wait(hub, finish)?;
    // Only a code that was just used shows that the hub's passkey is a new one.
    let (trusts, left_out) = if finish {
        if fleet.unfinished {
            say("Your last code made no new passkey.".into());
        }
        say("Your machines get the passkey that the hub trusts now. If you lost that one, run veg owner recover.".into());
        (
            "trusts the same passkey as the hub",
            "may still trust an older passkey",
        )
    } else {
        say("The hub trusts your new passkey.".into());
        ("trusts your new passkey", "still trusts the lost passkey")
    };
    fleet.machines.retain(Machine::is_real);
    if fleet.machines.is_empty() && !found.is_empty() {
        return Err("the hub lists no other machine. Let yours back into the fleet in Canopy, then run: veg owner recover --finish".into());
    }
    let mut done: Vec<String> = Vec::new();
    for destination in found {
        let nodes: Vec<&str> = fleet.machines.iter().map(|m| m.node.as_str()).collect();
        match link.pin(destination, &nodes, &fleet.owner) {
            Ok(node) => done.push(node),
            Err(error) => say(format!("{destination}: {error}")),
        }
    }
    for machine in &fleet.machines {
        if !done.contains(&machine.node)
            && let Some(address) = machine.address
        {
            let destination = format!("{}@{address}", fleet.username);
            match link.pin(&destination, &[&machine.node], &fleet.owner) {
                Ok(node) => done.push(node),
                Err(error) => say(format!("{}: {error}", machine.name())),
            }
        }
    }
    let (done, left): (Vec<_>, Vec<_>) = fleet
        .machines
        .iter()
        .partition(|machine| done.contains(&machine.node));
    let names: Vec<String> = done.iter().map(|machine| machine.name()).collect();
    for name in &names {
        say(format!("{name} {trusts}."));
    }
    if left.is_empty() {
        let result = match (finish, names.is_empty()) {
            (true, _) => "Done.".into(),
            (false, true) => "Done. The hub no longer accepts the lost passkey.".into(),
            (false, false) => format!(
                "Done. The hub and {} no longer accept the lost passkey.",
                names.join(", ")
            ),
        };
        say(format!(
            "{result}\nIf you let another machine back into the fleet later, run veg owner recover --finish again."
        ));
        return Ok(());
    }
    for machine in &left {
        say(format!("{} {left_out}.", machine.name()));
    }
    Err("not every machine is done. If one gave no answer, turn it on and connect to the same network. Then run: veg owner recover --finish\nIf a machine has another address, add --machine <user@address>. If it is gone for good, remove it in Canopy.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, os::unix::process::ExitStatusExt, process::Output};

    const HUB: &str = "veg-hub-12345678-1234-4234-8234-123456789012";
    type Asked = (String, String, Option<Vec<u8>>);
    /// The ID that a machine called `a` would have.
    fn id(a: &str) -> String {
        format!("node-{}", a.repeat(58))
    }
    /// Machines that are on, by destination, and what each was asked.
    struct Fake {
        on: Vec<(&'static str, &'static str)>,
        asked: RefCell<Vec<Asked>>,
        listed: Value,
        /// The last code ran out unused.
        unfinished: bool,
        said: RefCell<Vec<String>>,
    }
    impl SshTransport for Fake {
        fn preflight(&self, _: &Path, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn identity(&self, _: &Path, hub: &str) -> Result<Vec<String>, String> {
            assert_eq!(hub, HUB);
            Ok(vec!["the hub's key".into()])
        }
        fn execute(
            &self,
            _: &Path,
            _: &str,
            _: &[&str],
            _: Option<&[u8]>,
        ) -> Result<Output, String> {
            unreachable!("every machine is offered the hub's key")
        }
        fn execute_as(
            &self,
            _: &Path,
            machine: &str,
            identity: &[String],
            args: &[&str],
            stdin: Option<&[u8]>,
        ) -> Result<Output, String> {
            assert_eq!(identity, ["the hub's key"]);
            assert_eq!(
                args[..4],
                ["/usr/bin/sudo", "-n", "/usr/bin/veg-node", "approve"]
            );
            self.asked.borrow_mut().push((
                machine.into(),
                args[4..].join(" "),
                stdin.map(<[u8]>::to_vec),
            ));
            let mut failure = 255;
            let answer = match args[4] {
                "recover-start" => {
                    Some(r#"{"url":"https://canopy.example.com/?new-passkey"}"#.into())
                }
                "recover-wait" if self.listed.is_null() => None,
                "recover-wait" => Some(
                    json!({"owner":{"credential":"new"},"unfinished":self.unfinished,"username":"sam","machines":self.listed})
                        .to_string(),
                ),
                _ => {
                    // A shell on the machine reads these, so they never depend on the hub.
                    assert_eq!(args[4..], ["recover-owner", "/dev/stdin"]);
                    let sent: Value = serde_json::from_slice(stdin.unwrap()).unwrap();
                    assert_eq!(sent["owner"], json!({"credential":"new"}));
                    let meant = |node: &str| {
                        let nodes = sent["nodes"].as_array().unwrap();
                        nodes.iter().any(|meant| *meant == id(node))
                    };
                    let reached = self
                        .on
                        .iter()
                        .find(|(destination, _)| *destination == machine);
                    if reached.is_some_and(|(_, node)| !meant(node)) {
                        failure = 1;
                    }
                    reached
                        .filter(|(_, node)| meant(node))
                        .map(|(_, node)| format!("{{\"node\":\"{}\",\"changed\":true}}", id(node)))
                }
            };
            Ok(Output {
                status: std::process::ExitStatus::from_raw(if answer.is_some() {
                    0
                } else {
                    failure << 8
                }),
                stdout: format!("write /some/file\n{}\n", answer.unwrap_or_default()).into_bytes(),
                stderr: Vec::new(), // As in a terminal, where ssh shows it itself.
            })
        }
    }
    fn asks(fake: &Fake, args: &[&str]) -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::write(&config, format!("Host {HUB}\n")).unwrap();
        let mut args: Vec<String> = args.iter().map(|&a| a.into()).collect();
        args.extend(["--config".into(), config.to_string_lossy().into_owned()]);
        fake.said.borrow_mut().clear();
        recover(fake, &args, &|line| fake.said.borrow_mut().push(line))
    }
    #[test]
    fn a_new_passkey_reaches_every_machine_now_or_later() {
        let mut fake = Fake {
            on: vec![("sam@192.168.1.9", "a")],
            asked: RefCell::default(),
            said: RefCell::default(),
            unfinished: false,
            listed: json!([
                {"node":id("a"),"name":"Garlic","address":"192.168.1.9"},
                {"node":id("b"),"name":"Pea","address":"192.168.1.10"},
                {"node":id("c"),"name":"Corn","address":null},
            ]),
        };
        // Pea is off and the hub never learned where Corn is.
        let error = asks(&fake, &[]).unwrap_err();
        assert!(error.contains("veg owner recover --finish"), "{error}");
        let silent = "Pea: no answer over SSH from sam@192.168.1.10";
        assert!(fake.said.borrow().contains(&silent.into()));
        {
            let asked = fake.asked.borrow();
            assert_eq!(asked[0].0, HUB);
            let hash = asked[0].1.strip_prefix("recover-start ").unwrap();
            assert_eq!(
                hash.len(),
                64,
                "only the hash of the code leaves this computer"
            );
            assert_eq!(
                (asked[1].0.as_str(), asked[1].1.as_str()),
                (HUB, "recover-wait")
            );
            assert_eq!(asked[2].0, "sam@192.168.1.9");
            let sent: Value = serde_json::from_slice(asked[2].2.as_ref().unwrap()).unwrap();
            assert_eq!(sent["nodes"], json!([id("a")]));
        }
        // Later both are on, and Pea's old address belongs to Corn.
        fake.asked.borrow_mut().clear();
        fake.on
            .extend([("sam@192.168.1.10", "c"), ("sam@pea.lan", "b")]);
        assert!(asks(&fake, &["--finish"]).is_err());
        assert!(
            fake.said
                .borrow()
                .contains(&"Pea: it answered but refused; see its message above".into())
        );
        let found = ["--machine", "sam@pea.lan", "--machine", "sam@192.168.1.10"];
        assert!(asks(&fake, &[&["--finish"], &found[..]].concat()).is_ok());
        assert!(
            !fake
                .asked
                .borrow()
                .iter()
                .any(|asked| asked.1.starts_with("recover-start")),
            "finishing never asks for another passkey"
        );
        assert!(asks(&fake, &["--machine", "-oProxyCommand=x@y"]).is_err());
        assert!(asks(&fake, &["--everything"]).is_err());
    }
    #[test]
    fn finishing_never_says_that_a_lost_passkey_was_replaced() {
        let mut fake = Fake {
            on: vec![("sam@192.168.1.9", "a")],
            asked: RefCell::default(),
            said: RefCell::default(),
            unfinished: true,
            listed: json!([{"node":id("a"),"name":"Garlic","address":"192.168.1.9"}]),
        };
        // An earlier replacement still reaches the machine that was off then.
        for unfinished in [true, false] {
            fake.unfinished = unfinished;
            asks(&fake, &["--finish"]).unwrap();
            let said = fake.said.borrow().join("\n");
            assert_eq!(
                said.contains("Your last code made no new passkey."),
                unfinished
            );
            assert!(said.contains("Garlic trusts the same passkey as the hub."));
            assert!(!said.contains("your new passkey") && !said.contains("the lost passkey"));
        }
        asks(&fake, &[]).unwrap();
        let said = fake.said.borrow().join("\n");
        assert!(said.contains("The hub and Garlic no longer accept the lost passkey."));
        // This computer slept until the code had expired, or lost its connection.
        fake.unfinished = true;
        let error = asks(&fake, &[]).unwrap_err();
        assert!(error.contains("expired"), "{error}");
        fake.listed = Value::Null;
        let error = asks(&fake, &[]).unwrap_err();
        assert!(error.contains("already made your new passkey, run: veg owner recover --finish"));
    }
    #[test]
    fn a_hub_that_lists_nonsense_or_nothing_reaches_no_machine() {
        let mut fake = Fake {
            on: vec![("sam@192.168.1.9", "a")],
            asked: RefCell::default(),
            said: RefCell::default(),
            unfinished: false,
            listed: json!([
                {"node":"node-a; reboot","name":"\u{1b}[2JPea","address":"192.168.1.9"},
                {"node":format!("{}$(id)", id("a")),"name":null,"address":"192.168.1.9"},
                {"node":id("A"),"name":null,"address":"192.168.1.9"},
            ]),
        };
        let machine = ["--finish", "--machine", "sam@192.168.1.9"];
        for _ in 0..2 {
            let error = asks(&fake, &machine).unwrap_err();
            assert!(error.contains("Let yours back into the fleet"), "{error}");
            let asked = fake.asked.take();
            assert!(asked.iter().all(|(machine, ..)| machine == HUB));
            fake.listed = json!([]);
        }
        assert_eq!(plain("\u{1b}[2JPea\n", "x"), "[2JPea");
    }
}
