# MCP implementer's guide for V-O-U-Y VIDEO

Audience: the engineer who writes the VOUY MCP server and MCP client in Rust without an SDK.
Researched: 2026-12-23.
Goal: be conformant with the current revision, 2026-07-28, and still work with clients that use the older `initialize` handshake.

## 0. Sources and how to read this document

### 0.1 Primary sources

| Short name | What | Version read |
| --- | --- | --- |
| SPEC | github.com/modelcontextprotocol/modelcontextprotocol, `docs/specification/<revision>` | commit `fb2bcf7ed6be7c262d60b4323690b08d08b8c1ad` |
| SCHEMA | same repository, `schema/<revision>/schema.ts` and `schema/2026-07-28/examples` | same commit |
| TASKS | github.com/modelcontextprotocol/ext-tasks, `specification/2026-07-28/tasks.md` and `schema/2026-07-28/schema.ts` | commit `09781e8` |
| SUITE | github.com/modelcontextprotocol/conformance, the official test suite | commit `42652fa` |
| TS-SDK | github.com/modelcontextprotocol/typescript-sdk, used only to see how a real dual-era peer behaves | shallow clone, December 2026 |
| CC-DOCS | code.claude.com/docs/en/mcp, Claude Code documentation | read 2026-12-23 |

Published pages have the form `https://modelcontextprotocol.io/specification/2026-07-28/...`.

### 0.2 Labels

- **MUST, SHOULD, MAY** in capitals repeat a requirement from the specification.
- **[Ours]** marks a VOUY design recommendation. The specification does not require it.
- **[Unverified]** marks a claim that has no primary source behind it.
- **[TS-SDK]** marks observed behaviour of the official TypeScript SDK. It is evidence about peers, not a rule.
- JSON blocks are examples. Field names in them are exact. Values are illustrative.
- Rust fragments are sketches. They were not compiled.
- The complete protocol messages in the JSON blocks were checked against the official `schema.json` files of 2026-07-28 and 2025-11-25. Task objects were checked only as generic results, because the tasks extension has its own schema. No server or client was run for this guide.

### 0.3 Terms

- **Modern**: revision 2026-07-28 and later. Stateless. Every request carries its own version and capabilities in `params._meta`.
- **Legacy**: revisions 2024-11-05, 2025-03-26, 2025-06-18 and 2025-11-25. The connection starts with `initialize`.
- **Dual-era**: an implementation that supports both.

## 1. What to support

### 1.1 Revisions

| Revision | Era | Main points for an implementer |
| --- | --- | --- |
| 2024-11-05 | Legacy | stdio, and the old HTTP+SSE transport with two endpoints. No annotations, no structured output. |
| 2025-03-26 | Legacy | Adds Streamable HTTP, tool annotations, audio content, progress `message`, `completions` capability. The only revision with JSON-RPC batching. |
| 2025-06-18 | Legacy | Removes batching. Adds `outputSchema`, `structuredContent`, `title`, `resource_link`, elicitation (form only), and the `MCP-Protocol-Version` header. |
| 2025-11-25 | Legacy | Adds `icons`, URL elicitation, experimental core tasks, SSE polling, tool name guidance, JSON Schema 2020-12 as default dialect, explicit HTTP 403 for a bad `Origin`. |
| 2026-07-28 | Modern | Current. Removes the handshake, sessions, `ping`, the HTTP GET stream and all server-to-client requests. |

**[Ours]** Server: serve 2026-07-28 plus all four legacy revisions on stdio. On HTTP serve 2026-07-28, 2025-11-25, 2025-06-18 and 2025-03-26. Do not build the 2024-11-05 HTTP+SSE transport. It is deprecated.
**[Ours]** Client: try modern first, then fall back to legacy.

### 1.2 What today's clients speak

| Client | Finding | Status |
| --- | --- | --- |
| Claude Code | Version 2.1.323 and later supports 2026-07-28. It asks each server whether it supports that revision and uses the handshake otherwise. `MCP_PROTOCOL_NEGOTIATION` accepts `auto` or `legacy`. | CC-DOCS |
| Claude Desktop | A public bug report shows it sending `protocolVersion: "2025-11-25"` in `initialize`. An Anthropic blog post says 2026-07-28 support "is being rolled out across Claude products" but names no product version. | [Unverified] for the current build |
| Cursor | A forum report from September 2026, seen only as a search result, says it speaks 2025-11-25 and earlier and rejects modern-only servers. | [Unverified] |
| MCP Inspector | Offers `legacy`, `auto` and `modern`. The default is `legacy`. | SPEC docs |

Conclusion: a modern-only server would lock out some current clients. A legacy-only server works everywhere today but is behind the specification. Build dual-era.

### 1.3 What changed from 2025-11-25 to 2026-07-28

| Removed or changed | Replacement |
| --- | --- |
| `initialize`, `notifications/initialized` | `server/discover` and per-request `_meta` |
| `Mcp-Session-Id`, protocol sessions | None. Use explicit handles in tool arguments. |
| HTTP GET stream, `resources/subscribe`, `resources/unsubscribe` | `subscriptions/listen` |
| `ping` | None |
| `logging/setLevel` | `_meta["io.modelcontextprotocol/logLevel"]` on each request |
| `notifications/roots/list_changed` | None |
| Server-to-client requests | `InputRequiredResult` and a retry (multi round-trip requests, MRTR) |
| Core tasks | Extension `io.modelcontextprotocol/tasks` |
| `notifications/elicitation/complete`, `elicitationId`, error `-32042` | None |
| SSE resumption with `Last-Event-ID` | None. Send the request again with a new `id`. |
| Error `-32002` for a missing resource | `-32602` |
| New: `resultType` on every result | Required |
| New: `ttlMs` and `cacheScope` on list, read and discover results | Required |
| New: `Mcp-Method` and `Mcp-Name` HTTP headers | Required |

Deprecated in 2026-07-28 but still present: roots, sampling, logging, OAuth Dynamic Client Registration. The earliest removal is the first revision on or after 2027-07-28. **[Ours]** Do not build new VOUY features on roots, sampling or logging.

## 2. JSON-RPC base rules (both eras)

1. Every message has `"jsonrpc": "2.0"`. Text is UTF-8.
2. A request has `id`, `method` and usually `params`. `id` is a string or an integer. It MUST NOT be `null`.
3. The sender MUST NOT reuse an `id` that is still in flight. Legacy: never reuse an `id` within a session.
4. A response repeats the same `id` with the same JSON type. `1` and `"1"` are different ids.
5. A response has either `result` or `error`, never both.
6. An error has integer `code`, string `message`, and optional `data`.
7. An error response may omit `id` only when the request id could not be read.
8. A notification has no `id`. The receiver MUST NOT answer it.
9. Batches (JSON arrays) exist only in 2025-03-26. Every other revision rejects them.
10. Receivers must ignore unknown fields. Do not use `deny_unknown_fields` on protocol types.

Request, result, error and notification:

```json
{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}
```

```json
{"jsonrpc":"2.0","id":1,"result":{}}
```

```json
{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"Method not found: foo/bar"}}
```

```json
{"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":"t1","progress":1}}
```

In the modern era the server never sends requests and the client never sends responses.
In the legacy era both directions carry requests.

Type sketch:

```rust
#[derive(Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum RequestId { Num(i64), Str(String) }

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum ProgressToken { Num(serde_json::Number), Str(String) }

struct RpcError { code: i64, message: String, data: Option<serde_json::Value> }
```

Notes for Rust:

- Classify a message by which keys exist: `method` plus `id` is a request, `method` alone is a notification, `result` or `error` is a response. Do this on `serde_json::Value` first. An untagged enum gives poor error messages.
- `"id": null` with `method` is an invalid request. Do not treat it as a notification. `Option<RequestId>` hides this case, so check the raw value.
- Skip `None` fields when serialising. MCP optional fields are absent, not `null`. The one exception is `ttlMs: null` on a task.

## 3. Modern era: per-request metadata and discovery

### 3.1 `params._meta` on every request

`params` is therefore required on every modern request, including `tools/list` and `server/discover`.

| Key | Type | Rule |
| --- | --- | --- |
| `io.modelcontextprotocol/protocolVersion` | string | Required |
| `io.modelcontextprotocol/clientCapabilities` | object | Required. May be `{}`. |
| `io.modelcontextprotocol/clientInfo` | `Implementation` | SHOULD. The server MUST NOT reject a request that omits it. |
| `io.modelcontextprotocol/logLevel` | log level | Optional. Deprecated. |
| `progressToken` | string or number | Optional. No prefix on this key. |
| `traceparent`, `tracestate`, `baggage` | string | Optional OpenTelemetry context. No prefix. |

If a required key is missing or malformed, answer `-32602`. On HTTP use status 400.

`Implementation` has `name` and `version` (required), and `title`, `description`, `websiteUrl`, `icons` (optional).
`clientInfo` and `serverInfo` are for display and logs. They must not change behaviour or drive a security decision.

`_meta` key names: an optional prefix, then a name. A prefix is dot-separated labels followed by `/`. Prefixes whose second label is `modelcontextprotocol` or `mcp` are reserved. **[Ours]** Use a reverse-DNS prefix for a domain the project controls.

Server results SHOULD carry `result._meta["io.modelcontextprotocol/serverInfo"]`.

### 3.2 Capabilities

Client capabilities, sent in each request:

```json
{
  "elicitation": {"form": {}, "url": {}},
  "extensions": {"io.modelcontextprotocol/tasks": {}}
}
```

| Client key | Meaning |
| --- | --- |
| `elicitation` | `{}` means form mode only. `form` and `url` name the modes. |
| `extensions` | Map of extension id to settings object |
| `experimental` | Map of name to object |
| `roots` | Deprecated |
| `sampling` | Deprecated. Optional `context` and `tools`. |

Server capabilities, returned by `server/discover`:

```json
{
  "tools": {"listChanged": true},
  "resources": {"subscribe": true, "listChanged": true},
  "prompts": {"listChanged": true},
  "completions": {},
  "extensions": {"io.modelcontextprotocol/tasks": {}}
}
```

Also defined: `experimental` and `logging` (deprecated).
A method whose capability is not advertised MUST answer `-32601`. The SUITE tests both directions: advertised means it works, not advertised means `-32601`.

### 3.3 `server/discover`

Servers MUST implement it. Clients MAY call it. A client may also send any request straight away with its preferred version.

Request, quoted from the official examples:

```json
{
  "jsonrpc": "2.0",
  "id": "discover-1",
  "method": "server/discover",
  "params": {
    "_meta": {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientInfo": {"name": "ExampleClient", "version": "1.0.0"},
      "io.modelcontextprotocol/clientCapabilities": {}
    }
  }
}
```

Response:

