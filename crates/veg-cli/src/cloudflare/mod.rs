//! Owner-machine Cloudflare provisioning. No OAuth, account certificate or guest changes.
mod api;
pub(crate) mod files;
mod operator;
mod organization;
mod provision;
use std::{
    collections::BTreeMap,
    io::{BufRead, IsTerminal, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use veg_common::validation::{valid_dns, valid_uuid};
use zeroize::Zeroizing;

const TUNNEL: &str = "Account  Cloudflare Tunnel — Edit";
const ACCESS: &str = "Account  Access: Apps and Policies — Edit";
const ORG: &str = "Account  Access: Organizations, Identity Providers, and Groups — Edit";
const DNS: &str = "Zone     DNS — Edit";
const ZONE: &str = "Zone     Zone — Read";
// Verified 2026-11-02: https://developers.cloudflare.com/fundamentals/api/how-to/account-owned-token-template/
// access/edit and access_acct/edit.
// argotunnel (Account Cloudflare Tunnel Edit) is not in the documented key list but was
// observed to pre-fill on 2026-11-03; the steps still list that row for the owner to check.
// Service Tokens Write has no documented user-template short key: add that row
// manually. Do not invent a key the dashboard silently drops.
// Minimum: tunnel, DNS, zone lookup, apps/policies, IdP/team and service tokens.
pub const TEMPLATE: &str = "https://dash.cloudflare.com/profile/api-tokens?name=VegetableOS%20setup&permissionGroupKeys=%5B%7B%22key%22%3A%22argotunnel%22%2C%22type%22%3A%22edit%22%7D%2C%7B%22key%22%3A%22dns%22%2C%22type%22%3A%22edit%22%7D%2C%7B%22key%22%3A%22zone%22%2C%22type%22%3A%22read%22%7D%2C%7B%22key%22%3A%22access%22%2C%22type%22%3A%22edit%22%7D%2C%7B%22key%22%3A%22access_acct%22%2C%22type%22%3A%22edit%22%7D%5D";
pub const REVOKE: &str = "https://dash.cloudflare.com/profile/api-tokens";
pub(crate) const SUCCESS: &str = "Cloudflare set up; hub.toml written";
const USAGE: &str = "usage: veg cloudflare setup [--operator-access] [--plain] [--non-interactive] [--force] [--restart] [--zone DOMAIN] [--fleet-id UUID] [--ui-hostname FQDN] [--ssh-hostname FQDN] [--owner-email EMAIL] [--hub-user NAME] [--hub-out FILE] [--ssh-config FILE] (token: hidden prompt or one line on stdin; never argv/env)";
struct Options {
    zone: String,
    fleet: String,
    ui: String,
    ssh: String,
    email: String,
    user: String,
    hub: PathBuf,
    hub_checked: HubOutput,
    ssh_config: PathBuf,
    force: bool,
    restart: bool,
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn permissions(o: &Options) -> String {
    format!(
        "1. Open the link printed below this box. It pre-fills the token name\n   and supported permission rows. Add Access: Service Tokens — Edit.\n2. Under Permissions, check the rows match this list exactly. Add\n   any missing row with \"+ Add more\" and remove any other row.\n   Account  Cloudflare Tunnel — Edit\n   Account  Access: Apps and Policies — Edit\n   Account  Access: Organizations, Identity Providers, and Groups — Edit\n   Account  Access: Service Tokens — Edit\n   Zone     DNS — Edit\n   Zone     Zone — Read\n3. Under Account Resources, choose the account for {}.\n4. Under Zone Resources, choose \"Specific zone\" and {}.\n5. Under TTL, set the end date to tomorrow. Setup accepts a token\n   with 15 minutes to 48 hours left.\n6. Continue to summary, then Create Token, then copy it.\n\nPaste it below. It is held in memory only and never written to disk.\nSetup then creates in your account: one tunnel, two DNS records and\ntwo Access applications that admit only {} with an\nemailed one-time code. WARNING: enabling this login method also permits\nemail-code sign-in on existing Access apps without restricted login methods.\nRestrict those apps before continuing.",
        o.zone, o.zone, o.email
    )
}
fn note(interactive: bool, title: &str, body: &str) -> Result<(), String> {
    if interactive {
        crate::iso::wizard::note(title, wrap(body, 72)).map_err(|e| e.to_string())
    } else {
        println!("{title}\n{}", wrap(body, 80));
        Ok(())
    }
}
fn wrap(body: &str, width: usize) -> String {
    body.lines()
        .map(|line| {
            let numbered = line.as_bytes().get(1..3) == Some(b". ");
            textwrap::fill(
                line,
                textwrap::Options::new(width)
                    .break_words(false)
                    .word_splitter(textwrap::WordSplitter::NoHyphenation)
                    .subsequent_indent(if numbered || line.starts_with("   ") {
                        "   "
                    } else {
                        ""
                    }),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn new_fleet_id() -> Result<String, String> {
    let mut raw = veg_common::identity::random_hex(16)?;
    raw.replace_range(12..13, "4");
    let variant = u8::from_str_radix(&raw[16..17], 16).map_err(|_| "invalid random hex")?;
    raw.replace_range(16..17, &format!("{:x}", (variant & 3) | 8));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &raw[..8],
        &raw[8..12],
        &raw[12..16],
        &raw[16..20],
        &raw[20..]
    ))
}
fn valid_host(host: &str, zone: &str) -> bool {
    valid_dns(host, true)
        && host
            .strip_suffix(&format!(".{zone}"))
            .is_some_and(|prefix| !prefix.is_empty() && !prefix.contains('.'))
}
fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && user.len() <= 32
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn valid_email(s: &str) -> bool {
    s.len() <= 254
        && s.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && local
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
                && valid_dns(&domain.to_ascii_lowercase(), true)
        })
}
// Preserve the chosen file's early state across the owner prompts.
#[derive(Default, PartialEq, Eq)]
struct HubOutput {
    fleet: Option<String>,
    exists: bool,
    bytes: Option<Zeroizing<Vec<u8>>>,
}
fn check_hub_output(path: &Path, force: bool, fleet: Option<&str>) -> Result<HubOutput, String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HubOutput::default()),
        Ok(m) if m.is_file() => {
            if m.len() > 1024 * 1024 {
                return Err(format!(
                    "{} is larger than 1 MiB, so it cannot be a hub block. Run setup again and choose a different file name.",
                    path.display()
                ));
            }
        }
        Ok(_) => {
            return Err(format!(
                "{} is not a regular file (a directory or a symlink, for example). Run setup again and choose a file name.",
                path.display()
            ));
        }
        Err(_) => {
            return Err(format!(
                "Cannot inspect {}. Check the path and permissions.",
                path.display()
            ));
        }
    }
    if !force {
        return Err(format!(
            "{} already exists. For a new fleet, run setup again and choose a different file name. To rotate this fleet's tunnel credential and replace the file, rerun with --force (this replaces only a hub block from setup); the credential on any installed hub stops working, and that hub must be reinstalled or updated by hand.",
            path.display()
        ));
    }
    // An unreadable file can never be compared or replaced safely: refuse it now
    // rather than after every prompt.
    let bytes = std::fs::File::open(path)
        .and_then(|file| {
            let mut bytes = Zeroizing::new(Vec::new());
            file.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        })
        .map(Some)
        .map_err(|_| format!("Cannot read {}. Check its permissions.", path.display()))?;
    let existing = match bytes
        .as_deref()
        .map(|bytes| files::parse_block(path, bytes))
    {
        Some(Ok(block)) => Some(block.fleet_id),
        Some(Err(files::BlockError::NotHubBlock)) => {
            return Err(format!(
                "{} is not a hub block from veg cloudflare setup, so --force will not replace it. Run setup again and choose a different file name, or move this file away yourself.",
                path.display()
            ));
        }
        _ => None,
    };
    if let Some(id) = &existing
        && fleet.is_some_and(|fleet| fleet != id)
    {
        return Err(format!(
            "{} belongs to fleet {id}, not the --fleet-id you gave. To rotate that fleet, drop --fleet-id or pass {id}. For a new fleet, choose a new --hub-out file name.",
            path.display()
        ));
    }
    Ok(HubOutput {
        fleet: existing,
        exists: true,
        bytes,
    })
}
fn prepare_hub_output(o: &Options) -> Result<files::Output, String> {
    let current = check_hub_output(&o.hub, o.force, Some(&o.fleet))?;
    let changed = format!(
        "{} changed while setup was asking questions. Nothing was written or created; run setup again.",
        o.hub.display()
    );
    // Defensive: an existing file always has bytes after check_hub_output.
    if current != o.hub_checked || (current.exists && current.bytes.is_none()) {
        return Err(changed.clone());
    }
    let output = files::Output::prepare_private(&o.hub, o.force)?;
    if !output.matches_original(o.hub_checked.bytes.as_ref().map(|bytes| bytes.as_slice())) {
        return Err(changed);
    }
    Ok(output)
}
// Keep the ordered prompts and their validation together.
#[allow(clippy::too_many_lines)]
fn options(args: &[String], interactive: bool) -> Result<Options, String> {
    let mut values = BTreeMap::new();
    let mut iter = args.iter().filter(|s| {
        !matches!(
            s.as_str(),
            "--plain" | "--non-interactive" | "--force" | "--restart" | "--operator-access"
        )
    });
    while let Some(flag) = iter.next() {
        if !matches!(
            flag.as_str(),
            "--zone"
                | "--fleet-id"
                | "--ui-hostname"
                | "--ssh-hostname"
                | "--owner-email"
                | "--hub-user"
                | "--hub-out"
                | "--ssh-config"
        ) {
            return Err(USAGE.into());
        }
        let value = iter.next().ok_or(USAGE)?;
        if value.starts_with("--")
            || value.is_empty()
            || values.insert(flag.as_str(), value.clone()).is_some()
        {
            return Err(USAGE.into());
        }
    }
    let operator_mode = args.iter().any(|s| s == "--operator-access");
    let force = args.iter().any(|s| s == "--force");
    let path_ok = |s: &str| !s.is_empty() && !s.chars().any(char::is_control);
    let hub: PathBuf = match values.remove("--hub-out") {
        Some(path) if path_ok(&path) => path,
        Some(_) => return Err("--hub-out: Enter a file path.".into()),
        None if interactive => crate::iso::wizard::ask(
            "Private hub block output",
            "hub.toml",
            path_ok,
            "Enter a file path.",
        )
        .map_err(|e| e.to_string())?,
        None => "hub.toml".into(),
    }
    .into();
    let hub_checked = if operator_mode {
        HubOutput {
            fleet: files::read_block(&hub).ok().map(|b| b.fleet_id),
            ..HubOutput::default()
        }
    } else {
        check_hub_output(&hub, force, values.get("--fleet-id").map(String::as_str))?
    };
    let resume = if operator_mode {
        None
    } else {
        files::resume_state(&files::resume_output(&hub)?)?
    };
    let saved_fleet = resume.as_ref().map(|state| state.fleet().to_owned());
    let existing = &hub_checked.fleet.as_ref().or(saved_fleet.as_ref()).cloned();
    let replacing = force && hub_checked.exists;
    if replacing {
        note(
            interactive,
            "Replace existing hub block",
            &format!(
                "{} will be replaced after every Cloudflare check passes. This rotates the tunnel credential; the credential on any installed hub stops working, and that hub must be reinstalled or updated by hand.{}",
                hub.display(),
                if existing.is_none() {
                    " The existing block is damaged, so its fleet ID cannot be read. At the Fleet ID prompt, enter that fleet's ID yourself."
                } else {
                    ""
                }
            ),
        )?;
    }
    let fleet_default = match existing {
        Some(id) => id.clone(),
        None if interactive && !replacing && !operator_mode => new_fleet_id()?,
        None => String::new(),
    };
    let mut field = |flag: &str,
                     label: &str,
                     default: &str,
                     valid: Box<dyn Fn(&str) -> bool>,
                     hint: &str|
     -> Result<String, String> {
        if let Some(v) = values.remove(flag) {
            if valid(&v) {
                Ok(v)
            } else {
                Err(format!("{flag}: {hint}"))
            }
        } else if interactive {
            crate::iso::wizard::ask(label, default, valid, hint).map_err(|e| e.to_string())
        } else if default.is_empty() {
            Err(format!("{flag} is required with --non-interactive"))
        } else {
            Ok(default.into())
        }
    };
    let zone = field(
        "--zone",
        "Your domain on Cloudflare",
        "",
        Box::new(|s| valid_dns(s, true)),
        "Enter the domain exactly as it appears in Cloudflare, e.g. example.com.",
    )?;
    let fleet_hint = existing.as_ref().map_or_else(
        || if replacing {
            "Enter the fleet's lowercase UUID. This file is damaged, so setup cannot read the ID from it.".to_owned()
        } else {
            "Enter the same lowercase UUID on every run.".to_owned()
        },
        |id| format!("{} belongs to fleet {id}. Clear what you typed and press Enter to rotate that fleet. For a new fleet, run setup again and enter a new file name at the first prompt.", hub.display()),
    );
    let fleet_binding = existing.clone();
    let fleet = field(
        "--fleet-id",
        if existing.is_some() {
            "Fleet ID (from the existing file; press Enter to rotate this fleet)"
        } else if replacing {
            "Fleet ID (required to replace this damaged file)"
        } else {
            "Fleet ID (press Enter to create a new fleet, or paste an existing one)"
        },
        &fleet_default,
        Box::new(move |s| valid_uuid(s) && fleet_binding.as_ref().is_none_or(|id| s == id)),
        &fleet_hint,
    )?;
    let host_zone = zone.clone();
    let ui = field(
        "--ui-hostname",
        "UI hostname",
        &format!("vegos.{zone}"),
        Box::new(move |s| valid_host(s, &host_zone)),
        "Enter one label below the domain, e.g. vegos.example.com.",
    )?;
    let host_zone = zone.clone();
    let other = ui.clone();
    let ssh = field(
        "--ssh-hostname",
        "SSH hostname",
        &format!("vegos-ssh.{zone}"),
        Box::new(move |s| valid_host(s, &host_zone) && s != other),
        "Enter one label below the domain, different from the UI hostname.",
    )?;
    let email = field(
        "--owner-email",
        "Owner Access email",
        "",
        Box::new(valid_email),
        "Enter the email you sign in to Cloudflare Access with, e.g. you@example.com.",
    )?;
    let user = field(
        "--hub-user",
        "Hub SSH user",
        &veg_common::owner_user::configured(Path::new("/"))
            .unwrap_or_else(veg_common::install_config::default_owner_username),
        Box::new(valid_user),
        "Enter letters, digits, - or _; at most 32 characters.",
    )?;
    let default_ssh =
        PathBuf::from(std::env::var_os("HOME").ok_or("HOME is required")?).join(".ssh/config");
    let ssh_config = field(
        "--ssh-config",
        "Workstation SSH config",
        default_ssh.to_str().ok_or("invalid HOME path")?,
        Box::new(path_ok),
        "Enter a file path.",
    )?
    .into();
    let result = Options {
        zone,
        fleet,
        ui,
        ssh,
        email: email.to_ascii_lowercase(),
        user,
        hub,
        hub_checked,
        ssh_config,
        force: args.iter().any(|s| s == "--force"),
        restart: args.iter().any(|s| s == "--restart"),
    };
    result.validate()?;
    if let Some(state) = resume {
        state.matches(&result)?;
    }
    Ok(result)
}
impl Options {
    fn validate(&self) -> Result<(), String> {
        if !valid_dns(&self.zone, true)
            || !valid_uuid(&self.fleet)
            || !valid_email(&self.email)
            || self.ui == self.ssh
            || [&self.ui, &self.ssh].iter().any(|host| {
                !valid_dns(host, true)
                    || host
                        .strip_suffix(&format!(".{}", self.zone))
                        .is_none_or(|prefix| prefix.contains('.'))
            })
            || self.user.is_empty()
            || self.user.len() > 32
            || !self
                .user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err("invalid setup fields: use a fleet UUID, owner email, and two distinct hostnames one level below the zone".into());
        }
        for path in [&self.hub, &self.ssh_config] {
            if path
                .to_str()
                .is_none_or(|s| s.chars().any(char::is_control))
            {
                return Err("invalid output path".into());
            }
        }
        if std::fs::canonicalize(parent(&self.hub))
            .ok()
            .map(|p| p.join(self.hub.file_name().unwrap_or_default()))
            == std::fs::canonicalize(parent(&self.ssh_config))
                .ok()
                .map(|p| p.join(self.ssh_config.file_name().unwrap_or_default()))
        {
            return Err("hub block and SSH config need distinct paths".into());
        }
        let resume_path = files::resume_path(&self.hub);
        if std::fs::canonicalize(parent(&resume_path))
            .ok()
            .map(|p| p.join(resume_path.file_name().unwrap_or_default()))
            == std::fs::canonicalize(parent(&self.ssh_config))
                .ok()
                .map(|p| p.join(self.ssh_config.file_name().unwrap_or_default()))
        {
            return Err("SSH config and resume file need distinct paths".into());
        }
        Ok(())
    }
}
fn verify(api: &api::Api<'_>) -> Result<(), String> {
    let token = api.get(
        "/user/tokens/verify",
        "an active user-owned API token",
        "verifying the setup token",
    )?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "system clock is invalid")?
        .as_secs();
    verify_at(&token, now)
}
fn verify_at(token: &serde_json::Value, now: u64) -> Result<(), String> {
    if token["status"] != "active" {
        return Err("token is not active; create a short-lived user token".into());
    }
    let expires = token["expires_on"].as_str().ok_or(
        "This token has no expiry. Create a new one with the TTL end date set to today\n(or tomorrow if it is late in the day), then revoke this one.")?;
    let expiry = expiry_seconds(expires).ok_or("This token's expiry is invalid. Create a new token with a TTL end date, then revoke this one.")?;
    let remaining = expiry - i64::try_from(now).map_err(|_| "system clock is invalid")?;
    if !(15 * 60..=48 * 60 * 60).contains(&remaining) {
        return Err("This token has less than 15 minutes left or lasts longer than 48 hours.\nCreate a new one with the TTL end date set to today (or tomorrow if it is\nlate in the day), then revoke this one.".into());
    }
    Ok(())
}
fn expiry_seconds(text: &str) -> Option<i64> {
    // Reuse toml's existing RFC 3339 parser (including calendar/offset validation).
    // Convert its validated date by counting days since the Unix epoch; no process
    // or new dependency. Token expiries are bounded to post-epoch four-digit years.
    if text.len() > 40 {
        return None;
    }
    let dt: toml::value::Datetime = text.parse().ok()?;
    let (date, time, offset) = (dt.date?, dt.time?, dt.offset?);
    if date.year < 1970 || time.second > 59 {
        return None;
    }
    let leap = |y: u16| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let years: i64 = (1970..date.year)
        .map(|y| if leap(y) { 366 } else { 365 })
        .sum();
    let months = [
        31,
        if leap(date.year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let days =
        years + months[..usize::from(date.month - 1)].iter().sum::<i64>() + i64::from(date.day - 1);
    let minutes = match offset {
        toml::value::Offset::Z => 0,
        toml::value::Offset::Custom { minutes } => i64::from(minutes),
    };
    Some(
        days * 86400
            + i64::from(time.hour) * 3600
            + i64::from(time.minute) * 60
            + i64::from(time.second)
            - minutes * 60,
    )
}

#[cfg(test)]
fn execute(
    api: &api::Api<'_>,
    o: &Options,
    hub: files::Output,
    ssh: Option<files::Output>,
) -> Result<(), String> {
    execute_progress(api, o, hub, ssh, &mut |_| {})
}
// Keep checkpoint, verification, publication and compensation ordered together.
#[allow(clippy::too_many_lines)]
fn execute_progress(
    api: &api::Api<'_>,
    o: &Options,
    mut hub: files::Output,
    mut ssh: Option<files::Output>,
    progress: &mut impl FnMut(&str),
) -> Result<(), String> {
    let mut resume_output = files::resume_output(&o.hub)?;
    let mut saved = files::resume_state(&resume_output)?;
    if let Some(state) = &saved {
        state.matches(o)?;
    }
    progress("Checking the token");
    verify(api)?;
    let mut transaction = provision::Transaction::new(api);
    if let Some(state) = &saved {
        transaction.check_scope(state, o).map_err(|e| format!("{e}\nSaved Cloudflare setup could not be verified. Use the same options with --restart to abandon it; nothing was changed."))?;
    }
    if o.restart
        && let Some(state) = &saved
    {
        if !transaction.restart(state) {
            return Err(format!(
                "Restart cleanup incomplete. Resume file kept: retry --restart or clean up the saved objects in the Cloudflare dashboard, then delete {}.",
                files::resume_path(&o.hub).display()
            ));
        }
        std::fs::remove_file(files::resume_path(&o.hub))
            .map_err(|_| "cannot remove resume file after cleanup")?;
        resume_output = files::resume_output(&o.hub)?;
        saved = None;
    }
    if let Some(state) = &saved {
        transaction.recheck(state, o).map_err(|e| format!("{e}\nSaved Cloudflare setup could not be verified. Use the same options with --restart to abandon it; nothing was changed."))?;
    }
    let mut checkpointed = saved.is_some();
    let mut security_mismatch = false;
    let result: Result<bool, String> = (|| {
        let state = if let Some(state) = saved.take() {
            state
        } else {
            let (block, old) = transaction.provision(o, progress)?;
            let state = transaction.checkpoint(o, block, old);
            state.validate_paths().map_err(
                |_| "Internal checkpoint check failed; this run's changes are being undone.",
            )?;
            let text = Zeroizing::new(
                serde_json::to_string(&state).map_err(|_| "cannot encode resume state")?,
            );
            resume_output.stage(text.as_bytes())?;
            resume_output.publish()?;
            checkpointed = true;
            state
        };
        transaction.load_undo(&state);
        progress("Verifying Access from outside");
        for host in [&o.ui, &o.ssh] {
            if let Err(error) = api.redirect(host, &state.hub.access_team) {
                security_mismatch = error.security();
                if security_mismatch {
                    checkpointed = false;
                }
                return Err(error.message());
            }
        }
        transaction.check_old(&state)?;
        let mut block = state.hub;
        block.access_verification = Some(veg_common::install_config::AccessVerification {
            config_sha256: veg_common::tunnel::digest(
                veg_common::tunnel::from_hub(&block).as_bytes(),
            ),
            verified_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "invalid clock")?
                .as_secs(),
            owner_policy: true,
            ui_redirect: true,
            ssh_redirect: true,
        });
        progress("Both hostnames redirect to your exact Access team; owner policies verified");
        let old = state.old;
        let text = Zeroizing::new(
            toml::to_string(&files::HubBlock {
                fleet_id: o.fleet.clone(),
                cloudflare: block,
                source: o.hub.clone(),
            })
            .map_err(|_| "cannot encode hub block")?,
        );
        progress("Writing hub.toml");
        hub.stage(text.as_bytes())?;
        hub.publish()?;
        if let Some(ssh) = &mut ssh {
            ssh.publish()?;
        }
        std::fs::remove_file(files::resume_path(&o.hub))
            .map_err(|_| "cannot remove completed resume file; remove it before rotating again")?;
        checkpointed = false;
        Ok(transaction.retire(&old))
    })();
    if matches!(result, Ok(false)) {
        return Err("New tunnel, DNS and private hub block are in place, but old tunnel retirement could not be confirmed. They were kept to avoid restoring a revoked credential. Stop the old hub's vegetableos-cloudflared.service, then delete the old tunnel in the Cloudflare dashboard once its connections close. The new hub can activate only the verified config.".into());
    }
    if let Err(e) = result {
        if checkpointed {
            let local_hub = hub.rollback().is_ok();
            let local_ssh = ssh.as_mut().is_none_or(|ssh| ssh.rollback().is_ok());
            return Err(format!(
                "{e}\nKept in Cloudflare: the tunnel, both owner-only Access applications and policies, and both proxied DNS records. Private resume state is in {}. Rerun the same command with a fresh token to resume (also with --force if rotating); --force alone resumes rather than starting another rotation. To abandon, rerun with the same options and --restart to restore/delete the saved objects, then start fresh.{}",
                files::resume_path(&o.hub).display(),
                if local_hub && local_ssh {
                    ""
                } else {
                    " Local output restoration failed; inspect hub.toml and the SSH config before retrying."
                }
            ));
        }
        let changed = transaction.changed();
        if changed {
            progress("Undoing this run's changes");
        }
        let remote = transaction.rollback();
        let local_resume = if security_mismatch {
            remote && std::fs::remove_file(files::resume_path(&o.hub)).is_ok()
        } else {
            resume_output.rollback().is_ok()
        };
        let local_hub = hub.rollback().is_ok();
        let local_ssh = ssh.as_mut().is_none_or(|ssh| ssh.rollback().is_ok());
        if !changed
            && !transaction.organization_changed
            && remote
            && local_hub
            && local_ssh
            && local_resume
        {
            return Err(e);
        }
        return Err(format!(
            "{e}\n{}{}",
            if transaction.organization_changed {
                "Additive owner login settings remain.\n"
            } else {
                ""
            },
            if remote && local_hub && local_ssh && local_resume {
                if transaction.organization_changed {
                    "Managed fleet changes were undone.".to_owned()
                } else {
                    "Nothing from this run was kept. Changes were undone.".to_owned()
                }
            } else {
                format!(
                    "Rollback incomplete. In the Cloudflare dashboard check tunnels named vegetableos-{}-hub-*, Access applications vegetableos-{}-ui and -ssh, and DNS records for {} and {}. Also check {} and, if setup wrote it, {}. Keep the tunnel disabled until this is clean.{}",
                    o.fleet,
                    o.fleet,
                    o.ui,
                    o.ssh,
                    o.hub.display(),
                    o.ssh_config.display(),
                    if security_mismatch && !local_resume {
                        format!(
                            " Resume file kept at {}; retry with the same options and --restart.",
                            files::resume_path(&o.hub).display()
                        )
                    } else {
                        String::new()
                    }
                )
            }
        ));
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<(), String> {
    let requested_interactive = !args.iter().any(|s| s == "--non-interactive");
    let terminal = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    let interactive = requested_interactive && terminal;
    let mut token_prompted = false;
    let result = (|| {
        if args.first().map(String::as_str) != Some("setup") {
            return Err(USAGE.into());
        }
        if requested_interactive && !terminal {
            return Err(
                "a terminal is required; use --non-interactive and send one token line on stdin"
                    .into(),
            );
        }
        if interactive {
            crate::iso::wizard::theme::install(
                args.iter().any(|s| s == "--plain")
                    || std::env::var("VEG_PLAIN").as_deref() == Ok("1"),
            );
            cliclack::intro("VegetableOS · Cloudflare setup").map_err(|_| "terminal failed")?;
        }
        if args.iter().any(|s| s == "--operator-access") {
            token_prompted = true;
            return operator_existing(&args[1..], interactive);
        }
        run_setup(&args[1..], interactive, &mut token_prompted)
    })();
    if let Err(error) = &result {
        note(interactive, "What went wrong", error)?;
        if token_prompted {
            note(
                interactive,
                "Revoke the setup token",
                &format!("Revoke the setup token now:\n{REVOKE}"),
            )?;
        }
        if interactive {
            cliclack::outro_cancel("Cloudflare setup stopped.").map_err(|_| "terminal failed")?;
        }
    }
    result
}
fn prepare_ssh(
    o: &Options,
    interactive: bool,
    sudo: Option<(u32, u32)>,
    mut display: impl FnMut(&str) -> Result<(), String>,
) -> Result<(Option<files::Output>, bool), String> {
    if sudo.is_some() {
        let (block, _) = files::ssh("", &o.fleet, &o.ssh, &o.user, &o.ssh_config)?;
        display(&format!(
            "Add this block to your SSH config (~/.ssh/config) as your normal user:\n{block}"
        ))?;
        return Ok((None, false));
    }
    // Inspect without writing. No skips the alias and continues setup.
    let original = std::fs::read_to_string(&o.ssh_config)
        .or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(String::new())
            } else {
                Err(e)
            }
        })
        .map_err(|_| "cannot read SSH config")?;
    let (new, diff) = files::ssh(&original, &o.fleet, &o.ssh, &o.user, &o.ssh_config)?;
    let unchanged = new == original;
    if unchanged {
        note(
            interactive,
            "Workstation SSH config",
            &format!(
                "SSH alias veg-hub-{} already configured; nothing to write.",
                o.fleet
            ),
        )?;
    } else {
        note(interactive, "Workstation SSH config", &diff)?;
    }
    let write_ssh = unchanged || !interactive || cliclack::confirm(wrap(&format!("Add this block to {} when setup succeeds?\nNo skips the SSH alias; setup still continues.", o.ssh_config.display()), 72))
        .initial_value(false).interact().map_err(|_| "setup cancelled")?;
    let ssh = if write_ssh && new != original {
        // Create only the conventional SSH directory; preserve existing modes.
        if parent(&o.ssh_config)
            .file_name()
            .is_some_and(|n| n == ".ssh")
            && !parent(&o.ssh_config).exists()
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(parent(&o.ssh_config))
                .map_err(|_| "cannot create .ssh directory")?;
        }
        let mut ssh = files::Output::prepare(&o.ssh_config, true, false)?;
        if ssh.text()? != original {
            return Err("SSH config changed during setup; refusing to overwrite".into());
        }
        ssh.stage(new.as_bytes())?;
        Some(ssh)
    } else {
        None
    };
    Ok((ssh, write_ssh))
}
// Keep the ordered owner prompts and publication flow together.
#[allow(clippy::too_many_lines)]
fn run_setup(args: &[String], interactive: bool, token_prompted: &mut bool) -> Result<(), String> {
    note(
        interactive,
        "Welcome",
        "This creates the hub's remote access in your Cloudflare account: one\ntunnel, two DNS names and two Access applications that admit only you\nwith an emailed one-time code. Run it once per fleet on your own computer.\nYou will need: a domain on Cloudflare, Zero Trust enabled for that\naccount, and about ten minutes. hub.toml (and, unless run with sudo, your\nSSH config) are written only after every Cloudflare check passes.",
    )?;
    let o = options(args, interactive)?;
    let hub = prepare_hub_output(&o)?;
    let (ssh, write_ssh) = prepare_ssh(&o, interactive, files::sudo_owner(), |message| {
        note(interactive, "Workstation SSH config", message)
    })?;
    // Print links without opening a browser or making unattended requests.
    note(interactive, "Create the setup token", &permissions(&o))?;
    // Deliberately unframed: keep the encoded URL one copyable logical line.
    println!("{TEMPLATE}");
    *token_prompted = true;
    let result: Result<(), String> = (|| {
        // Zeroizing clears buffers we own, not copies inside cliclack, stdin,
        // ureq's headers or allocator/OS buffers. No claim of complete memory erasure.
        let token = if interactive {
            Zeroizing::new(
                cliclack::password("Cloudflare user API token (hidden)")
                    .interact()
                    .map_err(|_| "setup cancelled")?,
            )
        } else {
            let mut value = Zeroizing::new(String::new());
            std::io::stdin()
                .lock()
                .take(4097)
                .read_line(&mut value)
                .map_err(|_| "cannot read token from stdin")?;
            while value.ends_with(['\n', '\r']) {
                value.pop();
            }
            value
        };
        if token.is_empty() || token.len() > 4096 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid token input".into());
        }
        #[cfg(test)]
        let base = std::env::var("VEG_TEST_CLOUDFLARE").ok();
        #[cfg(test)]
        let api = base.as_deref().map_or_else(
            || api::Api::new(&token),
            |base| api::Api::local(&token, base),
        );
        #[cfg(not(test))]
        let api = api::Api::new(&token);
        // Report an inactive token clearly before the read-only permission probe.
        verify(&api)?;
        let operator_needed = operator::setup_needed(&api, &o)?;
        let previous_operator = o
            .hub_checked
            .bytes
            .as_ref()
            .and_then(|bytes| files::parse_block(&o.hub, bytes).ok())
            .is_some_and(|block| block.cloudflare.operator_access.is_some());
        let plain = !interactive
            || args.iter().any(|s| s == "--plain")
            || std::env::var("VEG_PLAIN").as_deref() == Ok("1");
        let spinner = crate::iso::wizard::start_progress(plain, "Checking the token", false);
        let result = execute_progress(&api, &o, hub, ssh, &mut |stage| {
            if let Some(bar) = &spinner {
                bar.set_message(stage.to_owned());
            } else if stage != "Checking the token" {
                eprintln!("{stage}");
            }
        });
        crate::iso::wizard::finish_progress(
            spinner,
            if result.is_ok() {
                SUCCESS
            } else {
                "Setup stopped"
            },
            result.is_err(),
        );
        result?;
        if !operator_needed {
            if previous_operator {
                // Keeping the old secret could write a rotated (revoked) one; never rotate implicitly.
                eprintln!(
                    "The new hub block has no Assistant identity; run `veg cloudflare setup --operator-access` (this rotates it)"
                );
            }
            return Ok(());
        }
        let mut block = files::read_block(&o.hub)?;
        attach_operator(&mut block.cloudflare, operator::provision(&api, &o)?);
        let text = Zeroizing::new(toml::to_string(&block).map_err(|_| "cannot encode hub block")?);
        let mut output = files::Output::prepare_private(&o.hub, true)?;
        output.stage(text.as_bytes())?;
        output.publish()?;
        Ok(())
    })();
    result?;
    note(
        interactive,
        "Verified",
        "Email-code login is ready. Both VegetableOS apps admit only the owner, with MFA disabled and 15-minute sessions. Shared organization MFA and App Launcher settings were left untouched; remove them manually if unused. Both hostnames redirect to your exact Access team. The hub will activate only the verified config.",
    )?;
    let ending = if write_ssh {
        format!("Cloudflare setup complete.\nSSH alias: veg-hub-{}", o.fleet)
    } else {
        "Cloudflare setup complete. Add the SSH alias shown above to ~/.ssh/config.".into()
    };
    if interactive {
        cliclack::outro(ending).map_err(|_| "terminal failed")?;
    } else {
        println!("{ending}");
    }
    Ok(())
}

