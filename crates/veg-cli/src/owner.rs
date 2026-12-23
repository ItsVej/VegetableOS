//! Owner management operations through the hub.
use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::cloudflare::files::Output;
use crate::workspace::{classify_ssh_error, default_ssh_config, hub_alias};
use veg_common::validation::valid_dns;

pub const USAGE: &str = "usage: veg owner recover [--finish]; register-start <exact-pwa-hostname> <https-origin> [--config <path>] [--out <path>]; register-finish <registration.json> [--config <path>]; approval-dismiss <request-id>";

pub(crate) trait SshTransport {
    fn preflight(&self, config: &Path, hub: &str) -> Result<(), String>;
    fn execute(
        &self,
        config: &Path,
        hub: &str,
        remote_args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Result<std::process::Output, String>;
    /// The SSH options that make another machine see the same key as the hub.
    fn identity(&self, _config: &Path, _hub: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    /// Like `execute`, for a machine that the SSH configuration does not name.
    fn execute_as(
        &self,
        config: &Path,
        destination: &str,
        _identity: &[String],
        remote_args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Result<std::process::Output, String> {
        self.execute(config, destination, remote_args, stdin)
    }
}

/// `ssh` with the owner's configuration, up to the destination.
fn ssh(config: &Path, identity: &[String]) -> std::process::Command {
    let mut command = std::process::Command::new("ssh");
    command.arg("-F").arg(config).args(identity);
    command.args(["-o", "ForwardAgent=no", "-o", "ServerAliveInterval=15"]);
    command
}
/// The installer's own setup gives the owner's key to `Host veg-hub-*` only. Read what applies to
/// the hub, so that a machine reached by address is offered the same key.
pub(crate) fn hub_identity(config: &Path, hub: &str) -> Result<Vec<String>, String> {
    let output = ssh(config, &[])
        .args(["-G", hub])
        .output()
        .map_err(|e| format!("cannot run ssh: {e}"))?;
    if !output.status.success() {
        return Err("cannot read the hub's SSH settings".into());
    }
    let home = std::env::home_dir().unwrap_or_default();
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_once(' '))
        .filter(|(key, value)| match *key {
            // Without a setting, ssh lists every default name. Those that are not there only make noise.
            "identityfile" => {
                value.contains('%')
                    || value
                        .strip_prefix("~/")
                        .map_or_else(|| PathBuf::from(value), |rest| home.join(rest))
                        .exists()
            }
            "identityagent" | "identitiesonly" => true,
            _ => false,
        })
        .map(|(key, value)| format!("-o{key}=\"{value}\""))
        .collect())
}

pub(crate) struct SystemSshTransport;

impl SshTransport for SystemSshTransport {
    fn preflight(&self, config: &Path, hub: &str) -> Result<(), String> {
        crate::workspace::preflight_ssh_config(config, hub)
    }