```json
{
  "jsonrpc": "2.0",
  "id": "discover-1",
  "result": {
    "resultType": "complete",
    "supportedVersions": ["2026-07-28"],
    "capabilities": {"tools": {}, "resources": {}},
    "instructions": "This server provides weather and resource utilities.",
    "ttlMs": 3600000,
    "cacheScope": "public",
    "_meta": {
      "io.modelcontextprotocol/serverInfo": {"name": "ExampleServer", "version": "1.0.0"}
    }
  }
}
```

| Field | Rule |
| --- | --- |
| `resultType` | Required. `"complete"`. |
| `supportedVersions` | Required. Array of strings. |
| `capabilities` | Required |
| `ttlMs`, `cacheScope` | Required. See section 16. |
| `instructions` | Optional |
| `_meta` server info | SHOULD. There is no `serverInfo` field in the result body. |

What to put in `supportedVersions`: the schema says "MCP Protocol Versions this server supports". It does not say whether a dual-era server lists its legacy versions. The TS-SDK lists modern versions only. The SUITE requires every entry in the `-32022` error's `data.supported` to also be in `supportedVersions`. **[Ours]** List only `["2026-07-28"]` in both places. A client that finds a legacy version in the list might send it in `_meta`, where it has no meaning.

### 3.4 Unsupported version

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "error": {
    "code": -32022,
    "message": "Unsupported protocol version",
    "data": {"supported": ["2026-07-28"], "requested": "1900-01-01"}
  }
}
```

`data.supported` and `data.requested` are both required. On HTTP the status is 400.
The client SHOULD choose a version it shares from `supported` and retry with a new `id`.

### 3.5 `resultType`

Every modern result has `resultType`.

| Value | Meaning |
| --- | --- |
| `"complete"` | Final result |
| `"input_required"` | The server needs input. See section 17. |
| `"task"` | A task was created. Tasks extension only. See section 18. |

Client rules: if `resultType` is absent, treat it as `"complete"`. If it has a value the client does not know, treat the response as invalid.
Legacy results do not have `resultType`. **[Ours]** Do not send it to legacy clients.

## 4. Legacy era: `initialize`

### 4.1 Exchange

Client request:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "initialize",
  "params": {
    "protocolVersion": "2025-11-25",
    "capabilities": {"elicitation": {"form": {}, "url": {}}},
    "clientInfo": {"name": "ExampleClient", "title": "Example Client", "version": "1.0.0"}
  }
}
```

Server response:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "protocolVersion": "2025-11-25",
    "capabilities": {
      "tools": {"listChanged": true},
      "resources": {"subscribe": true, "listChanged": true},
      "prompts": {"listChanged": true}
    },
    "serverInfo": {"name": "vouy-video", "title": "V-O-U-Y VIDEO", "version": "0.1.0"},
    "instructions": "Edit video projects. Call project_list first."
  }
}
```

Client notification after the response:

```json
{"jsonrpc":"2.0","method":"notifications/initialized"}
```

`protocolVersion`, `capabilities` and `serverInfo` are required in the result. `instructions` is optional.
Note the differences from modern: `serverInfo` is a body field, and there is no `resultType`, `ttlMs` or `cacheScope`.

### 4.2 Version negotiation

1. If the server supports the requested legacy version, it MUST answer with the same version.
2. Otherwise it MUST answer with another version it supports. This SHOULD be its latest legacy version, `2025-11-25`.
3. If the client cannot use the answered version, it SHOULD disconnect.
4. Never answer `initialize` with `2026-07-28`. That revision has no handshake. If a client asks `initialize` for `2026-07-28`, answer `2025-11-25`. The TS-SDK does the same.

### 4.3 Lifecycle rules

- `initialize` MUST be the first interaction and MUST NOT be part of a batch. It MUST NOT be cancelled.
- Before the server answers `initialize`, the client SHOULD NOT send requests other than `ping`.
- Before `notifications/initialized` arrives, the server SHOULD NOT send requests other than `ping` and logging.
- **[Ours]** Do not reject requests that arrive after `initialize` but before `notifications/initialized`. Some clients are not careful about this order.
- `ping` works in both directions. The answer is an empty result, `{}`. Answer promptly, also while a long tool call runs.
- Both sides use only the capabilities that were negotiated.

### 4.4 Legacy capability differences

| Capability | 2024-11-05 | 2025-03-26 | 2025-06-18 | 2025-11-25 |
| --- | --- | --- | --- | --- |
| Client `roots.listChanged`, `sampling`, `experimental` | yes | yes | yes | yes |
| Client `elicitation` | no | no | object without modes | `form`, `url` |
| Client `sampling.context`, `sampling.tools` | no | no | no | yes |
| Client `tasks` | no | no | no | yes, experimental |
| Server `tools`, `resources`, `prompts`, `logging`, `experimental` | yes | yes | yes | yes |
| Server `completions` | no | yes | yes | yes |
| Server `tasks` | no | no | no | yes, experimental |

### 4.5 What each legacy revision can receive

Filter outgoing fields by negotiated version. Unknown fields are normally ignored, but some clients validate strictly.

| Field or type | First legacy revision that defines it |
| --- | --- |
| `Tool.annotations`, `AudioContent`, progress `message` | 2025-03-26 |
| `Tool.title`, `Tool.outputSchema`, `structuredContent`, `resource_link`, `_meta` on more types | 2025-06-18 |
| `icons`, `Tool.execution`, `Implementation.description`, `Implementation.websiteUrl` | 2025-11-25 |

In legacy revisions `outputSchema` MUST have `"type": "object"` and `structuredContent` MUST be a JSON object. **[Ours]** Make every VOUY output schema an object, so one definition serves both eras.

## 5. Dual-era logic

### 5.1 Server on stdio

Decide for each incoming message. Keep one flag for the process: `legacy: Option<LegacySession>`.

1. Parse the line. On failure send `-32700` without `id`.
2. If it is a request and `params._meta["io.modelcontextprotocol/protocolVersion"]` exists, it is modern.
   - Validate the required `_meta` keys. On failure send `-32602`.
   - If the version is not supported, send `-32022`.
   - Dispatch to the modern method table. In that table `initialize`, `ping`, `logging/setLevel`, `resources/subscribe` and `resources/unsubscribe` do not exist and answer `-32601`.
3. Otherwise, if the method is `initialize`, create the legacy session and answer as in section 4.
4. Otherwise, if a legacy session exists, dispatch to the legacy method table.
5. Otherwise, there is no era evidence.
   - `ping`: answer `{}`.
   - `server/discover` without `_meta`: answer `-32602`.
   - Anything else: answer `-32602` with a message that names the missing `_meta` keys and also mentions `initialize`. **[Ours]** The specification does not fix this answer.
6. Never exit because of an unexpected first message. See 5.4.

A dual-era server MAY serve both eras on the same process at the same time. The specification scopes legacy semantics to the stdio process or HTTP session that sent `initialize`. The TS-SDK instead fixes the era of a stdio connection from the opening exchange. A peer will therefore not normally mix eras.

### 5.2 Server on HTTP

There is no process state to rely on. Use the body first, then the header.

1. Check `Origin`, `Host` and authentication before reading the body.
2. Method is not POST: go to section 8 if legacy sessions are enabled. Otherwise answer 405.
3. Body has a modern `_meta` protocol version: modern path. Then check that `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` agree with the body.
4. Body has no modern `_meta`, but `MCP-Protocol-Version` is `2026-07-28` or later: answer 400 with `-32602` and name the missing keys. Do not serve it as legacy.
5. Body is `initialize` without modern `_meta`: legacy path.
6. Header names a legacy version, or there is no header: legacy path. A missing header means 2025-03-26.
7. Header has a value that is not a supported version, and there is no modern `_meta`: answer 400.

### 5.3 Client on stdio

1. Start the process. Send `server/discover` with `_meta` version `2026-07-28`.
2. A `DiscoverResult` with a shared version: modern. Remember this for the lifetime of the process.
3. Error `-32022` with a modern version in `data.supported` that the client also has: retry with that version. Do not fall back.
4. Error `-32022` that lists only modern versions the client does not have: fail with a clear message.
5. Any other error, or no answer before the timeout: legacy. Send `initialize`.
6. The fallback MUST NOT depend on one specific error code. Legacy servers answer unknown methods in many ways.

### 5.4 Trap: some legacy servers exit on the probe

The TS-SDK documents that some stdio servers end the process on any request before `initialize`. It names servers built on the official Rust SDK (`rmcp`). The source of `rmcp` 3.17.0 now answers `server/discover` before `initialize`, so this applies to servers built with older versions. Which version changed it was not checked. For this reason the TS-SDK sends its probe to a second, short-lived copy of the process.

**[Ours]** For the VOUY client: if the child exits during the probe, start it again and go directly to `initialize`. Record the result per configured server, with a date, so that later starts skip the probe. Probe again after an application update or when the server command changes.

### 5.5 Client on HTTP

1. POST a modern request, for example `server/discover`.
2. Status 400 with a recognised modern error code in the body (`-32022`, `-32020` or `-32021`): the server is modern. Use a version from `data.supported` or correct the request. Do not send `initialize`. Do not count `-32602` as modern evidence. The specification says legacy servers commonly answer with `-32601` or `-32602`.
3. Status 400 with an empty or unrecognised body, or 404 or 405 without a modern JSON-RPC error: POST `initialize`.
4. If `initialize` also fails with 400, 404 or 405, the server may be a 2024-11-05 HTTP+SSE server. A client MAY send GET and wait for an SSE event named `endpoint`.
5. 401 or 403 is not era evidence. Handle authentication, then probe again. [TS-SDK]
6. A 5xx status or a timeout is an outage. Do not fall back. [TS-SDK]

One disagreement to know about: the specification calls `-32020` and `-32021` modern errors. The TS-SDK deliberately does not treat them as era evidence during the probe and falls back. A correct client never triggers them on `server/discover`, so this rarely matters.

### 5.6 Compatibility result

| Client | Server | Result |
| --- | --- | --- |
| Modern | Modern | Works |
| Modern only | Legacy only | Fails. On stdio, probing with `server/discover` makes the failure clear. |
| Legacy only | Modern only | Fails. The server SHOULD name its supported versions in the error to `initialize`. |
| Dual-era | Modern | Works after the probe |
| Dual-era | Legacy | Works after the fallback |
| Any | Dual-era | Works |

## 6. stdio transport (both eras)

1. The client starts the server as a child process.
2. One JSON-RPC message per line. The delimiter is a newline. A message MUST NOT contain an embedded newline.
3. The server writes only MCP messages to stdout. The client writes only MCP messages to stdin.
4. stderr is free for logs. The client SHOULD NOT treat stderr output as an error.
5. Requests may overlap. The server answers in any order. Several notifications and responses for different requests may be interleaved, line by line.
6. Modern: no server requests on stdout. Legacy: server requests such as `elicitation/create` are allowed if the client declared the capability.
7. Modern: the server must not keep per-connection protocol state.

Shutdown, driven by the client:

1. Close the child's stdin.
2. Wait for exit.
3. Send SIGTERM, then SIGKILL after a further wait. On Windows use `TerminateProcess` or a Job Object.

The server SHOULD exit promptly when stdin reaches end of file.
If the server exits unexpectedly, the client SHOULD restart it. It may then retry requests, and it MUST send `subscriptions/listen` again to restore subscriptions.

Rust notes **[Ours]**:

- `serde_json::to_string` escapes newlines inside strings, so compact output is always one line. Never use `to_string_pretty`.
- Give stdout to one writer task that owns a queue. Write message and newline in one call, then flush.
- A `println!` anywhere in a dependency corrupts the stream. Before starting FFmpeg or any library that may print, duplicate the real stdout descriptor for the MCP writer and point descriptor 1 at stderr. FFmpeg logs to stderr by default through `av_log`.
- Accept `\r\n`. Ignore empty lines.
- Set a maximum line length and answer an over-long line with an error rather than allocating without limit. Leave room for base64 images.
- Drain a child's stderr all the time. A full pipe blocks the child.
- Send heavy work to other threads so that the reader keeps processing cancellations and `ping`.
- Do not start the GPUI window from the stdio server process unless asked. Let the stdio process connect to a running application over a private socket, or run headless.

## 7. Streamable HTTP, modern (2026-07-28)

### 7.1 Endpoint

- One path, for example `/mcp`. It supports POST.
- Each JSON-RPC message is its own POST. The body is one request or one notification. No arrays. No responses.
- The server answers a request with either `application/json` (one object) or `text/event-stream` (SSE). The client MUST support both.
- GET and DELETE: answer 405, unless legacy sessions are served on the same path.
- Ignore `Mcp-Session-Id` and `Last-Event-ID` on modern requests.

### 7.2 Request headers

| Header | Source | Required on |
| --- | --- | --- |
| `Content-Type: application/json` | constant | every POST |
| `Accept` | must list both `application/json` and `text/event-stream` | every POST |
| `MCP-Protocol-Version` | `params._meta["io.modelcontextprotocol/protocolVersion"]` | every request |
| `Mcp-Method` | `method` | every request |
| `Mcp-Name` | `params.name` for `tools/call` and `prompts/get`, `params.uri` for `resources/read` | those requests |
| `Mcp-Name` | `params.taskId` for `tasks/get`, `tasks/update`, `tasks/cancel` | those requests, tasks extension |
| `Mcp-Param-{Name}` | a tool argument marked with `x-mcp-header` | `tools/call`, when the argument has a value |

Header names are case-insensitive. Header values are case-sensitive.
Header rules for notification POSTs are not defined by this revision. **[Ours]** Do not require them on notifications. If `Mcp-Method` is present on a notification and disagrees with the body, reject it.

Example, quoted from the specification:

```http
POST /mcp HTTP/1.1
Host: example.com
Content-Type: application/json
Accept: application/json, text/event-stream
MCP-Protocol-Version: 2026-07-28
Mcp-Method: tools/call
Mcp-Name: get_weather