#[cfg(test)]
mod tests;

// Called only by the owner-side media builder, never by installed services.
thread_local! {
    pub(crate) static INLINE_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static INLINE_ARGS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static INLINE_BLOCK: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn inline_recovery() {
    INLINE_BLOCK.with(|p| { if let Some(path) = p.borrow().as_ref() {
        eprintln!("Cloudflare resources remain. Saved hub block: {}. Rerun: veg iso personalize --hub-block '{}' --config <config> --iso <generic> --out <new-output>", path.display(), path.display());
    }});
}
pub(crate) fn inline(fleet: Option<&str>, extra: &[String]) -> Result<files::HubBlock, String> {
    let inherited = INLINE_ARGS.with(|a| a.borrow().clone());
    let extra = if extra.is_empty() { &inherited } else { extra };
    if let Some(expected) = fleet
        && extra
            .windows(2)
            .any(|pair| pair[0] == "--fleet-id" && pair[1] != expected)
    {
        return Err("--fleet-id differs from the config fleet ID; use the same fleet ID before running setup".into());
    }
    let output = extra
        .windows(2)
        .find(|p| p[0] == "--hub-out")
        .map_or(Path::new("hub.toml"), |p| Path::new(&p[1]));
    if output.symlink_metadata().is_ok() {
        return Err(format!(
            "{} already exists; reuse it with --hub-block {}. To rotate a live tunnel, run veg cloudflare setup explicitly.",
            output.display(),
            output.display()
        ));
    }
    let mut args = vec!["setup".to_owned()];
    args.extend_from_slice(extra);
    if !extra.iter().any(|s| s == "--hub-out") {
        args.extend(["--hub-out".into(), "hub.toml".into()]);
    }
    if let Some(id) = fleet.filter(|s| !s.is_empty())
        && !extra.iter().any(|s| s == "--fleet-id")
    {
        args.extend(["--fleet-id".into(), id.into()]);
    }
    INLINE_ACTIVE.with(|active| {
        active.set(true);
        let result = run(&args);
        active.set(false);
        result
    })?;
    let output = extra
        .windows(2)
        .find(|p| p[0] == "--hub-out")
        .map_or(Path::new("hub.toml"), |p| Path::new(&p[1]));
    let block = files::read_block(output)?;
    INLINE_BLOCK.with(|p| *p.borrow_mut() = Some(block.source.clone()));
    Ok(block)
}

fn operator_existing(args: &[String], interactive: bool) -> Result<(), String> {
    let o = options(args, interactive)?;
    note(interactive, "Create the setup token", &permissions(&o))?;
    println!("{TEMPLATE}");
    let token = if interactive {
        Zeroizing::new(
            cliclack::password("Cloudflare API token (hidden)")
                .interact()
                .map_err(|_| "cancelled")?,
        )
    } else {
        let mut s = Zeroizing::new(String::new());
        std::io::stdin()
            .lock()
            .take(4097)
            .read_line(&mut s)
            .map_err(|_| "cannot read token")?;
        while s.ends_with(['\n', '\r']) {
            s.pop();
        }
        s
    };
    if token.is_empty() || token.len() > 4096 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("invalid token".into());
    }
    let api = api::Api::new(&token);
    verify(&api)?;
    // Prove the SSH route before rotating: rotation revokes the previous secret.
    probe_hub(&o, &mut std::process::Command::new("ssh"))?;
    let identity = operator::provision(&api, &o)?;
    deliver_operator(&o, &identity, &mut std::process::Command::new("ssh"))?;
    println!("Assistant access installed. Revoke the setup API token: {REVOKE}");
    Ok(())
}

