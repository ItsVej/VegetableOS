//! Bounded data for the owner's guest display and input relay.
use serde::{Deserialize, Serialize};

pub const MAX_PNG: usize = 640 * 1024;
pub const MAX_FRAME: usize = MAX_PNG.div_ceil(3) * 4;
pub const MAX_INPUT: usize = 32;

#[derive(Deserialize, Serialize)]
#[allow(missing_debug_implementations)] // Keystrokes can contain passwords.
#[serde(untagged, deny_unknown_fields)]
pub enum Input {
    Keys { keys: Vec<u16> },
    Click { x: u16, y: u16, button: u8 },
}

impl Input {
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::Keys { keys } => {
                (1..=4).contains(&keys.len())
                    && keys.iter().all(|key| matches!(key, 1..=127 | 257..=383))
            }
            Self::Click { x, y, button } => *x < 4096 && *y < 4096 && (1..=5).contains(button),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[allow(missing_debug_implementations)] // Do not expose keystrokes.
#[serde(deny_unknown_fields)]
pub struct Command {
    pub session: String,
    pub name: String,
    pub windows: bool,
    pub input: Vec<Input>,
}

#[derive(Default, Deserialize, Serialize)]
#[allow(missing_debug_implementations)] // Do not expose screen pixels.
#[serde(deny_unknown_fields)]
pub struct Report {
    pub session: Option<String>,
    pub frame: Option<String>,
    pub closed: Option<Closed>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    Frozen,
    Stopped,
    Busy,
    Unavailable,
}

#[must_use]
pub fn valid_png(png: &[u8]) -> bool {
    if png.len() > MAX_PNG || png.get(..16) != Some(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return false;
    }
    png.get(16..24).is_some_and(|bounds| {
        bounds
            .as_chunks::<4>()
            .0
            .iter()
            .all(|axis| (1..=4096).contains(&u32::from_be_bytes(*axis)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn desktop_accepts_only_bounded_clicks_and_key_chords() {
        let key: Input = serde_json::from_value(json!({"keys":[29,56,339]})).unwrap();
        assert!(key.valid());
        let outside: Input = serde_json::from_value(json!({"x":4096,"y":0,"button":1})).unwrap();
        assert!(!outside.valid());
        assert!(serde_json::from_value::<Input>(json!({"keys":[30],"command":"host"})).is_err());
    }
}