{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "get_weather",
    "arguments": {"location": "Seattle, WA"},
    "_meta": {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientInfo": {"name": "ExampleClient", "version": "1.0.0"},
      "io.modelcontextprotocol/clientCapabilities": {}
    }
  }
}
```

### 7.3 Header validation

Reject with HTTP 400 and `-32020` when:

- `MCP-Protocol-Version`, `Mcp-Method` or a needed `Mcp-Name` is missing.
- A header does not match the body value.
- A header has invalid characters.
- An argument marked with `x-mcp-header` has a value but its `Mcp-Param-*` header is missing or different.

Trim optional whitespace around a header value first. The SUITE checks this.

### 7.4 Base64 form for unsafe values

Applies to `Mcp-Name` and `Mcp-Param-*`. Format: `=?base64?{standard base64 of the UTF-8 bytes}?=`. The markers are case-sensitive.

The client MUST encode a value that has non-ASCII characters, control characters, or leading or trailing whitespace. It MUST also encode a plain value that itself starts with `=?base64?` and ends with `?=`.
The server MUST decode before it compares.

| Value | Header value |
| --- | --- |
| `us-west1` | `us-west1` |
| `Hello, 世界` | `=?base64?SGVsbG8sIOS4lueVjA==?=` |
| ` padded ` (one space each side) | `=?base64?IHBhZGRlZCA=?=` |
| `line1`, newline, `line2` | `=?base64?bGluZTEKbGluZTI=?=` |
| `=?base64?literal?=` | `=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?=` |

### 7.5 `x-mcp-header`

A server may mark a tool parameter in `inputSchema` so that the client copies its value to a header:

```json
{
  "name": "execute_sql",
  "description": "Execute SQL on Google Cloud Spanner",
  "inputSchema": {
    "type": "object",
    "properties": {
      "region": {"type": "string", "description": "The region to execute the query in", "x-mcp-header": "Region"},
      "query": {"type": "string", "description": "The SQL query to execute"}
    },
    "required": ["region", "query"]
  }
}
```

This gives `Mcp-Param-Region: us-west1`.

Rules for the annotation value: not empty, an HTTP token (`1*tchar`), no control characters, unique without regard to case.
Rules for the parameter: type `integer`, `string` or `boolean`. Type `number` is not allowed. Integers stay within plus or minus (2^53 - 1). The property is reachable from the schema root through `properties` keys only.

Value text: strings as they are, integers in decimal, booleans as `true` or `false`. `null` or absent: omit the header. Servers SHOULD compare integers as numbers.

Client on HTTP: support is mandatory. If an annotation breaks a rule, the client MUST remove that tool from the list and SHOULD log the tool name and reason. Other tools stay usable. On stdio the client MAY ignore the annotation.
After a `-32020` error the client SHOULD call `tools/list` again and retry with correct headers.

**[Ours]** The VOUY server does not need this feature. The VOUY client must implement it for HTTP servers.

### 7.6 Status codes

| Situation | HTTP status | Body |
| --- | --- | --- |
| Request accepted, any JSON-RPC result | 200 | JSON or SSE |
| Tool failed (`isError: true`) | 200 | JSON-RPC result |
| Notification accepted | 202 | empty |
| Notification not accepted | 4xx, for example 400 | optional JSON-RPC error without `id` |
| `Origin` present and not allowed | 403 | optional JSON-RPC error without `id` |
| Body is not valid JSON | 400 **[Ours]** | `-32700` without `id` |
| Body is an array, a response, or not JSON-RPC | 400 **[Ours]** | `-32600` |
| Missing or malformed required `_meta` | 400 | `-32602` |
| Unsupported protocol version | 400 | `-32022` |
| Header missing, malformed or different from body | 400 | `-32020` |
| Client capability missing | 400 | `-32021` |
| Method not implemented or not advertised | 404 | `-32601` |
| GET or DELETE, no legacy support | 405 | `Allow: POST` **[Ours]** |
| Missing or wrong access token | 401 | `WWW-Authenticate` |
| Token lacks scope | 403 | `WWW-Authenticate` with `insufficient_scope` |

The specification does not fix the status for other JSON-RPC errors, such as an unknown tool (`-32602`) or `-32603`. **[Ours]** Use 200 for errors that a handler raises. Clients must read the JSON-RPC body whatever the status is.
Every error answer to a readable request carries the request `id`. The SUITE checks this.

### 7.7 SSE response

Response headers: `Content-Type: text/event-stream`, `Cache-Control: no-cache` **[Ours]**, and `X-Accel-Buffering: no` (SHOULD).

```text
data: {"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":"p1","progress":10,"total":100}}

data: {"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":"p1","progress":60,"total":100}}

data: {"jsonrpc":"2.0","id":7,"result":{"resultType":"complete","content":[{"type":"text","text":"Rendered."}]}}

```

- Each event ends with an empty line.
- Notifications on the stream must relate to the request that opened it.
- The final response SHOULD end the stream.
- No requests on the stream. No event ids and no resumption.
- Send a comment line such as `:` followed by CRLF as keep-alive on long streams. The client must ignore comments.
- The client joins several `data:` lines of one event with a newline, accepts LF, CR and CRLF, and ignores unknown fields and a leading byte order mark. This follows the WHATWG SSE format.

When to choose SSE: **[Ours]** use SSE when the request has a `progressToken`, or when the method is `subscriptions/listen`. Use plain JSON otherwise.

### 7.8 Disconnects

- The client closes the response stream to cancel. The server MUST treat this as cancellation of that request. Do not send `notifications/cancelled` over HTTP.
- If a stream breaks before the response, the client MUST send the request again as a new request with a new `id`. It must be careful with tools that are not idempotent.
- This makes a long export fragile on plain HTTP. Use the tasks extension for exports when the client declares it. See section 18.

## 8. Streamable HTTP, legacy (2025-03-26 to 2025-11-25)

### 8.1 Two ways to serve it

1. **Stateless legacy.** Answer `initialize` without a session id. Serve each later POST on its own. Answer GET and DELETE with 405. This is conformant: the session id is optional and GET may be 405. The TS-SDK does this by default. Limits: no list-changed notifications and no server-to-client requests outside a request stream. The server also has to assume capabilities, because it does not remember `initialize`.
2. **Session based.** Issue a session id and keep state.

**[Ours]** Start with stateless legacy on HTTP. Full legacy behaviour is available on stdio, which has its own process state.

### 8.2 POST

- Body: one request, notification or response. In 2025-03-26 also a batch array.
- `Accept` lists both media types.
- Notification or response accepted: 202 without body.
- Request: JSON or SSE. The stream may carry server requests and notifications before the response. The client answers a server request with a separate POST.
- A disconnect is NOT a cancellation. The client sends `notifications/cancelled`.

### 8.3 Protocol version header

- From 2025-06-18 the client MUST send `MCP-Protocol-Version: <negotiated version>` on every request after `initialize`.
- If the header is missing and the server cannot tell the version in another way, it SHOULD assume `2025-03-26`.
- If the value is invalid or unsupported, the server MUST answer 400.

### 8.4 Sessions

- The server MAY set `MCP-Session-Id` on the HTTP response that carries `InitializeResult`.
- The value has only visible ASCII characters, 0x21 to 0x7E. It SHOULD be globally unique and cryptographically random.
- If the server issued an id, the client MUST send it on every later request.
- Missing id where one is required: 400. Unknown or ended session: 404. After a 404 the client MUST start again with a new `initialize` without a session id.
- The client SHOULD send DELETE with the id when it is finished. The server MAY answer 405.
- A session id is not authentication.

Header spelling differs between revisions (`Mcp-Session-Id`, `MCP-Session-Id`). Header names are case-insensitive, so compare without case.

### 8.5 GET stream and resumption

- The client MAY open GET with `Accept: text/event-stream`. The server answers with an SSE stream or 405.
- The stream carries server requests and notifications that do not belong to a running client request. It never carries responses, except when resuming.
- A server may attach event ids. They are unique within the session. A client resumes with GET and `Last-Event-ID`. The server replays only messages of the broken stream.
- Do not send the same message on more than one stream.
- 2025-11-25: at the start of a stream the server SHOULD send an event with an id and empty data. It may then close the connection, and SHOULD send a `retry` field first. The client MUST respect `retry` and reconnects. A client must therefore accept an event with empty data and not parse it as JSON.

### 8.6 Old HTTP+SSE (2024-11-05)

GET opens an SSE stream. The first event is named `endpoint`, and its data is the URL for POST messages. Server messages arrive as events named `message`. The transport is deprecated. **[Ours]** The client may support it later if users ask. The server does not.

## 9. Tools

### 9.1 `tools/list`

Request params: `_meta` (modern), optional `cursor`.

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "result": {
    "resultType": "complete",
    "tools": [
      {
        "name": "timeline_split_clip",
        "title": "Split clip",
        "description": "Split one clip at a time position. Returns the ids of both parts.",
        "inputSchema": {
          "$schema": "https://json-schema.org/draft/2020-12/schema",
          "type": "object",
          "properties": {
            "project_id": {"type": "string"},
            "clip_id": {"type": "string"},
            "at_seconds": {"type": "number", "minimum": 0}
          },
          "required": ["project_id", "clip_id", "at_seconds"],
          "additionalProperties": false
        },
        "outputSchema": {
          "type": "object",
          "properties": {
            "left_clip_id": {"type": "string"},
            "right_clip_id": {"type": "string"}
          },
          "required": ["left_clip_id", "right_clip_id"]
        },
        "annotations": {
          "title": "Split clip",
          "readOnlyHint": false,
          "destructiveHint": false,
          "idempotentHint": false,
          "openWorldHint": false
        }
      }
    ],
    "ttlMs": 300000,
    "cacheScope": "private"
  }
}
```