/// Check the owner's hub SSH route (Cloudflare Access sign-in plus passwordless sudo).
/// SSH and cloudflared errors stay visible; nothing secret is sent.
fn probe_hub(o: &Options, command: &mut std::process::Command) -> Result<(), String> {
    let alias = format!("veg-hub-{}", o.fleet);
    let ok = command
        .args([alias.as_str(), "sudo", "-n", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if ok {
        return Ok(());
    }
    Err(format!(
        "Cannot reach the hub as {alias} with passwordless sudo. Nothing was changed.\nSign in to Cloudflare Access once with: cloudflared access login https://{}\nThen check that `ssh {alias} sudo -n true` works, and rerun.",
        o.ssh
    ))
}
fn deliver_operator(
    o: &Options,
    identity: &veg_common::operator_access::Identity,
    command: &mut std::process::Command,
) -> Result<(), String> {
    use std::io::Write;
    let failed = "Hub delivery failed after the Assistant's Access secret was rotated, so the hub has no working Assistant identity. Fix the error shown above, then rerun veg cloudflare setup --operator-access.";
    let body =
        Zeroizing::new(serde_json::to_vec(&identity).map_err(|_| "identity encoding failed")?);
    let mut child = command
        .args([
            &format!("veg-hub-{}", o.fleet),
            "sudo",
            "-n",
            "veg-node",
            "operator-access",
            "import",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        // SSH, cloudflared and importer errors are static and secret-free.
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .map_err(|_| failed)?;
    let sent = child.stdin.take().ok_or(failed)?.write_all(&body);
    let status = child.wait().map_err(|_| failed)?;
    if sent.is_err() || !status.success() {
        return Err(failed.into());
    }
    Ok(())
}

// Provisioning happens after UI/SSH verification: bind the final MCP route too.
fn attach_operator(
    block: &mut veg_common::install_config::Cloudflare,
    identity: veg_common::operator_access::Identity,
) {
    block.operator_access = Some(identity);
    let digest = veg_common::tunnel::digest(veg_common::tunnel::from_hub(block).as_bytes());
    if let Some(record) = &mut block.access_verification {
        record.config_sha256 = digest;
    }
}
