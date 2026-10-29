//! Keep the active checkbox visible without colour; provide a frameless ASCII mode.
use cliclack::{StringCursor, Theme, ThemeState};

struct DefaultTheme;
impl Theme for DefaultTheme {}
struct WizardTheme {
    plain: bool,
}
fn ascii(text: &str) -> String {
    text.replace(['·', '—', '–'], "-").replace('…', "...")
}
impl Theme for WizardTheme {
    fn checkbox_symbol(&self, state: &ThemeState, selected: bool, active: bool) -> String {
        if !matches!(state, ThemeState::Active | ThemeState::Error(_)) {
            return String::new();
        }
        format!(
            "{} {}",
            if active { ">" } else { " " },
            if selected { "[x]" } else { "[ ]" }
        )
    }
    fn radio_symbol(&self, state: &ThemeState, selected: bool) -> String {
        if self.plain {
            if matches!(state, ThemeState::Active) && selected {
                ">".into()
            } else {
                " ".into()
            }
        } else {
            DefaultTheme.radio_symbol(state, selected)
        }
    }
    fn password_mask(&self) -> char {
        if self.plain {
            '*'
        } else {
            DefaultTheme.password_mask()
        }
    }
    fn format_intro(&self, title: &str) -> String {
        if self.plain {
            format!("{}\n\n", ascii(title))
        } else {
            DefaultTheme.format_intro(title)
        }
    }
    fn format_outro(&self, message: &str) -> String {
        if self.plain {
            format!("{}\n", ascii(message))
        } else {
            DefaultTheme.format_outro(message)
        }
    }
    fn format_outro_cancel(&self, message: &str) -> String {
        self.format_outro(message)
    }
    fn format_header(&self, state: &ThemeState, prompt: &str) -> String {
        if self.plain {
            format!("{}\n", ascii(prompt))
        } else {
            DefaultTheme.format_header(state, prompt)
        }
    }
    fn format_footer(&self, state: &ThemeState) -> String {
        self.format_footer_with_message(state, "")
    }
    fn format_footer_with_message(&self, state: &ThemeState, message: &str) -> String {
        if self.plain {
            match state {
                ThemeState::Error(e) => format!("Error: {}\n", ascii(e)),
                _ => format!("{}\n", ascii(message)),
            }
        } else {
            DefaultTheme.format_footer_with_message(state, message)
        }
    }
    fn format_input(&self, state: &ThemeState, cursor: &StringCursor) -> String {
        if self.plain {
            format!(
                "{}\n",
                self.cursor_with_style(cursor, &self.input_style(state))
            )
        } else {
            DefaultTheme.format_input(state, cursor)
        }
    }
    fn format_placeholder(&self, state: &ThemeState, cursor: &StringCursor) -> String {
        if self.plain {
            format!(
                "{}\n",
                self.cursor_with_style(cursor, &self.placeholder_style(state))
            )
        } else {
            DefaultTheme.format_placeholder(state, cursor)
        }
    }
    fn format_select_item(
        &self,
        state: &ThemeState,
        selected: bool,
        label: &str,
        hint: &str,
    ) -> String {
        if self.plain {
            let item = self.radio_item(state, selected, &ascii(label), &ascii(hint));
            if item.is_empty() {
                item
            } else {
                format!("{item}\n")
            }
        } else {
            DefaultTheme.format_select_item(state, selected, label, hint)
        }
    }
    fn format_multiselect_item(
        &self,
        state: &ThemeState,
        selected: bool,
        active: bool,
        label: &str,
        hint: &str,
    ) -> String {
        let item = self.checkbox_item(state, selected, active, label, "");
        let hint = if active
            && !hint.is_empty()
            && matches!(state, ThemeState::Active | ThemeState::Error(_))
        {
            format!(
                "{}{}\n",
                if self.plain { "      " } else { "│        " },
                if self.plain { ascii(hint) } else { hint.into() }
            )
        } else {
            String::new()
        };
        if item.is_empty() {
            return item;
        }
        if self.plain {
            format!("{}\n{hint}", ascii(&item))
        } else {
            format!("│  {item}\n{hint}")
        }
    }
    fn format_confirm(&self, state: &ThemeState, confirm: bool) -> String {
        if self.plain {
            format!(
                "{} {}\n",
                self.radio_item(state, confirm, "Yes", ""),
                self.radio_item(state, !confirm, "No", "")
            )
        } else {
            DefaultTheme.format_confirm(state, confirm)
        }
    }
    fn format_note_generic(&self, outro: bool, prompt: &str, message: &str) -> String {
        if self.plain {
            format!("{}\n{}\n\n", ascii(prompt), ascii(message))
        } else {
            DefaultTheme.format_note_generic(outro, prompt, message)
        }
    }
    fn format_log_with_spacing(&self, text: &str, symbol: &str, spacing: bool) -> String {
        if self.plain {
            format!("{}\n{}", ascii(text), if spacing { "\n" } else { "" })
        } else {
            DefaultTheme.format_log_with_spacing(
                text,
                symbol,
                spacing && text != crate::cloudflare::SUCCESS,
            )
        }
    }
    fn spinner_chars(&self) -> String {
        if self.plain {
            "|/-\\".into()
        } else {
            DefaultTheme.spinner_chars()
        }
    }
    fn format_progress_start(&self, template: &str, grouped: bool, last: bool) -> String {
        if self.plain {
            format!("{{spinner}} {}", ascii(template))
        } else {
            DefaultTheme.format_progress_start(template, grouped, last)
        }
    }
    fn format_progress_with_state(
        &self,
        msg: &str,
        grouped: bool,
        last: bool,
        state: &ThemeState,
    ) -> String {
        if self.plain {
            format!("{}\n", ascii(msg))
        } else {
            DefaultTheme.format_progress_with_state(msg, grouped, last, state)
        }
    }
}
pub(crate) fn install(plain: bool) {
    if plain || std::env::var_os("NO_COLOR").is_some() {
        console::set_colors_enabled(false);
        console::set_colors_enabled_stderr(false);
    }
    cliclack::set_theme(WizardTheme { plain });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_checkbox_and_plain_frames() {
        let theme = WizardTheme { plain: true };
        assert_ne!(
            theme.checkbox_symbol(&ThemeState::Active, false, true),
            theme.checkbox_symbol(&ThemeState::Active, false, false)
        );
        assert!(
            theme
                .checkbox_symbol(&ThemeState::Active, true, true)
                .starts_with('>')
        );
        let rendered = theme.format_note("Review", "Machine - hub");
        assert!(rendered.is_ascii());
        assert!(!rendered.contains('|'));
        assert_eq!(theme.password_mask(), '*');
        let theme = WizardTheme { plain: false };
        let label = "id_ed25519.pub  SHA256:kmYcvdi2GkPeWxB6XLjrZB8JHsy2Hm8luHMFp9GMvqk";
        let rendered = theme.format_multiselect_item(
            &ThemeState::Active,
            false,
            true,
            label,
            "Ed25519, comment laptop-2026…",
        );
        let lines: Vec<_> = rendered.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines
                .iter()
                .all(|line| console::measure_text_width(line) <= 80)
        );
        assert!(lines[0].contains(label));
        assert!(lines[1].ends_with("laptop-2026…"));
    }
}
