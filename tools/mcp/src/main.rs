//! MCP (Model Context Protocol) server for Client.
//!
//! Gives any MCP-compatible LLM client instant access to ThetaData market
//! data via structured tool calls over stdio JSON-RPC 2.0.
//!
//! Architecture:
//! ```text
//! MCP-compatible LLM client
//!     |  JSON-RPC 2.0 over stdio
//!     v
//! thetadatadx-mcp-server (long-running process)
//!     |  Single Client client, authenticated once
//!     v
//! ThetaData servers (MDDS + FPSS)
//! ```
//!
//! The server authenticates ONCE at startup, keeps the Client client alive,
//! and serves tool calls instantly with no per-request auth overhead.
//!
//! Tool definitions and dispatch are driven by the shared endpoint registry
//! (`thetadatadx::registry`). When ThetaData adds a new RPC, add
//! one entry to the registry and this server picks it up automatically.

// The EOD Greeks row is too long for `json!` at the default macro recursion
// limit of 128.
#![recursion_limit = "256"]

use std::io::Write as _;
use std::sync::Arc;

use serde::Serialize;
use sonic_rs::{JsonContainerTrait, JsonValueMutTrait, JsonValueTrait, Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::OnceCell;
use tokio::task::{JoinError, JoinSet};
use zeroize::Zeroizing;

use thetadatadx::columns::{Ticks, WireColumns};
use thetadatadx::endpoint::{self, EndpointArgValue, EndpointArgs, EndpointError, EndpointOutput};
use thetadatadx::{
    Client, Credentials, DirectConfig, ENDPOINTS, EndpointMeta, ParamMeta, WaitMode,
    param_type_to_json_type,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROTOCOL_VERSION: &str = "2026-07-28";

/// Newest revision that still uses the `initialize` handshake. Only a legacy
/// client sends `initialize`, so an unusable `protocolVersion` in one falls
/// back here rather than to `PROTOCOL_VERSION` — answering a handshake with a
/// handshake-less revision names something the caller provably cannot speak.
const LEGACY_PROTOCOL_VERSION: &str = "2025-11-25";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &[PROTOCOL_VERSION, LEGACY_PROTOCOL_VERSION, "2024-11-05"];

/// `_meta` key a client uses to declare the revision a single request speaks.
/// `2026-07-28` dropped the handshake, so the revision travels per request
/// instead of being agreed once at `initialize`.
const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// `_meta` key a server uses to name itself on a result.
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

/// JSON-RPC code for a request declaring a revision this server does not
/// speak. Allocated to the specification's reserved band, not the
/// implementation-defined one.
const UNSUPPORTED_PROTOCOL_VERSION_CODE: i32 = -32022;

/// Freshness hint on the cacheable `tools/list` result. The advertised set
/// changes exactly once per process — when the background connect lands and
/// the account's subscription becomes known — so a minute is honest and keeps
/// a client from re-listing on every turn.
const TOOL_LIST_TTL_MS: u64 = 60_000;

// ═══════════════════════════════════════════════════════════════════════════
//  JSON-RPC types
// ═══════════════════════════════════════════════════════════════════════════

/// Validated JSON-RPC 2.0 request (built from raw JSON, not via Deserialize).
/// The `jsonrpc` version is validated to be `"2.0"` during parsing and then
/// dropped — nothing downstream re-reads it.
struct JsonRpcRequest {
    id: Option<Value>,
    method: String,
    params: Value,
}

#[derive(Serialize)]
struct JsonRpcResponse {
    jsonrpc: String,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
    /// Structured payload a client can act on. Only the unsupported-revision
    /// error carries one today: it lists the revisions this server speaks so
    /// the client can retry without a second round trip to discover them.
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
}

impl JsonRpcResponse {
    fn success(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(result),
            error: None,
        }
    }

    fn error(id: Value, code: i32, message: String) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message,
                data: None,
            }),
        }
    }

    fn error_with_data(id: Value, code: i32, message: String, data: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message,
                data: Some(data),
            }),
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  JSON-RPC parsing with proper error codes
// ═══════════════════════════════════════════════════════════════════════════

/// Parse a raw JSON line into a validated `JsonRpcRequest`.
fn parse_jsonrpc_request(line: &str) -> Result<JsonRpcRequest, JsonRpcResponse> {
    let val: Value = sonic_rs::from_str(line).map_err(|e| {
        JsonRpcResponse::error(Value::new_null(), -32700, format!("Parse error: {e}"))
    })?;

    let obj = val.as_object().ok_or_else(|| {
        JsonRpcResponse::error(
            Value::new_null(),
            -32600,
            "Invalid request: expected JSON object".into(),
        )
    })?;

    let id = obj.get(&"id").cloned();
    let id_for_error = id.clone().unwrap_or_else(Value::new_null);

    // Validate `id` type: JSON-RPC 2.0 spec allows number, string, or null.
    // Reject arrays, objects, and booleans.
    if let Some(ref id_val) = id
        && !(id_val.is_number() || id_val.is_str() || id_val.is_null())
    {
        let type_name = if id_val.is_boolean() {
            "boolean"
        } else if id_val.is_array() {
            "array"
        } else if id_val.is_object() {
            "object"
        } else {
            "unknown"
        };
        return Err(JsonRpcResponse::error(
            Value::new_null(),
            -32600,
            format!("Invalid request: 'id' must be a number, string, or null, got: {type_name}"),
        ));
    }

    let jsonrpc = obj
        .get(&"jsonrpc")
        .and_then(|v: &Value| v.as_str())
        .ok_or_else(|| {
            JsonRpcResponse::error(
                id_for_error.clone(),
                -32600,
                "Invalid request: missing or non-string 'jsonrpc' field".into(),
            )
        })?;

    if jsonrpc != "2.0" {
        return Err(JsonRpcResponse::error(
            id_for_error.clone(),
            -32600,
            format!("Invalid request: unsupported JSON-RPC version '{jsonrpc}', expected '2.0'"),
        ));
    }

    let method = obj
        .get(&"method")
        .and_then(|v: &Value| v.as_str())
        .ok_or_else(|| {
            JsonRpcResponse::error(
                id_for_error.clone(),
                -32600,
                "Invalid request: missing or non-string 'method' field".into(),
            )
        })?
        .to_string();

    let params = obj.get(&"params").cloned().unwrap_or(json!({}));

    // Validate `params` type: JSON-RPC 2.0 spec requires a structured value
    // (object or array), but MCP only uses objects. Reject non-object types.
    if !params.is_object() {
        let type_name = if params.is_array() {
            "array"
        } else if params.is_str() {
            "string"
        } else if params.is_number() {
            "number"
        } else if params.is_boolean() {
            "boolean"
        } else if params.is_null() {
            "null"
        } else {
            "unknown"
        };
        return Err(JsonRpcResponse::error(
            id_for_error.clone(),
            -32600,
            format!("Invalid request: 'params' must be an object or absent, got: {type_name}"),
        ));
    }

    Ok(JsonRpcRequest { id, method, params })
}

// ═══════════════════════════════════════════════════════════════════════════
//  Error sanitization
// ═══════════════════════════════════════════════════════════════════════════

/// Maximum length for sanitized error messages exposed to MCP clients.
const MAX_ERROR_LEN: usize = 200;

/// Strip potential session UUIDs, email addresses, hex tokens, and other
/// sensitive data from error messages before sending them to MCP clients.
///
/// Also truncates to [`MAX_ERROR_LEN`] chars to avoid leaking verbose
/// backtraces or internal state. The cap counts characters and always lands on
/// a character boundary, so an upstream message bearing non-ASCII text (a
/// localized server string or a symbol-bearing payload) is reproduced verbatim
/// up to the limit rather than mangled or cut mid-character.
///
/// The redaction patterns (UUID, email, long hex token) are ASCII by
/// construction and advance only over ASCII bytes, so byte-index detection
/// always resumes on a character boundary; only the verbatim copy decodes and
/// emits a full character at a time.
pub(crate) fn sanitize_error(msg: &str) -> String {
    /// Placeholder substituted for each redacted span. ASCII, so its character
    /// and byte lengths coincide.
    const REDACTION: &str = "[REDACTED]";
    let mut result = String::with_capacity(msg.len().min(MAX_ERROR_LEN + 16));
    let bytes = msg.as_bytes();
    let len = bytes.len();
    // Decode the character beginning at byte index `pos`. The redaction
    // branches advance only over ASCII bytes, so the verbatim branch is always
    // entered on a character boundary and this never panics.
    let char_at = |pos: usize| {
        msg[pos..]
            .chars()
            .next()
            .expect("verbatim copy resumes on a character boundary")
    };
    // Characters emitted so far. The cap is expressed in characters so a
    // multi-byte character can never be split by truncation.
    let mut emitted = 0usize;
    let mut i = 0;
    while i < len {
        // UUID pattern: 8-4-4-4-12 hex chars
        if i + 36 <= len && is_uuid_at(bytes, i) {
            result.push_str(REDACTION);
            emitted += REDACTION.len();
            i += 36;
        // Email pattern: contains @ with word chars on both sides
        } else if bytes[i] == b'@' && i > 0 && is_email_boundary(&result, bytes, i, len) {
            // Walk back to erase the local part we already pushed
            while result.ends_with(|c: char| {
                c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' || c == '+'
            }) {
                result.pop();
                emitted -= 1;
            }
            // Skip forward past the domain part
            i += 1; // skip @
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'-')
            {
                i += 1;
            }
            result.push_str(REDACTION);
            emitted += REDACTION.len();
        // Long hex token: 32+ consecutive hex chars (API keys, session tokens)
        } else if bytes[i].is_ascii_hexdigit() && is_hex_token_at(bytes, i) {
            result.push_str(REDACTION);
            emitted += REDACTION.len();
            while i < len && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
        } else {
            // Copy one whole character, preserving non-ASCII text intact.
            let ch = char_at(i);
            result.push(ch);
            emitted += 1;
            i += ch.len_utf8();
        }

        // Truncate early once the character budget is spent. The cut sits on a
        // character boundary because `result` only ever grows by whole
        // characters or the ASCII `[REDACTED]` marker.
        if emitted >= MAX_ERROR_LEN {
            result.push_str("...");
            return result;
        }
    }
    result
}

fn is_uuid_at(bytes: &[u8], pos: usize) -> bool {
    let groups = [8, 4, 4, 4, 12];
    let mut offset = pos;
    for (gi, &count) in groups.iter().enumerate() {
        if gi > 0 {
            if offset >= bytes.len() || bytes[offset] != b'-' {
                return false;
            }
            offset += 1;
        }
        for _ in 0..count {
            if offset >= bytes.len() || !bytes[offset].is_ascii_hexdigit() {
                return false;
            }
            offset += 1;
        }
    }
    true
}

/// Check if we're at an `@` that looks like part of an email address.
fn is_email_boundary(result: &str, bytes: &[u8], at_pos: usize, len: usize) -> bool {
    // Must have a word char before @
    let has_local = result
        .as_bytes()
        .last()
        .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_');
    // Must have a word char after @
    let has_domain = at_pos + 1 < len && bytes[at_pos + 1].is_ascii_alphanumeric();
    has_local && has_domain
}

/// Check if position starts a run of 32+ hex characters (likely an API key or token).
fn is_hex_token_at(bytes: &[u8], pos: usize) -> bool {
    let mut count = 0;
    let mut i = pos;
    while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
        count += 1;
        i += 1;
        if count >= 32 {
            return true;
        }
    }
    false
}

// ═══════════════════════════════════════════════════════════════════════════
//  Tool definitions — generated from endpoint registry + generated utilities
// ═══════════════════════════════════════════════════════════════════════════

/// Tools that run without a connected ThetaData client.
///
/// `ping` reports server status without touching an upstream server. When no
/// client is connected the server advertises exactly this — the rest of the
/// surface (registry market-data endpoints, flat-file tools) requires a live
/// connection and is withheld until one exists, so `tools/list` never offers a
/// tool a `tools/call` would reject for lack of a client. The set must match
/// the offline-mode tools the README and process banner promise.
const OFFLINE_TOOL_NAMES: [&str; 1] = ["ping"];

/// `tools/list` waits up to this long for the detached connect so a client that lists once at
/// startup does not cache the ping-only set; on timeout the offline set is served.
const CONNECT_SETTLE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Asset class an endpoint's data belongs to, used to gate a tool behind the
/// authenticated account's per-asset-class subscription.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AssetClass {
    Stock,
    Option,
    Index,
    InterestRate,
}

impl AssetClass {
    /// Registry category ([`EndpointMeta::category`]) to asset class. `None`
    /// for categories not gated by a market-data subscription — notably
    /// `"calendar"`, the trading-session calendar every account can read.
    fn from_category(category: &str) -> Option<Self> {
        match category {
            "stock" => Some(Self::Stock),
            "option" => Some(Self::Option),
            "index" => Some(Self::Index),
            "rate" => Some(Self::InterestRate),
            // Dividends and splits are served on the stock subscription.
            "corporate_action" => Some(Self::Stock),
            _ => None,
        }
    }

    /// Name of the subscription a tool in this class needs, for the tool
    /// description so the gating is transparent to the LLM.
    fn subscription_label(self) -> &'static str {
        match self {
            Self::Stock => "stock",
            Self::Option => "options",
            Self::Index => "indices",
            Self::InterestRate => "interest-rate",
        }
    }
}

