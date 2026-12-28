//! Messages between the owner's browser and a workspace console, relayed by the hub.
//!
//! The console helper on the node writes length-prefixed messages: `u32` length, a type byte
//! and the payload. The hub passes them on unread, one WebSocket message each, and carries the
//! owner's input back as one JSON object per line.
use serde::{Deserialize, Serialize};

/// Frames follow the browser's pace, so a message is one compressed screen at most.
pub const MAX_MESSAGE: usize = 8 * 1024 * 1024;
/// UTF-8 bytes of copied text.
pub const MAX_CLIPBOARD: usize = 512 * 1024;
/// JSON may write one character as six.
pub const MAX_INPUT: usize = 6 * MAX_CLIPBOARD + 1024;
/// Message types the node and the hub write themselves.
pub const STATE: u8 = 1;
pub const CLOSED: u8 = 5;

/// What the owner does. Buttons are a mask: 1 left, 2 middle, 4 right.
#[derive(Deserialize, Serialize)]
#[allow(missing_debug_implementations)] // Keystrokes and copied text can contain passwords.
#[serde(tag = "t", rename_all = "lowercase", deny_unknown_fields)]
pub enum Input {
    /// A PC XT set 1 scancode; an E0-prefixed key is `0x100 | code`.
    Key {
        code: u16,
        down: bool,
    },
    Point {
        x: u16,
        y: u16,
        buttons: u8,
    },
    Move {
        dx: i16,
        dy: i16,
        buttons: u8,
    },
    Wheel {
        up: bool,
    },
    Clip {
        text: String,
    },
    Ack {
        frame: u32,
    },
    Release {},
}

impl Input {
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::Key { code, .. } => matches!(code, 1..=127 | 257..=383),
            Self::Point { x, y, buttons } => *x < 4096 && *y < 4096 && *buttons < 8,
            Self::Move { dx, dy, buttons } => {
                (-2048..=2048).contains(dx) && (-2048..=2048).contains(dy) && *buttons < 8
            }
            Self::Clip { text } => text.len() <= MAX_CLIPBOARD,
            Self::Wheel { .. } | Self::Ack { .. } | Self::Release {} => true,
        }
    }

    /// One checked line for the next hop, or nothing when the input is not acceptable.
    #[must_use]
    pub fn line(text: &str) -> Option<String> {
        if text.len() > MAX_INPUT {
            return None;
        }
        let input = serde_json::from_str::<Self>(text)
            .ok()
            .filter(Self::valid)?;
        let mut line = serde_json::to_string(&input).ok()?;
        line.push('\n');
        Some(line)
    }
}

/// The session a machine is asked to open.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub session: String,
    pub name: String,
    pub windows: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    Frozen,
    Stopped,
    Busy,
    ConsoleBusy,
    /// The owner opened a desktop on this machine somewhere else.
    Replaced,
    Unavailable,
}

/// A type byte and its payload, without the length.
#[must_use]
pub fn closed(reason: Option<Closed>) -> Vec<u8> {
    message(CLOSED, &serde_json::json!({ "reason": reason }))
}

#[must_use]
pub fn message(kind: u8, value: &serde_json::Value) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend_from_slice(value.to_string().as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bounded_input_becomes_a_line() {
        for good in [
            r#"{"t":"key","code":339,"down":true}"#,
            r#"{"t":"point","x":4095,"y":0,"buttons":7}"#,
            r#"{"t":"move","dx":-2048,"dy":5,"buttons":0}"#,
            r#"{"t":"wheel","up":false}"#,
            r#"{"t":"ack","frame":7}"#,
            r#"{"t":"release"}"#,
        ] {
            assert!(Input::line(good).is_some_and(|line| line.ends_with('\n')));
        }
        // Copied text stays on its line.
        let clip = Input::line("{\"t\":\"clip\",\"text\":\"a\\nb\"}").unwrap();
        assert_eq!(clip.matches('\n').count(), 1);
        for bad in [
            r#"{"t":"key","code":128,"down":true}"#,
            r#"{"t":"key","code":30}"#,
            r#"{"t":"point","x":4096,"y":0,"buttons":0}"#,
            r#"{"t":"point","x":1,"y":0,"buttons":8}"#,
            r#"{"t":"move","dx":2049,"dy":0,"buttons":0}"#,
            r#"{"t":"run","command":"host"}"#,
            r#"{"t":"key","code":30,"down":true,"command":"host"}"#,
            "[]",
        ] {
            assert!(Input::line(bad).is_none(), "{bad}");
        }
        let long = serde_json::json!({"t":"clip","text":"x".repeat(MAX_CLIPBOARD + 1)});
        assert!(Input::line(&long.to_string()).is_none());
    }
}
