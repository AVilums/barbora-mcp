use super::mcp::Tools;
use crate::barbora::Barbora;
use axum::{Router, http::StatusCode, response::IntoResponse};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};

pub(super) fn router(
    barbora: Barbora,
    public_host: Option<&str>,
    access_key: Option<&str>,
) -> Router {
    let tools = Tools(barbora);
    let mut config = StreamableHttpServerConfig::default();
    if let Some(host) = public_host {
        config = config.with_allowed_hosts(["localhost", "127.0.0.1", "::1", host]);
    }
    let service = StreamableHttpService::new(
        move || Ok(tools.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    let app = Router::new().route_service("/mcp", service);
    match access_key {
        Some(key) => protect(app, key),
        None => app,
    }
}

fn protect(app: Router, key: &str) -> Router {
    let expected = format!("Bearer {key}");
    app.layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            use subtle::ConstantTimeEq;
            let authorized = request
                .headers()
                .get("authorization")
                .is_some_and(|h| bool::from(h.as_bytes().ct_eq(expected.as_bytes())));
            async move {
                if authorized {
                    next.run(request).await
                } else {
                    StatusCode::UNAUTHORIZED.into_response()
                }
            }
        },
    ))
}
