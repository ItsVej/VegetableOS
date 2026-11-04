//! Prompt termination for host services, including private PID namespaces.
/// # Errors
/// Returns signal-handler installation errors.
pub fn install() -> Result<(), String> {
    ctrlc::set_handler(|| std::process::exit(0)).map_err(|e| e.to_string())
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    #[test]
    fn vej_shadow_sigterm_exits_promptly() {
        use std::{
            io::{BufRead, Write},
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        if std::env::var_os("VEJ_SIGNAL_CHILD").is_some() {
            super::install().unwrap();
            println!("ready");
            std::io::stdout().flush().unwrap();
            loop {
                std::thread::park();
            }
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "termination::tests::vej_shadow_sigterm_exits_promptly",
                "--nocapture",
            ])
            .env("VEJ_SIGNAL_CHILD", "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                if line.unwrap() == "ready" {
                    sender.send(()).unwrap();
                    break;
                }
            }
        });
        if receiver.recv_timeout(Duration::from_secs(5)).is_err() {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("handler readiness timed out");
        }
        assert!(
            Command::new("kill")
                .args(["-TERM", &child.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("SIGTERM exit took over one second");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
