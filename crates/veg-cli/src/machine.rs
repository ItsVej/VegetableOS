//! `veg machine`: VegetableOS in a contained virtual machine, on a PC that keeps its own system.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
};
mod add;
mod pc;
mod run;

/// Root owns this file and the service only reads it. It holds no secrets.
const CONFIG: &str = "/etc/vegetableos-machine.json";
const RUNTIME: &str = "/run/vegetableos-machine";
const FENCE: &str = include_str!("machine/fence.nft");
const USAGE: &str = "usage: veg machine add [<its ssh name>] [--memory <GB>]
       veg machine status [<its ssh name>]
       veg machine remove [<its ssh name>]

  add     Let a PC that you keep using join your garden, inside a virtual machine. Run it on the
          computer where you set up your hub. Without a name it adds that computer itself.
  status  What the machine on that PC does, and how much it uses.
  remove  Erase the machine and its workspaces. The PC's own system and files stay.";

/// What the PC gives to its virtual machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Machine {
    /// What Canopy shows as the model, such as "laptop (inside Debian)".
    product: String,
    memory_gib: u64,
    threads: u64,
    disk_gib: u64,
    uuid: String,
    serial: String,
    hub: Ipv4Addr,
    data: PathBuf,
    /// Where the owner approves it.
    canopy: Option<String>,
    /// What was installed for it.
    packages: Vec<String>,
}
impl Machine {
    fn read() -> Result<Self, String> {
        let text = fs::read(CONFIG).map_err(|e| format!("cannot read {CONFIG}: {e}"))?;
        serde_json::from_slice(&text).map_err(|e| format!("cannot read {CONFIG}: {e}"))
    }
    fn file(&self, name: &str) -> PathBuf {
        self.data.join(name)
    }
}

/// What the service is doing, for whoever asks on the PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum State {
    Downloading {
        done: u64,
        size: u64,
    },
    Installing,
    Starting,
    /// For approval in Canopy, with this fingerprint.
    Waiting(String),
    /// In the garden, under this name.
    Running(String),
    /// The PC's disk is nearly full.
    Paused,
    /// Something went wrong, and the service tries again by itself.
    Retrying(String),
    /// Something went wrong that needs the owner.
    Failed(String),
    /// Nobody approved it in time.
    Expired,
}
impl State {
    /// The service wrote this. Its virtual machine must not be able to control a terminal.
    fn read() -> Option<Self> {
        let text = fs::read(Path::new(RUNTIME).join("state")).ok()?;
        let plain = |text: String| text.chars().filter(|c| !c.is_control()).collect();
        Some(match serde_json::from_slice(&text).ok()? {
            Self::Waiting(key) => Self::Waiting(plain(key)),
            Self::Running(name) => Self::Running(plain(name)),
            Self::Retrying(reason) => Self::Retrying(plain(reason)),
            Self::Failed(reason) => Self::Failed(plain(reason)),
            state => state,
        })
    }
    fn write(&self) -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        let (path, new) = (
            Path::new(RUNTIME).join("state"),
            Path::new(RUNTIME).join("new"),
        );
        // Root writes here too, in the service's own folder: never through a link that it left.
        let write = || {
            let _ = fs::remove_file(&new);
            let mut file = fs::File::create_new(&new)?;
            file.set_permissions(fs::Permissions::from_mode(0o644))?;
            serde_json::to_writer(&mut file, self)?;
            fs::rename(&new, path)
        };
        write().map_err(|e| format!("cannot write the state: {e}"))
    }
}

/// Free space on the PC's disk that holds `path`.
fn free(path: &Path) -> Result<u64, String> {
    rustix::fs::statvfs(path)
        .map(|space| space.f_bavail * space.f_frsize)
        .map_err(|e| format!("cannot measure {}: {e}", path.display()))
}
/// Load the fence, whole or not at all, in place of an earlier one.
fn fence() -> Result<(), String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut nft = Command::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run nft: {e}"))?;
    let written = nft
        .stdin
        .take()
        .map(|mut input| input.write_all(FENCE.as_bytes()));
    let status = nft.wait().map_err(|e| e.to_string())?;
    if status.success() && matches!(written, Some(Ok(()))) {
        Ok(())
    } else {
        Err("nft did not accept the rules that keep the virtual machine away from this PC".into())
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["run"] => run::run(),
        // The service does not start after this fails, so nobody else can say why.
        ["here", "fence"] => fence().inspect_err(|e| {
            let _ = State::Retrying(e.clone()).write();
        }),
        ["here", verb, rest @ ..] => pc::run(verb, rest),
        ["add", rest @ ..] => std::process::exit(add::add(rest)?),
        [verb @ ("status" | "remove"), rest @ ..] if rest.len() < 2 => {
            std::process::exit(add::later(verb, rest.first().copied())?)
        }
        _ => Err(USAGE.into()),
    }
}