/// Asset class a tool's data belongs to, or `None` when the tool is not gated
/// by a market-data subscription: `ping` and the trading calendar. A flat
/// file's `<endpoint>_to_path` tool belongs to its endpoint's class.
fn tool_asset_class(name: &str) -> Option<AssetClass> {
    let endpoint = name
        .strip_suffix(flatfile_tools::TO_PATH_SUFFIX)
        .unwrap_or(name);
    ENDPOINTS
        .iter()
        .find(|e| e.name == endpoint)
        .and_then(|ep| AssetClass::from_category(ep.category))
}

/// Per-asset-class access granted by the authenticated subscription.
///
/// A class is accessible when the Nexus auth response carried any tier for it,
/// FREE included — FREE grants delayed data for that class, so its tools stay
/// advertised. A class the response omits (no decoded tier) is withheld.
#[derive(Clone, Copy)]
struct SubscriptionAccess {
    stock: bool,
    option: bool,
    index: bool,
    interest_rate: bool,
}

impl SubscriptionAccess {
    /// Read the per-asset-class tiers captured at authentication time. A class
    /// is accessible when its Nexus tier decoded to a known value (FREE..=PRO);
    /// an omitted or unrecognized tier reads as no access.
    fn from_client(client: &Client) -> Self {
        let hist = client.market_data();
        Self {
            stock: hist.stock_tier().is_some(),
            option: hist.options_tier().is_some(),
            index: hist.indices_tier().is_some(),
            interest_rate: hist.interest_rate_tier().is_some(),
        }
    }

    fn allows(&self, class: AssetClass) -> bool {
        match class {
            AssetClass::Stock => self.stock,
            AssetClass::Option => self.option,
            AssetClass::Index => self.index,
            AssetClass::InterestRate => self.interest_rate,
        }
    }
}

/// Tool definitions to advertise given the connection and subscription state.
///
/// `None` — no client yet — advertises only [`OFFLINE_TOOL_NAMES`], matching
/// what `tools/call` can serve offline. `Some(access)` advertises every tool
/// whose asset class the subscription grants plus the always-available tools
/// (`ping`, the trading calendar). The multi-asset flat-file dispatcher is
/// advertised only when the account holds a flat-file-eligible subscription
/// (stock or option), so `tools/list` never offers a tool the account cannot
/// call. That is both a correctness win and sharper tool selection for the
/// LLM, which no longer picks tools that only ever return a not-subscribed
/// error.
///
/// Gating is per asset class only. The upstream per-endpoint minimum-tier
/// matrix (`x-min-subscription` in scripts/ci/data/upstream_openapi.yaml) is
/// consumed only by the docs tooling and is not carried on `EndpointMeta` at
/// runtime, so finer per-endpoint tier gating (e.g. hiding a PRO-only tool
/// from a VALUE stock account) is a follow-up that needs that field threaded
/// through the registry codegen. See issue #1123.
fn tool_definitions_for(access: Option<SubscriptionAccess>) -> Vec<Value> {
    fn tool_name(tool: &Value) -> Option<&str> {
        tool.get("name").and_then(|n: &Value| n.as_str())
    }
    let all = tool_definitions();
    let Some(access) = access else {
        return all
            .into_iter()
            .filter(|tool| tool_name(tool).is_some_and(|name| OFFLINE_TOOL_NAMES.contains(&name)))
            .collect();
    };
    all.into_iter()
        .filter(|tool| {
            tool_name(tool).is_some_and(|name| match tool_asset_class(name) {
                Some(class) => access.allows(class),
                None => true,
            })
        })
        .collect()
}

fn tool_definitions() -> Vec<Value> {
    let mut tools = Vec::with_capacity(ENDPOINTS.len() + 3);

    // Registry-driven: every MarketDataClient endpoint
    for ep in ENDPOINTS {
        let mut props = sonic_rs::Object::new();
        let mut required = Vec::new();
        for p in ep.params {
            props.insert(
                &p.name,
                json!({
                    "type": param_type_to_json_type(p.param_type),
                    "description": mcp_param_description(ep, p),
                }),
            );
            if p.required && !required.contains(&p.name) {
                required.push(p.name);
            }
        }
        // Note the required asset class in the description so the subscription
        // gating (see `tool_definitions_for`) is transparent to the LLM.
        let description = match AssetClass::from_category(ep.category) {
            Some(class) => format!(
                "{} Requires a {} subscription.",
                ep.description,
                class.subscription_label()
            ),
            None => ep.description.to_string(),
        };
        tools.push(json!({
            "name": ep.name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": props,
                "required": required,
            }
        }));
    }

    tools.push(json!({
        "name": "ping",
        "description": "Check MCP server status. Returns uptime and connection info without hitting ThetaData servers.",
        "inputSchema": { "type": "object", "properties": {}, "required": [] }
    }));
    tools.push(json!({
        "name": "entitlements",
        "description": "The authenticated account's subscription tier for each asset class: stock, options, indices and interest rate. Tools are advertised per asset class: a class this account holds no tier for is withheld from tools/list entirely, so a whole family of missing tools usually means a class you are not subscribed to. Within a class every tool is advertised, so an individual endpoint can still refuse a call when it needs a higher tier than the one held. Check here before concluding an endpoint is missing, and read the tier back from the error when a call is refused.",
        "inputSchema": { "type": "object", "properties": {}, "required": [] }
    }));
    flatfile_tools::push_flatfile_tool_definitions(&mut tools);

    tools
}

/// Return the LLM-facing MCP parameter description for a registry endpoint.
///
/// Most parameters can use the shared registry wording directly. A small set of
/// option bulk-query parameters benefit from MCP-specific clarification: `*`
/// selects every strike or expiration, and `strike_range` only filters an
/// already-bulk selection.
fn mcp_param_description(ep: &EndpointMeta, param: &ParamMeta) -> String {
    if ep.category == "option" {
        match param.name {
            "strike" => {
                return format!(
                    "{}. Use \"*\" for wildcard/bulk strike selection on endpoints that support bulk option queries.",
                    param.description
                );
            }
            "expiration" => {
                return format!(
                    "{}. Use \"*\" for wildcard/bulk expiration selection on endpoints that support bulk option queries.",
                    param.description
                );
            }
            "strike_range" => {
                return format!(
                    "{}. Filters a wildcard/bulk option selection around spot/ATM; it does not expand a pinned strike.",
                    param.description
                );
            }
            _ => {}
        }
    }

    param.description.to_string()
}

/// The revision a request declares in `_meta`, if it declares one.
///
/// A `2026-07-28` client sends it on every request. A handshake-era client
/// sends nothing here, which is not an error: the revision it agreed at
/// `initialize` still governs, so the caller treats `None` as "no claim".
fn declared_protocol_version(params: &Value) -> Option<&str> {
    params
        .get("_meta")
        .and_then(|meta: &Value| meta.get(META_PROTOCOL_VERSION))
        .and_then(|version: &Value| version.as_str())
        .filter(|version| !version.is_empty())
}

fn is_supported_protocol_version(version: &str) -> bool {
    SUPPORTED_PROTOCOL_VERSIONS.contains(&version)
}

/// This server's identity, as carried in a result's `_meta`.
fn server_info() -> Value {
    json!({ "name": "thetadatadx-mcp-server", "version": VERSION })
}

fn negotiate_protocol_version(client_version: Option<&str>) -> &'static str {
    client_version
        .and_then(|version| {
            SUPPORTED_PROTOCOL_VERSIONS
                .iter()
                .copied()
                .find(|supported| version == *supported)
        })
        .unwrap_or(LEGACY_PROTOCOL_VERSION)
}

// ═══════════════════════════════════════════════════════════════════════════
//  Serialization helpers
// ═══════════════════════════════════════════════════════════════════════════

/// Render ThetaData's option right code as a human-readable MCP field value.
fn option_right_value(right: char) -> Value {
    Value::from(right.to_string().as_str())
}

/// Attach wildcard option contract identifiers to a serialized tick row.
///
/// ThetaData only populates these fields on wildcard/bulk queries, where
/// callers request `expiration = "*"` and/or `strike = "*"`. Single-contract
/// queries leave them as zero, so MCP omits them to keep those payloads lean.
fn insert_contract_id_fields(row: &mut Value, expiration: i32, strike: f64, right: char) {
    if expiration == 0 {
        return;
    }

    let object = row
        .as_object_mut()
        .expect("serialized tick rows must always be JSON objects");
    object.insert(
        "expiration",
        sonic_rs::to_value(&expiration).expect("i32 contract expiration should serialize"),
    );
    object.insert(
        "strike",
        sonic_rs::to_value(&strike).expect("f64 contract strike should serialize"),
    );
    object.insert("right", option_right_value(right));
}

/// A condition or exchange cell: its code when the response carried one,
/// JSON `null` when the upstream left the cell empty. Zero is itself a code
/// (a regular quote, the composite exchange), so the decoder's zero fill
/// cannot stand in for "not sent".
fn code_or_null(code: i32, present: bool) -> Value {
    if present {
        Value::from(code)
    } else {
        Value::new_null()
    }
}

/// The source of a binomial Greeks row's implied volatility, or `null` on a
/// route that does not send one.
fn source_or_null(source: thetadatadx::ImpliedVolSource, present: bool) -> Value {
    if present {
        Value::from(source.as_str())
    } else {
        Value::new_null()
    }
}

/// The most rows one tool call returns.
///
/// A tool result is one JSON-RPC message that the server builds in memory and
/// the client reads into a model's context. Serialized, a row is a few hundred
/// bytes, and each row is held several times over while the message is built,
/// so this bounds a response at tens of megabytes. A query's rows are fetched
/// before they are counted, so for one the limit bounds what is serialized and
/// sent, not what is downloaded; a flat file, which cannot be narrowed, is
/// counted as it streams and refused once past the limit.
const MAX_TOOL_ROWS: usize = 50_000;

/// Refuse a result larger than [`MAX_TOOL_ROWS`], naming its size and the ways
/// to narrow the request, rather than serializing it.
fn check_row_count(rows: usize) -> Result<(), ToolError> {
    if rows <= MAX_TOOL_ROWS {
        return Ok(());
    }
    Err(ToolError::InvalidParams(format!(
        "the result has {rows} rows; one tool call returns at most {MAX_TOOL_ROWS}. \
         Narrow the request: a symbol, a single strike and right, a strike_range or max_dte, a \
         coarser interval, a start_time/end_time window, or a shorter date range. Pull larger \
         results with the SDK's streaming history builders."
    )))
}

/// Serialize decoded rows as `{key: [...], "count": n}`.
///
/// `row` renders every field of one tick. The tick struct is a superset of
/// every endpoint's columns, so each row then keeps only the schema columns
/// the response actually carried: a column the vendor did not send is left
/// out rather than published as the decoder's zero seed. Keys that are not
/// schema column names (EOD's `created` / `last_trade`) are kept as rendered.
/// Each row is labelled with the symbol the response attributed it to, so a
/// multi-symbol snapshot, whose rows come back in the vendor's order and omit
/// symbols with no data, can be read row by row.
fn tick_rows<T: WireColumns>(
    key: &str,
    ticks: &Ticks<T>,
    row: impl Fn(&T) -> Value,
) -> Result<Value, ToolError> {
    check_row_count(ticks.len())?;
    let columns = ticks.columns();
    let schema = T::all_columns();
    let unsent: Vec<&str> = schema
        .present_names()
        .filter(|name| !columns.contains(name))
        .collect();
    let rows: Vec<Value> = ticks
        .iter()
        .enumerate()
        .map(|(i, tick)| {
            let mut value = row(tick);
            let object = value
                .as_object_mut()
                .expect("serialized tick rows must always be JSON objects");
            object.retain(|name, _| !unsent.contains(&name));
            let symbol = columns
                .symbols()
                .and_then(|symbols| symbols.get(i))
                .map(|symbol| &**symbol)
                .or_else(|| columns.symbol());
            if let Some(symbol) = symbol {
                object.insert("symbol", Value::from(symbol));
            }
            value
        })
        .collect();
    Ok(json!({ key: rows, "count": rows.len() }))
}

