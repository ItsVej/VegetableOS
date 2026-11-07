//! Bounded text-only OpenAI-compatible transport; no arbitrary guest URLs/headers.
use crate::frontend::Request;
use crate::{Broker, Result};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Cursor, Read},
    sync::{Arc, Mutex},
    time::Duration,
};
use tiny_http::{Header, Response, StatusCode};
use veg_common::ledger::RuleCode;
pub type Shared = Arc<Mutex<Broker>>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wire {
    OpenAi,
    Messages,
    Gemini,
}
const MAX_BODY: u64 = veg_common::MODEL_REQUEST_BYTES;
const MAX_EVENT: u64 = 4_194_304;
fn header(r: &Request, name: &'static str) -> String {
    r.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map_or_else(String::new, |h| h.value.to_string())
}
fn reply(r: Request, status: u16, msg: &str) {
    let _ = r.respond(
        Response::from_string(json!({"error":{"message":msg}}).to_string())
            .with_status_code(status),
    );
}
fn json_header() -> Header {
    Header::from_bytes("Content-Type", "application/json").unwrap_or_else(|()| unreachable!())
}
fn redact(v: &mut Value, secret: &str) {
    if secret.is_empty() {
        return;
    }
    match v {
        Value::String(s) => *s = s.replace(secret, "[redacted]"),
        Value::Array(a) => {
            for v in a {
                redact(v, secret);
            }
        }
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut v) in old {
                redact(&mut v, secret);
                o.insert(k.replace(secret, "[redacted]"), v);
            }
        }
        _ => {}
    }
}
fn usage(v: &Value) -> Option<u64> {
    let u = if v["usage"].is_object() {
        &v["usage"]
    } else {
        &v["response"]["usage"]
    };
    let a = u["input_tokens"]
        .as_u64()
        .or_else(|| u["prompt_tokens"].as_u64())?;
    let b = u["output_tokens"]
        .as_u64()
        .or_else(|| u["completion_tokens"].as_u64())?;
    let sum = a.checked_add(b)?;
    (u["total_tokens"].as_u64() == Some(sum)).then_some(sum)
}
fn anthropic_input(u: &Value) -> Option<u64> {
    u["input_tokens"]
        .as_u64()?
        .checked_add(
            u.get("cache_creation_input_tokens")
                .map_or(Some(0), Value::as_u64)?,
        )?
        .checked_add(
            u.get("cache_read_input_tokens")
                .map_or(Some(0), Value::as_u64)?,
        )
}
fn anthropic_usage(v: &Value) -> Option<u64> {
    anthropic_input(&v["usage"])?.checked_add(v["usage"]["output_tokens"].as_u64()?)
}
fn text_only(v: &Value) -> bool {
    text_only_context(v, false, true)
}
fn text_only_context(v: &Value, tool: bool, root: bool) -> bool {
    match v {
        Value::Object(o)
            if o.get("type").is_some_and(|v| v == "tool_search")
                && o.get("execution").is_none_or(|v| v != "client") =>
        {
            false
        }
        Value::Object(o) => o.iter().all(|(k, v)| {
            // Tool inputs are opaque text data replayed by the client, never hosted tools.
            if o.get("type").is_some_and(|v| v == "tool_use") && k == "input" {
                return true;
            }
            // Only declarations carry opaque schemas; input items cannot hide media
            // behind arbitrary keys named parameters/properties.
            if tool && ["parameters", "input_schema"].contains(&k.as_str())
                || root && k == "client_metadata"
            {
                return true;
            }
            ![
                "image_url",
                "image",
                "audio",
                "file_id",
                "file_url",
                "previous_response_id",
                "conversation",
                "prompt",
                "background",
            ]
            .contains(&k.as_str())
                && (k != "type"
                    || v.as_str().is_some_and(|s| {
                        [
                            "local_shell",
                            "exec",
                            "agent_message",
                            "compaction",
                            "compaction_summary",
                            "context_compaction",
                            "compaction_trigger",
                            "configuration_update",
                            "ghost_snapshot",
                            "web_search_call",
                            "search",
                            "open_page",
                            "find_in_page",
                            "tool_search",
                            "tool_search_call",
                            "tool_search_output",
                            "namespace",
                            "grammar",
                            "json_object",
                            "additional_tools",
                            "reasoning",
                            "summary_text",
                            "reasoning_text",
                            "output_text",
                            "json_schema",
                            "custom",
                            "custom_tool_call",
                            "custom_tool_call_output",
                            "local_shell_call",
                            "local_shell_call_output",
                            "shell",
                            "tool_use",
                            "tool_result",
                            "thinking",
                            "redacted_thinking",
                            "enabled",
                            "disabled",
                            "adaptive",
                            "auto",
                            "any",
                            "tool",
                            "ephemeral",
                            "text",
                            "input_text",
                            "function",
                            "function_call",
                            "function_call_output",
                            "message",
                            "object",
                            "array",
                            "string",
                            "integer",
                            "number",
                            "boolean",
                            "null",
                        ]
                        .contains(&s)
                    }))
                && text_only_context(
                    v,
                    (k == "tools"
                        && (root
                            || tool
                            || o.get("type").is_some_and(|v| {
                                v == "additional_tools" || v == "tool_search_output"
                            })))
                        || (tool && k == "function"),
                    false,
                )
        }),
        Value::Array(a) => a.iter().all(|v| text_only_context(v, tool, false)),
        _ => true,
    }
}
/// Handle one request; errors never include an upstream body/header or credential.
pub fn handle(request: impl Into<Request>, shared: &Shared) -> Result<()> {
    let mut request = request.into();
    let token = header(&request, "Authorization")
        .strip_prefix("Bearer ")
        .unwrap_or("")
        .to_owned();
    let authentication = if request.url() == "/tenant" {
        shared.lock().map_err(|_| "lock")?.tenant_scope(&token)
    } else {
        shared.lock().map_err(|_| "lock")?.authenticate(&token)
    };
    let Ok((workspace, task)) = authentication else {
        static LAST_LOG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let now = crate::now();
        let last = LAST_LOG.load(std::sync::atomic::Ordering::Relaxed);
        if now > last
            && LAST_LOG
                .compare_exchange(
                    last,
                    now,
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .is_ok()
        {
            eprintln!("veg-broker: unauthenticated request refused");
        }
        reply(request, 401, "unauthorized");
        return Ok(());
    };
    if !shared.lock().map_err(|_| "lock")?.enter(&workspace) {
        reply(request, 429, "busy");
        return Ok(());
    }
    let slot = Slot {
        shared: shared.clone(),
        workspace,
    };
    let path = if request.url() == "/v1/messages?beta=true" {
        "/v1/messages".to_owned()
    } else {
        request.url().to_owned()
    };
    if path == "/tenant" && request.method() == &tiny_http::Method::Post {
        let result = request.body().and_then(|bytes| {
            tenant_request(shared, &token, &bytes, crate::tenant::node).map_err(io::Error::other)
        });
        match result {
            Ok(value) => {
                let _ = request
                    .respond(Response::from_string(value.to_string()).with_header(json_header()));
            }
            Err(_) => reply(request, 400, "tenant request refused"),
        }
        return Ok(());
    }
    let gemini = crate::gemini::Request::parse(&path);
    let anthropic = path == "/v1/messages";
    let wire = if gemini.is_some() {
        Wire::Gemini
    } else if anthropic {
        Wire::Messages
    } else {
        Wire::OpenAi
    };
    let muse_models = path == "/muse-code/models" && request.method() == &tiny_http::Method::Get;
    let models =
        (path == "/v1/models" && request.method() == &tiny_http::Method::Get) || muse_models;
    if !(models
        || request.method() == &tiny_http::Method::Post
            && (gemini.is_some()
                || ["/v1/chat/completions", "/v1/responses", "/v1/messages"]
                    .contains(&path.as_str())))
    {
        shared
            .lock()
            .map_err(|_| "lock")?
            .deny(&task, RuleCode::InvalidRequest)?;
        reply(request, 404, "invalid request");
        return Ok(());
    }
    let bytes = if models {
        Vec::new()
    } else {
        match request.body() {
            Ok(bytes) if bytes.len() as u64 <= MAX_BODY => bytes,
            _ => {
                shared
                    .lock()
                    .map_err(|_| "lock")?
                    .deny(&task, RuleCode::InvalidRequest)?;
                reply(request, 400, "invalid request");
                return Ok(());
            }
        }
    };
    let mut body: Value = if models {
        json!({})
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let request_model = gemini
        .as_ref()
        .map_or_else(
            || body["model"].as_str().unwrap_or(""),
            |g| g.effective_model(&body),
        )
        .to_owned();
    let config = shared.lock().map_err(|_| "lock")?.config.clone();
    let allowed = [
        "system",
        "thinking",
        "metadata",
        "top_k",
        "stop_sequences",
        "store",
        "include",
        "prompt_cache_key",
        "service_tier",
        "client_metadata",
        "model",
        "messages",
        "input",
        "instructions",
        "max_tokens",
        "max_completion_tokens",
        "max_output_tokens",
        "stream",
        "stream_options",
        "temperature",
        "top_p",
        "tools",
        "tool_choice",
        "parallel_tool_calls",
        "reasoning",
        "text",
        "response_format",
        "stop",
        "seed",
        "user",
    ];
    let valid_body = if gemini.is_some() {
        crate::gemini::valid(&body)
    } else {
        body.as_object()
            .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
            && text_only(&body)
            && (!anthropic
                || (crate::route::claude_model(&request_model)
                    && ["", "2023-06-01"]
                        .contains(&header(&request, "anthropic-version").as_str())))
            && body.get("store").is_none_or(|v| v == false)
            && body.get("include").is_none_or(|v| {
                v.as_array()
                    .is_some_and(|a| a.iter().all(|v| v == "reasoning.encrypted_content"))
            })
            && body.get("n").is_none_or(|v| v == 1)
            && body.get("stream").is_none_or(Value::is_boolean)
    };
    // Only approved dynamic routes discover models; catalog failures deny subscription-only models.
    let catalog = if (config.models.iter().any(|m| {
        crate::route::claude_model(m)
            || crate::route::grok_model(m)
            || crate::route::gemini_model(m)
            || crate::route::muse_model(m)
    }) || config.catalog_providers.iter().any(|p| p == "claude"))
        && (models
            || valid_body
                && (crate::route::claude_model(&request_model)
                    || crate::route::grok_model(&request_model)
                    || crate::route::gemini_model(&request_model)
                    || crate::route::muse_model(&request_model)))
    {
        let credential = shared.lock().map_err(|_| "lock")?.credential();
        if let Ok(catalog) = credential.and_then(|key| crate::route::model_catalog(&config, &key)) {
            catalog
        } else if models {
            // A dynamic catalog outage must not hide independently approved GPT models.
            Vec::new()
        } else {
            shared
                .lock()
                .map_err(|_| "lock")?
                .deny(&task, RuleCode::PolicyDenied)?;
            reply(request, 503, "models paused: subscription unavailable");
            return Ok(());
        }
    } else {
        Vec::new()
    };
    let served_models = crate::route::served_models(
        &config.models,
        &catalog,
        config.catalog_providers.iter().any(|p| p == "claude"),
    );
    let max = if gemini.is_some() {
        body["generationConfig"]["maxOutputTokens"].as_u64()
    } else if path == "/v1/responses" {
        body["max_output_tokens"].as_u64()
    } else {
        body["max_completion_tokens"]
            .as_u64()
            .or_else(|| body["max_tokens"].as_u64())
    };
    let max = if models {
        Some(0)
    } else {
        max.or(Some(if path == "/v1/responses" {
            config.max_output_tokens
        } else {
            config.default_output_tokens.min(config.max_output_tokens)
        }))
    };
    if !models
        && (bytes.len() as u64 > config.max_input_tokens
            || !valid_body
            || ((crate::route::grok_model(&request_model)
                || crate::route::muse_model(&request_model))
                && path != "/v1/responses")
            || (crate::route::gemini_model(&request_model) != gemini.is_some())
            || !served_models.contains(&request_model)
            || !shared
                .lock()
                .map_err(|_| "lock")?
                .model_allowed(&token, &request_model)
            || max.is_none_or(|n| n == 0 || n > config.max_output_tokens))
    {
        shared
            .lock()
            .map_err(|_| "lock")?
            .deny(&task, RuleCode::InvalidRequest)?;
        reply(request, 400, "invalid request");
        return Ok(());
    }
    let admission =
        shared
            .lock()
            .map_err(|_| "lock")?
            .begin_request(&token, &slot.workspace, &task);
    let request_id = match admission {
        Ok(id) => id,
        Err(e) => {
            reply(
                request,
                if e == "paused" {
                    429
                } else if [
                    "revoked",
                    "invalid scope",
                    "restore pending",
                    "restore barrier unavailable",
                ]
                .contains(&e.as_str())
                {
                    401
                } else {
                    503
                },
                if e == "paused" {
                    "paused"
                } else {
                    "admission failed"
                },
            );
            return Ok(());
        }
    };
    let mut guard = UsageRecord {
        shared: shared.clone(),
        id: request_id,
        usage: None,
        rejected: false,
        done: false,
    };
    if models {
        guard.usage = Some(0);
        guard.finish()?;
        let data = json!({"object":"list","data":served_models.iter()
            .filter(|m| (!muse_models || *m == veg_common::MUSE_MODEL) && shared.lock().is_ok_and(|b| b.model_allowed(&token, m)))
            .map(|m| if muse_models {json!({"id":m,"object":"model","owned_by":"host","metadata":{"muse-code":{"release_date":"2026-10-12","is_hidden":false,"limit":{"context":1_007_997,"output":config.max_output_tokens.min(128_000)}}}})} else {json!({"id":m,"object":"model","owned_by":"host"})}).collect::<Vec<_>>()});
        request
            .respond(Response::from_string(data.to_string()).with_header(json_header()))
            .map_err(|_| "downstream")?;
        return Ok(());
    }
    let Some(base) = crate::route::subscription_origin(&config)? else {
        shared
            .lock()
            .map_err(|_| "lock")?
            .deny(&task, RuleCode::PolicyDenied)?;
        guard.rejected = true;
        guard.finish()?;
        reply(request, 503, "models paused: subscription unavailable");
        return Ok(());
    };
    let credential = shared.lock().map_err(|_| "lock")?.credential();
    let Ok(credential) = credential else {
        shared
            .lock()
            .map_err(|_| "lock")?
            .deny(&task, RuleCode::PolicyDenied)?;
        guard.rejected = true;
        guard.finish()?;
        reply(
            request,
            503,
            "models paused: subscription credential unavailable",
        );
        return Ok(());
    };
    let stream = gemini.as_ref().map_or(body["stream"] == true, |g| g.stream);
    if gemini.is_some() {
        body["generationConfig"]["maxOutputTokens"] = json!(max);
        // Client-local attribution is not upstream conversation state.
        body.as_object_mut().ok_or("body")?.remove("sessionId");
    } else if path == "/v1/responses" {
        body["max_output_tokens"] = json!(max);
        body.as_object_mut().ok_or("body")?.remove("max_tokens");
        body.as_object_mut()
            .ok_or("body")?
            .remove("max_completion_tokens");
    } else if anthropic {
        body["max_tokens"] = json!(max);
    } else {
        body.as_object_mut()
            .ok_or("body")?
            .remove("max_output_tokens");
        body.as_object_mut().ok_or("body")?.remove("max_tokens");
        body["max_completion_tokens"] = json!(max);
    }
    if stream && path == "/v1/chat/completions" {
        body["stream_options"] = json!({"include_usage":true});
    }
    // Disable environment proxies and redirects to keep host credentials confined.
    let sent = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let agent_config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_per_read(Some(Duration::from_secs(120)))
        .timeout_global(Some(Duration::from_secs(config.upstream_total_seconds)))
        .build();
    let agent = ureq::Agent::with_parts(
        agent_config,
        crate::transport::TrackedConnector(sent.clone()),
        ureq::unversioned::resolver::DefaultResolver::default(),
    );
    let Ok(_watchdog) = Watchdog::new(&agent, shared.clone(), token.clone()) else {
        // No upstream bytes were sent: release rather than charge worst case.
        guard.rejected = true;
        guard.finish()?;
        reply(request, 503, "upstream unavailable");
        return Ok(());
    };
    let upstream_path = gemini
        .as_ref()
        .map_or_else(|| path.clone(), |g| g.upstream_path(&request_model));
    let mut outbound = agent
        .post(format!("{}{upstream_path}", base.trim_end_matches('/')))
        .header("Content-Type", "application/json");
    if anthropic {
        outbound = outbound.header("anthropic-version", "2023-06-01");
    }
    if !credential.is_empty() {
        outbound = outbound.header("Authorization", format!("Bearer {credential}"));
    }
    let Ok(mut response) = outbound.send(body.to_string().as_bytes()) else {
        shared
            .lock()
            .map_err(|_| "lock")?
            .deny(&task, RuleCode::PolicyDenied)?;
        guard.rejected = !sent.load(std::sync::atomic::Ordering::Relaxed);
        guard.finish()?;
        reply(request, 503, "models paused: subscription unavailable");
        return Ok(());
    };
    if !response.status().is_success() {
        // 4xx rejects are confirmed non-generations; ambiguous 5xx keep the cap.
        shared
            .lock()
            .map_err(|_| "lock")?
            .deny(&task, RuleCode::PolicyDenied)?;
        guard.rejected = response.status().is_client_error();
        if response.status().is_server_error() {
            // v8.0.48 uses this distinct code for terminal OAuth failures.
            // Generic internal_server_error (including no-auth selection) is ambiguous.
            let mut bytes = Vec::new();
            if response
                .body_mut()
                .as_reader()
                .take(16_385)
                .read_to_end(&mut bytes)
                .is_ok()
                && bytes.len() <= 16_384
                && let Ok(error) = serde_json::from_slice::<Value>(&bytes)
            {
                guard.rejected = error["error"]["code"] == "upstream_authentication_required";
            }
        }
        guard.finish()?;
        let paused = matches!(response.status().as_u16(), 401 | 403 | 429 | 500..=599);
        reply(
            request,
            if paused { 503 } else { 502 },
            if paused {
                "models paused: subscription unavailable"
            } else {
                "request rejected"
            },
        );
        return Ok(());
    }
    if stream {
        let reader = Events {
            upstream: BufReader::new(response.into_body().into_reader()),
            token,
            pending: Cursor::new(Vec::new()),
            guard,
            secret: credential,
            completed: false,
            anthropic_input: None,
            wire,
            gemini_finished: false,
        };
        let h = Header::from_bytes("Content-Type", "text/event-stream").map_err(|()| "header")?;
        request
            .respond(Response::new(StatusCode(200), vec![h], reader, None, None))
            .map_err(|_| "downstream")?;
    } else {
        let mut data = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(MAX_EVENT + 1)
            .read_to_end(&mut data)
            .map_err(|_| "upstream body")?;
        if data.len() as u64 > MAX_EVENT {
            return Err("upstream body too large".into());
        }
        let mut v: Value = serde_json::from_slice(&data).map_err(|_| "upstream json")?;
        if wire == Wire::Gemini && (v.get("error").is_some() || !crate::gemini::finished(&v)) {
            guard.finish()?;
            reply(request, 503, "models paused: subscription unavailable");
            return Ok(());
        }
        guard.usage = if wire == Wire::Gemini {
            crate::gemini::usage(&v)
        } else if anthropic {
            anthropic_usage(&v)
        } else {
            usage(&v)
        };
        guard.finish()?;
        redact(&mut v, &credential);
        request
            .respond(Response::from_string(v.to_string()).with_header(json_header()))
            .map_err(|_| "downstream")?;
    }
    Ok(())
}
struct UsageRecord {
    shared: Shared,
    id: String,
    usage: Option<u64>,
    rejected: bool,
    done: bool,
}
impl UsageRecord {
    fn finish(&mut self) -> Result<()> {
        if !self.done {
            self.shared.lock().map_err(|_| "lock")?.finish_request(
                &self.id,
                self.usage,
                self.rejected,
            )?;
            self.done = true;
        }
        Ok(())
    }
}
impl Drop for UsageRecord {
    fn drop(&mut self) {
        if !self.done {
            self.usage = None;
            let _ = self.finish();
        }
    }
}
struct Events<R: Read> {
    upstream: BufReader<R>,
    token: String,
    pending: Cursor<Vec<u8>>,
    guard: UsageRecord,
    secret: String,
    completed: bool,
    anthropic_input: Option<u64>,
    wire: Wire,
    gemini_finished: bool,
}
impl<R: Read> Read for Events<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            if !self.completed
                && self
                    .guard
                    .shared
                    .lock()
                    .map_err(|_| io::Error::other("lock"))?
                    .authenticate(&self.token)
                    .is_err()
            {
                return Err(io::Error::other("access ended"));
            }
            let n = self.pending.read(out)?;
            if n > 0 {
                return Ok(n);
            }
            if self.completed {
                return Ok(0);
            }
            let mut data = String::new();
            let mut event = String::new();
            let mut size = 0;
            loop {
                let mut line = String::new();
                let n = self
                    .upstream
                    .by_ref()
                    .take(MAX_EVENT + 1 - size)
                    .read_line(&mut line)?;
                size += n as u64;
                if size > MAX_EVENT {
                    return Err(io::Error::other("event too large"));
                }
                if n == 0 {
                    if size == 0 && self.wire == Wire::Gemini && self.gemini_finished {
                        self.guard.finish().map_err(io::Error::other)?;
                        self.completed = true;
                        return Ok(0);
                    }
                    return Err(io::Error::other("incomplete stream"));
                }
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    break;
                }
                if let Some(s) = line.strip_prefix("data:") {
                    if !data.is_empty() {
                        data.push('\n');
                    }
                    data.push_str(s.trim_start());
                }
                if let Some(s) = line.strip_prefix("event:") {
                    s.trim().clone_into(&mut event);
                }
            }
            if data == "[DONE]" {
                if self.wire == Wire::Gemini {
                    return Err(io::Error::other("invalid Gemini terminal event"));
                }
                self.guard.finish().map_err(io::Error::other)?;
                self.completed = true;
            } else if !data.is_empty() {
                let mut v: Value =
                    serde_json::from_str(&data).map_err(|_| io::Error::other("invalid event"))?;
                if self.wire == Wire::Messages {
                    if v["type"] == "message_start" {
                        self.anthropic_input = anthropic_input(&v["message"]["usage"]);
                    } else if v["type"] == "message_delta" {
                        self.guard.usage = self
                            .anthropic_input
                            .and_then(|n| n.checked_add(v["usage"]["output_tokens"].as_u64()?));
                    }
                }
                if self.wire == Wire::OpenAi
                    && let Some(n) = usage(&v)
                {
                    self.guard.usage = Some(n);
                }
                if self.wire == Wire::Gemini {
                    if v.get("error").is_some() {
                        return Err(io::Error::other("upstream stream error"));
                    }
                    self.gemini_finished |= crate::gemini::finished(&v);
                    if v.get("usageMetadata").is_some() {
                        self.guard.usage = crate::gemini::usage(&v);
                    }
                }
                let completed = self.wire == Wire::OpenAi
                    && [
                        "response.completed",
                        "response.incomplete",
                        "response.failed",
                    ]
                    .iter()
                    .any(|t| v["type"] == *t)
                    || (self.wire == Wire::Messages && v["type"] == "message_stop");
                redact(&mut v, &self.secret);
                data = v.to_string();
                if completed {
                    self.guard.finish().map_err(io::Error::other)?;
                    self.completed = true;
                }
            } else {
                continue;
            }
            // Event names are structural, not upstream diagnostic text.
            let prefix = if event
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && !event.is_empty()
            {
                format!(
                    "event: {}\n",
                    if self.secret.is_empty() {
                        event
                    } else {
                        event.replace(&self.secret, "redacted")
                    }
                )
            } else {
                String::new()
            };
            self.pending = Cursor::new(format!("{prefix}data: {data}\n\n").into_bytes());
        }
    }
}

