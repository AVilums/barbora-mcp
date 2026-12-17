//! MCP over JSON-RPC: the handshake, the tool list and tool calls.

mod http;
mod tools;

pub use http::serve_http;

use crate::barbora::Barbora;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

/// Protocol revisions this server answers, oldest first. From 2026-07-28 on,
/// clients send their version with each request instead of `initialize`.
pub const VERSIONS: [&str; 5] = [
    "2024-11-05",
    "2025-03-26",
    "2025-06-18",
    "2025-11-25",
    "2026-07-28",
];
const LAST_WITH_INITIALIZE: &str = "2025-11-25";

const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

fn instructions(barbora: &Barbora) -> String {
    let mut text = format!(
        "Use the local language of {} for product searches.",
        barbora.site
    );
    if let Err(error) = barbora.account() {
        text = format!("{text} {error}");
    }
    text
}

fn server_info() -> Value {
    json!({"name": "barbora-mcp", "version": env!("CARGO_PKG_VERSION")})
}

/// Answers one JSON-RPC message. Notifications and client responses get no reply.
fn handle(barbora: &Barbora, message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    let Some(method) = message["method"].as_str() else {
        let is_response = message.get("result").is_some() || message.get("error").is_some();
        return (!is_response).then(|| error(id, INVALID_REQUEST, "Invalid request"));
    };
    let params = &message["params"];
    // Clients without a handshake name their revision in each request.
    let revision = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(revision) = revision.filter(|v| !VERSIONS.contains(v)) {
        let mut reply = error(
            id,
            UNSUPPORTED_VERSION,
            &format!("Unsupported protocol version {revision}"),
        );
        reply["error"]["data"] = json!({"supportedVersions": VERSIONS});
        return Some(reply);
    }
    let result = match method {
        "initialize" => {
            let requested = params["protocolVersion"].as_str().unwrap_or_default();
            let agreed = if VERSIONS.contains(&requested) && requested < LAST_WITH_INITIALIZE {
                requested
            } else {
                LAST_WITH_INITIALIZE
            };
            Ok(json!({
                "protocolVersion": agreed,
                "capabilities": {"tools": {}},
                "serverInfo": server_info(),
                "instructions": instructions(barbora)
            }))
        }
        "server/discover" => Ok(json!({
            "supportedVersions": VERSIONS,
            "capabilities": {"tools": {}},
            "instructions": instructions(barbora),
            "ttlMs": 0,
            "cacheScope": "private",
            "_meta": {"io.modelcontextprotocol/serverInfo": server_info()}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list()),
        "tools/call" => tools::call(barbora, params),
        _ => Err((METHOD_NOT_FOUND, format!("Method not found: {method}"))),
    };
    Some(match result {
        Ok(mut result) => {
            // Revisions without initialize expect every result to say it is
            // final, and lists to say how long they may be cached.
            if method == "server/discover" || revision.is_some_and(|v| v > LAST_WITH_INITIALIZE) {
                result["resultType"] = json!("complete");
                if method == "tools/list" {
                    result["ttlMs"] = json!(0);
                    result["cacheScope"] = json!("private");
                }
            }
            json!({"jsonrpc": "2.0", "id": id, "result": result})
        }
        Err((code, message)) => error(id, code, &message),
    })
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Parses and answers a message, or a batch of them as 2025-03-26 allows.
/// Returns None when nothing needs a reply.
pub fn respond(barbora: &Barbora, bytes: &[u8]) -> Option<String> {
    let reply = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Array(batch)) if !batch.is_empty() => {
            let replies: Vec<_> = batch
                .iter()
                .filter_map(|message| handle(barbora, message))
                .collect();
            (!replies.is_empty()).then(|| json!(replies))?
        }
        Ok(message) if message.is_object() => handle(barbora, &message)?,
        Ok(_) => error(&Value::Null, INVALID_REQUEST, "Expected a JSON-RPC message"),
        Err(_) => error(&Value::Null, -32700, "Parse error"),
    };
    Some(reply.to_string())
}

/// Serves MCP over stdin and stdout, one message per line. Each request runs
/// on its own thread, so a slow tool call does not hold up the rest.
pub fn serve_stdio(barbora: &Barbora) -> io::Result<()> {
    std::thread::scope(|scope| {
        for line in io::stdin().lock().split(b'\n') {
            let line = line?;
            if line.trim_ascii().is_empty() {
                continue;
            }
            scope.spawn(move || {
                if let Some(reply) = respond(barbora, &line) {
                    let mut out = io::stdout().lock();
                    // A closed stdout means the client left; nothing to report to.
                    let _ = writeln!(out, "{reply}").and_then(|()| out.flush());
                }
            });
        }
        Ok(())
    })
}

#[cfg(test)]
#[path = "../../tests/unit/mcp.rs"]
mod tests;
