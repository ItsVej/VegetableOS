//! Public console greeting. Never reads bootstrap material or tunnel credentials.
use qrcode::{QrCode, render::unicode};
use veg_common::install_config::OwnerAccess;
pub fn read() -> Result<String, String> {
    let owner: OwnerAccess = serde_json::from_slice(
        &std::fs::read("/etc/vegetableos/owner-access.json")
            .map_err(|_| "owner URL unavailable")?,
    )
    .map_err(|_| "invalid owner URL")?;
    if !owner.valid() {
        return Err("invalid owner URL".into());
    }
    render(&owner.hostname)
}
fn render(hostname: &str) -> Result<String, String> {
    let url = format!("https://{hostname}");
    let qr = QrCode::new(url.as_bytes())
        .map_err(|_| "URL too long")?
        .render::<unicode::Dense1x2>()
        .quiet_zone(true)
        .build();
    Ok(format!(
        "\x1b[1mYour garden is ready\x1b[0m\n\x1b[1m{url}\x1b[0m\n\x1b[30;47m{qr}\x1b[0m\nSign in with the code you got during setup\n"
    ))
}
#[cfg(test)]
mod tests {
    #[test]
    fn greeting_has_public_url_and_terminal_qr_only() {
        let text = super::render("vegos.example.com").unwrap();
        assert!(text.contains("Your garden is ready"));
        assert!(text.contains("https://vegos.example.com"));
        assert!(text.contains('█') || text.contains('▀') || text.contains('▄'));
        assert!(text.contains("Sign in with the code you got during setup"));
        assert!(!text.contains("bootstrap"));
    }
}