    fn execute(
        &self,
        config: &Path,
        hub: &str,
        remote_args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Result<std::process::Output, String> {
        self.execute_as(config, hub, &[], remote_args, stdin)
    }

    fn identity(&self, config: &Path, hub: &str) -> Result<Vec<String>, String> {
        hub_identity(config, hub)
    }

    fn execute_as(
        &self,
        config: &Path,
        hub: &str,
        identity: &[String],
        remote_args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Result<std::process::Output, String> {
        use std::io::IsTerminal;
        let is_term = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();

        let mut cmd = ssh(config, identity);
        if hub.contains('@') {
            // A machine reached by address, without a sign-in in between: it answers or it is off.
            cmd.args(["-o", "ConnectTimeout=10"]);
        }
        if is_term {
            cmd.stderr(std::process::Stdio::inherit());
        } else {
            cmd.args(["-o", "BatchMode=yes"]);
            cmd.stderr(std::process::Stdio::piped());
        }
        cmd.arg(hub);
        cmd.args(remote_args);
        // Without input, ssh would take what the owner types for the next question.
        cmd.stdin(if stdin.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        });
        cmd.stdout(std::process::Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| format!("cannot spawn ssh: {e}"))?;
        if let Some(input) = stdin {
            use std::io::Write;
            if let Some(mut cin) = child.stdin.take() {
                cin.write_all(input)
                    .map_err(|e| format!("cannot write to ssh stdin: {e}"))?;
            }
        }
        child
            .wait_with_output()
            .map_err(|e| format!("ssh execution failed: {e}"))
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    run_with_transport(&SystemSshTransport, args)
}

pub(crate) fn validate_rp_and_origin(rp: &str, origin: &str) -> Result<(), String> {
    if !valid_dns(rp, false) {
        return Err(format!("invalid RP hostname: {rp}"));
    }
    let url = url::Url::parse(origin).map_err(|e| format!("invalid origin URL: {e}"))?;
    if url.scheme() != "https" {
        return Err("origin scheme must be https".into());
    }
    if url.host_str() != Some(rp) {
        return Err(format!(
            "RP '{rp}' does not match origin host '{:?}'",
            url.host_str()
        ));
    }
    if url.origin().ascii_serialization() != origin {
        return Err(
            "origin must be canonical (no path, query, fragment, or non-default port)".into(),
        );
    }
    Ok(())
}

pub(crate) fn run_with_transport<T: SshTransport>(
    transport: &T,
    args: &[String],
) -> Result<(), String> {
    let action = args.first().map(String::as_str);
    match action {
        Some("recover") => crate::lost_passkey::run(transport, &args[1..]),
        Some("register-start") => handle_register_start(transport, &args[1..]),
        Some("register-finish") => handle_register_finish(transport, &args[1..]),
        Some("approval-dismiss") => match &args[1..] {
            [id] => dismiss_approval(id),
            _ => Err(USAGE.into()),
        },
        _ => Err(USAGE.into()),
    }
}

fn dismiss_approval(id: &str) -> Result<(), String> {
    if !veg_common::install_config::fleet::valid_hex(id, 32) {
        return Err("expected the 64-character request ID from Technical details".into());
    }
    let base = std::env::var("VEG_OWNER_URL").map_err(|_| "VEG_OWNER_URL required")?;
    let url = url::Url::parse(&base).map_err(|_| "invalid owner URL")?;
    let hostname = url.host_str().ok_or("owner URL must be an HTTPS origin")?;
    validate_rp_and_origin(hostname, base.trim_end_matches('/'))?;
    let jar = std::env::var("VEG_OWNER_COOKIE_JAR").map_err(|_| "VEG_OWNER_COOKIE_JAR required")?;
    let jar = std::fs::canonicalize(jar).map_err(|_| "owner cookie jar could not be opened")?;
    let jar = jar
        .to_str()
        .filter(|path| !path.contains('='))
        .ok_or("unsupported cookie jar path")?;
    let endpoint = format!(
        "{}/owner/approvals/dismiss",
        url.origin().ascii_serialization()
    );
    let body = serde_json::json!({"id": id}).to_string();
    let output = std::process::Command::new("/usr/bin/curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--max-time",
            "30",
            "--cookie",
            jar,
            "--header",
            "Content-Type: application/json",
            "--data",
            &body,
            &endpoint,
        ])
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !output.status.success()
        || !serde_json::from_slice::<Value>(&output.stdout)
            .is_ok_and(|result| result["status"] == "dismissed")
    {
        return Err("could not dismiss request; check the hub and your owner session".into());
    }
    println!("Request dismissed from Approvals.");
    Ok(())
}

fn validate_options(bytes: &[u8], rp: &str) -> Result<(), String> {
    if bytes.len() > 65536 {
        return Err("hub returned oversized registration options (maximum 64 KB)".into());
    }

    let json: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("invalid registration options JSON received from hub: {e}"))?;
    let public_key = json
        .get("publicKey")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            "invalid registration options returned by hub (missing or non-object publicKey)"
                .to_string()
        })?;
    let _challenge = public_key
        .get("challenge")
        .and_then(|c| c.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "invalid registration options returned by hub (missing or empty challenge)".to_string()
        })?;
    let hub_rp_id = public_key
        .get("rp")
        .and_then(|r| r.get("id"))
        .and_then(|id| id.as_str())
        .ok_or_else(|| {
            "invalid registration options returned by hub (missing rp.id)".to_string()
        })?;
    if hub_rp_id != rp {
        return Err(format!(
            "registration options rp.id '{hub_rp_id}' does not match requested RP '{rp}'"
        ));
    }

    Ok(())
}

