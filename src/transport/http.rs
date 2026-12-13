use super::mcp::Tools;
use crate::{barbora::Barbora, config::HttpConfig};
use axum::{Router, http::StatusCode, response::IntoResponse};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};

pub async fn serve_http(
    barbora: Barbora,
    http: HttpConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let tools = Tools(barbora);
    let mut config = StreamableHttpServerConfig::default();
    if let Some(host) = http.public_host.as_deref() {
        config = config.with_allowed_hosts(["localhost", "127.0.0.1", "::1", host]);
    }
    let service = StreamableHttpService::new(
        move || Ok(tools.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    let app = Router::new().route_service("/mcp", service);
    let app = match http.access_key {
        Some(key) => protect(app, &key),
        None => app,
    };
    let listener = tokio::net::TcpListener::bind(http.bind).await?;
    eprintln!("Serving on {}", listener.local_addr()?);
    axum::serve(listener, app).await?;
    Ok(())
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