For a legacy client leave out `resultType`, `ttlMs` and `cacheScope`.

| `Tool` field | Rule |
| --- | --- |
| `name` | Required. SHOULD be 1 to 128 characters from `A-Z a-z 0-9 _ - .`. Case-sensitive. Unique in the server. |
| `title` | Optional display name. Display order: `title`, then `annotations.title`, then `name`. |
| `description` | Optional. Text for the model. |
| `icons` | Optional array of `{src, mimeType?, sizes?, theme?}`. `sizes` is an array of strings. `theme` is `light` or `dark`. |
| `inputSchema` | Required. A JSON Schema object with `"type": "object"` at the root. Never `null`. |
| `outputSchema` | Optional. Modern: any valid JSON Schema. Legacy: root type `object`. |
| `annotations` | Optional. See 9.2. |
| `execution` | 2025-11-25 only: `{"taskSupport": "forbidden" or "optional" or "required"}` |
| `_meta` | Optional |

Schema rules:

- The default dialect is JSON Schema 2020-12 when `$schema` is absent.
- Modern allows any 2020-12 keyword next to `"type": "object"`, including `oneOf` and `$defs`.
- A tool without parameters uses `{"type": "object", "additionalProperties": false}`.
- Never fetch a `$ref` that points to a network address automatically. The SUITE tests this on clients. Limit schema depth and validation time.

List rules:

- Modern: the list MUST NOT differ between connections. It may differ by authorisation.
- Return tools in a stable order (SHOULD).

### 9.2 Annotations

| Field | Default | Meaning |
| --- | --- | --- |
| `title` | none | Display name |
| `readOnlyHint` | `false` | The tool does not change anything |
| `destructiveHint` | `true` | The tool may delete or overwrite. Only meaningful when `readOnlyHint` is false. |
| `idempotentHint` | `false` | A repeat call with the same arguments has no further effect. Only meaningful when `readOnlyHint` is false. |
| `openWorldHint` | `true` | The tool reaches outside systems, such as the web |

They are hints. A client MUST treat them as untrusted unless it trusts the server.
**[Ours]** Set all four booleans on every VOUY tool. The defaults describe a dangerous tool.

### 9.3 `tools/call`

Params: `name` (required), `arguments` (optional object), and for a retry `inputResponses` and `requestState`.

```json
{
  "jsonrpc": "2.0",
  "id": "call-tool-example",
  "method": "tools/call",
  "params": {
    "_meta": {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientInfo": {"name": "ExampleClient", "version": "1.0.0"},
      "io.modelcontextprotocol/clientCapabilities": {},
      "progressToken": "p1"
    },
    "name": "get_weather",
    "arguments": {"location": "New York"}
  }
}
```

Result:

```json
{
  "jsonrpc": "2.0",
  "id": "call-tool-example",
  "result": {
    "resultType": "complete",
    "content": [
      {"type": "text", "text": "{\"temperature\":22.5,\"conditions\":\"Partly cloudy\"}"}
    ],
    "structuredContent": {"temperature": 22.5, "conditions": "Partly cloudy"},
    "isError": false
  }
}
```

| Field | Rule |
| --- | --- |
| `content` | Required array, may be empty |
| `structuredContent` | Optional. Modern: any JSON value, including `null`. Legacy: object. If the tool has an `outputSchema`, the server MUST provide a structured result that conforms. |
| `isError` | Optional. Absent means `false`. |

A tool that returns `structuredContent` SHOULD also put the same JSON as text in `content`. Older clients need that.
Clients SHOULD validate `structuredContent` against `outputSchema`.
`tools/call` results never have `ttlMs` or `cacheScope`.

### 9.4 Errors: two channels

| Case | Answer |
| --- | --- |
| Unknown tool name | JSON-RPC error `-32602` |
| `params` has the wrong shape, for example `name` is missing | JSON-RPC error `-32602` |
| Arguments do not match `inputSchema` | Result with `isError: true` |
| The operation failed: file missing, codec unsupported, clip locked | Result with `isError: true` |
| Unexpected server fault | `-32603`, or a result with `isError: true` |

A model sees `isError` results and can correct itself. Write the message for the model: say what was wrong, which value, and what to do next.

```json
{
  "jsonrpc": "2.0",
  "id": 4,
  "result": {
    "resultType": "complete",
    "content": [
      {"type": "text", "text": "at_seconds is 42.0 but clip c12 ends at 30.5. Use a value between 0 and 30.5."}
    ],
    "isError": true
  }
}
```

The specification says that a tool with an `outputSchema` MUST provide conforming structured results. It does not say whether that covers `isError: true` results. **[Ours]** Leave `structuredContent` out of error results. A strict client that insists on it is possible but was not observed. [Unverified]

### 9.5 Content blocks

All blocks accept optional `annotations` and `_meta`.
`annotations` here means `{audience?: ("user" or "assistant")[], priority?: 0 to 1, lastModified?: ISO 8601 string}`. It is not the same type as tool annotations.

```json
[
  {"type": "text", "text": "Frame at 00:00:12.500"},
  {"type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png"},
  {"type": "audio", "data": "UklGRg==", "mimeType": "audio/wav"},
  {
    "type": "resource_link",
    "uri": "vouy://project/p1/export/e7",
    "name": "final.mp4",
    "description": "Finished export",
    "mimeType": "video/mp4",
    "size": 48211904
  },
  {
    "type": "resource",
    "resource": {"uri": "vouy://project/p1/timeline", "mimeType": "application/json", "text": "{}"}
  }
]
```

- `data` is standard base64 without a `data:` prefix. `mimeType` is required for `image` and `audio`.
- There is no video block. Return a `resource_link` or a file path for video.
- `audio` needs 2025-03-26 or later. `resource_link` needs 2025-06-18 or later. For older clients send text instead.
- A `resource_link` need not appear in `resources/list`.

### 9.6 Client limits that affect tool design (Claude Code, from CC-DOCS)

- Default maximum tool output is 25,000 tokens (`MAX_MCP_OUTPUT_TOKENS`). A warning appears above 10,000 tokens.
- Text results above 50,000 characters go to a file unless the tool sets `_meta["anthropic/maxResultSizeChars"]`. The ceiling is 500,000.
- Results with image data stay under the token limit. PNG, JPEG, GIF and WebP are shown to the model.
- Server instructions, and descriptions of tools that load at start, are cut at 4,096 characters. Descriptions found through tool search are cut at 16,384.
- The full tool name `mcp__<server>__<tool>` must be at most 128 characters.
- A tool call without a response or progress is ended after 30 minutes on stdio and 5 minutes on HTTP. Progress notifications keep it alive.
- `_meta["anthropic/requiresUserInteraction"]: true` asks for approval on every call.

These are product behaviours, not protocol. They can change.

### 9.7 State across calls

Modern MCP has no session. If a tool creates state, return an explicit handle, such as `project_id`, and take it as an argument in later calls. A handle must be hard to guess if it protects something. Document its lifetime. When it has expired, answer with `isError: true` and tell the model how to get a new one.

## 10. Resources

### 10.1 Methods

| Method | Params | Result |
| --- | --- | --- |
| `resources/list` | `cursor?` | `resources[]`, `nextCursor?`, cache fields |
| `resources/templates/list` | `cursor?` | `resourceTemplates[]`, `nextCursor?`, cache fields |
| `resources/read` | `uri` | `contents[]`, cache fields |
| `resources/subscribe` (legacy) | `uri` | `{}` |
| `resources/unsubscribe` (legacy) | `uri` | `{}` |

`Resource`: `uri`, `name` (required), `title`, `description`, `icons`, `mimeType`, `annotations`, `size` (bytes before encoding), `_meta`.
`ResourceTemplate`: `uriTemplate` (RFC 6570) and `name` (required), `title`, `description`, `icons`, `mimeType`, `annotations`, `_meta`.

List result:

```json
{
  "resultType": "complete",
  "resources": [
    {
      "uri": "vouy://project/p1/timeline",
      "name": "timeline",
      "title": "Timeline of Demo Film",
      "mimeType": "application/json"
    }
  ],
  "nextCursor": "b2Zmc2V0PTUw",
  "ttlMs": 0,
  "cacheScope": "private"
}
```

Templates result:

```json
{
  "resultType": "complete",
  "resourceTemplates": [
    {
      "uriTemplate": "vouy://project/{project_id}/frame/{timecode}",
      "name": "frame",
      "description": "One rendered frame as PNG",
      "mimeType": "image/png"
    }
  ],
  "ttlMs": 3600000,
  "cacheScope": "public"
}
```

