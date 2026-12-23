//! Push messages that may leave from any machine of the fleet.
use serde::{Deserialize, Serialize};

/// A finished Web Push request for one of the owner's devices. The text is already encrypted
/// for that device, so a holder cannot write another. The signature lasts a day and covers
/// only the push service: until then a holder can repeat the message or send an unreadable one.
#[derive(Clone, Serialize, Deserialize)]
pub struct Message {
    pub url: String,
    pub authorization: String,
    pub body: Vec<u8>,
}
/// What members send on the hub's behalf when it has disappeared, and when it is back.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HubMessages {
    pub down: Vec<Message>,
    pub back: Vec<Message>,
    /// SHA-256 of the hub's current recovery copy, so members notice a newer one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
}
// Endpoints identify the owner's devices, and holding a message is enough to send it.
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message([redacted])")
    }
}
/// The browser vendors' push services. Nothing else may receive a message.
#[must_use]
pub fn known_host(host: &str) -> bool {
    matches!(
        host,
        "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
    ) || host
        .strip_suffix(".notify.windows.com")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}
