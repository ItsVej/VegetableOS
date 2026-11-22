# OpenCode server API pin (#VOBP6T1)

Verified 2026-11-02 on a development host. The founder's “v2” is **not** a verified server
API version. OpenCode **1.19.5** serves **OpenAPI 3.1.0**, with
`info.title=opencode`, `info.version=1.0.0`, `info.description=opencode api`.
Do not interpret SDK `v2` imports as an HTTP `/v2` route or protocol promise.

## Reproducible evidence

Fetched the upstream
[npm Linux x64 package](https://registry.npmjs.org/opencode-linux-x64/-/opencode-linux-x64-1.19.5.tgz)
(SHA-256 `2d7cfc303decc6cbbcdb22ff1be258b03ce2b5eae57583545afc8f12c01dd5e0`).
Extracted only `package/bin/opencode`; `opencode --version` returned `1.19.5`.
Ran it locally with no real credentials:

```sh
OPENCODE_DISABLE_MODELS_FETCH=1 opencode serve --hostname 127.0.0.1 --port 19496
curl --fail http://127.0.0.1:19496/doc -o doc.json
jq '{openapi,info}' doc.json
```

The fetched `/doc` SHA-256 was
`eebb56042880e07c354e0ad0a31f70aab45f536adf5b40b6b1fd5abf4663417b`.
Also fetched the tag-specific, upstream-published
[OpenAPI document](https://raw.githubusercontent.com/anomalyco/opencode/v1.19.5/packages/sdk/openapi.json)
(SHA-256 `d224c1a7506ae981c8d4fc1a8d1f58ac185e27324f94d4daf1b8f84fc2552d26`).
Both report the version above and have identical path sets, including the endpoints below. These hashes
record observations, not a requirement that runtime formatting stays identical.
No upstream binary or full schema is redistributed in this repository.

## Endpoint contract for the host chat relay

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/doc` | Inspect runtime OpenAPI; fail closed on incompatible API |
| GET | `/global/health` | Read server version and health |
| POST / GET | `/session` | Create / list sessions |
| GET | `/session/{sessionID}` | Read session |
| GET | `/session/{sessionID}/message` | Read message history |
| POST | `/session/{sessionID}/prompt_async` | Submit prompt without blocking the stream |
| GET | `/event` | Server-sent events, including message updates |
| POST | `/session/{sessionID}/abort` | Cancel active work |
| GET | `/mcp` | Check pre-registered fleet MCP connection |

These are observed upstream routes reserved for P6T3 integration, not routes
published by this task. Newer `/api/session` routes also exist in the spec;
there is no need to guess or depend on them. P6T3 must scope sessions to the
owner and allowlist its required operations rather than relay arbitrary config,
authentication or filesystem endpoints. **#VOBP6T3 must never relay `/config`**
(GET or PATCH): its response exposes the broker task token as `apiKey`.

The [server documentation](https://opencode.ai/docs/server/) describes `/doc`,
headless `serve` and optional basic authentication. Basic authentication is
normally configured by `OPENCODE_SERVER_PASSWORD`; this deployment deliberately
enforces it on the host ingress instead, keeping the secret outside the guest.
The [MCP configuration documentation](https://opencode.ai/docs/mcp-servers/)
describes remote MCP registration; the recipe pre-registers only the host's
credential-injecting fleet proxy with OAuth disabled. The
[pinned provider source](https://github.com/anomalyco/opencode/blob/v1.19.5/packages/opencode/src/provider/provider.ts)
bundles `@ai-sdk/openai` and selects Responses for OpenAI, so the operator uses
`POST /v1/responses` on the broker without downloading an SDK in the guest.

Live Incus isolation, broker quota binding and browser streaming acceptance
remain integration checks. This API observation does not claim those passed.

The pinned upstream root package declares `packageManager=bun@1.4.4`; its
[third-party notices](https://github.com/oven-sh/bun/blob/bun-v1.4.4/LICENSE.md)
identify JavaScriptCore/WebCore (LGPL2) and tinycc (LGPL2.1), declared in the recipe.
The recipe configuration was also passed to the pinned server and read back
through `/config`: provider restriction, model, fleet MCP registration and
permissions were accepted. No provider credentials or real broker were used.
