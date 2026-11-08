//! Fixed inference surface shared by local and authenticated fleet transports.
/// Native session hints are never authorization headers.
pub const HEADERS: &[&str] = &[
    "anthropic-version",
    "anthropic-beta",
    "openai-beta",
    "user-agent",
    "x-opencode-session",
    "x-claude-code-session-id",
    "x-claude-code-agent-id",
    "x-claude-code-parent-agent-id",
    "session-id",
    "session_id",
    "thread-id",
    "thread_id",
    "x-codex-parent-thread-id",
    "x-codex-turn-metadata",
    "x-openai-subagent",
    "x-http-session-id",
    "x-session-id",
    "x-session-affinity",
    "x-parent-session-id",
    "x-parent-session-affinity",
];
/// Only provider inference/catalog endpoints; no adapter management or tenant MCP.
#[must_use]
pub fn allowed(method: &str, uri: &str) -> bool {
    let path = uri.split('?').next().unwrap_or("");
    if method == "GET" {
        return path == "/v1/models";
    }
    if method != "POST" {
        return false;
    }
    if ["/v1/messages", "/v1/responses", "/v1/chat/completions"].contains(&path) {
        return true;
    }
    let Some(rest) = path.strip_prefix("/v1beta/models/") else {
        return false;
    };
    let Some((model, verb)) = rest.split_once(':') else {
        return false;
    };
    !model.is_empty()
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && ["generateContent", "streamGenerateContent"].contains(&verb)
}
#[cfg(test)]
mod tests {
    #[test]
    fn inference_surface_excludes_admin_paths_and_authorization() {
        for path in [
            "/v0/management/auth-files",
            "/tenant",
            "http://evil/v1/messages",
            "/v1beta/models/../admin:generateContent",
        ] {
            assert!(!super::allowed("POST", path));
        }
        assert!(super::allowed("POST", "/v1/messages?beta=true"));
        assert!(super::allowed(
            "POST",
            "/v1beta/models/gemini-future:streamGenerateContent?alt=sse"
        ));
        assert!(super::allowed("GET", "/v1/models"));
        assert!(
            !super::HEADERS
                .iter()
                .any(|h| h.contains("authorization") || h.contains("api-key"))
        );
    }
}
