//! MCP's Streamable HTTP transport. Each POST gets one JSON reply, and no
//! sessions are kept.

use crate::{
    barbora::Barbora,
    config::HttpConfig,
    http::{self, Request, Response},
};
use std::{io, net::TcpListener};
use subtle::ConstantTimeEq;

/// The host name of a `Host` header or an `Origin` URL, without port.
fn host_name(authority: &str) -> &str {
    let authority = authority
        .split_once("://")
        .map_or(authority, |(_, rest)| rest);
    let authority = authority.split('/').next().unwrap_or_default();
    match authority.strip_prefix('[') {
        Some(ipv6) => ipv6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    }
}

/// Answers MCP requests at `/mcp`.
pub fn endpoint(barbora: &Barbora, config: &HttpConfig, request: &Request) -> Response {
    if request.target.split('?').next() != Some("/mcp") {
        return Response::empty(404);
    }
    if let Some(key) = &config.access_key {
        let token = match request
            .header("authorization")
            .and_then(|h| h.split_once(' '))
        {
            Some((scheme, token)) if scheme.eq_ignore_ascii_case("bearer") => token,
            _ => "",
        };
        if !bool::from(token.as_bytes().ct_eq(key.as_bytes())) {
            return Response::empty(401).with("www-authenticate", "Bearer");
        }
    }
    // Browsers can reach localhost from any site. Only answer requests
    // addressed to this server, from pages served by it.
    let allowed = |authority: &str| {
        let host = host_name(authority);
        ["localhost", "127.0.0.1", "::1"]
            .into_iter()
            .chain(config.public_host.as_deref().map(host_name))
            .any(|allowed| allowed.eq_ignore_ascii_case(host))
    };
    if !request.header("host").is_some_and(allowed) || !request.header("origin").is_none_or(allowed)
    {
        return Response::empty(403);
    }
    if request.method != "POST" {
        return Response::empty(405).with("allow", "POST");
    }
    // Clients name their protocol revision on every request after the handshake.
    if let Some(version) = request.header("mcp-protocol-version")
        && !super::VERSIONS.contains(&version)
    {
        let error = format!("Unsupported MCP-Protocol-Version {version}");
        return Response::json(400, serde_json::json!({ "error": error }).to_string());
    }
    match super::respond(barbora, &request.body) {
        Some(reply) => Response::json(200, reply),
        None => Response::empty(202),
    }
}

pub fn serve_http(barbora: &Barbora, config: &HttpConfig) -> io::Result<()> {
    let listener = TcpListener::bind(&config.bind)?;
    eprintln!("Serving on {}", listener.local_addr()?);
    http::serve(listener, &|request| endpoint(barbora, config, request))
}

#[cfg(test)]
#[path = "../../tests/unit/mcp_http.rs"]
mod tests;