fn eod_row(t: &thetadatadx::EodTick) -> Value {
    let mut row = json!({
        "date": t.date,
        "created": t.created_ms_of_day,
        "last_trade": t.last_trade_ms_of_day,
        "open": t.open,
        "high": t.high,
        "low": t.low,
        "close": t.close,
        "volume": t.volume,
        "count": t.count,
        "bid_exchange": code_or_null(t.bid_exchange, t.has_bid_exchange),
        "bid": t.bid,
        "bid_condition": code_or_null(t.bid_condition, t.has_bid_condition),
        "ask_exchange": code_or_null(t.ask_exchange, t.has_ask_exchange),
        "ask": t.ask,
        "ask_condition": code_or_null(t.ask_condition, t.has_ask_condition),
        "bid_size": t.bid_size,
        "ask_size": t.ask_size,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn ohlc_row(t: &thetadatadx::OhlcTick) -> Value {
    let mut row = json!({
        "date": t.date,
        "ms_of_day": t.ms_of_day,
        "open": t.open,
        "high": t.high,
        "low": t.low,
        "close": t.close,
        "volume": t.volume,
        "count": t.count,
        "vwap": t.vwap,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_row(t: &thetadatadx::TradeTick) -> Value {
    let mut row = json!({
        "date": t.date,
        "ms_of_day": t.ms_of_day,
        "price": t.price,
        "size": t.size,
        "exchange": code_or_null(t.exchange, t.has_exchange),
        "condition": code_or_null(t.condition, t.has_condition),
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1),
        "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3),
        "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition_flags": t.condition_flags,
        "price_flags": t.price_flags,
        "volume_type": t.volume_type,
        "records_back": t.records_back,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn quote_row(t: &thetadatadx::QuoteTick) -> Value {
    let mut row = json!({
        "date": t.date,
        "ms_of_day": t.ms_of_day,
        "bid": t.bid,
        "bid_size": t.bid_size,
        "bid_exchange": code_or_null(t.bid_exchange, t.has_bid_exchange),
        "bid_condition": code_or_null(t.bid_condition, t.has_bid_condition),
        "ask": t.ask,
        "ask_size": t.ask_size,
        "ask_exchange": code_or_null(t.ask_exchange, t.has_ask_exchange),
        "ask_condition": code_or_null(t.ask_condition, t.has_ask_condition),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn interval_quote_row(t: &thetadatadx::IntervalQuoteTick) -> Value {
    let mut row = json!({
        "date": t.date,
        "interval_ms_of_day": t.interval_ms_of_day,
        "quote_ms_of_day": t.quote_ms_of_day,
        "bid": t.bid,
        "bid_size": t.bid_size,
        "bid_exchange": code_or_null(t.bid_exchange, t.has_bid_exchange),
        "bid_condition": code_or_null(t.bid_condition, t.has_bid_condition),
        "ask": t.ask,
        "ask_size": t.ask_size,
        "ask_exchange": code_or_null(t.ask_exchange, t.has_ask_exchange),
        "ask_condition": code_or_null(t.ask_condition, t.has_ask_condition),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_quote_row(t: &thetadatadx::TradeQuoteTick) -> Value {
    let mut row = json!({
        "date": t.date,
        "ms_of_day": t.ms_of_day,
        "price": t.price,
        "size": t.size,
        "exchange": code_or_null(t.exchange, t.has_exchange),
        "condition": code_or_null(t.condition, t.has_condition),
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1),
        "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3),
        "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition_flags": t.condition_flags,
        "price_flags": t.price_flags,
        "volume_type": t.volume_type,
        "records_back": t.records_back,
        "quote_ms_of_day": t.quote_ms_of_day,
        "bid": t.bid,
        "bid_size": t.bid_size,
        "bid_exchange": code_or_null(t.bid_exchange, t.has_bid_exchange),
        "bid_condition": code_or_null(t.bid_condition, t.has_bid_condition),
        "ask": t.ask,
        "ask_size": t.ask_size,
        "ask_exchange": code_or_null(t.ask_exchange, t.has_ask_exchange),
        "ask_condition": code_or_null(t.ask_condition, t.has_ask_condition),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn open_interest_row(t: &thetadatadx::OpenInterestTick) -> Value {
    let mut row =
        json!({"date": t.date, "ms_of_day": t.ms_of_day, "open_interest": t.open_interest});
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn market_value_row(t: &thetadatadx::MarketValueTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "market_bid": t.market_bid, "market_ask": t.market_ask,
        "market_price": t.market_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn greeks_all_row(t: &thetadatadx::GreeksAllTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "bid": t.bid, "ask": t.ask,
        "implied_volatility": t.implied_volatility,
        "delta": t.delta, "gamma": t.gamma, "theta": t.theta,
        "vega": t.vega, "rho": t.rho, "iv_error": t.iv_error,
        "vanna": t.vanna, "charm": t.charm, "vomma": t.vomma,
        "veta": t.veta, "speed": t.speed, "zomma": t.zomma,
        "color": t.color, "ultima": t.ultima,
        "d1": t.d1, "d2": t.d2,
        "dual_delta": t.dual_delta, "dual_gamma": t.dual_gamma,
        "epsilon": t.epsilon, "lambda": t.lambda, "vera": t.vera,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
        "implied_vol_source": source_or_null(t.implied_vol_source, t.has_implied_vol_source),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn greeks_eod_row(t: &thetadatadx::GreeksEodTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "open": t.open, "high": t.high, "low": t.low, "close": t.close,
        "volume": t.volume, "count": t.count,
        "bid_size": t.bid_size, "bid_exchange": code_or_null(t.bid_exchange, t.has_bid_exchange),
        "bid": t.bid, "bid_condition": code_or_null(t.bid_condition, t.has_bid_condition),
        "ask_size": t.ask_size, "ask_exchange": code_or_null(t.ask_exchange, t.has_ask_exchange),
        "ask": t.ask, "ask_condition": code_or_null(t.ask_condition, t.has_ask_condition),
        "delta": t.delta, "theta": t.theta, "vega": t.vega, "rho": t.rho,
        "epsilon": t.epsilon, "lambda": t.lambda,
        "gamma": t.gamma, "vanna": t.vanna, "charm": t.charm,
        "vomma": t.vomma, "veta": t.veta, "vera": t.vera,
        "speed": t.speed, "zomma": t.zomma, "color": t.color, "ultima": t.ultima,
        "d1": t.d1, "d2": t.d2,
        "dual_delta": t.dual_delta, "dual_gamma": t.dual_gamma,
        "implied_volatility": t.implied_volatility, "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
        "implied_vol_source": source_or_null(t.implied_vol_source, t.has_implied_vol_source),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn greeks_first_order_row(t: &thetadatadx::GreeksFirstOrderTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "bid": t.bid, "ask": t.ask,
        "delta": t.delta, "theta": t.theta, "vega": t.vega,
        "rho": t.rho, "epsilon": t.epsilon, "lambda": t.lambda,
        "implied_volatility": t.implied_volatility,
        "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
        "implied_vol_source": source_or_null(t.implied_vol_source, t.has_implied_vol_source),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn greeks_second_order_row(t: &thetadatadx::GreeksSecondOrderTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "bid": t.bid, "ask": t.ask,
        "gamma": t.gamma, "vanna": t.vanna, "charm": t.charm,
        "vomma": t.vomma, "veta": t.veta,
        "implied_volatility": t.implied_volatility,
        "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
        "implied_vol_source": source_or_null(t.implied_vol_source, t.has_implied_vol_source),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn greeks_third_order_row(t: &thetadatadx::GreeksThirdOrderTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "bid": t.bid, "ask": t.ask,
        "speed": t.speed, "zomma": t.zomma, "color": t.color,
        "ultima": t.ultima,
        "implied_volatility": t.implied_volatility,
        "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
        "implied_vol_source": source_or_null(t.implied_vol_source, t.has_implied_vol_source),
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_greeks_all_row(t: &thetadatadx::TradeGreeksAllTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1), "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3), "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition": code_or_null(t.condition, t.has_condition), "size": t.size, "exchange": code_or_null(t.exchange, t.has_exchange), "price": t.price,
        "delta": t.delta, "gamma": t.gamma, "theta": t.theta,
        "vega": t.vega, "rho": t.rho, "epsilon": t.epsilon, "lambda": t.lambda,
        "vanna": t.vanna, "charm": t.charm, "vomma": t.vomma,
        "veta": t.veta, "vera": t.vera,
        "speed": t.speed, "zomma": t.zomma, "color": t.color, "ultima": t.ultima,
        "d1": t.d1, "d2": t.d2,
        "dual_delta": t.dual_delta, "dual_gamma": t.dual_gamma,
        "implied_volatility": t.implied_volatility, "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_greeks_first_order_row(t: &thetadatadx::TradeGreeksFirstOrderTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1), "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3), "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition": code_or_null(t.condition, t.has_condition), "size": t.size, "exchange": code_or_null(t.exchange, t.has_exchange), "price": t.price,
        "delta": t.delta, "theta": t.theta, "vega": t.vega,
        "rho": t.rho, "epsilon": t.epsilon, "lambda": t.lambda,
        "implied_volatility": t.implied_volatility, "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_greeks_second_order_row(t: &thetadatadx::TradeGreeksSecondOrderTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1), "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3), "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition": code_or_null(t.condition, t.has_condition), "size": t.size, "exchange": code_or_null(t.exchange, t.has_exchange), "price": t.price,
        "gamma": t.gamma, "vanna": t.vanna, "charm": t.charm,
        "vomma": t.vomma, "veta": t.veta,
        "implied_volatility": t.implied_volatility, "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_greeks_third_order_row(t: &thetadatadx::TradeGreeksThirdOrderTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1), "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3), "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition": code_or_null(t.condition, t.has_condition), "size": t.size, "exchange": code_or_null(t.exchange, t.has_exchange), "price": t.price,
        "speed": t.speed, "zomma": t.zomma, "color": t.color,
        "ultima": t.ultima,
        "implied_volatility": t.implied_volatility, "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn trade_greeks_implied_volatility_row(t: &thetadatadx::TradeGreeksImpliedVolatilityTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1), "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3), "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition": code_or_null(t.condition, t.has_condition), "size": t.size, "exchange": code_or_null(t.exchange, t.has_exchange), "price": t.price,
        "implied_volatility": t.implied_volatility, "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn iv_row(t: &thetadatadx::IvTick) -> Value {
    let mut row = json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "bid": t.bid, "bid_implied_volatility": t.bid_implied_volatility,
        "midpoint": t.midpoint, "implied_volatility": t.implied_volatility,
        "ask": t.ask, "ask_implied_volatility": t.ask_implied_volatility,
        "iv_error": t.iv_error,
        "underlying_date": t.underlying_date, "underlying_ms_of_day": t.underlying_ms_of_day,
        "underlying_price": t.underlying_price,
    });
    insert_contract_id_fields(&mut row, t.expiration, t.strike, t.right);
    row
}

fn price_row(t: &thetadatadx::PriceTick) -> Value {
    json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "price": t.price,
    })
}

fn index_price_at_time_row(t: &thetadatadx::IndexPriceAtTimeTick) -> Value {
    json!({
        "date": t.date, "ms_of_day": t.ms_of_day,
        "sequence": t.sequence,
        "ext_condition1": code_or_null(t.ext_condition1, t.has_ext_condition1),
        "ext_condition2": code_or_null(t.ext_condition2, t.has_ext_condition2),
        "ext_condition3": code_or_null(t.ext_condition3, t.has_ext_condition3),
        "ext_condition4": code_or_null(t.ext_condition4, t.has_ext_condition4),
        "condition": code_or_null(t.condition, t.has_condition),
        "size": t.size,
        "exchange": code_or_null(t.exchange, t.has_exchange),
        "price": t.price,
    })
}

fn calendar_day_row(d: &thetadatadx::CalendarDay) -> Value {
    // A day with no session carries no open or close time; the vendor leaves
    // the cells empty, which the decoder reads as midnight.
    let (open_time, close_time) = if d.status.is_open() {
        (Value::from(d.open_time), Value::from(d.close_time))
    } else {
        (Value::new_null(), Value::new_null())
    };
    json!({
        "date": d.date,
        "open_time": open_time, "close_time": close_time,
        "status": d.status.as_str(),
    })
}

fn interest_rate_row(t: &thetadatadx::InterestRateTick) -> Value {
    json!({"date": t.date, "rate": t.rate})
}

fn dividend_row(d: &thetadatadx::Dividend) -> Value {
    json!({
        "announcement_date": d.has_announcement_date.then_some(d.announcement_date),
        "ex_dividend_date": d.ex_dividend_date,
        "record_date": d.record_date,
        "payment_date": d.payment_date,
        "amount": d.has_amount.then_some(d.amount),
        "event_code": d.event_code,
        "is_component": d.is_component,
        "distribution_type": d.distribution_type,
    })
}

fn split_row(s: &thetadatadx::Split) -> Value {
    json!({
        "effective_date": s.effective_date,
        "before_shares": s.before_shares, "after_shares": s.after_shares,
        "split_ratio": s.split_ratio,
        "event_code": s.event_code,
    })
}

fn serialize_option_contracts(
    contracts: &[thetadatadx::OptionContract],
) -> Result<Value, ToolError> {
    check_row_count(contracts.len())?;
    let rows: Vec<Value> = contracts
        .iter()
        .map(|c| {
            json!({
                "symbol": c.symbol, "expiration": c.expiration,
                "strike": c.strike, "right": option_right_value(c.right),
            })
        })
        .collect();
    Ok(json!({ "contracts": rows, "count": rows.len() }))
}

fn serialize_string_list(name: &str, values: &[String]) -> Result<Value, ToolError> {
    check_row_count(values.len())?;
    let key = if name.ends_with("_symbols") {
        "symbols"
    } else if name.ends_with("_dates") {
        "dates"
    } else if name.ends_with("_expirations") {
        "expirations"
    } else if name.ends_with("_strikes") {
        "strikes"
    } else {
        "values"
    };
    Ok(json!({ key: values, "count": values.len() }))
}

fn serialize_endpoint_output(name: &str, output: &EndpointOutput) -> Result<Value, ToolError> {
    match output {
        EndpointOutput::StringList(values) => serialize_string_list(name, values),
        EndpointOutput::EodTicks(ticks) => tick_rows("ticks", ticks, eod_row),
        EndpointOutput::OhlcTicks(ticks) => tick_rows("ticks", ticks, ohlc_row),
        EndpointOutput::TradeTicks(ticks) => tick_rows("ticks", ticks, trade_row),
        EndpointOutput::QuoteTicks(ticks) => tick_rows("ticks", ticks, quote_row),
        EndpointOutput::TradeQuoteTicks(ticks) => tick_rows("ticks", ticks, trade_quote_row),
        EndpointOutput::IntervalQuoteTicks(ticks) => tick_rows("ticks", ticks, interval_quote_row),
        EndpointOutput::OpenInterestTicks(ticks) => tick_rows("ticks", ticks, open_interest_row),
        EndpointOutput::MarketValueTicks(ticks) => tick_rows("ticks", ticks, market_value_row),
        EndpointOutput::GreeksAllTicks(ticks) => tick_rows("ticks", ticks, greeks_all_row),
        EndpointOutput::GreeksEodTicks(ticks) => tick_rows("ticks", ticks, greeks_eod_row),
        EndpointOutput::GreeksFirstOrderTicks(ticks) => {
            tick_rows("ticks", ticks, greeks_first_order_row)
        }
        EndpointOutput::GreeksSecondOrderTicks(ticks) => {
            tick_rows("ticks", ticks, greeks_second_order_row)
        }
        EndpointOutput::GreeksThirdOrderTicks(ticks) => {
            tick_rows("ticks", ticks, greeks_third_order_row)
        }
        EndpointOutput::TradeGreeksAllTicks(ticks) => {
            tick_rows("ticks", ticks, trade_greeks_all_row)
        }
        EndpointOutput::TradeGreeksFirstOrderTicks(ticks) => {
            tick_rows("ticks", ticks, trade_greeks_first_order_row)
        }
        EndpointOutput::TradeGreeksSecondOrderTicks(ticks) => {
            tick_rows("ticks", ticks, trade_greeks_second_order_row)
        }
        EndpointOutput::TradeGreeksThirdOrderTicks(ticks) => {
            tick_rows("ticks", ticks, trade_greeks_third_order_row)
        }
        EndpointOutput::TradeGreeksImpliedVolatilityTicks(ticks) => {
            tick_rows("ticks", ticks, trade_greeks_implied_volatility_row)
        }
        EndpointOutput::IvTicks(ticks) => tick_rows("ticks", ticks, iv_row),
        EndpointOutput::PriceTicks(ticks) => tick_rows("ticks", ticks, price_row),
        EndpointOutput::IndexPriceAtTimeTicks(ticks) => {
            tick_rows("ticks", ticks, index_price_at_time_row)
        }
        EndpointOutput::CalendarDays(days) => tick_rows("days", days, calendar_day_row),
        EndpointOutput::InterestRateTicks(ticks) => tick_rows("ticks", ticks, interest_rate_row),
        EndpointOutput::OptionContracts(contracts) => serialize_option_contracts(contracts),
        EndpointOutput::Dividends(rows) => tick_rows("dividends", rows, dividend_row),
        EndpointOutput::Splits(rows) => tick_rows("splits", rows, split_row),
    }
}

/// Read a required string argument from a JSON tool-call `args` map.
fn arg_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(|v: &Value| v.as_str())
        .map(ToString::to_string)
        .ok_or_else(|| format!("missing required string argument: {key}"))
}

fn convert_endpoint_args(args: &Value) -> Result<EndpointArgs, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "tool arguments must be a JSON object".to_string())?;
    let mut converted = EndpointArgs::new();
    for (key, value) in obj.iter() {
        let arg_value = if let Some(v) = value.as_str() {
            EndpointArgValue::Str(v.to_string())
        } else if let Some(v) = value.as_i64() {
            EndpointArgValue::Int(v)
        } else if let Some(v) = value.as_f64() {
            EndpointArgValue::Float(v)
        } else if let Some(v) = value.as_bool() {
            EndpointArgValue::Bool(v)
        } else {
            return Err(format!(
                "argument '{}' must be a string, integer, number, or boolean",
                key
            ));
        };
        converted.insert(key.to_string(), arg_value);
    }
    Ok(converted)
}

// ═══════════════════════════════════════════════════════════════════════════
//  Tool execution — registry-driven dispatch
// ═══════════════════════════════════════════════════════════════════════════

/// Failure of a tool invocation, mapped to a JSON-RPC error code at the
/// dispatch boundary.
#[derive(Debug)]
pub(crate) enum ToolError {
    /// -32602: Invalid params
    InvalidParams(String),
    /// -32000: Server error
    ServerError(String),
}

macro_rules! param {
    ($expr:expr) => {
        ($expr).map_err(ToolError::InvalidParams)?
    };
}

/// Map a core [`thetadatadx::Error`] onto the JSON-RPC error taxonomy.
///
/// A request the SDK refuses on its own input, such as a malformed date or a
/// list `symbol` filter naming several symbols where the list cannot
/// attribute its values, fails with a typed invalid-parameter error before any
/// upstream call. That is a client request fault (`-32602` Invalid params), not
/// a server-side outage (`-32000` Server error). This mirrors the REST `400`
/// and C-ABI `THETADATADX_ERR_INVALID_PARAMETER` mappings: any core error whose
/// kind reports [`is_invalid_parameter`](thetadatadx::ConfigErrorKind::is_invalid_parameter)
/// routes to Invalid params, generically, never keyed on the tool name.
pub(crate) fn classify_core_error(e: &thetadatadx::Error) -> ToolError {
    let message = sanitize_error(&e.to_string());
    if matches!(
        e,
        thetadatadx::Error::Config { kind, .. } if kind.is_invalid_parameter()
    ) {
        ToolError::InvalidParams(message)
    } else {
        ToolError::ServerError(message)
    }
}

mod flatfile_tools;

async fn execute_tool(
    client: Option<&Client>,
    name: &str,
    args: &Value,
    start_time: std::time::Instant,
) -> Result<Value, ToolError> {
    match name {
        "ping" => {
            return Ok(json!({
                "status": "ok",
                "server": "thetadatadx-mcp-server",
                "version": VERSION,
                "uptime_secs": start_time.elapsed().as_secs(),
                "connected": client.is_some(),
            }));
        }
        "entitlements" => {
            let client = client.ok_or_else(|| {
                ToolError::ServerError("not connected to ThetaData yet; retry shortly".into())
            })?;
            let info = client.subscription_info();
            return Ok(json!({
                "stock": info.stock,
                "options": info.options,
                "indices": info.indices,
                "interest_rate": info.interest_rate,
            }));
        }
        _ => {}
    }
    if let Some(result) = flatfile_tools::try_execute_flatfile_tool(client, name, args).await {
        return result;
    }

    // The tool schema advertises exactly the endpoint's parameters. A key
    // outside it, such as a misspelled filter, would be dropped and the call
    // answered as a wider request, so it is refused by name.
    if let (Some(ep), Some(obj)) = (thetadatadx::find(name), args.as_object())
        && let Some((key, _)) = obj
            .iter()
            .find(|(key, _)| !ep.params.iter().any(|p| p.name == *key))
    {
        let accepted: Vec<&str> = ep.params.iter().map(|p| p.name).collect();
        return Err(ToolError::InvalidParams(format!(
            "unknown argument '{key}' for {name}; accepted: {}",
            accepted.join(", ")
        )));
    }

    // ── Online tools (require connected client) ─────────────────────
    let client = client.ok_or_else(|| {
        ToolError::ServerError(
            "ThetaData client not connected. Set THETADATA_API_KEY, or THETADATA_EMAIL + THETADATA_PASSWORD, or pass --api-key / --creds.".to_string(),
        )
    })?;

    let converted_args = param!(convert_endpoint_args(args));
    let fetched = async {
        // A flat file is the whole universe for one date and cannot be
        // narrowed, and most are far past the row limit. Count its rows as
        // they stream and stop past the limit, rather than download the whole
        // file only to refuse it. One that fits is then fetched whole.
        if name.contains("_flat_file_") {
            let mut rows = 0usize;
            endpoint::invoke_endpoint_stream(
                client.market_data(),
                name,
                &converted_args,
                |_, len, _| {
                    rows += len;
                    if rows > MAX_TOOL_ROWS {
                        std::ops::ControlFlow::Break(())
                    } else {
                        std::ops::ControlFlow::Continue(())
                    }
                },
            )
            .await?;
            if rows > MAX_TOOL_ROWS {
                return Ok(None);
            }
        }
        endpoint::invoke_endpoint(client.market_data(), name, &converted_args)
            .await
            .map(Some)
    };
    let output = match fetched.await {
        Ok(Some(output)) => output,
        Ok(None) => {
            return Err(ToolError::InvalidParams(format!(
                "{name} has more than {MAX_TOOL_ROWS} rows; one tool call returns at most \
                 {MAX_TOOL_ROWS}, and a flat file cannot be narrowed. Write it to disk with \
                 {name}{}.",
                flatfile_tools::TO_PATH_SUFFIX
            )));
        }
        Err(EndpointError::InvalidParams(message)) => {
            return Err(ToolError::InvalidParams(message));
        }
        Err(EndpointError::UnknownEndpoint(_)) => {
            return Err(ToolError::InvalidParams(format!("unknown tool: {name}")));
        }
        Err(EndpointError::Server(error)) => {
            return Err(classify_core_error(&error));
        }
    };

    serialize_endpoint_output(name, &output)
}

// ═══════════════════════════════════════════════════════════════════════════
//  Request handling
// ═══════════════════════════════════════════════════════════════════════════

/// The connected client, waiting up to [`CONNECT_SETTLE_WAIT`] for the
/// background connect to settle.
///
/// Returns `None` when there are no credentials, when the connect failed, or
/// when it has not settled inside `bound`. All three are the same answer to
/// the caller: there is no connection to list or call tools against.
async fn wait_for_connect<'a>(
    client: &'a Arc<OnceCell<Client>>,
    connect_settled: &tokio::sync::watch::Receiver<bool>,
    bound: std::time::Duration,
) -> Option<&'a Client> {
    if let Some(c) = client.get() {
        return Some(c);
    }
    let mut rx = connect_settled.clone();
    // `wait_for` returns immediately when the predicate already holds, so a
    // settled connect costs nothing here.
    let _ = tokio::time::timeout(bound, rx.wait_for(|settled| *settled)).await;
    client.get()
}

async fn handle_request(
    req: &JsonRpcRequest,
    client: &Arc<OnceCell<Client>>,
    connect_settled: &tokio::sync::watch::Receiver<bool>,
    start_time: std::time::Instant,
) -> JsonRpcResponse {
    // The background connect may not have landed yet, so the arms that need
    // the client read it through `wait_for_connect` when they run rather than
    // from a snapshot taken here.
    let id = req.id.clone().unwrap_or(Value::new_null());

    // `2026-07-28` moved version negotiation onto every request, so the check
    // happens here rather than once at `initialize`. A request that declares
    // nothing is a handshake-era client and passes through untouched.
    if let Some(declared) = declared_protocol_version(&req.params)
        && !is_supported_protocol_version(declared)
    {
        // Field names are load-bearing: the client's retry path reads
        // `supported` to pick a revision and `requested` to know which of
        // its own attempts was refused.
        return JsonRpcResponse::error_with_data(
            id,
            UNSUPPORTED_PROTOCOL_VERSION_CODE,
            "Unsupported protocol version".into(),
            json!({
                "supported": SUPPORTED_PROTOCOL_VERSIONS,
                "requested": declared,
            }),
        );
    }

    match req.method.as_str() {
        "server/discover" => JsonRpcResponse::success(
            id,
            json!({
                "resultType": "complete",
                "supportedVersions": SUPPORTED_PROTOCOL_VERSIONS,
                "capabilities": { "tools": {} },
                "instructions": "ThetaData market data. Call tools/list first: the \
                    set of endpoints offered reflects what the authenticated \
                    account's subscription actually grants, so a tool that is \
                    absent is out of plan rather than missing.",
                "ttlMs": TOOL_LIST_TTL_MS,
                "cacheScope": "private",
                "_meta": { META_SERVER_INFO: server_info() },
            }),
        ),

        "initialize" => {
            let client_version = req
                .params
                .get("protocolVersion")
                .and_then(|v: &Value| v.as_str())
                .filter(|version| !version.is_empty());
            let protocol_version = negotiate_protocol_version(client_version);

            JsonRpcResponse::success(
                id,
                json!({
                    "resultType": "complete",
                    "protocolVersion": protocol_version,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": server_info(),
                    "_meta": { META_SERVER_INFO: server_info() },
                }),
            )
        }

        "notifications/initialized" => JsonRpcResponse::success(id, Value::new_null()),

        "tools/list" => {
            // Advertise only what `tools/call` can serve in the current state:
            // once connected, the tools the account's subscription grants;
            // otherwise just the offline tools.
            // Wait for the connect so a client that lists once at startup
            // does not cache the offline set.
            let access = wait_for_connect(client, connect_settled, CONNECT_SETTLE_WAIT)
                .await
                .map(SubscriptionAccess::from_client);
            let tools = tool_definitions_for(access);
            JsonRpcResponse::success(
                id,
                json!({
                    "resultType": "complete",
                    "tools": tools,
                    "ttlMs": TOOL_LIST_TTL_MS,
                    "cacheScope": "private",
                    "_meta": { META_SERVER_INFO: server_info() },
                }),
            )
        }

        "tools/call" => {
            let tool_name = req
                .params
                .get("name")
                .and_then(|v: &Value| v.as_str())
                .unwrap_or("");
            let arguments = req.params.get("arguments").cloned().unwrap_or(json!({}));

            // A call that arrives while the connect is still in flight, for
            // example from a client reusing a cached tool list across a
            // restart, waits for it rather than being told the credentials
            // are missing.
            let client = wait_for_connect(client, connect_settled, CONNECT_SETTLE_WAIT).await;
            match execute_tool(client, tool_name, &arguments, start_time).await {
                Ok(result) => build_tool_call_response(id, &result),
                Err(ToolError::InvalidParams(msg)) => {
                    JsonRpcResponse::error(id, -32602, format!("Invalid params: {msg}"))
                }
                Err(ToolError::ServerError(msg)) => {
                    JsonRpcResponse::error(id, -32000, format!("Server error: {msg}"))
                }
            }
        }

        _ => JsonRpcResponse::error(id, -32601, format!("Method not found: {}", req.method)),
    }
}

/// Build the JSON-RPC response for a successful `tools/call` invocation.
///
/// Surfaces any serialisation failure as a JSON-RPC `-32603` Internal Error
/// so the LLM client never receives a successful but empty `tools/call`
/// result. A non-finite f64 cannot reach the tree: `sonic_rs` turns one into
/// `null` when a row is built, so it serialises as JSON `null`. Kept separate
/// from the `tools/call` arm so a test can exercise the serialisation path
/// without spinning up a live `Client` client.
fn build_tool_call_response(id: Value, result: &Value) -> JsonRpcResponse {
    match sonic_rs::to_string(result) {
        Ok(text) => JsonRpcResponse::success(
            id,
            json!({
                "resultType": "complete",
                "content": [{
                    "type": "text",
                    "text": text,
                }],
                "_meta": { META_SERVER_INFO: server_info() },
            }),
        ),
        Err(err) => JsonRpcResponse::error(
            id,
            -32603,
            format!("Internal error: failed to serialise tool result: {err}"),
        ),
    }
}

fn emit_response(stdout: &std::io::Stdout, resp: &JsonRpcResponse) {
    match sonic_rs::to_string(resp) {
        Ok(out) => {
            let mut lock = stdout.lock();
            let _ = writeln!(lock, "{out}");
            let _ = lock.flush();
        }
        Err(e) => {
            eprintln!("FATAL: failed to serialize JSON-RPC response: {e}");
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  Credential source selection
// ═══════════════════════════════════════════════════════════════════════════

/// Canonical environment variable names, shared with the SDK and every
/// other binding so the same value authenticates everywhere without
/// per-tool divergence.
const API_KEY_ENV: &str = "THETADATA_API_KEY";
const EMAIL_ENV: &str = "THETADATA_EMAIL";
const PASSWORD_ENV: &str = "THETADATA_PASSWORD";

/// Which authentication path the resolved arguments and environment select,
/// decided before any credential value is constructed or any file is read.
///
/// Splitting the decision from the construction keeps the precedence rules
/// pure and unit-testable: the decision takes plain presence flags, so a
/// test can assert the ordering without a live upstream or a creds file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CredentialSource {
    /// An explicit `--api-key` flag was passed; use that key directly.
    ApiKeyFlag,
    /// No flag, but `THETADATA_API_KEY` is set; source the key from the
    /// environment.
    EnvApiKey,
    /// No api key anywhere, but both `THETADATA_EMAIL` and
    /// `THETADATA_PASSWORD` are set; build email + password credentials
    /// from the environment.
    EnvEmailPassword,
    /// None of the above; fall back to the `--creds` file if one was given,
    /// otherwise start in offline mode.
    CredsFileOrOffline,
}

/// Decide which credential source to use from plain presence flags.
///
/// Precedence (highest first): an explicit `--api-key` flag, then the
/// `THETADATA_API_KEY` environment variable, then the
/// `THETADATA_EMAIL` + `THETADATA_PASSWORD` environment pair, then the
/// `--creds` file (or offline mode when no file is given). This mirrors the
/// server binary and the SDK ordering, where an explicit argument wins over
/// the environment, which in turn wins over the creds file.
fn select_credential_source(
    api_key_flag: bool,
    env_api_key_present: bool,
    env_email_password_present: bool,
) -> CredentialSource {
    if api_key_flag {
        CredentialSource::ApiKeyFlag
    } else if env_api_key_present {
        CredentialSource::EnvApiKey
    } else if env_email_password_present {
        CredentialSource::EnvEmailPassword
    } else {
        CredentialSource::CredsFileOrOffline
    }
}

/// Whether an environment variable is set to a non-empty (after trim) value.
///
/// An empty or whitespace-only variable is treated as absent so it does not
/// shadow a lower-precedence credential source, matching the SDK's handling
/// of `THETADATA_API_KEY`.
fn env_var_present(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.trim().is_empty())
}

/// Resolve credentials by precedence, or `None` for offline mode.
///
/// The api key and password are secrets: neither is ever logged or echoed.
/// The "loaded credentials" lines name the source generically and never
/// interpolate a secret value. An argv-sourced `--api-key` is moved into a
/// [`Zeroizing`] buffer so the raw allocation is scrubbed on drop;
/// `Credentials::api_key` / `Credentials::new` keep their own zeroized copy.
fn resolve_credentials(args: &mut Args) -> Option<Credentials> {
    match select_credential_source(
        args.api_key.is_some(),
        env_var_present(API_KEY_ENV),
        env_var_present(EMAIL_ENV) && env_var_present(PASSWORD_ENV),
    ) {
        CredentialSource::ApiKeyFlag => {
            let raw_key = args.api_key.take().expect("api_key is Some on this arm");
            let key = Zeroizing::new(raw_key);
            tracing::info!("loaded credentials from --api-key flag");
            Some(Credentials::api_key(key.trim()))
        }
        CredentialSource::EnvApiKey => {
            // `from_env_or_file` reads `THETADATA_API_KEY` (already known
            // non-empty) and keeps the key inside its own zeroized buffer;
            // the key is never surfaced here. The file path is unused on
            // this arm because the env var is present.
            tracing::info!("loaded credentials from the THETADATA_API_KEY environment variable");
            match Credentials::from_env_or_file(args.creds_path.as_deref().unwrap_or_default()) {
                Ok(c) => Some(c),
                Err(e) => {
                    tracing::warn!(error = %e, "failed to source THETADATA_API_KEY, starting in offline mode");
                    None
                }
            }
        }
        CredentialSource::EnvEmailPassword => {
            // Both values are known non-empty. Move the password into a
            // `Zeroizing` buffer so the env-sourced allocation is scrubbed
            // on drop; `Credentials::new` keeps its own zeroized copy.
            let email = std::env::var(EMAIL_ENV).unwrap_or_default();
            let password = Zeroizing::new(std::env::var(PASSWORD_ENV).unwrap_or_default());
            tracing::info!(
                "loaded credentials from the THETADATA_EMAIL/THETADATA_PASSWORD environment variables"
            );
            Some(Credentials::new(email.trim(), password.trim()))
        }
        CredentialSource::CredsFileOrOffline => match args.creds_path.as_deref() {
            Some(path) => match Credentials::from_file(path) {
                Ok(c) => {
                    tracing::info!(path = %path, "loaded credentials from file");
                    Some(c)
                }
                Err(e) => {
                    tracing::warn!(path = %path, error = %e, "failed to load credentials, starting in offline mode");
                    None
                }
            },
            None => {
                tracing::info!("no credentials provided, starting in offline mode (ping only)");
                None
            }
        },
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  CLI argument parsing (minimal, no clap dependency)
// ═══════════════════════════════════════════════════════════════════════════

struct Args {
    api_key: Option<String>,
    creds_path: Option<String>,
}

fn parse_args() -> Args {
    let mut args = Args {
        api_key: None,
        creds_path: None,
    };
    let mut argv = std::env::args().skip(1);
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--api-key" => {
                args.api_key = argv.next();
            }
            "--creds" => {
                args.creds_path = argv.next();
            }
            "--help" | "-h" => {
                eprintln!("thetadatadx-mcp-server v{VERSION}");
                eprintln!("MCP server for ThetaData market data");
                eprintln!();
                eprintln!("USAGE:");
                eprintln!("  thetadatadx-mcp-server [OPTIONS]");
                eprintln!();
                eprintln!("OPTIONS:");
                eprintln!("  --api-key <KEY>  ThetaData API key (alternative to email + password)");
                eprintln!(
                    "  --creds <PATH>   Path to creds.txt (email on line 1, password on line 2)"
                );
                eprintln!("  -h, --help       Print help");
                eprintln!();
                eprintln!("ENVIRONMENT:");
                eprintln!("  THETADATA_API_KEY   ThetaData API key");
                eprintln!("  THETADATA_EMAIL     ThetaData account email");
                eprintln!("  THETADATA_PASSWORD  ThetaData account password");
                eprintln!("  RUST_LOG            Log level (default: info)");
                eprintln!();
                eprintln!("Credential precedence (highest first): --api-key flag,");
                eprintln!("THETADATA_API_KEY, THETADATA_EMAIL + THETADATA_PASSWORD,");
                eprintln!("then the --creds file.");
                eprintln!("If none resolve, the server starts in offline mode");
                eprintln!("(only the ping tool works).");
                std::process::exit(0);
            }
            _ => {
                eprintln!("unknown argument: {arg}");
                std::process::exit(1);
            }
        }
    }
    args
}

// ═══════════════════════════════════════════════════════════════════════════
//  Main
// ═══════════════════════════════════════════════════════════════════════════

#[tokio::main]
async fn main() {
    // Seat ring as the process-default rustls CryptoProvider before any
    // TLS handshake. The workspace compiles ring as the only provider;
    // reqwest's rustls path requires the default to be installed
    // explicitly. Mirrors the server binary's startup.
    let _ = thetadatadx::__internal_install_ring_crypto_provider();

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let mut cli_args = parse_args();
    let start_time = std::time::Instant::now();

    // ── Resolve credentials ─────────────────────────────────────────
    // Precedence (highest first): --api-key flag, THETADATA_API_KEY,
    // THETADATA_EMAIL + THETADATA_PASSWORD, then the --creds file. This
    // mirrors the server binary and the SDK so the same credential
    // authenticates everywhere. Secrets are never logged or echoed.
    let creds = resolve_credentials(&mut cli_args);

    // ── Connect to ThetaData in the background ──────────────────────
    // We must NOT block here: MCP clients (e.g. Claude Code) send `initialize`
    // immediately after spawning and time out waiting for a response if we block
    // on the ThetaData gRPC handshake (~800 ms).  Wrap the client in an
    // Arc<RwLock> so the background task can populate it while the stdin loop
    // is already running.
    let client: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());

    // Latches once the connect has either landed or failed, so `tools/list`
    // can wait for an answer instead of reporting whatever the cell held at
    // the moment the request arrived. Starts `true` when there is nothing to
    // wait for.
    let (connect_settled_tx, connect_settled) = tokio::sync::watch::channel(creds.is_none());

    if let Some(creds) = creds {
        let client_bg = Arc::clone(&client);
        tokio::spawn(async move {
            // Backoff, not the SDK's Spin default: this process shares a workstation
            // with the user, and a core spinning on an idle stream is the wrong trade here.
            let mut config = DirectConfig::production();
            config.streaming.wait_mode = WaitMode::Backoff;
            match Client::connect(&creds, config).await {
                Ok(c) => {
                    tracing::info!("connected to ThetaData MDDS");
                    if client_bg.set(c).is_err() {
                        tracing::warn!("client already initialised; dropping duplicate connect");
                    }
                }
                Err(e) => {
                    tracing::error!(error = %e, "failed to connect to ThetaData, running in offline mode");
                }
            }
            // Settled either way: a failed connect must release the waiters
            // rather than hold them to the timeout.
            let _ = connect_settled_tx.send(true);
        });
    }

    // ── Main JSON-RPC loop over stdin ───────────────────────────────
    tracing::info!(
        version = VERSION,
        "thetadatadx-mcp-server ready, reading JSON-RPC from stdin"
    );

    let stdin = tokio::io::stdin();
    let reader = BufReader::new(stdin);
    let mut lines = reader.lines();

    let stdout = std::io::stdout();

    // Tool calls run side by side, so a slow one holds up neither the others
    // nor the requests below, which are answered in the order they arrive.
    let mut calls = JoinSet::new();
    let emit_call = |call: Result<Option<JsonRpcResponse>, JoinError>| {
        if let Some(resp) = call.expect("a tool call panicked") {
            emit_response(&stdout, &resp);
        }
    };

    loop {
        let line = tokio::select! {
            Some(call) = calls.join_next() => {
                emit_call(call);
                continue;
            }
            line = lines.next_line() => line,
        };
        let Ok(Some(raw_line)) = line else { break };
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        let req = match parse_jsonrpc_request(line) {
            Ok(r) => r,
            Err(resp) => {
                tracing::warn!("invalid JSON-RPC request");
                emit_response(&stdout, &resp);
                continue;
            }
        };

        let is_notification = req.id.is_none();

        if req.method == "tools/call" {
            let client = Arc::clone(&client);
            let connect_settled = connect_settled.clone();
            calls.spawn(async move {
                let resp = handle_request(&req, &client, &connect_settled, start_time).await;
                (!is_notification).then_some(resp)
            });
            continue;
        }

        let resp = handle_request(&req, &client, &connect_settled, start_time).await;

        if !is_notification {
            emit_response(&stdout, &resp);
        }
    }

    // A client may write its requests and close stdin before it reads.
    while let Some(call) = calls.join_next().await {
        emit_call(call);
    }

    tracing::info!("stdin closed, shutting down");
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use thetadatadx::columns::ColumnPresence;
    use thetadatadx::{EodTick, GreeksAllTick, QuoteTick, TradeQuoteTick, TradeTick};

    fn sample_eod_tick(expiration: i32, strike: f64, right: char) -> EodTick {
        EodTick {
            created_ms_of_day: 34_200_000,
            last_trade_ms_of_day: 57_600_000,
            open: 1.0,
            high: 1.0,
            low: 1.0,
            close: 1.0,
            volume: 10,
            count: 1,
            bid_size: 2,
            bid_exchange: 11,
            has_bid_exchange: true,
            bid: 0.9,
            bid_condition: 22,
            has_bid_condition: true,
            ask_size: 3,
            ask_exchange: 33,
            has_ask_exchange: true,
            ask: 1.1,
            ask_condition: 44,
            has_ask_condition: true,
            date: 20221219,
            expiration,
            strike,
            right,
        }
    }

    fn sample_greeks_tick(expiration: i32, strike: f64, right: char) -> GreeksAllTick {
        GreeksAllTick {
            ms_of_day: 0,
            bid: 0.0,
            ask: 0.0,
            implied_volatility: 0.25,
            delta: 0.5,
            gamma: 0.1,
            theta: -0.01,
            vega: 0.2,
            rho: 0.05,
            iv_error: 0.0,
            vanna: 0.0,
            charm: 0.0,
            vomma: 0.0,
            veta: 0.0,
            speed: 0.0,
            zomma: 0.0,
            color: 0.0,
            ultima: 0.0,
            d1: 0.0,
            d2: 0.0,
            dual_delta: 0.0,
            dual_gamma: 0.0,
            epsilon: 0.0,
            lambda: 0.0,
            vera: 0.0,
            underlying_ms_of_day: 0,
            underlying_price: 0.0,
            date: 20221219,
            underlying_date: 20221220,
            implied_vol_source: thetadatadx::ImpliedVolSource::Interpolated,
            has_implied_vol_source: true,
            expiration,
            strike,
            right,
        }
    }

    #[test]
    fn negotiate_protocol_version_uses_requested_supported_version() {
        assert_eq!(negotiate_protocol_version(Some("2025-11-25")), "2025-11-25");
        assert_eq!(negotiate_protocol_version(Some("2024-11-05")), "2024-11-05");
    }

    #[test]
    fn negotiate_protocol_version_falls_back_to_the_newest_legacy_revision() {
        // Only a legacy client sends `initialize`, so an unusable version in
        // one must not be answered with the handshake-less revision: that names
        // something the caller provably cannot speak.
        assert_eq!(negotiate_protocol_version(None), LEGACY_PROTOCOL_VERSION);
        assert_eq!(
            negotiate_protocol_version(Some("")),
            LEGACY_PROTOCOL_VERSION
        );
        assert_eq!(
            negotiate_protocol_version(Some("2099-01-01")),
            LEGACY_PROTOCOL_VERSION
        );
    }

    #[test]
    fn unsupported_revision_code_sits_in_the_reserved_band() {
        // The end-to-end test compares against the constant, so only this
        // catches an edit that moves it into the -32000..=-32019 range this
        // server uses for its own errors.
        assert!((-32099..=-32020).contains(&UNSUPPORTED_PROTOCOL_VERSION_CODE));
    }

    #[test]
    fn declared_revision_is_read_from_request_meta() {
        let params = json!({ "_meta": { META_PROTOCOL_VERSION: "2026-07-28" } });
        assert_eq!(declared_protocol_version(&params), Some("2026-07-28"));

        // No `_meta` at all, an empty string, and a `_meta` without the key are
        // all "no claim" rather than a bad claim: a handshake-era client sends
        // none of them and must not be rejected.
        assert_eq!(declared_protocol_version(&json!({})), None);
        assert_eq!(
            declared_protocol_version(&json!({ "_meta": { META_PROTOCOL_VERSION: "" } })),
            None
        );
        assert_eq!(
            declared_protocol_version(&json!({ "_meta": { "unrelated": "x" } })),
            None
        );
    }

    /// A key the tool does not declare, such as a misspelled filter, is
    /// refused by name instead of being dropped and the call answered as a
    /// wider request.
    #[tokio::test]
    async fn an_undeclared_tool_argument_is_refused_by_name() {
        for (tool, args, key) in [
            (
                "stock_history_quote",
                json!({ "symbol": "AAPL", "date": "20260315", "start_tim": "09:30:00" }),
                "'start_tim'",
            ),
            // A filter cannot narrow a flat file written to disk either.
            (
                "stock_flat_file_eod_to_path",
                json!({ "date": "20260315", "symbol": "AAPL" }),
                "'symbol'",
            ),
        ] {
            match execute_tool(None, tool, &args, std::time::Instant::now()).await {
                Err(ToolError::InvalidParams(message)) => {
                    assert!(message.contains(key), "{message}");
                }
                other => panic!("expected {key} to be refused by {tool}, got {other:?}"),
            }
        }
    }

    /// A core error the SDK raises on the caller's own input maps to `-32602`
    /// Invalid params; any other core error to `-32000` Server error.
    #[test]
    fn core_errors_map_onto_their_json_rpc_codes() {
        let invalid =
            thetadatadx::Error::config_invalid("endpoint.params", "date must be YYYYMMDD");
        assert!(matches!(
            classify_core_error(&invalid),
            ToolError::InvalidParams(_)
        ));
        let internal = thetadatadx::Error::config_internal("decode task panicked");
        assert!(matches!(
            classify_core_error(&internal),
            ToolError::ServerError(_)
        ));
    }

    #[tokio::test]
    async fn discover_reports_every_supported_revision_and_identity() {
        let request = JsonRpcRequest {
            id: Some(Value::from(1)),
            method: "server/discover".into(),
            params: json!({ "_meta": { META_PROTOCOL_VERSION: "2026-07-28" } }),
        };
        let client: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());
        let (_tx, settled) = tokio::sync::watch::channel(true);
        let response = handle_request(&request, &client, &settled, std::time::Instant::now()).await;

        let result = response.result.expect("discover result");
        assert_eq!(
            result.get("resultType").and_then(|v: &Value| v.as_str()),
            Some("complete")
        );
        let versions: Vec<String> = result
            .get("supportedVersions")
            .and_then(|v: &Value| v.as_array().cloned())
            .expect("supportedVersions")
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            versions, SUPPORTED_PROTOCOL_VERSIONS,
            "by value, not by count"
        );
        assert!(
            result
                .get("capabilities")
                .and_then(|c: &Value| c.get("tools"))
                .is_some(),
            "a client reads capabilities.tools to know this server serves tools"
        );
        assert_eq!(
            result.get("ttlMs").and_then(|v: &Value| v.as_u64()),
            Some(TOOL_LIST_TTL_MS)
        );
        assert_eq!(
            result.get("cacheScope").and_then(|v: &Value| v.as_str()),
            Some("private")
        );
        let name = result
            .get("_meta")
            .and_then(|meta: &Value| meta.get(META_SERVER_INFO))
            .and_then(|info: &Value| info.get("name"))
            .and_then(|v: &Value| v.as_str());
        assert_eq!(name, Some("thetadatadx-mcp-server"));
    }

    #[tokio::test]
    async fn a_revision_this_server_does_not_speak_is_refused() {
        let request = JsonRpcRequest {
            id: Some(Value::from(7)),
            method: "tools/list".into(),
            params: json!({ "_meta": { META_PROTOCOL_VERSION: "2099-01-01" } }),
        };
        let client: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());
        let (_tx, settled) = tokio::sync::watch::channel(true);
        let response = handle_request(&request, &client, &settled, std::time::Instant::now()).await;

        assert!(response.result.is_none(), "must not answer the request");

        // Asserted through the serialised form, on the literal field names the
        // client's retry path reads. A test that only checks `data` is present
        // still passes when the payload is replaced with `{}`, which is exactly
        // the shape of bug that leaves a client unable to recover.
        let wire: Value = sonic_rs::from_str(&sonic_rs::to_string(&response).expect("serialise"))
            .expect("reparse");
        let error = wire.get("error").expect("error member");
        assert_eq!(
            error.get("code").and_then(|v: &Value| v.as_i64()),
            Some(i64::from(UNSUPPORTED_PROTOCOL_VERSION_CODE))
        );
        assert_eq!(
            error.get("message").and_then(|v: &Value| v.as_str()),
            Some("Unsupported protocol version")
        );
        let data = error.get("data").expect("data member");
        assert_eq!(
            data.get("requested").and_then(|v: &Value| v.as_str()),
            Some("2099-01-01"),
            "the client must learn which of its attempts was refused"
        );
        let supported: Vec<String> = data
            .get("supported")
            .and_then(|v: &Value| v.as_array().cloned())
            .expect("supported list")
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        assert_eq!(supported, SUPPORTED_PROTOCOL_VERSIONS);
        assert_eq!(wire.get("id").and_then(|v: &Value| v.as_i64()), Some(7));
    }

    #[tokio::test]
    async fn tool_list_is_cacheable_and_names_the_server() {
        let request = JsonRpcRequest {
            id: Some(Value::from(2)),
            method: "tools/list".into(),
            params: json!({}),
        };
        let client: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());
        let (_tx, settled) = tokio::sync::watch::channel(true);
        let response = handle_request(&request, &client, &settled, std::time::Instant::now()).await;

        let result = response.result.expect("tools/list result");
        assert_eq!(
            result.get("resultType").and_then(|v: &Value| v.as_str()),
            Some("complete")
        );
        assert_eq!(
            result.get("ttlMs").and_then(|v: &Value| v.as_u64()),
            Some(TOOL_LIST_TTL_MS)
        );
        // The advertised set depends on the account's subscription, so a shared
        // intermediary must never serve one caller's list to another.
        assert_eq!(
            result.get("cacheScope").and_then(|v: &Value| v.as_str()),
            Some("private")
        );
        assert!(
            result
                .get("tools")
                .and_then(|v: &Value| v.as_array())
                .is_some()
        );
        assert_eq!(
            result
                .get("_meta")
                .and_then(|meta: &Value| meta.get(META_SERVER_INFO))
                .and_then(|info: &Value| info.get("name"))
                .and_then(|v: &Value| v.as_str()),
            Some("thetadatadx-mcp-server")
        );
    }

    #[test]
    fn tool_call_results_are_typed_and_carry_identity() {
        let payload = json!({ "rows": [] });
        let response = build_tool_call_response(Value::from(3), &payload);
        let result = response.result.expect("tools/call result");
        assert_eq!(
            result.get("resultType").and_then(|v: &Value| v.as_str()),
            Some("complete")
        );
        assert_eq!(
            result
                .get("_meta")
                .and_then(|meta: &Value| meta.get(META_SERVER_INFO))
                .and_then(|info: &Value| info.get("version"))
                .and_then(|v: &Value| v.as_str()),
            Some(VERSION)
        );
    }

    #[test]
    fn tool_schemas_do_not_emit_duplicate_required_parameters() {
        for tool in tool_definitions() {
            let name = tool
                .get("name")
                .and_then(|value: &Value| value.as_str())
                .unwrap_or("<unnamed>");
            let Some(required) = tool
                .pointer(["inputSchema", "required"])
                .and_then(|value| value.as_array())
            else {
                continue;
            };

            let mut seen = HashSet::new();
            for param in required.as_slice() {
                let param = param
                    .as_str()
                    .expect("tool required parameters must be strings");
                assert!(
                    seen.insert(param),
                    "tool {name} emits duplicate required parameter {param}"
                );
            }
        }
    }

    #[test]
    fn tool_schemas_clarify_option_bulk_wildcards_for_llm_consumers() {
        let tool = tool_definitions()
            .into_iter()
            .find(|tool| {
                tool.get("name").and_then(|value: &Value| value.as_str())
                    == Some("option_history_greeks_eod")
            })
            .expect("option_history_greeks_eod tool should exist");

        let strike = tool
            .pointer(["inputSchema", "properties", "strike", "description"])
            .and_then(|value| value.as_str())
            .expect("strike description should exist");
        let expiration = tool
            .pointer(["inputSchema", "properties", "expiration", "description"])
            .and_then(|value| value.as_str())
            .expect("expiration description should exist");
        let strike_range = tool
            .pointer(["inputSchema", "properties", "strike_range", "description"])
            .and_then(|value| value.as_str())
            .expect("strike_range description should exist");

        assert!(
            strike.contains("\"*\" for wildcard/bulk strike selection"),
            "strike description should explain MCP wildcard strike semantics: {strike}"
        );
        assert!(
            expiration.contains("\"*\" for wildcard/bulk expiration selection"),
            "expiration description should explain MCP wildcard expiration semantics: {expiration}"
        );
        assert!(
            strike_range.contains("does not expand a pinned strike"),
            "strike_range description should explain wildcard-only filtering semantics: {strike_range}"
        );
    }

    fn tool_names(tools: &[Value]) -> HashSet<String> {
        tools
            .iter()
            .filter_map(|tool| {
                tool.get("name")
                    .and_then(|name: &Value| name.as_str())
                    .map(ToString::to_string)
            })
            .collect()
    }

    // ── Credential precedence ───────────────────────────────────────
    //
    // The decision function takes plain presence flags, so the precedence
    // can be asserted without touching the process environment, a creds
    // file, or a live upstream. Precedence (highest first): --api-key flag,
    // THETADATA_API_KEY, THETADATA_EMAIL + THETADATA_PASSWORD, then the
    // --creds file (or offline mode).

    /// An explicit `--api-key` flag wins over every environment source.
    #[test]
    fn api_key_flag_takes_precedence_over_env() {
        assert_eq!(
            select_credential_source(true, true, true),
            CredentialSource::ApiKeyFlag
        );
        assert_eq!(
            select_credential_source(true, false, false),
            CredentialSource::ApiKeyFlag
        );
    }

    /// With no flag, `THETADATA_API_KEY` wins over the email/password env pair.
    #[test]
    fn env_api_key_takes_precedence_over_env_email_password() {
        assert_eq!(
            select_credential_source(false, true, true),
            CredentialSource::EnvApiKey
        );
        assert_eq!(
            select_credential_source(false, true, false),
            CredentialSource::EnvApiKey
        );
    }

    /// With neither an api key flag nor `THETADATA_API_KEY`, the canonical
    /// `THETADATA_EMAIL` + `THETADATA_PASSWORD` env pair is selected.
    #[test]
    fn env_email_password_selected_when_no_api_key() {
        assert_eq!(
            select_credential_source(false, false, true),
            CredentialSource::EnvEmailPassword
        );
    }

    /// With no flag and no canonical env var, resolution falls back to the
    /// `--creds` file (or offline mode when no file is given).
    #[test]
    fn no_credentials_falls_back_to_creds_file_or_offline() {
        assert_eq!(
            select_credential_source(false, false, false),
            CredentialSource::CredsFileOrOffline
        );
    }

    /// The selected source resolves to the expected credential *kind*: the
    /// api-key arm builds API-key credentials, the email/password arm builds
    /// password credentials. This pins what each canonical source constructs.
    #[test]
    fn selected_source_constructs_expected_credential_kind() {
        let api = Credentials::api_key("secret-key");
        assert!(api.is_api_key());
        assert_eq!(api.api_key_secret(), Some("secret-key"));
        assert_eq!(api.password(), None);

        let pw = Credentials::new("you@example.com", "hunter2");
        assert!(!pw.is_api_key());
        assert_eq!(pw.password(), Some("hunter2"));
        assert_eq!(pw.api_key_secret(), None);
    }

    /// Subscription access granting every asset class, for tests that want the
    /// full connected surface without a live client.
    const ALL_ACCESS: SubscriptionAccess = SubscriptionAccess {
        stock: true,
        option: true,
        index: true,
        interest_rate: true,
    };

    /// Offline (no client yet), `tools/list` must advertise exactly the tools
    /// that run without an upstream connection — the same set the README and
    /// process banner promise — and nothing that `tools/call` would reject for
    /// lack of a client.
    #[test]
    fn offline_tools_list_advertises_only_the_offline_tools() {
        let offline = tool_definitions_for(None);
        let names = tool_names(&offline);

        let expected: HashSet<String> =
            OFFLINE_TOOL_NAMES.iter().map(ToString::to_string).collect();
        assert_eq!(
            names, expected,
            "offline tools/list must advertise exactly {OFFLINE_TOOL_NAMES:?}"
        );
    }

    /// Connected with every asset class subscribed, `tools/list` must advertise
    /// the full surface: the offline tools plus the registry market-data
    /// endpoints and the flat-file tools that require a live client.
    #[test]
    fn connected_tools_list_advertises_the_full_surface() {
        let connected = tool_definitions_for(Some(ALL_ACCESS));
        let names = tool_names(&connected);

        for offline in OFFLINE_TOOL_NAMES {
            assert!(
                names.contains(offline),
                "connected tools/list must still advertise the offline tool `{offline}`"
            );
        }
        // A flat-file tool and a registry market-data endpoint are connection-only
        // and must appear only in the connected surface.
        for online_only in [
            "option_flat_file_trade_quote_to_path",
            "option_history_greeks_eod",
        ] {
            assert!(
                names.contains(online_only),
                "connected tools/list must advertise the connection-only tool `{online_only}`"
            );
            assert!(
                !OFFLINE_TOOL_NAMES.contains(&online_only),
                "test fixture `{online_only}` must be a connection-only tool"
            );
        }
        assert_eq!(
            connected.len(),
            tool_definitions().len(),
            "connected tools/list must advertise the complete tool surface"
        );
    }

    /// `tools/list` gates the advertised surface by the account's per-asset
    /// subscription: a class the subscription omits contributes no tools, while
    /// the always-available tools (`ping`, calendar) stay regardless.
    #[test]
    fn tools_list_gates_by_asset_class_subscription() {
        // Stock only: stock tools present, option/index/rate withheld; the
        // ungated tools (`ping`) stay.
        let stock_only = tool_names(&tool_definitions_for(Some(SubscriptionAccess {
            stock: true,
            option: false,
            index: false,
            interest_rate: false,
        })));
        assert!(stock_only.contains("stock_history_eod"));
        assert!(stock_only.contains("stock_flat_file_eod_to_path"));
        assert!(stock_only.contains("ping"));
        assert!(!stock_only.contains("option_history_greeks_eod"));
        assert!(!stock_only.contains("option_flat_file_trade_quote_to_path"));

        // Options only: the mirror image.
        let option_only = tool_names(&tool_definitions_for(Some(SubscriptionAccess {
            stock: false,
            option: true,
            index: false,
            interest_rate: false,
        })));
        assert!(option_only.contains("option_history_greeks_eod"));
        assert!(option_only.contains("option_flat_file_trade_quote_to_path"));
        assert!(!option_only.contains("stock_history_eod"));
        assert!(!option_only.contains("stock_flat_file_eod_to_path"));

        // Interest-rate only: no flat file belongs to the class, so none is
        // offered; the always-available `ping` stays.
        let rate_only = tool_names(&tool_definitions_for(Some(SubscriptionAccess {
            stock: false,
            option: false,
            index: false,
            interest_rate: true,
        })));
        assert!(rate_only.contains("ping"));
        assert!(!rate_only.contains("stock_flat_file_eod_to_path"));
        assert!(!rate_only.contains("option_flat_file_trade_quote_to_path"));

        // Every class subscribed advertises the complete surface.
        assert_eq!(
            tool_definitions_for(Some(ALL_ACCESS)).len(),
            tool_definitions().len(),
            "all-tier access must advertise the complete tool surface"
        );
    }

    #[test]
    fn optional_i32_args_reject_out_of_range_values() {
        let args = convert_endpoint_args(&sonic_rs::json!({
            "strike_range": i64::from(i32::MAX) + 1
        }))
        .expect("arguments should convert");

        assert!(
            matches!(
                args.optional_int32("strike_range").unwrap_err(),
                EndpointError::InvalidParams(message) if message.contains("out of range for i32")
            ),
            "expected i32 overflow validation error"
        );
    }

    #[test]
    fn optional_args_reject_type_mismatches() {
        let args = convert_endpoint_args(&sonic_rs::json!({
            "exclusive": "false",
            "rate_value": "3.5",
            "venue": 42
        }))
        .expect("arguments should convert");

        assert!(
            matches!(
                args.optional_bool("exclusive").unwrap_err(),
                EndpointError::InvalidParams(message)
                    if message == "optional boolean argument 'exclusive' must be a boolean"
            ),
            "expected boolean type validation error"
        );
        assert!(
            matches!(
                args.optional_float64("rate_value").unwrap_err(),
                EndpointError::InvalidParams(message)
                    if message == "optional number argument 'rate_value' must be a number"
            ),
            "expected number type validation error"
        );
        assert!(
            matches!(
                args.optional_str("venue").unwrap_err(),
                EndpointError::InvalidParams(message)
                    if message == "optional string argument 'venue' must be a string"
            ),
            "expected string type validation error"
        );
    }

    #[test]
    fn optional_date_args_validate_format() {
        let args = convert_endpoint_args(&sonic_rs::json!({
            "start_date": "2026-04-09",
            "end_date": "20260409",
            "bad_date": "04/09/2026"
        }))
        .expect("arguments should convert");

        // Both the ISO-dashed and the compact form validate; wire
        // normalisation strips the dashes downstream.
        assert_eq!(
            args.optional_date("start_date")
                .expect("ISO-dashed start_date should validate"),
            Some("2026-04-09")
        );
        assert_eq!(
            args.optional_date("end_date")
                .expect("end_date should validate"),
            Some("20260409")
        );
        assert!(
            matches!(
                args.optional_date("bad_date").unwrap_err(),
                EndpointError::InvalidParams(message)
                    if message
                        == "'bad_date' must be 'YYYYMMDD' (8 digits) or 'YYYY-MM-DD', got: '04/09/2026'"
            ),
            "expected date format validation error for slash-separated input"
        );
    }

    #[test]
    fn serialize_option_history_eod_preserves_bulk_contract_identifiers() {
        let tick = eod_row(&sample_eod_tick(20230120, 385.0, 'C'));

        assert_eq!(
            tick.get("expiration")
                .and_then(|value: &Value| value.as_i64()),
            Some(20230120)
        );
        assert_eq!(
            tick.get("strike").and_then(|value: &Value| value.as_f64()),
            Some(385.0)
        );
        assert_eq!(
            tick.get("right").and_then(|value: &Value| value.as_str()),
            Some("C")
        );
    }

    #[test]
    fn serialize_eod_ticks_preserves_full_eod_fields() {
        let tick = eod_row(&sample_eod_tick(0, 0.0, '\0'));

        assert_eq!(
            tick.get("created").and_then(|value: &Value| value.as_i64()),
            Some(34_200_000)
        );
        assert_eq!(
            tick.get("last_trade")
                .and_then(|value: &Value| value.as_i64()),
            Some(57_600_000)
        );
        assert_eq!(
            tick.get("bid_exchange")
                .and_then(|value: &Value| value.as_i64()),
            Some(11)
        );
        assert_eq!(
            tick.get("bid_condition")
                .and_then(|value: &Value| value.as_i64()),
            Some(22)
        );
        assert_eq!(
            tick.get("ask_exchange")
                .and_then(|value: &Value| value.as_i64()),
            Some(33)
        );
        assert_eq!(
            tick.get("ask_condition")
                .and_then(|value: &Value| value.as_i64()),
            Some(44)
        );
    }

    #[test]
    fn serialize_option_history_greeks_eod_omits_contract_identifiers_for_single_contract_rows() {
        let tick = greeks_all_row(&sample_greeks_tick(0, 0.0, '\0'));

        assert!(
            tick.get("expiration").is_none(),
            "single-contract rows should not emit wildcard-only expiration metadata"
        );
        assert!(
            tick.get("strike").is_none(),
            "single-contract rows should not emit wildcard-only strike metadata"
        );
        assert!(
            tick.get("right").is_none(),
            "single-contract rows should not emit wildcard-only right metadata"
        );
    }

    // ── Serializer field-parity regression tests ──────────────────────
    // These catch future field loss by asserting specific keys exist in
    // the serialized JSON output.

    #[test]
    fn serialize_quote_ticks_includes_condition_fields() {
        let tick = QuoteTick {
            ms_of_day: 0,
            bid_size: 100,
            bid_exchange: 11,
            has_bid_exchange: true,
            bid: 150.0,
            bid_condition: 1,
            has_bid_condition: true,
            ask_size: 200,
            ask_exchange: 12,
            has_ask_exchange: true,
            ask: 151.0,
            ask_condition: 2,
            has_ask_condition: true,
            date: 20260410,
            expiration: 0,
            strike: 0.0,
            right: '\0',
        };
        let row = quote_row(&tick);
        for key in [
            "bid_condition",
            "ask_condition",
            "bid_exchange",
            "ask_exchange",
        ] {
            assert!(row.get(key).is_some(), "missing key: {key}");
        }
    }

    /// A market-data row carries what the response carried and nothing else:
    /// each row names the symbol the response attributed it to, a condition
    /// the vendor left empty is `null` rather than code 0, and a column the
    /// response did not send is absent rather than filled with the decoder's
    /// zero seed.
    #[test]
    fn endpoint_rows_follow_the_response_columns() {
        let quote = QuoteTick {
            ms_of_day: 34_200_000,
            bid_size: 100,
            bid_exchange: 11,
            has_bid_exchange: true,
            bid: 150.0,
            bid_condition: 0,
            has_bid_condition: false,
            ask_size: 200,
            ask_exchange: 12,
            has_ask_exchange: true,
            ask: 151.0,
            ask_condition: 2,
            has_ask_condition: true,
            date: 20260410,
            expiration: 0,
            strike: 0.0,
            right: '\0',
        };
        let quotes = EndpointOutput::QuoteTicks(Ticks::new(
            vec![
                quote,
                QuoteTick {
                    bid_condition: 1,
                    has_bid_condition: true,
                    ..quote
                },
            ],
            QuoteTick::all_columns().with_symbols(["MSFT", "AAPL"]),
        ));
        let payload = serialize_endpoint_output("stock_snapshot_quote", &quotes).unwrap();
        let rows = payload["ticks"].as_array().unwrap();
        assert_eq!(rows[0]["symbol"].as_str(), Some("MSFT"));
        assert_eq!(rows[1]["symbol"].as_str(), Some("AAPL"));
        assert!(rows[0]["bid_condition"].is_null(), "{:?}", rows[0]);
        assert_eq!(rows[1]["bid_condition"].as_i64(), Some(1));

        // The stock trade snapshot sends no exchange, extended-condition or
        // flag columns.
        let trade = TradeTick {
            ms_of_day: 34_200_000,
            sequence: 7,
            ext_condition1: 0,
            has_ext_condition1: false,
            ext_condition2: 0,
            has_ext_condition2: false,
            ext_condition3: 0,
            has_ext_condition3: false,
            ext_condition4: 0,
            has_ext_condition4: false,
            condition: 0,
            has_condition: true,
            size: 100,
            exchange: 0,
            has_exchange: false,
            price: 150.5,
            condition_flags: 0,
            price_flags: 0,
            volume_type: 0,
            records_back: 0,
            date: 20260410,
            expiration: 0,
            strike: 0.0,
            right: '\0',
        };
        let trades = EndpointOutput::TradeTicks(Ticks::new(
            vec![trade],
            ColumnPresence::from_names([
                "ms_of_day",
                "sequence",
                "condition",
                "size",
                "price",
                "date",
            ])
            .with_symbol("AAPL"),
        ));
        let payload = serialize_endpoint_output("stock_snapshot_trade", &trades).unwrap();
        let row = &payload["ticks"][0];
        assert_eq!(row["symbol"].as_str(), Some("AAPL"));
        assert_eq!(row["condition"].as_i64(), Some(0));
        for absent in [
            "exchange",
            "ext_condition1",
            "condition_flags",
            "records_back",
        ] {
            assert!(row.get(absent).is_none(), "unsent column {absent}: {row:?}");
        }
    }

    /// A result past the row limit is refused, naming its size and the limit,
    /// instead of being serialized into one oversized message.
    #[test]
    fn an_oversized_result_is_refused_with_its_size() {
        let rows = vec![sample_eod_tick(0, 0.0, '\0'); MAX_TOOL_ROWS + 1];
        let output = EndpointOutput::EodTicks(Ticks::from(rows));
        match serialize_endpoint_output("stock_history_eod", &output) {
            Err(ToolError::InvalidParams(message)) => {
                assert!(
                    message.contains(&(MAX_TOOL_ROWS + 1).to_string())
                        && message.contains(&MAX_TOOL_ROWS.to_string()),
                    "{message}"
                );
            }
            other => panic!("an oversized result must be refused; got {other:?}"),
        }
    }

    #[test]
    fn serialize_trade_quote_ticks_includes_extended_fields() {
        let tick = TradeQuoteTick {
            ms_of_day: 0,
            sequence: 1,
            ext_condition1: 10,
            has_ext_condition1: true,
            ext_condition2: 20,
            has_ext_condition2: true,
            ext_condition3: 30,
            has_ext_condition3: true,
            ext_condition4: 40,
            has_ext_condition4: true,
            condition: 1,
            has_condition: true,
            size: 100,
            exchange: 11,
            has_exchange: true,
            price: 150.0,
            condition_flags: 0,
            price_flags: 0,
            volume_type: 1,
            records_back: 0,
            quote_ms_of_day: 34_200_000,
            bid_size: 100,
            bid_exchange: 11,
            has_bid_exchange: true,
            bid: 149.0,
            bid_condition: 1,
            has_bid_condition: true,
            ask_size: 200,
            ask_exchange: 12,
            has_ask_exchange: true,
            ask: 151.0,
            ask_condition: 2,
            has_ask_condition: true,
            date: 20260410,
            expiration: 0,
            strike: 0.0,
            right: '\0',
        };
        let row = trade_quote_row(&tick);
        for key in [
            "quote_ms_of_day",
            "bid_exchange",
            "ask_exchange",
            "bid_condition",
            "ask_condition",
            "ext_condition1",
            "ext_condition2",
            "ext_condition3",
            "ext_condition4",
            "condition_flags",
            "price_flags",
            "volume_type",
            "records_back",
        ] {
            assert!(row.get(key).is_some(), "missing key: {key}");
        }
    }

    #[test]
    fn serialize_greeks_ticks_includes_all_22_greeks() {
        let tick = sample_greeks_tick(0, 0.0, '\0');
        let row = greeks_all_row(&tick);
        for key in [
            "implied_volatility",
            "delta",
            "gamma",
            "theta",
            "vega",
            "rho",
            "iv_error",
            "vanna",
            "charm",
            "vomma",
            "veta",
            "speed",
            "zomma",
            "color",
            "ultima",
            "d1",
            "d2",
            "dual_delta",
            "dual_gamma",
            "epsilon",
            "lambda",
            "vera",
        ] {
            assert!(row.get(key).is_some(), "missing Greek: {key}");
        }
        assert_eq!(
            row.get("implied_vol_source")
                .and_then(|v: &Value| v.as_str()),
            Some("interpolated")
        );
    }

    // -----------------------------------------------------------------------
    //  tools/call must not return a successful but empty result when the
    //  tool output carries a non-finite f64 cell.
    // -----------------------------------------------------------------------

    #[test]
    fn tools_call_response_serialises_nan_cell_as_null_not_empty() {
        // Mimic an `option_snapshot_greeks_*` row that came back with a
        // non-finite vega from the upstream solver, built the way the row
        // builders build one. Before the fix, the outer
        // `sonic_rs::to_string(...).unwrap_or_default()` would have
        // collapsed the entire serialise result to an empty string and the
        // MCP client would have seen `result.content[0].text = ""`.
        let tool_result = sonic_rs::json!({
            "ticks": [{
                "symbol": "AAPL",
                "delta": 0.5_f64,
                "vega": f64::NAN,
            }]
        });

        let id = sonic_rs::json!(42);
        let resp = build_tool_call_response(id, &tool_result);

        // Success path — `result` must be Some, `error` must be None.
        assert!(
            resp.error.is_none(),
            "expected success, got error: {:?}",
            resp.error.as_ref().map(|e| &e.message)
        );
        let result = resp.result.expect("success branch must populate result");

        // Drill into `result.content[0].text` and assert the embedded JSON
        // string is non-empty AND contains the canonicalised null.
        let content = result.get("content").expect("content field");
        let arr = content.as_array().expect("content is an array");
        assert_eq!(arr.len(), 1, "exactly one content block expected");
        let text = arr
            .first()
            .unwrap()
            .get("text")
            .and_then(|v: &Value| v.as_str())
            .expect("text field");
        assert!(
            !text.is_empty(),
            "issue #459: NaN cell must not collapse the tool result text to empty"
        );
        assert!(
            text.contains("\"vega\":null"),
            "vega must canonicalise to null, got {text}"
        );
        assert!(
            text.contains("\"delta\":0.5"),
            "delta must round-trip unchanged, got {text}"
        );
        assert!(
            text.contains("\"symbol\":\"AAPL\""),
            "symbol must round-trip unchanged, got {text}"
        );
    }

    #[test]
    fn tools_call_response_finite_only_round_trips_exact_values() {
        // Sanity check: a finite-only result tree must round-trip every cell
        // byte-for-byte. Object key order is not part of the JSON-RPC
        // contract (sonic_rs's hash table iteration order is the source of
        // truth on the wire), so this test re-parses the emitted text and
        // asserts the resulting tree is `==` to the input — exact value
        // agreement, not a containment check.
        let original = sonic_rs::json!({
            "ticks": [{ "symbol": "AAPL", "delta": 0.5_f64 }]
        });
        let id = sonic_rs::json!("call-1");
        let resp = build_tool_call_response(id, &original);
        assert!(resp.error.is_none());
        let text = resp
            .result
            .expect("success branch must populate result")
            .get("content")
            .and_then(|v| v.as_array().and_then(|a| a.first().cloned()))
            .and_then(|v| v.get("text").map(|s| s.as_str().map(str::to_owned)))
            .flatten()
            .expect("text field");
        let reparsed: Value = sonic_rs::from_str(&text).expect("emitted text must reparse");
        assert_eq!(
            reparsed, original,
            "finite-only payload must round-trip with all values preserved"
        );
    }

    #[test]
    fn sanitize_error_does_not_panic_on_non_ascii_at_truncation_boundary() {
        // An upstream message can carry arbitrary UTF-8 (a localized server
        // string, a symbol-bearing payload). A byte-indexed truncation could
        // land inside a multi-byte character and panic, taking down the server.
        // Exercise every padding around the cap so a multi-byte character
        // straddles the boundary at the lengths that historically split it.
        for pad in (MAX_ERROR_LEN - 4)..=(MAX_ERROR_LEN + 4) {
            let input = "z".repeat(pad) + "é€";
            let out = sanitize_error(&input);
            // Valid UTF-8 by virtue of being a `String`, but assert the cap and
            // that the head is reproduced verbatim rather than mangled.
            assert!(
                out.chars().count() <= MAX_ERROR_LEN + 3,
                "pad={pad}: sanitized output exceeds the character cap: {out:?}"
            );
            assert!(
                out.starts_with(&"z".repeat(pad.min(MAX_ERROR_LEN))),
                "pad={pad}: leading ASCII run was not reproduced verbatim: {out:?}"
            );
        }
    }

    #[test]
    fn sanitize_error_preserves_short_non_ascii_message_verbatim() {
        // Below the cap, a non-ASCII message must survive intact rather than
        // being rewritten byte-by-byte into mojibake.
        let msg = "résolution échouée: symbole €";
        assert_eq!(sanitize_error(msg), msg);
    }

    #[test]
    fn sanitize_error_still_redacts_around_non_ascii_text() {
        // Character iteration must not weaken the ASCII-pattern redaction.
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let hex = "a".repeat(40);
        let msg = format!("échec session {uuid} clé {hex} contact paul@example.com fin");
        let out = sanitize_error(msg.as_str());
        assert!(
            !out.contains(uuid),
            "UUID must be redacted even amid non-ASCII text: {out:?}"
        );
        assert!(
            !out.contains(&hex),
            "long hex token must be redacted: {out:?}"
        );
        assert!(
            !out.contains("paul@example.com"),
            "email must be redacted: {out:?}"
        );
        assert!(
            out.contains("[REDACTED]"),
            "redaction marker must be present: {out:?}"
        );
        // The surrounding non-ASCII prose is preserved.
        assert!(out.contains("échec session"), "prose lost: {out:?}");
    }
    /// `tools/list` is the one request whose answer depends on the background
    /// connect, and the connect is detached so `initialize` can reply fast.
    /// Answering from the snapshot taken when the request arrived is what
    /// leaves a client that lists once at startup holding a ping-only list
    /// for the session, with the documentation blaming its credentials.
    ///
    /// Three outcomes, all reachable in production: the connect has already
    /// landed, it lands while the request waits, and it never lands.
    #[tokio::test]
    async fn tools_list_waits_for_the_connect_to_settle() {
        use std::time::{Duration, Instant};

        let bound = Duration::from_millis(400);

        // Already settled and still empty (no credentials, or a failed
        // connect): answer at once rather than holding the client.
        let cell: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());
        let (_tx, settled) = tokio::sync::watch::channel(true);
        let t0 = Instant::now();
        assert!(wait_for_connect(&cell, &settled, bound).await.is_none());
        assert!(
            t0.elapsed() < Duration::from_millis(100),
            "a settled connect must not cost a wait; took {:?}",
            t0.elapsed()
        );

        // Settles while the request is in flight: release on the signal, not
        // on the bound.
        let cell: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());
        let (tx, settled) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let _ = tx.send(true);
        });
        let t0 = Instant::now();
        let _ = wait_for_connect(&cell, &settled, bound).await;
        let waited = t0.elapsed();
        assert!(
            waited >= Duration::from_millis(80),
            "must wait for the connect to settle; returned after {waited:?}"
        );
        assert!(
            waited < bound,
            "must release on the signal, not on the bound; took {waited:?}"
        );

        // Never settles: give up at the bound and serve the offline set. An
        // unreachable vendor must not hang the client.
        let cell: Arc<OnceCell<Client>> = Arc::new(OnceCell::new());
        let (_tx, settled) = tokio::sync::watch::channel(false);
        let t0 = Instant::now();
        assert!(wait_for_connect(&cell, &settled, bound).await.is_none());
        assert!(
            t0.elapsed() >= bound,
            "must wait the full bound before giving up; gave up after {:?}",
            t0.elapsed()
        );
    }
}
