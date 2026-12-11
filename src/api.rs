use crate::{
    barbora::{Barbora, Error, Product},
    cart::Cart,
    tools::{Recent, Search, Tools, results},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self {
            Error::Auth => StatusCode::UNAUTHORIZED,
            Error::Invalid(_) => StatusCode::BAD_REQUEST,
            Error::Missing(_) => StatusCode::NOT_FOUND,
            Error::Store(_) => StatusCode::BAD_GATEWAY,
        };
        (status, Json(serde_json::json!({"error": self.to_string()}))).into_response()
    }
}

async fn search(
    State(barbora): State<Barbora>,
    Query(input): Query<Search>,
) -> Result<Json<Vec<Product>>, Error> {
    results(&barbora, input, 60).await.map(Json)
}

async fn product(
    State(barbora): State<Barbora>,
    Path(id): Path<String>,
) -> Result<Json<Product>, Error> {
    barbora.product(&id).await.map(Json)
}

async fn cart(
    State(barbora): State<Barbora>,
    Json(input): Json<Cart>,
) -> Result<Json<serde_json::Value>, Error> {
    barbora.cart(input).await.map(Json)
}

pub fn router(barbora: Barbora) -> Result<Router, Box<dyn std::error::Error>> {
    let private = barbora.session.is_some();
    let tools = Tools(barbora.clone());
    let mut config = StreamableHttpServerConfig::default();
    if let Ok(host) = std::env::var("BARBORA_PUBLIC_HOST") {
        config = config.with_allowed_hosts(["localhost", "127.0.0.1", "::1", &host]);
    }
    let service = StreamableHttpService::new(
        move || Ok(tools.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    let app = Router::new()
        .route_service("/mcp", service)
        .route("/api/products", get(search))
        .route("/api/products/{id}", get(product))
        .route("/api/cart", post(cart))
        .route(
            "/api/cart/save",
            post(
                |State(b): State<Barbora>, Json(input): Json<crate::tools::SaveCart>| async move {
                    b.account()?.save(&input.name).await.map(Json)
                },
            ),
        )
        .route(
            "/api/cart",
            get(|State(b): State<Barbora>| async move { b.account()?.view().await.map(Json) }),
        )
        .route(
            "/api/cart/{id}",
            axum::routing::delete(
                |State(b): State<Barbora>, Path(id): Path<String>| async move {
                    b.account()?.remove(Some(&id)).await.map(Json)
                },
            ),
        )
        .route(
            "/api/cart",
            axum::routing::delete(|State(b): State<Barbora>| async move {
                b.account()?.remove(None).await.map(Json)
            }),
        )
        .route(
            "/api/orders",
            get(
                |State(b): State<Barbora>, Query(r): Query<Recent>| async move {
                    b.account()?.orders(r.limit.unwrap_or(5)).await.map(Json)
                },
            ),
        )
        .route(
            "/api/orders/{id}",
            get(
                |State(b): State<Barbora>, Path(id): Path<String>| async move {
                    b.account()?.detail(&id).await.map(Json)
                },
            ),
        )
        .route(
            "/api/orders/{id}/reorder",
            post(
                |State(b): State<Barbora>, Path(id): Path<String>| async move {
                    b.account()?.reorder(&id).await.map(Json)
                },
            ),
        )
        .route(
            "/api/cart/repeating",
            post(
                |State(b): State<Barbora>, Json(input): Json<crate::tools::Frequency>| async move {
                    b.account()?
                        .repeating(
                            input.order_count.unwrap_or(10),
                            input.min_frequency.unwrap_or(0.8),
                        )
                        .await
                        .map(Json)
                },
            ),
        )
        .with_state(barbora);
    if !private {
        return Ok(app);
    }
    let key = std::env::var("BARBORA_ACCESS_KEY").unwrap_or_default();
    if key.len() < 32
        || key.contains(char::is_whitespace)
        || !key.is_ascii()
        || Some(&key) == std::env::var("BARBORA_PASSWORD").ok().as_ref()
    {
        return Err(
            "Private HTTP mode needs a separate random BARBORA_ACCESS_KEY (32+ ASCII characters)"
                .into(),
        );
    }
    let expected = format!("Bearer {key}");
    Ok(app.layer(axum::middleware::from_fn(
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
    )))
}
