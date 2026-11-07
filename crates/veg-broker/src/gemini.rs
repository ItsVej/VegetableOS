//! Gemini URL compatibility and read-only usage accounting.
use serde_json::Value;

pub(crate) struct Request<'a> {
    pub model: &'a str,
    pub stream: bool,
}
impl<'a> Request<'a> {
    // The native ACP gateway sends the base Gemini ID plus thinkingLevel.
    // The subscription adapter catalogs the high-thinking variant explicitly.
    pub fn effective_model(&self, body: &Value) -> &str {
        if self.model == "gemini-3.8-flash"
            && body["generationConfig"]["thinkingConfig"]["thinkingLevel"] == "high"
        {
            veg_common::GEMINI_MODEL
        } else {
            self.model
        }
    }
    pub fn upstream_path(&self, model: &str) -> String {
        format!(
            "/v1beta/models/{model}:{}",
            if self.stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            }
        )
    }
    pub fn parse(path: &'a str) -> Option<Self> {
        let path = path.strip_prefix("/v1beta/models/")?;
        let (model, action) = path.split_once(':')?;
        if !crate::route::gemini_model(model) {
            return None;
        }
        let stream = match action {
            "generateContent" => false,
            "streamGenerateContent" | "streamGenerateContent?alt=sse" => true,
            _ => return None,
        };
        Some(Self { model, stream })
    }
}
/// Gemini total includes thinking and cached input. Refuse inconsistent totals;
/// missing counters remain unknown rather than guessing a cheaper amount.
pub(crate) fn usage(value: &Value) -> Option<u64> {
    let u = &value["usageMetadata"];
    let input = u["promptTokenCount"].as_u64()?;
    let output = u["candidatesTokenCount"].as_u64()?;
    let thinking = u.get("thoughtsTokenCount").map_or(Some(0), Value::as_u64)?;
    let sum = input.checked_add(output)?.checked_add(thinking)?;
    (u["totalTokenCount"].as_u64() == Some(sum)).then_some(sum)
}
pub(crate) fn finished(value: &Value) -> bool {
    value["candidates"].as_array().is_some_and(|a| {
        !a.is_empty()
            && a.iter().all(|candidate| {
                candidate["finishReason"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            })
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_paths_text_tools_and_usage() {
        assert!(
            Request::parse("/v1beta/models/gemini-3.8-flash:streamGenerateContent?alt=sse")
                .unwrap()
                .stream
        );
        for path in [
            "/v1beta/models/gemini-3.8-flash:countTokens",
            "/v1beta/models/gemini-3.8-flash:generateContent?key=secret",
            "/v1beta/models/gemini-%2f:generateContent",
            "/v1beta/models/grok-4.7:generateContent",
        ] {
            assert!(Request::parse(path).is_none());
        }
        assert_eq!(
            usage(
                &json!({"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":3,"thoughtsTokenCount":2,"totalTokenCount":15,"cachedContentTokenCount":4}})
            ),
            Some(15)
        );
        assert_eq!(
            usage(
                &json!({"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":3,"totalTokenCount":1}})
            ),
            None
        );
    }
}