fn handle_register_start<T: SshTransport>(transport: &T, args: &[String]) -> Result<(), String> {
    let mut rp = None;
    let mut origin = None;
    let mut config_path = None;
    let mut out_path = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => {
                let path = iter
                    .next()
                    .ok_or_else(|| format!("missing argument for --config. {USAGE}"))?;
                config_path = Some(PathBuf::from(path));
            }
            "--out" => {
                let path = iter
                    .next()
                    .ok_or_else(|| format!("missing argument for --out. {USAGE}"))?;
                out_path = Some(PathBuf::from(path));
            }
            s if s.starts_with("--") => {
                return Err(format!("unknown option: {s}. {USAGE}"));
            }
            val => {
                if rp.is_none() {
                    rp = Some(val);
                } else if origin.is_none() {
                    origin = Some(val);
                } else {
                    return Err(format!("unexpected argument: {val}. {USAGE}"));
                }
            }
        }
    }

    let rp = rp.ok_or_else(|| format!("missing RP hostname. {USAGE}"))?;
    let origin = origin.ok_or_else(|| format!("missing HTTPS origin. {USAGE}"))?;
    validate_rp_and_origin(rp, origin)?;

    // Reserve a private local output before creating a short-lived node ceremony.
    // Never replace an unrelated existing file, even when a previous attempt timed out.
    let dest = out_path.unwrap_or_else(|| PathBuf::from("options.json"));
    if dest
        .try_exists()
        .map_err(|e| format!("cannot inspect {}: {e}", dest.display()))?
    {
        return Err(format!(
            "{} already exists. Choose a new filename with --out (e.g. --out options2.json) or deliberately remove only this expired options file before starting a fresh ceremony.",
            dest.display()
        ));
    }
    let mut out = Output::prepare(&dest, false, true)?;

    let config_file = default_ssh_config(config_path)?;
    if !config_file.exists() {
        return Err(format!("SSH config not found at {}", config_file.display()));
    }
    let config_text = std::fs::read_to_string(&config_file)
        .map_err(|e| format!("cannot read {}: {e}", config_file.display()))?;
    let hub = hub_alias(&config_text)?;

    transport.preflight(&config_file, hub)?;

    let output = transport.execute(
        &config_file,
        hub,
        &[
            "/usr/bin/sudo",
            "-n",
            "/usr/bin/veg-node",
            "approve",
            "register-start",
            rp,
            origin,
            "--first-node",
        ],
        None,
    )?;

    if !output.status.success() {
        return Err(classify_ssh_error(
            output.status,
            &output.stderr,
            "start owner registration",
        ));
    }

    validate_options(&output.stdout, rp)?;

    out.stage(&output.stdout)?;
    out.publish()?;

    println!(
        "Saved registration options to {} (valid for 120 seconds).",
        dest.display()
    );
    println!("Open your VegetableOS app at {origin} to create your owner passkey.");
    println!(
        "If 120 seconds elapse or you need to retry, choose a new filename with --out or remove only this expired options file."
    );
    Ok(())
}

