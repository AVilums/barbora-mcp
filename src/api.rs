use crate::{
    barbora::{Barbora, Error, Product},
    cart::Cart,
    input::{Frequency, Recent, SaveCart, Search},
    tools::Tools,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};

type ApiResult<T> = Result<Json<T>, Error>;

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
) -> ApiResult<Vec<Product>> {
    barbora
        .search(&input.q, input.limit.unwrap_or(60))
        .await
        .map(Json)
}

async fn product(State(barbora): State<Barbora>, Path(id): Path<String>) -> ApiResult<Product> {
    barbora.product(&id).await.map(Json)
}

async fn cart(
    State(barbora): State<Barbora>,
    Json(input): Json<Cart>,
) -> ApiResult<serde_json::Value> {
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
        .route("/api/cart", get(view).post(cart).delete(clear))
        .route("/api/cart/save", post(save))
        .route("/api/cart/{id}", delete(remove))
        .route("/api/cart/repeating", post(repeating))
        .route("/api/orders", get(orders))
        .route("/api/orders/{id}", get(detail))
        .route("/api/orders/{id}/reorder", post(reorder))
        .with_state(barbora);
    if private { protect(app) } else { Ok(app) }
}

async fn view(State(b): State<Barbora>) -> ApiResult<crate::account::Basket> {
    b.account()?.view().await.map(Json)
}

async fn clear(State(b): State<Barbora>) -> ApiResult<crate::account::Basket> {
    b.account()?.remove(None).await.map(Json)
}

async fn remove(
    State(b): State<Barbora>,
    Path(id): Path<String>,
) -> ApiResult<crate::account::Basket> {
    b.account()?.remove(Some(&id)).await.map(Json)
}

async fn save(
    State(b): State<Barbora>,
    Json(input): Json<SaveCart>,
) -> ApiResult<serde_json::Value> {
    b.account()?.save(&input.name).await.map(Json)
}

async fn repeating(
    State(b): State<Barbora>,
    Json(input): Json<Frequency>,
) -> ApiResult<serde_json::Value> {
    b.account()?
        .repeating(input.count(), input.threshold())
        .await
        .map(Json)
}

async fn orders(
    State(b): State<Barbora>,
    Query(input): Query<Recent>,
) -> ApiResult<Vec<crate::orders::Order>> {
    b.account()?.orders(input.limit()).await.map(Json)
}

async fn detail(
    State(b): State<Barbora>,
    Path(id): Path<String>,
) -> ApiResult<crate::orders::Detail> {
    b.account()?.detail(&id).await.map(Json)
}

async fn reorder(State(b): State<Barbora>, Path(id): Path<String>) -> ApiResult<serde_json::Value> {
    b.account()?.reorder(&id).await.map(Json)
}

fn protect(app: Router) -> Result<Router, Box<dyn std::error::Error>> {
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
