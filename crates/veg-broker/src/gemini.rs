//! The narrow text/tool Gemini gateway contract used by the pinned ACP runtime.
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
fn closed_object(value: &Value, fields: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|o| o.keys().all(|key| fields.contains(&key.as_str())))
}
fn optional(value: &Value, key: &str, valid: impl FnOnce(&Value) -> bool) -> bool {
    value.get(key).is_none_or(valid)
}
fn string(value: &Value) -> bool {
    value.is_string()
}
fn strings(value: &Value) -> bool {
    value.as_array().is_some_and(|a| a.iter().all(string))
}
fn function_name(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    })
}
fn part(value: &Value) -> bool {
    if !closed_object(
        value,
        &[
            "text",
            "functionCall",
            "functionResponse",
            "thought",
            "thoughtSignature",
        ],
    ) || ["text", "functionCall", "functionResponse"]
        .iter()
        .filter(|key| value.get(**key).is_some())
        .count()
        != 1
        || !optional(value, "thought", Value::is_boolean)
        || !optional(value, "thoughtSignature", string)
    {
        return false;
    }
    if let Some(text) = value.get("text") {
        return text.is_string();
    }
    if let Some(call) = value.get("functionCall") {
        return closed_object(call, &["name", "args", "id"])
            && function_name(&call["name"])
            && call["args"].is_object()
            && optional(call, "id", string);
    }
    if let Some(response) = value.get("functionResponse") {
        return closed_object(response, &["name", "response", "id"])
            && function_name(&response["name"])
            && response["response"].is_object()
            && optional(response, "id", string);
    }
    false
}
fn content(value: &Value) -> bool {
    closed_object(value, &["role", "parts"])
        && optional(value, "role", |role| {
            role.as_str()
                .is_some_and(|s| ["user", "model"].contains(&s))
        })
        && value["parts"]
            .as_array()
            .is_some_and(|parts| !parts.is_empty() && parts.iter().all(part))
}
fn generation(value: &Value) -> bool {
    closed_object(
        value,
        &[
            "maxOutputTokens",
            "temperature",
            "topP",
            "topK",
            "stopSequences",
            "candidateCount",
            "thinkingConfig",
        ],
    ) && optional(value, "maxOutputTokens", |v| {
        v.as_u64().is_some_and(|n| n > 0)
    }) && optional(value, "candidateCount", |v| v == 1)
        && optional(value, "temperature", |v| {
            v.as_f64().is_some_and(|n| (0.0..=2.0).contains(&n))
        })
        && optional(value, "topP", |v| {
            v.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n))
        })
        && optional(value, "topK", |v| {
            v.as_u64().is_some_and(|n| n > 0 && n <= 1024)
        })
        && optional(value, "stopSequences", strings)
        && optional(value, "thinkingConfig", |v| {
            closed_object(v, &["includeThoughts", "thinkingLevel", "thinkingBudget"])
                && optional(v, "includeThoughts", Value::is_boolean)
                && optional(v, "thinkingLevel", |v| {
                    v.as_str()
                        .is_some_and(|s| ["minimal", "low", "medium", "high"].contains(&s))
                })
                && optional(v, "thinkingBudget", |v| v.as_i64().is_some_and(|n| n >= -1))
        })
}
fn tools(value: &Value) -> bool {
    value.as_array().is_some_and(|tools| {
        tools.iter().all(|tool| {
            closed_object(tool, &["functionDeclarations"])
                && tool["functionDeclarations"]
                    .as_array()
                    .is_some_and(|functions| {
                        functions.iter().all(|f| {
                            closed_object(
                                f,
                                &["name", "description", "parameters", "parametersJsonSchema"],
                            ) && function_name(&f["name"])
                                && optional(f, "description", string)
                                && optional(f, "parameters", Value::is_object)
                                && optional(f, "parametersJsonSchema", Value::is_object)
                        })
                    })
        })
    })
}
/// Client function arguments/results and schemas are opaque JSON data, never
/// instructions to execute a hosted tool. Media and server-side state are refused.
pub(crate) fn valid(value: &Value) -> bool {
    closed_object(
        value,
        &[
            "contents",
            "systemInstruction",
            "generationConfig",
            "tools",
            "toolConfig",
            "sessionId",
        ],
    ) && value["contents"]
        .as_array()
        .is_some_and(|a| !a.is_empty() && a.iter().all(content))
        && optional(value, "systemInstruction", content)
        && optional(value, "generationConfig", generation)
        && optional(value, "tools", tools)
        && optional(value, "sessionId", |v| {
            v.as_str().is_some_and(|s| s.len() <= 128)
        })
        && optional(value, "toolConfig", |v| {
            closed_object(v, &["functionCallingConfig"])
                && closed_object(
                    &v["functionCallingConfig"],
                    &["mode", "allowedFunctionNames"],
                )
                && optional(&v["functionCallingConfig"], "mode", |v| {
                    v.as_str()
                        .is_some_and(|s| ["AUTO", "ANY", "NONE", "VALIDATED"].contains(&s))
                })
                && optional(&v["functionCallingConfig"], "allowedFunctionNames", |v| {
                    v.as_array().is_some_and(|a| a.iter().all(function_name))
                })
        })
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
                candidate["finishReason"].as_str().is_some_and(|s| {
                    [
                        "STOP",
                        "MAX_TOKENS",
                        "SAFETY",
                        "RECITATION",
                        "OTHER",
                        "BLOCKLIST",
                        "PROHIBITED_CONTENT",
                        "SPII",
                        "MALFORMED_FUNCTION_CALL",
                        "UNEXPECTED_TOOL_CALL",
                        "TOO_MANY_TOOL_CALLS",
                        "MISSING_THOUGHT_SIGNATURE",
                    ]
                    .contains(&s)
                })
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
        let mut body = json!({"contents":[{"role":"user","parts":[{"text":"hello"}]}],"generationConfig":{"maxOutputTokens":8192,"thinkingConfig":{"includeThoughts":true,"thinkingLevel":"high"}},"tools":[{"functionDeclarations":[{"name":"read_file","parameters":{"type":"OBJECT"}}]}]});
        assert!(valid(&body));
        body["contents"][0]["parts"] = json!([{"functionCall":{"name":"tool","args":{"type":"image","opaque":"data"}}},{"functionResponse":{"name":"tool","response":{"value":"done"}}}]);
        assert!(valid(&body));
        for part in [
            json!({"inlineData":{"mimeType":"image/png","data":"AA"}}),
            json!({"fileData":{"fileUri":"https://example.com"}}),
            json!({"executableCode":{"code":"hello"}}),
        ] {
            body["contents"][0]["parts"] = json!([part]);
            assert!(!valid(&body));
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