fn handle_register_finish<T: SshTransport>(transport: &T, args: &[String]) -> Result<(), String> {
    let mut file_path = None;
    let mut config_path = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => {
                let path = iter
                    .next()
                    .ok_or_else(|| format!("missing argument for --config. {USAGE}"))?;
                config_path = Some(PathBuf::from(path));
            }
            s if s.starts_with("--") => {
                return Err(format!("unknown option: {s}. {USAGE}"));
            }
            val => {
                if file_path.is_some() {
                    return Err(format!("unexpected argument: {val}. {USAGE}"));
                }
                file_path = Some(PathBuf::from(val));
            }
        }
    }

    let Some(input_file) = file_path else {
        return Err(format!(
            "missing registration response file. Provide the path to registration.json (e.g. `veg owner register-finish ~/Downloads/registration.json` or drag the file into your terminal). {USAGE}"
        ));
    };
    let metadata = std::fs::metadata(&input_file).map_err(|e| {
        format!(
            "cannot read {}: {e}. If the browser saved the file to your Downloads folder, supply its full path (e.g. `veg owner register-finish ~/Downloads/{}`) or drag the file into your terminal.",
            input_file.display(),
            input_file.display()
        )
    })?;
    if !metadata.is_file() {
        return Err(format!("{} is not a regular file", input_file.display()));
    }
    if metadata.len() > 65536 {
        return Err(format!(
            "registration response file {} is too large (maximum 64 KB)",
            input_file.display()
        ));
    }

    let data = std::fs::read(&input_file)
        .map_err(|e| format!("cannot read {}: {e}", input_file.display()))?;
    let json: Value = serde_json::from_slice(&data).map_err(|e| {
        format!(
            "invalid registration response JSON in {}: {e}",
            input_file.display()
        )
    })?;
    if !json.is_object() || json.get("response").is_none() || json.get("id").is_none() {
        return Err(format!(
            "{} does not contain a valid WebAuthn registration response",
            input_file.display()
        ));
    }

    let config_file = default_ssh_config(config_path)?;
    if !config_file.exists() {
        return Err(format!("SSH config not found at {}", config_file.display()));
    }
    let config_text = std::fs::read_to_string(&config_file)
        .map_err(|e| format!("cannot read {}: {e}", config_file.display()))?;
    let hub = hub_alias(&config_text)?;

    transport.preflight(&config_file, hub)?;

    let output = transport.execute(
        &config_file,
        hub,
        &[
            "/usr/bin/sudo",
            "-n",
            "/usr/bin/veg-node",
            "approve",
            "register-finish",
            "/dev/stdin",
        ],
        Some(&data),
    )?;

    if !output.status.success() {
        return Err(classify_ssh_error(
            output.status,
            &output.stderr,
            "finish owner registration",
        ));
    }

    println!("Owner registration completed successfully on hub.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::os::unix::process::ExitStatusExt;

    struct MockTransport {
        preflight_result: RefCell<Result<(), String>>,
        execute_result: RefCell<Result<std::process::Output, String>>,
        last_args: RefCell<Vec<String>>,
        last_stdin: RefCell<Option<Vec<u8>>>,
        preflight_called: RefCell<bool>,
        execute_called: RefCell<bool>,
    }

    impl MockTransport {
        fn new(stdout: Vec<u8>) -> Self {
            Self {
                preflight_result: RefCell::new(Ok(())),
                execute_result: RefCell::new(Ok(std::process::Output {
                    status: std::process::ExitStatus::from_raw(0),
                    stdout,
                    stderr: Vec::new(),
                })),
                last_args: RefCell::new(Vec::new()),
                last_stdin: RefCell::new(None),
                preflight_called: RefCell::new(false),
                execute_called: RefCell::new(false),
            }
        }

        fn failing(status_code: i32, stderr: &[u8]) -> Self {
            Self {
                preflight_result: RefCell::new(Ok(())),
                execute_result: RefCell::new(Ok(std::process::Output {
                    status: std::process::ExitStatus::from_raw(status_code << 8),
                    stdout: Vec::new(),
                    stderr: stderr.to_vec(),
                })),
                last_args: RefCell::new(Vec::new()),
                last_stdin: RefCell::new(None),
                preflight_called: RefCell::new(false),
                execute_called: RefCell::new(false),
            }
        }
    }

    impl SshTransport for MockTransport {
        fn preflight(&self, _config: &Path, _hub: &str) -> Result<(), String> {
            *self.preflight_called.borrow_mut() = true;
            self.preflight_result.borrow().clone()
        }

        fn execute(
            &self,
            _config: &Path,
            _hub: &str,
            remote_args: &[&str],
            stdin: Option<&[u8]>,
        ) -> Result<std::process::Output, String> {
            *self.execute_called.borrow_mut() = true;
            *self.last_args.borrow_mut() = remote_args.iter().map(ToString::to_string).collect();
            *self.last_stdin.borrow_mut() = stdin.map(<[u8]>::to_vec);
            self.execute_result.borrow().clone()
        }
    }

    #[test]
    fn a_machine_reached_by_address_gets_the_key_that_the_hub_gets() {
        let dir = tempfile::tempdir().unwrap();
        let (config, key) = (dir.path().join("config"), dir.path().join("owner key"));
        std::fs::write(&key, "").unwrap();
        // As the installer writes it, before the owner's own settings.
        std::fs::write(
            &config,
            format!(
                "Host veg-hub-*\n  IdentityFile \"{}\"\n  IdentityFile {}/gone\n  IdentitiesOnly yes\nHost *\n",
                key.display(),
                dir.path().display()
            ),
        )
        .unwrap();
        let hub = "veg-hub-00000000-0000-0000-0000-000000000001";
        let identity = hub_identity(&config, hub).unwrap();
        // `ssh -G` only reads the configuration; nothing connects.
        let effective = |identity: &[String]| {
            let output = ssh(&config, identity)
                .args(["-G", "sam@192.168.1.9"])
                .output()
                .unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        };
        let offered = format!("identityfile {}\n", key.display());
        assert!(!effective(&[]).contains(&offered));
        let effective = effective(&identity);
        assert!(effective.contains(&offered), "{effective}");
        assert!(!effective.contains("gone"));
        assert!(effective.contains("identitiesonly yes\n"));
        assert!(effective.contains("hostname 192.168.1.9\n"));
    }

    fn write_test_ssh_config(dir: &Path) -> PathBuf {
        let path = dir.join("ssh_config");
        let hub = "veg-hub-00000000-0000-0000-0000-000000000001";
        std::fs::write(&path, format!("Host {hub}\n  HostName 10.0.0.1\n")).unwrap();
        path
    }

    #[test]
    fn validate_rp_and_origin_accepts_valid_and_rejects_mismatch() {
        assert!(validate_rp_and_origin("hub.example.com", "https://hub.example.com").is_ok());
        assert!(validate_rp_and_origin("veg-hub.internal", "https://veg-hub.internal").is_ok());

        // Mismatched hostname
        assert!(validate_rp_and_origin("hub.example.com", "https://other.example.com").is_err());
        // Non-https
        assert!(validate_rp_and_origin("hub.example.com", "http://hub.example.com").is_err());
        // Trailing slash (non-canonical)
        assert!(validate_rp_and_origin("hub.example.com", "https://hub.example.com/").is_err());
        // Path (non-canonical)
        assert!(
            validate_rp_and_origin("hub.example.com", "https://hub.example.com/login").is_err()
        );
        // Invalid DNS
        assert!(validate_rp_and_origin("hub..example.com", "https://hub..example.com").is_err());
    }

    #[test]
    fn register_start_happy_path_writes_atomic_options_file() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let out_path = temp.path().join("options.json");

        let valid_options = serde_json::json!({
            "publicKey": {
                "challenge": "AQIDBA",
                "rp": { "name": "VegetableOS", "id": "hub.example.com" }
            }
        });
        let mock = MockTransport::new(serde_json::to_vec(&valid_options).unwrap());

        let args = vec![
            "register-start".to_string(),
            "hub.example.com".to_string(),
            "https://hub.example.com".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
            "--out".to_string(),
            out_path.to_str().unwrap().to_string(),
        ];

        run_with_transport(&mock, &args).unwrap();

        assert!(out_path.exists());
        let saved_bytes = std::fs::read(&out_path).unwrap();
        let saved_json: Value = serde_json::from_slice(&saved_bytes).unwrap();
        assert_eq!(saved_json, valid_options);

        // Check remote command args
        let args_used = mock.last_args.borrow();
        assert_eq!(
            *args_used,
            vec![
                "/usr/bin/sudo",
                "-n",
                "/usr/bin/veg-node",
                "approve",
                "register-start",
                "hub.example.com",
                "https://hub.example.com",
                "--first-node"
            ]
        );
    }

    #[test]
    fn register_start_rejects_invalid_hub_output() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let out_path = temp.path().join("options.json");

        // Hub returned non-JSON
        let mock = MockTransport::new(b"not json".to_vec());
        let args = vec![
            "register-start".to_string(),
            "hub.example.com".to_string(),
            "https://hub.example.com".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
            "--out".to_string(),
            out_path.to_str().unwrap().to_string(),
        ];
        let err = run_with_transport(&mock, &args).unwrap_err();
        assert!(err.contains("invalid registration options JSON"));

        // Hub returned JSON without publicKey
        let mock2 = MockTransport::new(b"{\"error\":\"something\"}".to_vec());
        let err2 = run_with_transport(&mock2, &args).unwrap_err();
        assert!(err2.contains("missing or non-object publicKey"));
    }

    #[test]
    fn register_start_refuses_existing_destination_without_starting_preflight_or_transport() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let out_path = temp.path().join("options.json");

        // Existing file with sentinel bytes
        let original_bytes = b"sentinel original bytes that must remain untouched";
        std::fs::write(&out_path, original_bytes).unwrap();

        let mock = MockTransport::new(b"{}".to_vec());

        let args = vec![
            "register-start".to_string(),
            "hub.example.com".to_string(),
            "https://hub.example.com".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
            "--out".to_string(),
            out_path.to_str().unwrap().to_string(),
        ];

        let err = run_with_transport(&mock, &args).unwrap_err();
        assert!(err.contains("already exists"));
        assert!(err.contains("Choose a new filename with --out"));

        // Verify preflight and execute were never invoked
        assert!(!*mock.preflight_called.borrow());
        assert!(!*mock.execute_called.borrow());

        // Verify bytes on disk remain completely unmodified
        assert_eq!(std::fs::read(&out_path).unwrap(), original_bytes);
    }

    #[test]
    fn register_start_fails_early_on_unwritable_destination_before_transport() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        // Child path inside a nonexistent folder
        let out_path = temp.path().join("nonexistent_subdir").join("options.json");

        let mock = MockTransport::new(b"{}".to_vec());

        let args = vec![
            "register-start".to_string(),
            "hub.example.com".to_string(),
            "https://hub.example.com".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
            "--out".to_string(),
            out_path.to_str().unwrap().to_string(),
        ];

        let _err = run_with_transport(&mock, &args).unwrap_err();
        assert!(!*mock.preflight_called.borrow());
        assert!(!*mock.execute_called.borrow());
        assert!(!out_path.exists());
    }

    #[test]
    fn register_start_rejects_missing_or_empty_challenge_or_mismatched_rp_id() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let out_path = temp.path().join("options.json");

        // Missing challenge
        let no_challenge = serde_json::json!({
            "publicKey": {
                "rp": { "name": "VegetableOS", "id": "hub.example.com" }
            }
        });
        let mock = MockTransport::new(serde_json::to_vec(&no_challenge).unwrap());
        let args = vec![
            "register-start".to_string(),
            "hub.example.com".to_string(),
            "https://hub.example.com".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
            "--out".to_string(),
            out_path.to_str().unwrap().to_string(),
        ];
        let err = run_with_transport(&mock, &args).unwrap_err();
        assert!(err.contains("missing or empty challenge"));

        // Empty challenge
        let empty_challenge = serde_json::json!({
            "publicKey": {
                "challenge": "",
                "rp": { "name": "VegetableOS", "id": "hub.example.com" }
            }
        });
        let mock2 = MockTransport::new(serde_json::to_vec(&empty_challenge).unwrap());
        let err2 = run_with_transport(&mock2, &args).unwrap_err();
        assert!(err2.contains("missing or empty challenge"));

        // Mismatched rp.id
        let wrong_rp = serde_json::json!({
            "publicKey": {
                "challenge": "AQIDBA",
                "rp": { "name": "VegetableOS", "id": "evil.example.com" }
            }
        });
        let mock3 = MockTransport::new(serde_json::to_vec(&wrong_rp).unwrap());
        let err3 = run_with_transport(&mock3, &args).unwrap_err();
        assert!(err3.contains("does not match requested RP"));

        // Non-object publicKey
        let string_pk = serde_json::json!({
            "publicKey": "not an object"
        });
        let mock4 = MockTransport::new(serde_json::to_vec(&string_pk).unwrap());
        let err4 = run_with_transport(&mock4, &args).unwrap_err();
        assert!(err4.contains("missing or non-object publicKey"));
    }

    #[test]
    fn register_finish_happy_path_pipes_stdin_to_node() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let reg_file = temp.path().join("registration.json");

        let response_json = serde_json::json!({
            "id": "cred_123",
            "rawId": "AQID",
            "type": "public-key",
            "response": {
                "clientDataJSON": "AQID",
                "attestationObject": "AQID"
            }
        });
        std::fs::write(&reg_file, serde_json::to_vec(&response_json).unwrap()).unwrap();

        let mock = MockTransport::new(b"".to_vec());

        let args = vec![
            "register-finish".to_string(),
            reg_file.to_str().unwrap().to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
        ];

        run_with_transport(&mock, &args).unwrap();

        let args_used = mock.last_args.borrow();
        assert_eq!(
            *args_used,
            vec![
                "/usr/bin/sudo",
                "-n",
                "/usr/bin/veg-node",
                "approve",
                "register-finish",
                "/dev/stdin"
            ]
        );

        let stdin_used = mock.last_stdin.borrow();
        assert!(stdin_used.is_some());
        let piped_json: Value = serde_json::from_slice(stdin_used.as_ref().unwrap()).unwrap();
        assert_eq!(piped_json, response_json);
    }

    #[test]
    fn register_finish_validates_file_size_and_schema() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let reg_file = temp.path().join("invalid.json");

        // Not valid JSON
        std::fs::write(&reg_file, b"not json").unwrap();
        let mock = MockTransport::new(b"".to_vec());
        let args = vec![
            "register-finish".to_string(),
            reg_file.to_str().unwrap().to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
        ];
        let err = run_with_transport(&mock, &args).unwrap_err();
        assert!(err.contains("invalid registration response JSON"));

        // Missing fields
        std::fs::write(&reg_file, b"{\"foo\":\"bar\"}").unwrap();
        let err2 = run_with_transport(&mock, &args).unwrap_err();
        assert!(err2.contains("valid WebAuthn registration response"));

        // Oversized file > 64KB
        let huge = vec![b' '; 70000];
        std::fs::write(&reg_file, &huge).unwrap();
        let err3 = run_with_transport(&mock, &args).unwrap_err();
        assert!(err3.contains("too large"));
    }

    #[test]
    fn register_finish_missing_file_provides_guided_path_hint() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let mock = MockTransport::new(b"".to_vec());

        // Without argument and no local registration.json
        let args = vec![
            "register-finish".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
        ];
        let err = run_with_transport(&mock, &args).unwrap_err();
        assert!(err.contains("missing registration response file"));
        assert!(err.contains("~/Downloads/registration.json"));
        assert!(err.contains("drag the file into your terminal"));

        // With non-existent path
        let args2 = vec![
            "register-finish".to_string(),
            "nonexistent.json".to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
        ];
        let err2 = run_with_transport(&mock, &args2).unwrap_err();
        assert!(err2.contains("cannot read nonexistent.json"));
        assert!(err2.contains("~/Downloads/nonexistent.json"));
    }

    #[test]
    fn register_ssh_failure_is_classified_without_leaks() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = write_test_ssh_config(temp.path());
        let reg_file = temp.path().join("registration.json");
        std::fs::write(
            &reg_file,
            b"{\"id\":\"x\",\"response\":{\"clientDataJSON\":\"a\"}}",
        )
        .unwrap();

        let mock = MockTransport::failing(255, b"Permission denied (publickey). SecretToken12345");
        let args = vec![
            "register-finish".to_string(),
            reg_file.to_str().unwrap().to_string(),
            "--config".to_string(),
            config_path.to_str().unwrap().to_string(),
        ];
        let err = run_with_transport(&mock, &args).unwrap_err();
        assert!(err.contains("SSH authentication failed"));
        assert!(!err.contains("SecretToken12345"));
    }
}