struct Slot {
    shared: Shared,
    workspace: String,
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut b) = self.shared.lock() {
            b.leave(&self.workspace);
        }
    }
}
/// Validate host settings before any request can reserve spend.
pub fn validate_upstream(config: &crate::Config, owner: (u32, u32)) -> Result<()> {
    crate::route::subscription_origin(config)?;
    if let Some(path) = &config.credential_file {
        crate::private_file(path, owner)?;
        let credential = std::fs::read_to_string(path).map_err(|_| "credential unavailable")?;
        if credential.trim().is_empty() || credential.trim().bytes().any(|b| b <= 32 || b >= 127) {
            return Err("invalid credential".into());
        }
    }
    Ok(())
}

/// Each request owns an agent, so shutdown closes only this upstream.
struct Watchdog {
    stop: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    agent: ureq::Agent,
}
impl Watchdog {
    fn new(agent: &ureq::Agent, shared: Shared, token: String) -> io::Result<Self> {
        let (stop, rx) = std::sync::mpsc::channel();
        let cancel = agent.clone();
        let thread = spawn_watchdog(move || {
            while matches!(
                rx.recv_timeout(Duration::from_secs(1)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                if shared
                    .lock()
                    .map_or(true, |b| b.authenticate(&token).is_err())
                {
                    cancel.shutdown();
                    break;
                }
            }
        })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
            agent: agent.clone(),
        })
    }
}
#[cfg(test)]
thread_local! {
    static FAIL_SPAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn spawn_watchdog(f: impl FnOnce() + Send + 'static) -> io::Result<std::thread::JoinHandle<()>> {
    #[cfg(test)]
    if FAIL_SPAWN.replace(false) {
        return Err(io::Error::other("injected spawn failure"));
    }
    std::thread::Builder::new().spawn(f)
}
impl Drop for Watchdog {
    fn drop(&mut self) {
        self.agent.clone().shutdown();
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) fn tenant_request(
    shared: &Shared,
    token: &str,
    bytes: &[u8],
    call: impl FnOnce(&str, &str) -> Result<Value>,
) -> Result<Value> {
    let value = shared.lock().map_err(|_| "lock")?.tenant(token, bytes)?;
    if let (Some(action), Some(workspace)) =
        (value["node_action"].as_str(), value["workspace"].as_str())
    {
        // Identity was resolved at startup; action I/O holds no broker mutex.
        tenant_node(shared, token, action, workspace, call)
    } else {
        Ok(value)
    }
}

pub(crate) fn tenant_node(
    shared: &Shared,
    token: &str,
    action: &str,
    workspace: &str,
    call: impl FnOnce(&str, &str) -> Result<Value>,
) -> Result<Value> {
    shared.lock().map_err(|_| "lock")?.authenticate(token)?;
    let value = call(action, workspace)?;
    shared.lock().map_err(|_| "lock")?.authenticate(token)?;
    Ok(value)
}

#[cfg(test)]
mod review_tests {
    use super::*;
    #[test]
    #[allow(clippy::unwrap_used)]
    fn gemini_eof_requires_terminal_preserves_late_usage_and_honors_revocation() {
        use std::os::unix::fs::MetadataExt;
        let terminal = "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n";
        let usage = "data: {\"usageMetadata\":{\"promptTokenCount\":2,\"candidatesTokenCount\":3,\"thoughtsTokenCount\":1,\"totalTokenCount\":6}}\n\n";
        for (data, success, revoked) in [
            (format!("{terminal}{usage}"), true, false),
            (usage.to_owned(), false, false),
            ("data: [DONE]\n\n".to_owned(), false, false),
            (
                "data: {\"type\":\"response.completed\"}\n\n".to_owned(),
                false,
                false,
            ),
            (terminal.trim_end().to_owned(), false, false),
            (format!("{terminal}{usage}"), false, true),
        ] {
            let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
            let meta = dir.path().metadata().unwrap();
            let mut broker =
                Broker::open_owned(crate::Config::test(dir.path()), (meta.uid(), meta.gid()))
                    .unwrap();
            let token = broker.issue("ws", "task", 60).unwrap();
            let id = broker.begin_request(&token, "ws", "task").unwrap();
            if revoked {
                broker.revoke(&token).unwrap();
            }
            let shared = Arc::new(Mutex::new(broker));
            let mut events = Events {
                upstream: BufReader::new(Cursor::new(data)),
                token,
                pending: Cursor::new(Vec::new()),
                guard: UsageRecord {
                    shared: shared.clone(),
                    id,
                    usage: None,
                    rejected: false,
                    done: false,
                },
                secret: String::new(),
                completed: false,
                anthropic_input: None,
                wire: Wire::Gemini,
                gemini_finished: false,
            };
            assert_eq!(events.read_to_end(&mut Vec::new()).is_ok(), success);
            drop(events);
            let broker = shared.lock().unwrap();
            assert!(broker.requests.is_empty());
            assert_eq!(
                broker.workspace_usage.get("ws").map_or(0, |u| u.tokens),
                if success { 6 } else { 0 }
            );
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn failed_watchdog_spawn_replies_503_records_usage_and_workspace_slot() {
        use std::{
            io::Write,
            net::{TcpListener, TcpStream},
            os::unix::fs::MetadataExt,
        };
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let meta = dir.path().metadata().unwrap();
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        upstream.set_nonblocking(true).unwrap();
        let mut config = crate::Config::test(dir.path());
        config.upstream = Some(format!("http://{}", upstream.local_addr().unwrap()));
        config.workspace_concurrency = 1;
        let mut broker = Broker::open_owned(config, (meta.uid(), meta.gid())).unwrap();
        let token = broker.issue("ws", "task", 60).unwrap();
        let shared = Arc::new(Mutex::new(broker));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let data = json!({"model":"gpt-test","input":"hi","max_output_tokens":10}).to_string();
        write!(client, "POST /v1/responses HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{data}", data.len()).unwrap();
        let request = Request::read(listener.accept().unwrap().0, Duration::from_secs(2)).unwrap();
        FAIL_SPAWN.set(true);
        handle(request, &shared).unwrap();
        let mut line = String::new();
        BufReader::new(client).read_line(&mut line).unwrap();
        assert!(line.starts_with("HTTP/1.1 503"), "{line}");
        assert_eq!(
            upstream.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        let mut b = shared.lock().unwrap();
        assert_eq!(b.workspace_usage["ws"].tokens, 0);
        assert!(b.requests.is_empty());
        assert!(b.enter("ws"));
        b.leave("ws");
        // Request tracking and the concurrency slot are available immediately.
        assert!(b.begin_request(&token, "ws", "task").is_ok());
    }
    #[test]
    fn schemas_metadata_and_codex_history_are_text_compatible() {
        assert!(text_only(
            &json!({"tools":[{"type":"function","parameters":{
            "type":"object", "properties":{
                "type":{"type":["string","null"]}, "prompt":{"type":"string"},
                "image":{"type":"string"}, "background":{"type":"boolean"}
            }
        }},{"type":"local_shell"}], "client_metadata":{"type":"anything","image":"label"}})
        ));
        for kind in [
            "compaction",
            "compaction_summary",
            "context_compaction",
            "ghost_snapshot",
            "web_search_call",
            "configuration_update",
            "tool_search_call",
            "tool_search_output",
        ] {
            assert!(text_only(&json!({"input":[{"type":kind}]})));
        }
        assert!(!text_only(
            &json!({"input":[{"parameters":{"image_url":"remote"}}]})
        ));
        assert!(text_only(
            &json!({"tools":[{"type":"tool_search","execution":"client","parameters":{"type":"object"}}]})
        ));
        assert!(!text_only(
            &json!({"tools":[{"type":"tool_search","execution":"server"}]})
        ));
        for kind in ["web_search", "image_generation", "input_image"] {
            assert!(!text_only(&json!({"tools":[{"type":kind}]})));
        }
    }
}
