//! Regenerate with cargo run -p veg-hub -- openapi.
use serde_json::{Value, json};
pub fn spec() -> Value {
    let mut paths = serde_json::Map::new();
    for (method, path) in crate::api::ROUTES {
        let mut operation = json!({
            "summary": format!("{} {}",method.to_uppercase(),path),
            "security":[{"AccessIdentity":[], "OwnerSession":[]}],
            "responses":{"200":{"description":"Result or canonical pending operation (not approval)"},"400":{"description":"Invalid request"},"403":{"description":"Owner session required; sessions cannot approve"},"409":{"description":"Node rejected operation or containment incomplete"},"503":{"description":"Node transport unavailable; fleet panic may be partial"}}
        });
        let parameters: Vec<_> = path
            .split('/')
            .filter_map(|s| s.strip_prefix('{')?.strip_suffix('}'))
            .map(|name| json!({"name":name,"in":"path","required":true,"schema":{"type":"string"}}))
            .collect();
        operation["parameters"] = json!(parameters);
        if *method == "post" && (*path == "/owner/approvals" || path.ends_with("/{name}")) {
            operation["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":if *path=="/owner/approvals"{json!({"$ref":"#/components/schemas/Approval"})}else{json!({"$ref":"#/components/schemas/Template"})}}}});
        }
        paths.entry(*path).or_insert_with(|| json!({}))[*method] = operation;
    }
    let mut spec = json!({"openapi":"3.1.0","info":{"title":"VegetableOS owner API","version":"0.1.0","description":"Loopback only. Every request requires a verified Access JWT. Owner API requires a passkey session bound to Access identity (renewed on use for 12 hours, at most 7 days); POST /auth/start and /auth/finish perform a separate single-use 48-byte challenge ceremony. Node verifies and consumes assertions. Tasks/completions project node telemetry. Queue is a bounded transport cache; node retains durable pending operations. Adopted nodes use a certificate-bound polling relay; unknown and offline nodes fail closed. Thaw retains revoked tokens."},"servers":[{"url":"http://127.0.0.1:9080"}],"paths":paths,"components":{"securitySchemes":{"AccessIdentity":{"type":"apiKey","in":"header","name":"Cf-Access-Jwt-Assertion"},"OwnerSession":{"type":"apiKey","in":"cookie","name":"__Host-veg-owner"}},"schemas":{"Approval":{"type":"object","additionalProperties":false,"required":["operation","assertion"],"properties":{"operation":{"type":"object","description":"Exact node-issued Operation: kind, node, target, parameters (string map), id (32 byte array), expires (Unix seconds)"},"assertion":{"type":"object","description":"WebAuthn PublicKeyCredential bound to operation digest"}}}}}});
    spec["components"]["schemas"]["Approval"]["properties"]["operation"] =
        json!({"$ref":"#/components/schemas/Operation"});
    spec["components"]["schemas"]["Operation"] = json!({
        "type":"object","additionalProperties":false,
        "required":["kind","node","target","parameters","id","expires"],
        "properties":{
            "kind":{"type":"string"},"node":{"type":"string"},"target":{"type":"string"},
            "parameters":{"type":"object","additionalProperties":{"type":"string"}},
            "id":{"type":"array","minItems":32,"maxItems":32,"items":{"type":"integer","minimum":0,"maximum":255}},
            "expires":{"type":"integer","minimum":0}
        }
    });
    let schemas = &mut spec["components"]["schemas"];
    let skill = json!({"type":"object","additionalProperties":false,"required":["name","repo","subpath","commit","enabled"],"properties":{"name":{"type":"string","maxLength":64},"repo":{"type":"string"},"subpath":{"type":"string"},"commit":{"type":"string","pattern":"^[a-f0-9]{40}$"},"enabled":{"type":"boolean"},"excluded_workspaces":{"type":"array","maxItems":256,"items":{"type":"string"}},"workspaces":{"type":["array","null"],"maxItems":256,"items":{"type":"string"}}}});
    schemas["InstructionEdit"] = json!({"type":"object","additionalProperties":false,"required":["agents","skills"],"properties":{"workspace_agents":{"type":"object","maxProperties":256,"additionalProperties":{"type":"string","maxLength":65536}},"revision":{"type":"string"},"agents":{"type":"string","maxLength":65536},"skills":{"type":"array","maxItems":16,"items":skill}}});
    schemas["Instructions"] = json!({"type":"object","required":["agents","skills","machines","revision"],"properties":{"workspace_agents":{"type":"object","additionalProperties":{"type":"string"}},"agents":{"type":"string"},"skills":{"type":"array","items":{"type":"object","additionalProperties":true}},"machines":{"type":"object","additionalProperties":{"type":"object","additionalProperties":true}},"revision":{"type":"string"},"store_error":{"type":["string","null"]}}});
    helper_schemas(schemas);

    schemas["Assertion"] = json!({"type":"object","required":["id","rawId","type","response"],"properties":{"id":{"type":"string"},"rawId":{"type":"string"},"type":{"type":"string","const":"public-key"},"response":{"type":"object","required":["clientDataJSON","authenticatorData","signature"],"properties":{"clientDataJSON":{"type":"string"},"authenticatorData":{"type":"string"},"signature":{"type":"string"},"userHandle":{"type":["string","null"]}}},"extensions":{"type":"object","additionalProperties":true}}});
    schemas["Approval"]["properties"]["assertion"] =
        json!({"$ref":"#/components/schemas/Assertion"});
    schemas["Pending"] = json!({"type":"object","required":["operation","digest"],"properties":{"operation":{"$ref":"#/components/schemas/Operation"},"digest":{"type":"string","pattern":"^[0-9a-f]{64}$"}}});
    schemas["Result"] = json!({"type":"object","required":["status"],"properties":{"status":{"type":"string","enum":["ok","frozen","thawed","updated","restored","applied"]},"egress":{"type":"string"},"tokens":{"type":"string"},"scope":{"type":"string"}}});
    schemas["Queue"] = json!({"type":"array","items":{"type":"object","required":["node","canonical"],"properties":{"expired":{"type":"boolean"},"node":{"type":"string"},"canonical":{"$ref":"#/components/schemas/Pending"}}}});
    schemas["Projection"] = json!({"type":"array","items":{"type":"object","required":["node","items"],"properties":{"node":{"type":"string"},"items":{"type":"array","items":{"type":"object","additionalProperties":true}}}}});
    schemas["FleetResult"] = json!({"type":"array","items":{"type":"object","required":["node","result"],"properties":{"node":{"type":"string"},"result":{"$ref":"#/components/schemas/Result"}}}});
    schemas["OpenAPI"] = json!({"type":"object","required":["openapi","info","paths","components"],"properties":{"openapi":{"type":"string"},"info":{"type":"object","additionalProperties":true},"paths":{"type":"object","additionalProperties":{"type":"object","additionalProperties":true}},"components":{"type":"object","additionalProperties":true},"servers":{"type":"array","items":{"type":"object","additionalProperties":true}}}});
    for (method, path) in crate::api::ROUTES {
        let op = &mut spec["paths"][*path][*method];
        if *method == "post" && *path == "/owner/instructions" {
            op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/InstructionEdit"}}}});
        }
        let local_read = *method == "get" && !path.contains("{node}") && *path != "/owner/models";
        let mut responses = json!({"200":{"description":"Success","content":{"application/json":{"schema":response_schema(method, path)}}},"403":{"description":"Owner session required"}});
        if *path == "/owner/workspace-ssh-key" {
            responses["503"] = json!({"description":"Workspace SSH key unavailable"});
        }
        if !local_read {
            for (code, description) in [
                ("400", "Invalid request"),
                ("409", "Node rejected operation or containment incomplete"),
                ("503", "Node transport unavailable"),
            ] {
                responses[code] = json!({"description":description,"content":{"text/plain":{"schema":{"type":"string"}}}});
            }
        }
        if path.ends_with("/{name}") || path.ends_with("/thaw") {
            responses["429"] = json!({"description":"Pending queue full"});
        }
        if *method == "post" && (*path == "/owner/approvals" || path.ends_with("/{name}")) {
            for code in ["413", "415", "422"] {
                responses[code] = json!({"description":"JSON extraction rejected request"});
            }
        }
        if let ("/owner/panic", Some(responses)) = (*path, responses.as_object_mut()) {
            responses.remove("409");
        }
        op["responses"] = responses;
    }
    let metrics = json!({"type":"object","additionalProperties":{"type":"number","minimum":0}});
    let mut series = json!({"type":"object","required":["node","workspace","trust","points","workspaces","alerts","active_alerts"],"properties":{
        "node":{"type":"string"},"workspace":{"type":["string","null"]},"trust":{"const":"untrusted"},
        "workspaces":{"type":"array","maxItems":32,"items":{"type":"string"}},
        "points":{"type":"array","maxItems":2016,"items":{"type":"object","required":["observed_at","metrics"],"properties":{"observed_at":{"type":"integer"},"metrics":metrics}}},
        "alerts":{"type":"array","maxItems":256,"items":{"type":"object","required":["id","node","workspace","rule","observed_at"],"properties":{"id":{"type":"integer"},"node":{"type":"string"},"workspace":{"type":"string"},"rule":{"type":"string","enum":["snapshots_stale","on_battery","battery_low","snapshots_stale_recovered","on_battery_recovered","battery_low_recovered","pool","memory_pressure","spend_near_ceiling","stuck_vm","node_offline","node_recovered","pool_recovered","memory_pressure_recovered","spend_near_ceiling_recovered","stuck_vm_recovered"]},"observed_at":{"type":"integer"}}}}
    }});
    series["properties"]["active_alerts"] = json!({"type":"array","items":{"type":"object","required":["id","node","workspace","rule","observed_at","metrics","last_seen"],"properties":{
        "id":{"type":["integer","null"]},"node":{"type":"string"},"workspace":{"type":"string"},
        "rule":{"type":"string","description":"Includes historical retired rules; spending alerts are no longer generated (decision 64)","enum":["snapshots_stale","on_battery","battery_low","pool","memory_pressure","spend_near_ceiling","stuck_vm","node_offline"]},
        "observed_at":{"type":["integer","null"],"description":"Start time; null for legacy active alerts whose history has expired."},
        "metrics":metrics,"last_seen":{"type":["integer","null"],"description":"Last reporting time at the start of an active outage."}
    }}});
    for path in [
        "/owner/nodes/{node}/metrics",
        "/owner/nodes/{node}/workspaces/{workspace}/metrics",
    ] {
        spec["paths"][path]["get"]["responses"]["200"]["content"] =
            json!({"application/json":{"schema":series}});
    }
    spec["paths"]["/owner/metrics"]["get"]["responses"]["200"]["content"] = json!({"application/json":{"schema":{"type":"array","maxItems":16,"items":{"type":"object","required":["node","last_seen"],"properties":{"node":{"type":"string"},"last_seen":{"type":"integer"}}}}}});
    extend_paths(&mut spec);
    spec
}
fn extend_paths(spec: &mut Value) {
    spec["paths"]["/owner/nodes/{node}/workspaces/{name}/windows-initial-password"]["get"]["responses"]
        ["200"] = json!({"description":"Owner-session-only initial Windows credential. Never cache or log.","content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":["username","password"],"properties":{"username":{"type":"string","const":"veg"},"password":{"type":"string","format":"password"}}}}}});
    let dismiss = &mut spec["paths"]["/owner/approvals/dismiss"]["post"];
    dismiss["summary"] = json!("Remove one request from the hub approval queue");
    dismiss["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"oneOf":[
        {"type":"object","additionalProperties":false,"required":["id"],
         "properties":{"id":{"type":"string","pattern":"^[0-9a-f]{64}$"}}},
        {"$ref":"#/components/schemas/Pending"}
    ]}}}});
    if let Some(responses) = dismiss["responses"].as_object_mut() {
        responses.remove("409");
        responses.remove("503");
        for code in ["413", "415", "422"] {
            responses.insert(
                code.into(),
                json!({"description":"JSON extraction rejected request"}),
            );
        }
    }
    for (path, methods) in [
        (
            "/owner/nodes/{node}/workspaces/{name}/t3-login",
            vec!["get", "post"],
        ),
        (
            "/owner/nodes/{node}/workspaces/{name}/t3-login/cancel",
            vec!["post"],
        ),
    ] {
        for method in methods {
            spec["paths"][path][method]["responses"]["200"]["content"] = json!({"application/json":{"schema":{"type":"object","required":["state"],"additionalProperties":false,"properties":{"state":{"enum":["idle","waiting","connected","failed","expired","cancelling"]},"url":{"type":["string","null"]},"code":{"type":["string","null"]},"reason":{"type":["string","null"]}},"description":"Ephemeral initiating-owner-session-only T3 login. Never cache, persist or log."}}});
        }
    }
    for action in ["start", "stop"] {
        let path = format!("/owner/nodes/{{node}}/workspaces/{{name}}/{action}");
        spec["paths"][&path]["post"]["description"] = json!(
            "Owner session only. Operates an existing approved workspace without widening its envelope. Not available through fleet MCP."
        );
        spec["paths"][&path]["post"]["responses"]["200"]["content"]["application/json"]["schema"] = json!({"type":"object","required":["status","workspace"],"properties":{"status":{"const":"ok"},"workspace":{"type":"string"}}});
        spec["paths"][&path]["post"]["responses"]["404"] =
            json!({"description":"Workspace not found"});
        spec["paths"][&path]["post"]["responses"]["409"]["description"] =
            json!("Closed owner-safe message: busy, already running, or refused");
    }
    let github = &mut spec["paths"]["/owner/nodes/{node}/github-connect"]["post"];
    github["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":["action"],"properties":{"action":{"type":"string","enum":["start","convert","prepare","status","bind","unbind"]},"workspace":{"type":"string"},"repository":{"type":"string"},"organization":{"type":"string","maxLength":39},"state":{"type":"string"},"code":{"type":"string"}}}}}});
    github["responses"]["200"]["content"]["application/json"]["schema"] = json!({"description":"Public manifest form, canonical pending operation, or redacted connection status. Never contains App credentials or tokens.","oneOf":[{"$ref":"#/components/schemas/Pending"},{"type":"object","required":["action","manifest"],"properties":{"action":{"type":"string"},"manifest":{"type":"object","additionalProperties":true}}},{"type":"object","required":["state","connection","reason"],"additionalProperties":true,"properties":{"state":{"type":"string"},"connection":{"type":"string"},"reason":{"type":"string"}}}]});
    let path = "/owner/nodes/{node}/workspaces";
    spec["paths"][path]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":["name"],"properties":{"whole_machine":{"type":"boolean","description":"Defaults to true when size_gib, vcpu and memory_gib are all omitted. The node computes fixed sizes and keeps host headroom."},"t3_connect":{"type":"boolean","default":true},"windows_license_reviewed":{"type":"boolean","description":"The owner reviewed and accepted the Windows license terms for this workspace."},"name":{"type":"string","pattern":"^[a-z]([a-z0-9-]{0,38}[a-z0-9])?$"},"template":{"type":"string","description":"Defaults to the node's current template."},"size_gib":{"type":"integer","minimum":1,"maximum":1024},"vcpu":{"type":"integer","minimum":1,"maximum":64},"memory_gib":{"type":"integer","minimum":1,"maximum":256}}}}}});
    spec["paths"][path]["post"]["responses"]["200"]["content"]["application/json"]["schema"] = json!({"type":"object","required":["status","workspace","t3_connect"],"properties":{"status":{"const":"created"},"workspace":{"type":"string"},"t3_connect":{"type":"boolean"}},"description":"Created directly for the signed-in owner session; the workspace is stopped until started."});
    spec["paths"]["/owner/nodes/{node}/start-work"]["get"]["responses"]["200"]["content"]["application/json"]
        ["schema"] = json!({"type":"object","additionalProperties":true,"properties":{"frozen":{"type":["boolean","null"],"description":"Read-only node containment state. Null or missing means unknown; keep Thaw reachable."}},"description":"Host-computed defaults, capacity, workspaces and setup guidance. Contains no credentials."});
    for path in [
        "/owner/nodes/{node}/model-login",
        "/owner/nodes/{node}/model-login/cancel",
        "/owner/nodes/{node}/model-login/callback",
    ] {
        for method in ["get", "post"] {
            if spec["paths"][path][method].is_object() {
                spec["paths"][path][method]["responses"]["200"]["content"]["application/json"]["schema"] = json!({"type":"object","required":["state"],"properties":{"state":{"enum":["idle","waiting","verified","failed","expired"]},"url":{"type":"string","description":"Allowlisted provider authorization URL"},"provider":{"type":"string"},"callback":{"type":"boolean"},"code":{"type":"string"},"expires_in":{"type":"integer"}},"description":"Ephemeral owner-session-only device code. Never persist, cache or log."});
            }
        }
    }
    spec["paths"]["/owner/nodes/{node}/model-login"]["post"]["parameters"] = json!([
        {"name":"node","in":"path","required":true,"schema":{"type":"string"}},
        {"name":"provider","in":"query","schema":{"enum":["codex","claude","antigravity","kimi","kimi-ai","xai","meta"],"default":"codex"}}
    ]);
    spec["paths"]["/owner/nodes/{node}/model-key"]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","required":["provider","api_key"],"additionalProperties":false,"properties":{"provider":{"type":"string","enum":["opencode","opencode-go"]},"api_key":{"type":"string","writeOnly":true,"maxLength":4096}}}}}});
    spec["paths"]["/owner/nodes/{node}/model-login/callback"]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","required":["url"],"additionalProperties":false,"properties":{"url":{"type":"string","maxLength":4096}}}}}});
    spec["paths"]["/owner/nodes/{node}/model-route"]["post"]["responses"]["200"]["content"]["application/json"]
        ["schema"] = json!({"$ref":"#/components/schemas/Pending"});
    spec["paths"]["/owner/nodes/{node}/workspace-delete"]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":["workspace"],"properties":{"workspace":{"type":"string"},"windows":{"type":"boolean","default":false}}}}}});
    spec["paths"]["/owner/nodes/{node}/workspace-delete"]["post"]["responses"]["200"]["content"] =
        json!({"application/json":{"schema":{"$ref":"#/components/schemas/Pending"}}});
    let network = json!({"type":"object","additionalProperties":false,"required":["other_workspaces","local_network","internet"],"properties":{"other_workspaces":{"type":"boolean"},"local_network":{"type":"boolean"},"internet":{"type":"boolean"}}});
    spec["paths"]["/owner/nodes/{node}/workspaces/{name}/network"]["post"]["requestBody"] =
        json!({"required":true,"content":{"application/json":{"schema":network.clone()}}});
    for method in ["get", "post"] {
        let operation = &mut spec["paths"]["/owner/nodes/{node}/workspaces/{name}/network"][method];
        operation["parameters"] = json!([
            {"name":"node","in":"path","required":true,"schema":{"type":"string"}},
            {"name":"name","in":"path","required":true,"schema":{"type":"string"}},
            {"name":"kind","in":"query","schema":{"type":"string","enum":["windows"]},"description":"Selects a Windows workspace. Omit for Ubuntu."}
        ]);
        operation["responses"]["200"]["content"] = json!({"application/json":{"schema":{"type":"object","required":["workspace","policy"],"properties":{"workspace":{"type":"string"},"policy":network,"rules":{"type":"array","items":{"type":"object","additionalProperties":true}},"restart_required":{"type":"boolean"}}}}});
    }
    spec["paths"]["/owner/nodes/{node}/workspaces/{name}/network"]["get"]["responses"]["200"]["content"]
        ["application/json"]["schema"]["properties"]["internal_ipv4"] = json!({"type":"string","format":"ipv4","description":"The IPv4 address reserved for the workspace on the internal network."});
    spec["paths"]["/owner/nodes/{node}/workspaces/{name}/restore"]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":["snapshot"],"properties":{"snapshot":{"type":"string","maxLength":64}}}}}});
    spec["paths"]["/owner/nodes/{node}/t3-connect"]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":["workspace","enabled"],"properties":{"workspace":{"type":"string"},"enabled":{"type":"boolean"}}}}}});
    spec["paths"]["/owner/nodes/{node}/t3-connect"]["post"]["responses"]["200"]["content"] = json!({"application/json":{"schema":{"type":"object","required":["status","restart_required","message"],"properties":{"status":{"const":"applied"},"restart_required":{"type":"boolean"},"message":{"type":"string"}}}}});
    push_paths(spec);
    recovery_paths(spec);
    spec["components"]["schemas"]["AccountRouting"] = json!({"type":"object","additionalProperties":false,"required":["enabled","subagents","ttl_minutes","rebind_on"],"properties":{"enabled":{"type":"boolean"},"subagents":{"type":"boolean"},"ttl_minutes":{"type":"integer","minimum":1,"maximum":1440},"rebind_on":{"enum":["quota","any"]}}});
    spec["paths"]["/owner/models"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]
        ["properties"]["routing"] = json!({"$ref":"#/components/schemas/AccountRouting"});
    spec["paths"]["/owner/models/routing"]["post"]["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/AccountRouting"}}}});
    shell_path(spec);
    desktop_path(spec);
}
fn desktop_path(spec: &mut Value) {
    let desktop = &mut spec["paths"]["/owner/nodes/{node}/workspaces/{name}/desktop"]["post"];
    desktop["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{
        "type":"object","additionalProperties":false,"required":["action","windows"],"properties":{
            "action":{"enum":["open","poll","close"]},
            "windows":{"type":"boolean"},
            "session":{"type":"string","pattern":"^[a-f0-9]{48}$"},
            "input":{"type":"array","maxItems":32,"items":{"oneOf":[
                {"type":"object","additionalProperties":false,"required":["keys"],"properties":{
                    "keys":{"type":"array","minItems":1,"maxItems":4,"items":{"type":"integer","minimum":1,"maximum":383}}
                }},
                {"type":"object","additionalProperties":false,"required":["x","y","button"],"properties":{
                    "x":{"type":"integer","minimum":0,"maximum":4095},
                    "y":{"type":"integer","minimum":0,"maximum":4095},
                    "button":{"type":"integer","minimum":1,"maximum":5}
                }},
                {"type":"object","additionalProperties":false,"required":["dx","dy","button"],"properties":{
                    "dx":{"type":"integer","minimum":-2048,"maximum":2048},
                    "dy":{"type":"integer","minimum":-2048,"maximum":2048},
                    "button":{"type":"integer","minimum":0,"maximum":5}
                }}
            ]}}
        }
    }}}});
    desktop["responses"]["200"]["content"]["application/json"]["schema"] = json!({
        "type":"object","required":["state"],"properties":{
            "state":{"enum":["waiting","open","closed"]},
            "session":{"type":"string"},
            "frame":{"type":["string","null"],"description":"Base64 PNG of the guest display"},
            "input_busy":{"type":"boolean","description":"The submitted input was not accepted and can be retried"},
            "frame_too_large":{"type":"boolean","description":"The current frame exceeded the transport limit"},
            "reason":{"enum":["frozen","stopped","busy","console_busy","unavailable",null]}
        }
    });
    if let Some(parameters) = desktop["parameters"].as_array_mut() {
        parameters.push(json!({
            "name":"x-vegetableos-desktop","in":"header","required":true,"schema":{"const":"1"}
        }));
    }
}
fn shell_path(spec: &mut Value) {
    let shell = &mut spec["paths"]["/owner/nodes/{node}/workspaces/{name}/shell"]["post"];
    shell["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{
    "type":"object","additionalProperties":false,"required":["action","windows"],"properties":{
        "action":{"enum":["open","poll","close"]},"windows":{"type":"boolean"},
        "session":{"type":"string","pattern":"^[a-f0-9]{48}$"},
        "host_key":{"type":"string","maxLength":512},
        "input":{"type":"string","maxLength":8192,"pattern":"^([a-f0-9]{2})*$"},
        "cols":{"type":"integer","minimum":1,"maximum":512},
        "rows":{"type":"integer","minimum":1,"maximum":256}
    }}}}});
    shell["responses"]["200"]["content"]["application/json"]["schema"] = json!({
    "type":"object","required":["state"],"properties":{
        "session":{"type":"string"},"state":{"enum":["waiting","open","closed"]},
        "output":{"type":"string","description":"Hex-encoded terminal bytes"},
        "message":{"type":["string","null"]}
    }});
    if let Some(parameters) = shell["parameters"].as_array_mut() {
        parameters.push(json!({
            "name":"x-vegetableos-terminal","in":"header","required":true,"schema":{"const":"1"}
        }));
    }
}
/// Fleet update progress: server-observed phases only.
fn update_schemas(schemas: &mut Value) {
    let phase = json!({"enum":["verifying","waiting","downloading","downloaded","restarting","healthy","failed","undone","undo_failed","rolled_back"]});
    let span = json!({"type":"object","required":["started_at"],"properties":{"started_at":{"type":"integer"},"finished_at":{"type":["integer","null"]}}});
    schemas["UpdateRollout"] = json!({"type":"object","required":["state"],"description":"Server-observed fleet update phases; IDs, digests, epoch seconds and fixed reasons only.","properties":{
        "state":{"enum":["consuming","staging","applying","restarting_hub","undoing","applied","failed","consume_refused","interrupted"]},
        "target":{"type":"object","properties":{"version":{"type":["string","null"]},"image_digest":{"type":["string","null"]}}},
        "operation_digest":{"type":"string"},"hub":{"type":"string"},
        "started_at":{"type":"integer"},"updated_at":{"type":"integer"},"finished_at":{"type":["integer","null"]},
        "current":{"type":["string","null"]},"restored":{"type":"boolean"},
        "nodes":{"type":"array","items":{"type":"object","required":["node","phase","since"],"properties":{
            "node":{"type":"string"},"phase":phase,"since":{"type":"integer"},"reason":{"type":["string","null"]},
            "phases":{"type":"object","additionalProperties":span}}}},
        "failure":{"type":["object","null"],"required":["node","step","reason"],"properties":{"node":{"type":"string"},"step":{"type":"string"},"reason":{"type":"string"}}},
        "error":{"type":"string"},"undo_failures":{"type":"array","items":{"type":"string"}}}});
    schemas["UpdateProgress"] = json!({"type":"object","required":["rollout","pending","now"],"properties":{"rollout":{"oneOf":[{"$ref":"#/components/schemas/UpdateRollout"},{"type":"null"}]},"pending":{"type":"boolean"},"now":{"type":"integer"}}});
}
fn response_schema(method: &str, path: &str) -> Value {
    match (method, path) {
        ("get", "/owner/models") => {
            json!({"type":"object","required":["accounts","models","models_available","providers"],"properties":{"accounts":{"type":"array","items":{"type":"object","required":["provider","name"],"properties":{"provider":{"enum":["codex","claude","anthropic","antigravity","kimi","kimi-ai","xai","meta"]},"name":{"type":"string"},"health":{"type":"string"},"quota":{"type":"string"}}}},"models":{"type":"array","items":{"type":"string"}},"models_available":{"type":"boolean"},"providers":{"type":"array","items":{"type":"string"}}},"description":"Redacted hub-only provider accounts and live model discovery; never credentials."})
        }
        ("post", "/owner/models/routing") => {
            json!({"type":"object","additionalProperties":false,"required":["routing","active"],"properties":{"routing":{"$ref":"#/components/schemas/AccountRouting"},"active":{"type":"boolean"}}})
        }
        ("post", "/owner/models/remove") => {
            json!({"type":"object","required":["state"],"properties":{"state":{"const":"signed-out"}}})
        }
        (_, "/owner/instructions") => json!({"$ref":"#/components/schemas/Instructions"}),
        ("get", "/owner/nodes" | "/owner/ledgers") => {
            json!({"type":"array","items":{"type":"object","additionalProperties":true}})
        }
        ("get", "/owner/nodes/{node}/paused-tasks") => {
            json!({"type":"array","items":{"type":"string"}})
        }
        ("get", "/owner/approvals") => json!({"$ref":"#/components/schemas/Queue"}),
        ("get", "/owner/updates/progress") => {
            json!({"$ref":"#/components/schemas/UpdateProgress"})
        }
        ("post", "/owner/approvals/dismiss") => {
            json!({"type":"object","required":["status"],"properties":{"status":{"const":"dismissed","type":"string"}}})
        }
        (_, "/owner/tasks" | "/owner/completions") => {
            json!({"$ref":"#/components/schemas/Projection"})
        }
        (_, "/owner/workspace-ssh-key") => {
            json!({"type":"object","additionalProperties":false,"required":["public_key"],"properties":{"public_key":{"type":"string"}}})
        }
        (_, "/owner/openapi.json") => json!({"$ref":"#/components/schemas/OpenAPI"}),
        (_, "/owner/panic") => json!({"$ref":"#/components/schemas/FleetResult"}),
        ("get", "/owner/nodes/{node}/workspaces/{name}/snapshots") => {
            json!({"type":"object","required":["scope","snapshots"],"properties":{"scope":{"type":"string"},"snapshots":{"type":"array","items":{"type":"object","required":["name","kind","created","expires"],"properties":{"name":{"type":"string"},"kind":{"enum":["clean","crash","tenant","change"]},"created":{"type":"integer"},"expires":{"type":"integer"}}}}}})
        }
        ("post", "/owner/nodes/{node}/workspaces/{name}/checkpoint") => {
            json!({"type":"object","required":["workspace","status"],"properties":{"workspace":{"type":"string"},"status":{"const":"ok"}}})
        }
        (
            "post",
            "/owner/nodes/{node}/thaw"
            | "/owner/nodes/{node}/remove"
            | "/owner/nodes/{node}/return"
            | "/owner/nodes/{node}/tasks/{task}/clear-pause"
            | "/owner/nodes/{node}/workspaces/{name}/restore",
        ) => {
            json!({"$ref":"#/components/schemas/Pending"})
        }
        _ => json!({"$ref":"#/components/schemas/Result"}),
    }
}

