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
    Relative { dx: i16, dy: i16, button: u8 },
}

impl Input {
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::Keys { keys } => {
                (1..=4).contains(&keys.len())
                    && keys.iter().enumerate().all(|(index, key)| {
                        matches!(key, 1..=127 | 257..=383) && !keys[..index].contains(key)
                    })
            }
            Self::Click { x, y, button } => *x < 4096 && *y < 4096 && (1..=5).contains(button),
            Self::Relative { dx, dy, button } => {
                (-2048..=2048).contains(dx) && (-2048..=2048).contains(dy) && *button <= 5
            }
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
    #[serde(default)]
    pub frame_too_large: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    Frozen,
    Stopped,
    Busy,
    ConsoleBusy,
    Unavailable,
}

#[must_use]
pub fn png_size(png: &[u8]) -> Option<(u16, u16)> {
    if png.len() > MAX_PNG || png.get(..16) != Some(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return None;
    }
    let width = u16::try_from(u32::from_be_bytes(png.get(16..20)?.try_into().ok()?)).ok()?;
    let height = u16::try_from(u32::from_be_bytes(png.get(20..24)?.try_into().ok()?)).ok()?;
    ((1..=4096).contains(&width) && (1..=4096).contains(&height)).then_some((width, height))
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