### 10.2 Read

Quoted from the official examples:

```json
{
  "jsonrpc": "2.0",
  "id": "read-resource-with-ttl-example",
  "result": {
    "resultType": "complete",
    "contents": [
      {
        "uri": "file:///project/src/main.rs",
        "mimeType": "text/x-rust",
        "text": "fn main() {\n    println!(\"Hello world!\");\n}"
      }
    ],
    "ttlMs": 60000,
    "cacheScope": "private"
  }
}
```

Binary content uses `blob` (base64) in place of `text`. Exactly one of the two is present.
One read may return several items.

### 10.3 Missing resource

Modern:

```json
{
  "jsonrpc": "2.0",
  "id": 5,
  "error": {"code": -32602, "message": "Resource not found", "data": {"uri": "vouy://project/nope"}}
}
```

Legacy uses `-32002` with the same `data`. A modern server MUST NOT send `-32002`. A client SHOULD accept both.
Do not return an empty `contents` array for a resource that does not exist.

### 10.4 URIs and safety

Custom schemes are allowed. Use `https://` only when the client can fetch the address itself.
Validate every URI. For `file://`, resolve the path and check that it stays inside an allowed directory, after following symbolic links. Check permissions before reading.

## 11. Prompts and completion

### 11.1 Prompts

`prompts/list` returns `prompts[]`, `nextCursor?` and cache fields.
`Prompt`: `name` (required), `title`, `description`, `icons`, `arguments[]`, `_meta`.
`PromptArgument`: `name` (required), `title`, `description`, `required`.

`prompts/get` params: `name`, `arguments` (a map from string to string).

```json
{
  "jsonrpc": "2.0",
  "id": 6,
  "result": {
    "resultType": "complete",
    "description": "Cut a trailer from the open project",
    "messages": [
      {
        "role": "user",
        "content": {"type": "text", "text": "Make a 30 second trailer from project p1."}
      }
    ]
  }
}
```

- `role` is `user` or `assistant`. `content` is one content block, not an array.
- An unknown prompt or a missing required argument gives `-32602`.
- `prompts/get` results have no cache fields.

### 11.2 Completion

Advertise `completions: {}`. Method `completion/complete`:

```json
{
  "ref": {"type": "ref/prompt", "name": "make_trailer"},
  "argument": {"name": "style", "value": "ci"},
  "context": {"arguments": {"project_id": "p1"}}
}
```

`ref` is also `{"type": "ref/resource", "uri": "vouy://project/{project_id}/timeline"}`.

```json
{
  "resultType": "complete",
  "completion": {"values": ["cinematic", "city"], "total": 2, "hasMore": false}
}
```

`values` has at most 100 entries. `context` exists from 2025-06-18.

## 12. Change notifications

### 12.1 Modern: `subscriptions/listen`

One long request. Its response is a stream of notifications.

```json
{
  "jsonrpc": "2.0",
  "id": "listen-1",
  "method": "subscriptions/listen",
  "params": {
    "_meta": {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientInfo": {"name": "ExampleClient", "version": "1.0.0"},
      "io.modelcontextprotocol/clientCapabilities": {}
    },
    "notifications": {
      "toolsListChanged": true,
      "resourceSubscriptions": ["file:///project/config.json"]
    }
  }
}
```

Filter fields: `toolsListChanged`, `promptsListChanged`, `resourcesListChanged` (booleans), `resourceSubscriptions` (array of URIs), and `taskIds` (array, tasks extension).

The first message on the stream MUST be the acknowledgement. Its `notifications` object holds only what the server accepted:

```json
{
  "jsonrpc": "2.0",
  "method": "notifications/subscriptions/acknowledged",
  "params": {
    "_meta": {"io.modelcontextprotocol/subscriptionId": "listen-1"},
    "notifications": {
      "toolsListChanged": true,
      "resourceSubscriptions": ["file:///project/config.json"]
    }
  }
}
```

Later messages:

```json
{
  "jsonrpc": "2.0",
  "method": "notifications/resources/updated",
  "params": {
    "_meta": {"io.modelcontextprotocol/subscriptionId": "listen-1"},
    "uri": "file:///project/config.json"
  }
}
```

Rules:

- `subscriptionId` equals the `id` of the listen request, with the same JSON type. Every notification on the stream carries it.
- Send only types the client asked for.
- A client may have several listen requests open. Send each its own copy with its own `subscriptionId`.
- Progress and log notifications never go on a listen stream.
- The client ends it by closing the HTTP stream, or on stdio with `notifications/cancelled`.
- The server ends it cleanly with the listen response:

```json
{
  "jsonrpc": "2.0",
  "id": "listen-1",
  "result": {
    "resultType": "complete",
    "_meta": {"io.modelcontextprotocol/subscriptionId": "listen-1"}
  }
}
```

- After a broken connection or a server restart the client MUST send a new listen request. It should then read lists and resources again, because changes may have been missed.

Ending a subscription from the server: the specification disagrees with itself. See section 22, item 1.

### 12.2 Legacy

Notifications go out without a request, if the server advertised the capability:

- `notifications/tools/list_changed`, `notifications/prompts/list_changed`, `notifications/resources/list_changed`. No params.
- `notifications/resources/updated` with `{"uri": "..."}` after `resources/subscribe`.

They carry no `subscriptionId`. On HTTP they need a session and a GET stream.

### 12.3 Shared implementation

**[Ours]** Keep one internal event bus. Each connection has an adapter. The modern adapter filters by listen request and adds the `subscriptionId`. The legacy adapter sends plain notifications.
Coalesce `resources/updated` events. A timeline drag must not send one notification per frame. Limit to a few per second for each URI.

## 13. Progress, cancellation and timeouts

### 13.1 Progress

The caller opts in with `params._meta.progressToken`. The receiver may then send:

```json
{
  "jsonrpc": "2.0",
  "method": "notifications/progress",
  "params": {"progressToken": "oivaizmir", "progress": 50, "total": 100, "message": "Reticulating splines..."}
}
```

- `progress` MUST increase with each notification, even when `total` is unknown. Floats are allowed. Clamp encoder progress so that it never goes back.
- `progressToken` keeps its JSON type. It is unique among the caller's active requests.
- Stop after the final response.
- Do not send progress without a token. Limit the rate.
- `message` needs 2025-03-26 or later.
- On HTTP the notifications go on the SSE response of that request.

### 13.2 Cancellation

```json
{
  "jsonrpc": "2.0",
  "method": "notifications/cancelled",
  "params": {"requestId": "123", "reason": "User requested cancellation"}
}
```

| Topic | Modern | Legacy |
| --- | --- | --- |
| Who may send it | The client. The server only to end a `subscriptions/listen` stream on stdio. | Either side, for its own requests |
| stdio | `notifications/cancelled` | `notifications/cancelled` |
| HTTP | Close the response stream | `notifications/cancelled`. A disconnect does not cancel. |
| After it | The server MUST NOT send any further message for that request | The receiver SHOULD NOT send a response |
| Not allowed for | Tasks. Use `tasks/cancel`. | `initialize`, and task-augmented requests |

Races are normal. Ignore a cancellation for an unknown or finished request. The sender ignores a response that arrives after it cancelled.
Stop work soon and free resources. For an export: stop the encoder and delete the partial file.

### 13.3 Timeouts

Senders SHOULD set a timeout for each request. When it expires, cancel the request.
A progress notification MAY reset the timer. Keep a hard maximum as well.

## 14. Logging (deprecated)

```json
{
  "jsonrpc": "2.0",
  "method": "notifications/message",
  "params": {"level": "warning", "logger": "render", "data": {"dropped_frames": 3}}
}
```

Levels, low to high: `debug`, `info`, `notice`, `warning`, `error`, `critical`, `alert`, `emergency`.

- Modern: send only if the request has `_meta["io.modelcontextprotocol/logLevel"]`, only at that level or above, and only on that request's stream. The SUITE checks that nothing is sent without the key.
- Legacy: advertise `logging: {}`. The client may set the level with `logging/setLevel` and `{"level": "info"}`. The result is `{}`. An invalid level gives `-32602`.
- Never log secrets or personal data.

**[Ours]** Do not advertise `logging`. Write logs to stderr and to a file.

## 15. Pagination

Methods: `tools/list`, `prompts/list`, `resources/list`, `resources/templates/list`.

- Request: optional `cursor`. Response: optional `nextCursor`.
- A missing `nextCursor` means the end. An empty string is a valid cursor and does not mean the end. In Rust test `Option::is_none`, not `is_empty`.
- Cursors are opaque to the client. Do not parse, change or store them for later sessions.
- The server chooses the page size.
- An invalid cursor gives `-32602`.
- The client SHOULD support both paged and unpaged answers. **[Ours]** Stop if the same cursor comes back twice.

**[Ours]** Return all VOUY tools in one page. Page long media lists.

## 16. Caching hints (modern only)

Required on complete results of `server/discover`, `tools/list`, `prompts/list`, `resources/list`, `resources/templates/list` and `resources/read`.

| Field | Type | Meaning |
| --- | --- | --- |
| `ttlMs` | integer, 0 or more | How long the client may treat the result as fresh. 0 means stale at once. |
| `cacheScope` | `"public"` or `"private"` | `public`: no user data, may be shared between users. `private`: only within the same authorisation context. |

- Not on `tools/call`, `prompts/get`, `completion/complete` or any `input_required` result.
- All pages of one list have the same `cacheScope`.
- The client treats a missing or negative `ttlMs` as 0. **[Ours]** Treat a missing `cacheScope` as `private`. The TS-SDK does the same.
- A matching change notification makes the cached value stale, whatever the TTL says.
- A result obtained through a retry with `inputResponses` MUST NOT be cached.

**[Ours]** Values: `server/discover` 3600000 and `public`. `tools/list` 300000 and `private`. Project resources 0 and `private`.

## 17. Asking the client for input

### 17.1 Modern: `input_required` (MRTR)

The server cannot send requests. It returns an incomplete result, and the client repeats its own request with the answers.

Allowed only as the answer to `tools/call`, `prompts/get` and `resources/read`.

Step 1. The client calls a tool. Step 2. The server answers:

```json
{
  "jsonrpc": "2.0",
  "id": 10,
  "result": {
    "resultType": "input_required",
    "inputRequests": {
      "confirm_overwrite": {
        "method": "elicitation/create",
        "params": {
          "mode": "form",
          "message": "final.mp4 already exists. Overwrite it?",
          "requestedSchema": {
            "type": "object",
            "properties": {
              "overwrite": {"type": "boolean", "title": "Overwrite", "default": false}
            },
            "required": ["overwrite"]
          }
        }
      }
    },
    "requestState": "opaque-server-token"
  }
}
```