fn recovery_paths(spec: &mut Value) {
    let security = json!([{"AccessIdentity":[],"OwnerSession":[]}]);
    spec["paths"]["/owner/recovery"]["get"] = json!({"security":security,"responses":{
        "200":{"description":"The hub's locked recovery copy: when it was made, which members keep it, and why the last attempt failed, if it did. `saved_at` is null until the owner has a recovery code.","content":{"application/json":{"schema":{"type":"object","required":["saved_at","held_by","problem"],"properties":{"saved_at":{"type":["integer","null"],"minimum":0},"held_by":{"type":"array","items":{"type":"string"}},"problem":{"type":["string","null"]}}}}}},
        "403":{"description":"Owner passkey session required"}}});
    spec["paths"]["/owner/recovery/copy"]["get"] = json!({"security":security,"responses":{
        "200":{"description":"The locked copy. Only the owner's recovery code opens it.","content":{"application/octet-stream":{"schema":{"type":"string","format":"binary"}}}},
        "403":{"description":"Owner passkey session required"},
        "404":{"description":"No copy yet"}}});
}
fn push_paths(spec: &mut Value) {
    for (method, path, schema) in [
        ("get", "/owner/push", Value::Null),
        (
            "post",
            "/owner/push",
            json!({"type":"object","required":["endpoint","keys"],"additionalProperties":false,"properties":{"endpoint":{"type":"string"},"keys":{"type":"object","required":["p256dh","auth"],"additionalProperties":false,"properties":{"p256dh":{"type":"string"},"auth":{"type":"string"}}}}}),
        ),
        (
            "post",
            "/owner/push/revoke",
            json!({"type":"object","required":["id"],"additionalProperties":false,"properties":{"id":{"type":"string"}}}),
        ),
    ] {
        let mut op = json!({"security":[{"AccessIdentity":[],"OwnerSession":[]}],"responses":{"200":{"description":"Push settings","content":{"application/json":{"schema":{"type":"object","additionalProperties":true}}}},"403":{"description":"Owner passkey session required"},"400":{"description":"Invalid subscription"},"503":{"description":"Busy, retry"}}});
        if method == "get" {
            op["responses"]["200"]["content"]["application/json"]["schema"] = json!({"type":"object","required":["publicKey","devices","deliveryFailures"],"properties":{"publicKey":{"type":"string"},"devices":{"type":"array","items":{"type":"string"}},"deliveryFailures":{"type":"integer","minimum":0}}});
        }
        if !schema.is_null() {
            op["requestBody"] =
                json!({"required":true,"content":{"application/json":{"schema":schema}}});
        }
        spec["paths"][path][method] = op;
    }
}

