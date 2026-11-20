//! Shared reviewed T3 runtime pin and guest installer (runtime-only licensing exception).
pub const VERSION: &str = "0.1.11";
pub const URL: &str =
    "https://github.com/pingdotgg/t3code/releases/download/v0.1.11/t3-0.1.11-linux-x64.tar.gz";
pub const SHA256: &str = "2b691c07f5bcb5adea4a863d5324aae7db21bd6d82280cec7787836dcaa013e1";
pub const READY: &str = r#"test -x "$HOME/.t3/runtime/versions/0.1.11/t3" && test "$(cat "$HOME/.t3/runtime/versions/0.1.11/.install-complete" 2>/dev/null)" = 0.1.11"#;
pub const INSTALL: &str = r#"set -eu
[ "$(uname -sm)" = 'Linux x86_64' ] || { echo 'T3 runtime requires Linux x86_64' >&2; exit 1; }
base="$HOME/.t3/runtime/versions"
dest="$base/0.1.11"
ready() { [ -x "$dest/t3" ] && [ "$(cat "$dest/.install-complete" 2>/dev/null)" = '0.1.11' ]; }
if ready; then exit 0; fi
mkdir -p "$base"
lock="$base/.0.1.11.install.lock"
(set -C; printf '%s\n' "$$" > "$lock") 2>/dev/null || { echo "T3 runtime install already locked; if no installation is running remove .0.1.11.install.lock and retry" >&2; exit 1; }
trap 'rm -f "$lock"' EXIT HUP INT TERM
if ready; then exit 0; fi
# Do not replace a partial or owner-managed installation silently.
[ ! -e "$dest" ] || { echo 'Incomplete T3 runtime exists; move it aside and retry' >&2; exit 1; }
stage=$(mktemp -d "$base/.vegetableos-XXXXXX")
trap 'rm -rf "$stage"; rm -f "$lock"' EXIT HUP INT TERM
tar -xzf - -C "$stage" --strip-components=1
"$stage/t3" --version >/dev/null
printf '0.1.11\n' > "$stage/.install-complete"
mv -T "$stage" "$dest"
"#;

/// Refuse unverified bytes before any guest transfer.
///
/// # Errors
/// Returns an error on read failure or a digest mismatch.
pub fn verify(mut input: impl std::io::Read) -> Result<(), String> {
    verify_digest(&mut input, SHA256)
}

fn verify_digest(mut input: impl std::io::Read, expected: &str) -> Result<(), String> {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = [0; 8192];
    loop {
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    let actual = digest.finish();
    if !actual
        .as_ref()
        .iter()
        .enumerate()
        .all(|(i, byte)| u8::from_str_radix(&expected[2 * i..2 * i + 2], 16).ok() == Some(*byte))
    {
        return Err("T3 runtime checksum mismatch; nothing was sent to the guest".into());
    }
    Ok(())
}

#[test]
fn accepts_known_sha256_vector_and_refuses_mismatch() {
    assert!(
        verify_digest(
            &b"abc"[..],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
        .is_ok()
    );
    assert!(verify(&b"abc"[..]).is_err());
}

#[test]
fn shared_runtime_scripts_and_url_match_the_version() {
    assert!(URL.contains(&format!("/v{VERSION}/t3-{VERSION}-linux-x64.tar.gz")));
    assert!(READY.contains(&format!("/versions/{VERSION}/t3")));
    assert!(INSTALL.contains(&format!("dest=\"$base/{VERSION}\"")));
    assert!(INSTALL.contains(&format!("printf '{VERSION}\\n'")));
}