Step 3. The client repeats the request with a new `id`, the same params, the answers and the same `requestState`:

```json
{
  "jsonrpc": "2.0",
  "id": 11,
  "method": "tools/call",
  "params": {
    "_meta": {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientCapabilities": {"elicitation": {"form": {}}}
    },
    "name": "export_start",
    "arguments": {"project_id": "p1", "path": "final.mp4"},
    "inputResponses": {
      "confirm_overwrite": {"action": "accept", "content": {"overwrite": true}}
    },
    "requestState": "opaque-server-token"
  }
}
```

Shape rules:

- `inputRequests` is a map. Keys are chosen by the server and unique in the request. Values have `method` and `params`, without `jsonrpc` or `id`.
- Allowed methods: `elicitation/create`, `sampling/createMessage`, `roots/list`. The last two are deprecated features.
- `inputResponses` is a map with the same keys. Values are the bare result objects, without a wrapper.
- `inputRequests` or `requestState` MUST be present. Both may be. With only `requestState` the client simply retries.
- No `ttlMs` or `cacheScope`.

Server rules:

- MUST NOT ask for something the client did not declare on this request. If the tool cannot work without it, answer `-32021`, or an `isError` result that names another way.
- MUST treat `requestState` as input from an attacker. If it affects access or logic, protect it with HMAC or AEAD and reject a bad value.
- SHOULD put the user, an expiry time and a digest of method and params inside the protected state, and check them.
- If an answer is missing, SHOULD send a new `input_required` result. Ignore unknown keys.
- MUST NOT assume that the client will come back. Do not hold locks or half-finished edits between rounds.
- Several rounds are allowed.

Client rules:

- Echo `requestState` exactly. If there was none, do not send one.
- Use a new `id`.
- Never use these fields on another request.
- **[Ours]** Limit the number of rounds, for example to 10.

### 17.2 Elicitation, form mode

`params`: `mode` (`"form"`, may be absent), `message`, `requestedSchema`.
`requestedSchema` is a flat object: `type: "object"`, `properties`, optional `required` and `$schema`. Nested objects are not allowed.

| Property kind | Schema fields |
| --- | --- |
| String | `type: "string"`, `title`, `description`, `minLength`, `maxLength`, `format` (`email`, `uri`, `date`, `date-time`), `default` |
| Number | `type: "number"` or `"integer"`, `title`, `description`, `minimum`, `maximum`, `default` |
| Boolean | `type: "boolean"`, `title`, `description`, `default` |
| One choice | `type: "string"` with `enum`, or with `oneOf: [{"const": "...", "title": "..."}]`, `default` |
| Several choices | `type: "array"`, `items` with `type: "string"` and `enum`, or `items.anyOf: [{"const": "...", "title": "..."}]`, `minItems`, `maxItems`, `default` |
| Old titled choice | `type: "string"`, `enum`, `enumNames`. Accept it. Do not produce it. |

Result:

```json
{"action": "accept", "content": {"overwrite": true}}
```

`action` is `accept`, `decline` (the user said no) or `cancel` (the user closed the dialog). `content` is present only with `accept` in form mode. Values are strings, numbers, booleans or arrays of strings.

Never ask for passwords, API keys or payment data in form mode. Validate the answer on the server.

### 17.3 Elicitation, URL mode

`params`: `mode: "url"`, `message`, `url`. The client opens the page after consent. The answer `accept` means that the user agreed to open it, not that the flow is finished.

Client duties: show the full URL and the server name, ask for consent, never fetch the URL in advance, open it in the system browser.
Server duties: no credentials or personal data in the URL, no pre-authenticated links, and check that the person who opens the page is the same user.

### 17.4 Legacy elicitation

In 2025-06-18 and 2025-11-25 the server sends a real JSON-RPC request while the tool call is open:

```json
{
  "jsonrpc": "2.0",
  "id": "srv-1",
  "method": "elicitation/create",
  "params": {
    "message": "final.mp4 already exists. Overwrite it?",
    "requestedSchema": {
      "type": "object",
      "properties": {"overwrite": {"type": "boolean"}},
      "required": ["overwrite"]
    }
  }
}
```

The client answers with a normal response whose `result` is the object from 17.2.

- 2025-06-18: form only. No `mode` field. No array values.
- 2025-11-25: adds `mode`, URL mode with a required `elicitationId`, the notification `notifications/elicitation/complete` with `elicitationId`, and the error `-32042` with `data.elicitations`.
- 2025-03-26 and 2024-11-05: no elicitation.
- Client and server ids are separate number spaces. The server may use id `1` while client request `1` is open.

### 17.5 One internal interface

**[Ours]** Let a tool handler return an enum: `Done(result)` or `NeedInput { requests, state }`. The modern adapter sends `input_required`. The legacy stdio adapter sends real requests, waits, and calls the handler again with the answers. If the client has no elicitation, use the fallback of the tool.
For VOUY every tool must work without elicitation. For example, `export_start` takes `overwrite: true` as an argument.

## 18. Tasks extension

Identifier: `io.modelcontextprotocol/tasks`. Status: an official extension in its own repository, not part of the core. It answers "this call takes minutes".

### 18.1 Negotiation

- Server: `capabilities.extensions["io.modelcontextprotocol/tasks"] = {}` in `server/discover`.
- Client: `clientCapabilities.extensions["io.modelcontextprotocol/tasks"] = {}` in the `_meta` of **each** request.
- Only `tools/call` can become a task.
- The server decides. The client cannot demand a task. A client that declares the extension MUST accept both a normal result and a task.
- The server MUST NOT return a task to a client that did not declare the extension on that request. If the tool works only as a task, answer `-32021`:

```json
{
  "jsonrpc": "2.0",
  "id": 12,
  "error": {
    "code": -32021,
    "message": "This tool requires the tasks extension",
    "data": {
      "requiredCapabilities": {"extensions": {"io.modelcontextprotocol/tasks": {}}}
    }
  }
}
```

### 18.2 Creating a task

```json
{
  "jsonrpc": "2.0",
  "id": 13,
  "result": {
    "resultType": "task",
    "taskId": "786512e2-9e0d-44bd-8f29-789f320fe840",
    "status": "working",
    "statusMessage": "Rendering 0 of 7200 frames",
    "createdAt": "2026-12-23T14:00:00Z",
    "lastUpdatedAt": "2026-12-23T14:00:00Z",
    "ttlMs": 3600000,
    "pollIntervalMs": 2000
  }
}
```

| Field | Rule |
| --- | --- |
| `taskId` | Required string. Hard to guess. |
| `status` | Required: `working`, `input_required`, `completed`, `failed`, `cancelled` |
| `statusMessage` | Optional text |
| `createdAt`, `lastUpdatedAt` | Required ISO 8601 strings |
| `ttlMs` | Required. Integer milliseconds from creation, or `null` for no limit. |
| `pollIntervalMs` | Optional integer. The client SHOULD respect it. |

The fields are in the result itself, not under a `task` key.
The task must be durable first: a `tasks/get` sent immediately after must work.
If the tool needs input before it starts, finish that with `input_required` first, then return the task.

### 18.3 `tasks/get`

Params: `taskId`. The result has `resultType: "complete"`, all task fields, and one more field that depends on the status:

| Status | Extra field |
| --- | --- |
| `working`, `cancelled` | none |
| `input_required` | `inputRequests` |
| `completed` | `result`: the full `CallToolResult` |
| `failed` | `error`: a JSON-RPC error object |

```json
{
  "jsonrpc": "2.0",
  "id": 14,
  "result": {
    "resultType": "complete",
    "taskId": "786512e2-9e0d-44bd-8f29-789f320fe840",
    "status": "completed",
    "createdAt": "2026-12-23T14:00:00Z",
    "lastUpdatedAt": "2026-12-23T14:04:10Z",
    "ttlMs": 3600000,
    "result": {
      "content": [{"type": "text", "text": "Export finished: final.mp4"}],
      "isError": false
    }
  }
}
```

A tool result with `isError: true` is `completed`, not `failed`. `failed` is only for JSON-RPC errors.

### 18.4 `tasks/update` and `tasks/cancel`

- `tasks/update`: params `taskId`, `inputResponses`. Result: `{"resultType": "complete"}`.
- `tasks/cancel`: params `taskId`. Result: `{"resultType": "complete"}`. Cancellation is cooperative. The task may still complete. The client polls until it sees a final status.
- Keys in `inputRequests` are unique for the whole life of the task.
- `notifications/cancelled` MUST NOT be used for a task.

### 18.5 Notifications

Ask with `subscriptions/listen` and `notifications.taskIds`. The server sends `notifications/tasks`. Its params are the same fields as a `tasks/get` result plus the `subscriptionId` in `_meta`. No progress or log notifications exist for tasks. Put progress text into `statusMessage`.
Polling must work without notifications.

### 18.6 Errors

- Unknown or expired `taskId`: `-32602`.
- Any `tasks/*` call, or `taskIds` in a listen request, from a client that did not declare the extension: `-32021`.
- On HTTP the client sends `Mcp-Name: <taskId>`.
- There is no `tasks/list` and no `tasks/result`.

### 18.7 Who supports it

Claude Code supports tasks (CC-DOCS). It accepts a `taskId` of up to 1024 printable ASCII characters, 128 before version 2.1.332. It ignores more than 16 input requests. It polls and does not use `notifications/tasks`. The community matrix in the specification repository does not list Claude Desktop or Cursor as supporting tasks.

### 18.8 Legacy core tasks (2025-11-25)

An experimental, different design: the client sends `params.task: {"ttl": 60000}`, the server returns `{"task": {...}}` with `ttl` and `pollInterval`, and there are `tasks/result`, `tasks/list` and `notifications/tasks/status`. **[Ours]** Do not implement it. For legacy clients keep the call open and send progress, or offer the pattern in 18.9.

### 18.9 Long exports for every client

**[Ours]** Offer three routes to the same export job:

1. Client declares the tasks extension: return a task.
2. Client sends a `progressToken`: keep the call open and send progress at least every few seconds.
3. Neither: `export_start` returns an `export_id` at once. `export_status` and `export_cancel` take that id.

Route 3 works in every client, so it is the base. Routes 1 and 2 wrap it.

## 19. Error codes

| Code | Name | Era | HTTP (modern) | `data` |
| --- | --- | --- | --- | --- |
| `-32700` | Parse error | both | 400 | |
| `-32600` | Invalid request | both | 400 | |
| `-32601` | Method not found, or capability not advertised | both | 404 | |
| `-32602` | Invalid params. Also: unknown tool, unknown prompt, bad cursor, missing `_meta` key, unknown task. Modern: resource not found. | both | 400 for `_meta` faults | `{"uri"}` for a missing resource |
| `-32603` | Internal error | both | not fixed | |
| `-32002` | Resource not found | legacy only | | `{"uri"}` |
| `-32042` | URL elicitation required | 2025-11-25 only | | `{"elicitations": [...]}` |
| `-32020` | Header mismatch | modern | 400 | |
| `-32021` | Missing required client capability | modern | 400 | `{"requiredCapabilities": {...}}` |
| `-32022` | Unsupported protocol version | modern | 400 | `{"supported": [...], "requested": "..."}` |