fn helper_schemas(schemas: &mut Value) {
    mcp_schemas(schemas);
    update_schemas(schemas);
}
fn mcp_schemas(schemas: &mut Value) {
    let mcp_entry = json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["type","url"],"properties":{"type":{"const":"remote"},"url":{"type":"string","maxLength":512},"sse":{"type":"boolean"},"env_names":{"type":"array","maxItems":1,"items":{"type":"string"}}}},
        {"type":"object","additionalProperties":false,"required":["type","command"],"properties":{"type":{"const":"stdio"},"command":{"type":"string","maxLength":240},"args":{"type":"array","maxItems":32,"items":{"type":"string"}},"env_names":{"type":"array","maxItems":32,"items":{"type":"string"}}}},
        {"type":"object","additionalProperties":false,"required":["type","package"],"properties":{"type":{"const":"catalog"},"package":{"type":"string","enum":["clock","workspace-info"]}}}
    ]});
    let workspace_mcp = json!({"type":"object","maxProperties":256,"additionalProperties":{"type":"object","maxProperties":16,"additionalProperties":mcp_entry}});
    schemas["InstructionEdit"]["properties"]["workspace_mcp"] = workspace_mcp.clone();
    schemas["Instructions"]["properties"]["workspace_mcp"] = workspace_mcp;
    schemas["Instructions"]["properties"]["mcp_catalog"] =
        json!({"type":"array","items":{"type":"object","additionalProperties":{"type":"string"}}});
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_spec_is_checked_in() {
        let checked: serde_json::Value =
            serde_json::from_str(include_str!("../openapi.json")).unwrap();
        assert_eq!(checked, super::spec());
    }
}