Ranges: `-32000` to `-32019` belongs to older implementations, so do not allocate there. `-32020` to `-32099` is reserved for MCP. Put VOUY's own codes outside `-32768` to `-32000`. **[Ours]** Avoid own codes. Use `isError` results.

`data.requiredCapabilities` is an object of the `ClientCapabilities` shape, not an array.
Error messages must not contain stack traces, tokens or private paths of other users.

## 20. Authentication and security

### 20.1 What the specification requires

- Authorisation is optional.
- stdio servers SHOULD NOT use the OAuth flow. They take credentials from the environment.
- HTTP servers SHOULD follow the OAuth-based authorisation specification when they support authorisation. Client and server MAY agree on another method.
- Local HTTP servers: MUST validate `Origin`, SHOULD bind to loopback only, SHOULD authenticate all connections.
- The security guide says that local servers SHOULD use stdio to limit access to the client. If they use HTTP, they should require an authorisation token, or use Unix domain sockets or similar with restricted access.

### 20.2 VOUY server design **[Ours]**

1. stdio is the default transport. It has no open port.
2. HTTP is off until the user turns it on in settings.
3. Bind to `127.0.0.1` and optionally `[::1]`. Never `0.0.0.0`.
4. Require `Authorization: Bearer <token>`. Create 32 random bytes from the operating system. Store the token readable only by the user. Compare in constant time. Offer a button to replace it.
5. Accept the token only in the header, never in the URL.
6. Check `Host`: allow `127.0.0.1`, `localhost` and `[::1]` with the right port. Otherwise 403. The SUITE requires a 4xx for a foreign `Host` with a foreign `Origin`.
7. Check `Origin`: absent is fine, because native clients do not send it. If present, allow only loopback origins or a configured list. Otherwise 403. Reject `null`.
8. Do not send `Access-Control-Allow-Origin: *`.
9. Answer 401 with `WWW-Authenticate: Bearer`. Do not add `resource_metadata` unless the OAuth documents exist. Without metadata some clients may still try OAuth discovery. Tell the user to configure the header. Claude Code supports `--header`.
10. Limit body size, open streams, and concurrent calls.

This is a static token, not MCP OAuth. Say so in the user documentation.

### 20.3 Tool safety **[Ours]**

- File access: only project folders and folders the user allowed. Resolve symbolic links before the check.
- No tool that runs a shell command. No free FFmpeg argument strings: FFmpeg can read and write any file and open network addresses. Build arguments from typed fields.
- Overwrite and delete need an explicit argument and `destructiveHint: true`.
- Text from media files, transcripts and project names is untrusted. Return it as data. Do not place it in `instructions`.
- Every edit made through MCP goes through the same undo history as edits in the window.

### 20.4 The VOUY client: starting other servers

- Before a local server is added by one click, a consent dialog is mandatory. It MUST show the exact command with all arguments, not shortened. It MUST say that this runs code on the computer. It MUST need explicit approval and allow cancel.
- SHOULD warn about risky patterns such as `sudo`, `rm -rf` or access to the home or SSH directory.
- Start the program directly with an argument list. Do not use a shell string.
- Pass only needed environment variables. Do not pass provider API keys of VOUY to third-party servers.
- Treat tool names, descriptions, annotations, icons and results as untrusted. Ask the user before calls that change data, and show the arguments.
- Load icons only from `https:` or `data:`. Do not send cookies or credentials. Limit size.

### 20.5 The VOUY client: OAuth for remote servers

Needed only for remote HTTP servers that use it. Summary of duties from the 2026-07-28 authorisation pages:

1. On 401 read `resource_metadata` from `WWW-Authenticate`. If absent, try `/.well-known/oauth-protected-resource` with the endpoint path appended, then at the root (RFC 9728).
2. Take `authorization_servers` from that document.
3. Fetch the authorisation server metadata. For an issuer with a path try, in order: `/.well-known/oauth-authorization-server/<path>`, `/.well-known/openid-configuration/<path>`, `<path>/.well-known/openid-configuration`. The `issuer` in the document must be exactly the expected issuer.
4. Get a client id: pre-registered, or a Client ID Metadata Document (preferred), or Dynamic Client Registration (deprecated, send `application_type`).
5. Use PKCE with `S256`. If `code_challenge_methods_supported` is missing, refuse to continue.
6. Send the `resource` parameter (RFC 8707) in the authorisation request and in the token request.
7. Check `state`, and check `iss` in the redirect (RFC 9207) against the recorded issuer.
8. Send the token only as `Authorization: Bearer`, on every request.
9. On 403 with `error="insufficient_scope"` ask for the wider scope. Limit retries.
10. Store credentials per issuer. Never use a token from one issuer with another. Redirect URIs are loopback or HTTPS.

**[Ours]** Release first with static headers and stdio. Add OAuth afterwards as a separate module.

## 21. Method table by era

| Method | Modern | Legacy | Direction |
| --- | --- | --- | --- |
| `server/discover` | yes | no | client to server |
| `initialize` | no | yes | client to server |
| `notifications/initialized` | no | yes | client to server |
| `ping` | no | yes | both |
| `tools/list`, `tools/call` | yes | yes | client to server |
| `resources/list`, `resources/templates/list`, `resources/read` | yes | yes | client to server |
| `resources/subscribe`, `resources/unsubscribe` | no | yes | client to server |
| `prompts/list`, `prompts/get` | yes | yes | client to server |
| `completion/complete` | yes | yes | client to server |
| `logging/setLevel` | no | yes | client to server |
| `subscriptions/listen` | yes | no | client to server |
| `notifications/subscriptions/acknowledged` | yes | no | server to client |
| `notifications/cancelled` | stdio only | yes | modern: client to server, plus the listen case in section 22, legacy: both |
| `notifications/progress` | yes | yes | modern: server to client, legacy: both |
| `notifications/message` | deprecated | yes | server to client |
| `notifications/tools/list_changed` and the two other list types | on listen streams | yes | server to client |
| `notifications/resources/updated` | on listen streams | yes | server to client |
| `elicitation/create` | inside `inputRequests` | request, from 2025-06-18 | server to client |
| `sampling/createMessage`, `roots/list` | inside `inputRequests`, deprecated | request | server to client |
| `notifications/roots/list_changed` | no | yes | client to server |
| `notifications/elicitation/complete` | no | 2025-11-25 | server to client |
| `tasks/get`, `tasks/update`, `tasks/cancel`, `notifications/tasks` | extension | no, other design in 2025-11-25 | see section 18 |

## 22. Places where the sources disagree or are silent

1. **Server ends a subscription on stdio.** `cancellation.mdx` says the server MUST send `notifications/cancelled` for the listen request. `subscriptions.mdx` says it SHOULD send the successful listen response. The TS-SDK server sends only the response. **[Ours]** On stdio send `notifications/cancelled`, then the response. On HTTP send the response and close the stream. As a client, accept either one, both, or neither.
2. **Invalid tool arguments.** The `tools` page and the schema comments say `isError: true`. One example file in the schema folder shows `-32602` for invalid tool arguments. Follow the page: use `isError: true`. As a client accept both.
3. **`supportedVersions` of a dual-era server.** Not defined whether legacy versions belong there. The example error lists `2025-11-25`. See 3.3 for our choice.
4. **HTTP status for errors raised by a handler.** Not defined for `-32602` from an unknown tool or for `-32603`. We use 200.
5. **Header rules for notification POSTs.** Explicitly not defined in 2026-07-28.
6. **First stdio message without era evidence.** Not defined. See 5.1.
7. **Structured output on error results.** Not defined. See 9.4.
8. **Task input example.** The prose example in the tasks extension uses another key inside an elicitation answer than its schema property. It looks like a typing error. The schema decides.

## 23. Recommendations for VOUY **[Ours]**

1. One crate `vouy-mcp` with four layers: JSON-RPC types, transport (stdio, HTTP), era adapters (modern, legacy), and a registry of tools, resources and prompts that knows nothing about eras.
2. Tool names use only `A-Z a-z 0-9 _`, at most 40 characters. This stays safe with the prefixes that clients add. Avoid dots. Some model APIs do not accept them. [Unverified] for each provider.
3. Start names with the object: `project_open`, `timeline_split_clip`, `export_start`.
4. All output schemas are objects.
5. `render_frame` returns an `image` block, JPEG or PNG, with the long side limited (default 1024 pixels). Give the time, size and project revision in `structuredContent`.
6. Each edit tool returns the new project revision. Each edit tool accepts an optional expected revision and fails with `isError` when it does not match.
7. Exports follow 18.9.
8. Keep `instructions` below 2,000 characters. Put the most important rule first.
9. Keep descriptions short, and put search words near the start.
10. Generate schema JSON in tests and compare it with stored files, so that a change to the public interface is visible in review.
11. The existing Rust SDK, `rmcp`, is Apache-2.0 according to its repository. It can serve as a test peer even if VOUY does not link it. Version 3.17.0 has code for 2026-07-28. Its behaviour was not tested for this guide.

## 24. Conformance checklist

Each item is one test. S is server, C is client.

### Base protocol

1. [S C] Every sent message has `jsonrpc: "2.0"`.
2. [S] The response `id` equals the request `id` in value and JSON type. Test with `1`, `"1"` and `"abc"`.
3. [S] A request with `id: null` gives `-32600`. It is not treated as a notification.
4. [S] Malformed JSON gives `-32700` without `id`, and the server keeps running.
5. [S] An unknown notification gets no answer and causes no fault.
6. [S C] Unknown fields in any object are ignored.
7. [S C] Absent optional fields are not sent as `null`.
8. [S C] Non-ASCII text, for example `世界` and emoji, survives a round trip.
9. [S] An array body is rejected in every revision except 2025-03-26.
10. [C] No `id` is reused while a request is open.

### Modern discovery and metadata

11. [S] `server/discover` returns `resultType`, `supportedVersions`, `capabilities`, `ttlMs` and `cacheScope`.
12. [S] The discover result has `_meta["io.modelcontextprotocol/serverInfo"]` with `name` and `version`, and no `serverInfo` in the body.
13. [S] A modern request without `clientCapabilities` in `_meta` gives `-32602`.
14. [S] A request without `clientInfo` is served normally.
15. [S] Version `1900-01-01` gives `-32022` with `data.supported` and `data.requested`.
16. [S] Each entry in `data.supported` is also in `supportedVersions`.
17. [S] `tools/list` works as the very first message, with modern `_meta` and no earlier discover.
18. [S] Two requests with different client capabilities on one stdio process are each judged by their own `_meta`.
19. [S] Every modern result has `resultType`.
20. [S] A method of a capability that is not advertised gives `-32601`.
21. [S] `initialize`, `ping`, `logging/setLevel`, `resources/subscribe` and `resources/unsubscribe` with modern `_meta` give `-32601`.
22. [C] Every modern request has `protocolVersion`, `clientCapabilities` and `clientInfo` in `_meta`.
23. [C] After `-32022` the client retries with a shared version and a new `id`.
24. [C] A result without `resultType` is treated as complete. A result with an unknown `resultType` is an error.

### Legacy handshake

25. [S] `initialize` with each of the four legacy versions returns the same version.
26. [S] `initialize` with `1999-01-01` or `2026-07-28` returns `2025-11-25`.
27. [S] The result has `protocolVersion`, `capabilities` and `serverInfo`, and no `resultType`.
28. [S] Legacy list results have no `ttlMs` and no `cacheScope`.
29. [S] `ping` returns `{}` while a long tool call is running.
30. [S] A client on 2024-11-05 gets no `audio`, `resource_link` or `structuredContent`, only text.
31. [S] A missing resource gives `-32002` to a legacy client and `-32602` to a modern client.
32. [C] The client sends `notifications/initialized` after the result and before other requests.
33. [C] The client disconnects when it cannot use the version in the result.

### Era selection

34. [S] One stdio server binary passes both a modern session and a legacy session.
35. [S] A request without `_meta` and without `initialize` gets an error, and the process stays alive.
36. [C] The client falls back to `initialize` after `-32601`, `-32602`, `-32000` and a timeout on stdio.
37. [C] The client does not fall back after `-32022` with a modern version list.
38. [C] When the child process exits on the probe, the client starts it again and uses `initialize`.
39. [C] On HTTP the client falls back after 400 with an empty body, but not after 401, 403, 500 or a timeout.

### stdio

40. [S] stdout holds only one-line JSON messages, also while FFmpeg runs and when a codec prints warnings.
41. [S] Text with newlines inside is sent as one line.
42. [S] Two requests run at the same time, and the short one is answered first.
43. [S] The process exits soon after stdin closes, with no orphan encoder.
44. [S] After `notifications/cancelled` no further message for that request appears.
45. [S] An over-long line does not exhaust memory.
46. [C] stderr output is logged and not shown as a failure.
47. [C] Shutdown closes stdin, waits, then terminates, then kills.
48. [C] After a crash the client restarts the server and sends its listen requests again.

### HTTP, modern

49. [S] Missing `MCP-Protocol-Version` with a modern body gives 400 and `-32020`.
50. [S] Missing or different `Mcp-Method` gives 400 and `-32020`.
51. [S] Missing or different `Mcp-Name` on `tools/call`, `prompts/get` and `resources/read` gives 400 and `-32020`.
52. [S] A base64 `Mcp-Name` is decoded before the comparison.
53. [S] Header names in any letter case work. `mcp-method: Tools/Call` is rejected.
54. [S] Whitespace around a header value is accepted.
55. [S] Missing `_meta` with a modern version header gives 400 and `-32602`.
56. [S] An unknown method gives 404 and `-32601`, with the request `id`.
57. [S] An unsupported version gives 400 and `-32022`.
58. [S] A tool failure gives 200 and `isError: true`.
59. [S] An accepted notification gives 202 with an empty body.
60. [S] GET and DELETE give 405 when legacy sessions are off.
61. [S] `Mcp-Session-Id` on a modern request is ignored, and none is returned.
62. [S] An SSE answer has the right content type and `X-Accel-Buffering: no`, and ends after the response.
63. [S] Closing the SSE connection cancels the work.
64. [C] Every POST has `Accept` with both types, plus the version, method and name headers.
65. [C] The client reads JSON and SSE answers, comment lines, and events split across network packets.
66. [C] The client encodes the five values of section 7.4 exactly as shown.
67. [C] Arguments with `x-mcp-header` are sent as `Mcp-Param-*`. `null` and absent values are not.
68. [C] A tool with an invalid `x-mcp-header` is removed. The other tools remain.
69. [C] After a broken stream the client sends a new request with a new `id`, and asks first when the tool is not idempotent.

### HTTP, legacy

70. [S] A POST without a version header after a legacy `initialize` works and is treated as 2025-03-26.
71. [S] A version header with an unknown value gives 400.
72. [S] If sessions are on: missing id gives 400, unknown id gives 404.
73. [C] The client sends the session id it received on each later request, and starts again after 404.
74. [C] The client accepts an SSE event with empty data and respects `retry`.
75. [C] The client sends `MCP-Protocol-Version` after `initialize`.

### Tools

76. [S] Every tool has an `inputSchema` with `type: "object"` that is valid JSON Schema 2020-12.
77. [S] Names match `[A-Za-z0-9_.-]{1,128}` and are unique.
78. [S] The order of `tools/list` is the same on each call.
79. [S] An unknown tool gives `-32602`.
80. [S] A wrong argument type gives `isError: true` with a message that names the argument.
81. [S] `structuredContent` validates against `outputSchema` for every tool.
82. [S] The JSON of `structuredContent` is also present as a text block.
83. [S] Image data is standard base64, without a `data:` prefix, and matches `mimeType`.
84. [S] Every tool sets all four annotation hints. Delete and overwrite tools have `destructiveHint: true`.
85. [C] A `$ref` to a network address in a schema causes no network request.

### Resources, prompts, lists

86. [S] `resources/read` returns `text` or `blob`, never both.
87. [S] A missing resource gives an error with `data.uri`, not an empty array.
88. [S] Path tricks (`..`, encoded dots, symbolic links) cannot leave the allowed folders.
89. [S] An unknown prompt or a missing required argument gives `-32602`.
90. [S] An invalid cursor gives `-32602`.
91. [C] The client follows `nextCursor`, including the empty string, until it is absent.
92. [S] All six cacheable results have `ttlMs` of 0 or more and a valid `cacheScope`.
93. [S] `tools/call`, `prompts/get` and `input_required` results have no cache fields.

### Subscriptions, progress, cancellation

94. [S] The first message on a listen stream is the acknowledgement with the accepted subset.
95. [S] Every notification has `subscriptionId` with the type of the request `id`.
96. [S] A type that was not requested is never sent.
97. [S] Two listen requests get separate copies.
98. [S] Progress is sent only with a token, always increases, and stops after the response.
99. [S] No `notifications/message` is sent without `logLevel` in a modern request.
100. [C] A tool timeout cancels the request, and progress resets the timer up to a hard maximum.

### Input requests

101. [S] No elicitation is requested from a client that did not declare it.
102. [S] A changed `requestState` is rejected.
103. [S] A `requestState` that is expired, or that belongs to another call, is rejected.
104. [S] A missing answer leads to a new `input_required` result.
105. [S] `decline` and `cancel` leave the project unchanged.
106. [C] A retry has a new `id`, the same params, and the exact `requestState`. If there was none, the field is absent.
107. [C] An elicitation without `mode` is shown as a form.
108. [C] In URL mode the full URL is shown, and nothing is fetched before consent.

### Tasks

109. [S] A task is never returned to a client that did not declare the extension on that request.
110. [S] `tasks/get` right after creation succeeds.
111. [S] A tool failure gives status `completed` with `result.isError: true`.
112. [S] `tasks/cancel` on an export stops the encoder and removes the partial file.
113. [S] An unknown `taskId` gives `-32602`. An undeclared client gives `-32021`.
114. [C] The client respects `pollIntervalMs` and continues polling after a restart.

### Security

115. [S] The HTTP server listens only on loopback.
116. [S] `Origin: http://evil.example` gives 403.
117. [S] `Host: evil.example` gives a 4xx.
118. [S] A missing or wrong token gives 401, and a token in the query string is not accepted.
119. [S] No token, key or environment value appears in logs, errors or results.
120. [C] A new local server cannot start before the user has seen the full command and approved it.
121. [C] Provider API keys are not in the environment of third-party servers.

## 25. Running the official conformance suite

The suite is a Node package. It tests servers over an HTTP URL only, so run stdio tests separately.

```text
npx @modelcontextprotocol/conformance server --url http://localhost:PORT/mcp
npx @modelcontextprotocol/conformance server --url http://localhost:PORT/mcp --spec-version 2025-11-25
npx @modelcontextprotocol/conformance client --command "path/to/test-client" --suite core
```

- The default revision is 2026-07-28.
- `--requirements <revision>` runs the frozen list for one revision. `--scenario <name>` runs one scenario. `--expected-failures <file>` takes a YAML file of known failures.
- The client under test gets the server URL as its last argument, and the variables `MCP_CONFORMANCE_SCENARIO`, `MCP_CONFORMANCE_PROTOCOL_VERSION` and `MCP_CONFORMANCE_CONTEXT`.
- These commands were read from the suite's documentation. They were not run for this guide.

The suite expects fixture tools, resources and prompts with fixed names. Build a test-only server binary that registers them on the same transport and era code. Examples of names in the suite: `test_simple_text`, `test_image_content`, `test_audio_content`, `test_embedded_resource`, `test_multiple_content_types`, `test_error_handling`, `test_tool_with_progress`, `test_missing_capability`, `test_streaming_elicitation`, `test_logging_tool`, `test_trigger_tool_change`, `test_trigger_prompt_change`, `test_input_required_result_elicitation`, `test_simple_prompt`, `test_prompt_with_arguments`, `test://static-text`, `test://static-binary`, `test://template/{id}/data`.

Required server scenarios for 2026-07-28 (from `requirements/2026-07-28.yaml`): `server-stateless`, `completion-complete`, `tools-list`, `tools-call-simple-text`, `tools-call-image`, `tools-call-audio`, `tools-call-embedded-resource`, `tools-call-mixed-content`, `tools-call-error`, `tools-call-with-progress`, `server-sse-multiple-streams`, `resources-list`, `resources-read-text`, `resources-read-binary`, `resources-templates-read`, `sep-2164-resource-not-found`, `prompts-list`, `prompts-get-simple`, `prompts-get-with-args`, `prompts-get-embedded-resource`, `prompts-get-with-image`, `dns-rebinding-protection`, `caching`, and fourteen scenarios whose names start with `input-required-result-`.

Required client scenarios outside OAuth: `tools_call`, `request-metadata`, `sep-2322-client-request-state`, `http-standard-headers`, `http-custom-headers`, `http-invalid-tool-headers`, `json-schema-ref-no-deref`. The rest are `auth/*` scenarios, needed only once OAuth is built.

Tasks scenarios are reported but not scored.
