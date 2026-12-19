//! HTTP/WebSocket API handlers.

use std::cmp::Ordering;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};

use axum::{
    extract::{Query, State, WebSocketUpgrade, ws::Message},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use marketpulse_core::{
    find_instrument, sessions_response, Sentiment, Timeframe,
};
use marketpulse_providers::{
    EventStatus, Importance, ProviderStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::market::MarketSnapshot;
use crate::settings::Settings;
use crate::state::AppState;

pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    fn bad_gateway(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

#[derive(Deserialize)]
struct SentimentQuery {
    symbol: String,
    tf: Option<String>,
}

#[derive(Deserialize)]
struct SymbolQuery {
    symbol: String,
}

#[derive(Serialize)]
struct SentimentSummary {
    symbol: String,
    timeframes: Vec<Sentiment>,
}

#[derive(Deserialize)]
struct NewsQuery {
    importance: Option<String>,
    currency: Option<String>,
    limit: Option<usize>,
}

#[derive(Serialize)]
struct NewsResponse {
    provider: ProviderStatus,
    events: Vec<marketpulse_providers::EconomicEvent>,
    error: Option<String>,
    count: usize,
}

async fn api_market(State(state): State<Arc<AppState>>) -> Result<Json<MarketSnapshot>, ApiError> {
    let settings = state.settings.read().await.clone();
    Ok(Json(state.market.snapshot(&settings).await))
}

async fn api_sentiment(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SentimentQuery>,
) -> Result<Json<Sentiment>, ApiError> {
    if find_instrument(&query.symbol).is_none() {
        return Err(ApiError::not_found(format!("unknown instrument: {}", query.symbol)));
    }
    let settings = state.settings.read().await.clone();
    let timeframe = match query.tf.as_deref() {
        Some(value) => Timeframe::from_str(value)
            .ok_or_else(|| ApiError::bad_request(format!("invalid timeframe: {value}")))?,
        None => settings.selected_tf,
    };
    let sentiment = state
        .market
        .detail(&query.symbol, timeframe, &settings.weights)
        .await
        .map_err(|error| ApiError::bad_gateway(format!("market data unavailable: {error}")))?;
    Ok(Json(sentiment))
}

async fn api_sentiment_summary(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SymbolQuery>,
) -> Result<Json<SentimentSummary>, ApiError> {
    if find_instrument(&query.symbol).is_none() {
        return Err(ApiError::not_found(format!("unknown instrument: {}", query.symbol)));
    }
    let settings = state.settings.read().await.clone();
    let mut timeframes = Vec::with_capacity(Timeframe::ALL.len());
    for timeframe in Timeframe::ALL {
        match state
            .market
            .detail(&query.symbol, timeframe, &settings.weights)
            .await
        {
            Ok(sentiment) => timeframes.push(sentiment),
            Err(error) => timeframes.push(Sentiment::unavailable(
                &query.symbol,
                timeframe,
                format!("Market data unavailable: {error}"),
            )),
        }
    }
    Ok(Json(SentimentSummary {
        symbol: query.symbol,
        timeframes,
    }))
}

fn importance_filter(value: &str) -> Option<Importance> {
    match value.to_ascii_lowercase().as_str() {
        "high" => Some(Importance::High),
        "medium" => Some(Importance::Medium),
        "low" => Some(Importance::Low),
        _ => None,
    }
}

fn currency_matches(event: &marketpulse_providers::EconomicEvent, currency: Option<&str>) -> bool {
    let Some(code) = currency else {
        return true;
    };
    event
        .currency
        .as_deref()
        .map(|available| {
            let available = available.to_ascii_uppercase();
            let code = code.to_ascii_uppercase();
            available.contains(&code) || code.contains(&available)
        })
        .unwrap_or(false)
}

async fn api_news(
    State(state): State<Arc<AppState>>,
    Query(query): Query<NewsQuery>,
) -> Json<NewsResponse> {
    let settings = state.settings.read().await.clone();
    let requested = query
        .importance
        .clone()
        .unwrap_or_else(|| settings.news_importance.clone());
    let filter = importance_filter(&requested);
    let limit = query.limit.unwrap_or(5).clamp(1, 50);
    let currency = query
        .currency
        .or(settings.news_currency.clone())
        .map(|value| value.to_ascii_uppercase());

    let status = state.calendar.status();
    let events = match state.calendar.events(50).await {
        Ok(events) => events,
        Err(error) => {
            return Json(NewsResponse {
                provider: status,
                events: Vec::new(),
                error: Some(error.to_string()),
                count: 0,
            })
        }
    };

    let mut filtered: Vec<marketpulse_providers::EconomicEvent> = events
        .into_iter()
        .filter(|event| filter.map(|importance| event.importance == importance).unwrap_or(true))
        .filter(|event| currency_matches(event, currency.as_deref()))
        .collect();

    filtered.sort_by(|left, right| match (left.status, right.status) {
        (EventStatus::Upcoming, EventStatus::Upcoming) => left.event_time.cmp(&right.event_time),
        (EventStatus::Released, EventStatus::Released) => right.event_time.cmp(&left.event_time),
        (EventStatus::Upcoming, EventStatus::Released) => Ordering::Less,
        (EventStatus::Released, EventStatus::Upcoming) => Ordering::Greater,
    });
    filtered.truncate(limit);
    let count = filtered.len();

    Json(NewsResponse {
        provider: status,
        events: filtered,
        error: None,
        count,
    })
}

async fn api_sessions() -> Json<marketpulse_core::SessionResponse> {
    Json(sessions_response(Utc::now()))
}

async fn get_settings(State(state): State<Arc<AppState>>) -> Json<Settings> {
    Json(state.settings.read().await.clone())
}

async fn put_settings(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Settings>,
) -> Result<Json<Settings>, ApiError> {
    let settings = payload.normalized();
    state
        .db
        .save_settings(&settings)
        .map_err(|error| ApiError::internal(format!("could not persist settings: {error}")))?;
    *state.settings.write().await = settings.clone();
    state.market.invalidate_sentiments().await;
    Ok(Json(settings))
}

async fn api_refresh(
    State(state): State<Arc<AppState>>,
) -> Result<Json<MarketSnapshot>, ApiError> {
    let settings = state.settings.read().await.clone();
    Ok(Json(state.market.refresh(&settings).await))
}

async fn api_health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "marketpulse",
        "time": Utc::now().to_rfc3339(),
    }))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> Response {
    ws.on_upgrade(|socket| async move {
        let (mut sender, mut receiver) = socket.split();
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            let settings = state.settings.read().await.clone();
            let snapshot = state.market.snapshot(&settings).await;
            let text = match serde_json::to_string(&snapshot) {
                Ok(text) => text,
                Err(error) => {
                    tracing::warn!("could not serialize market snapshot: {error}");
                    break;
                }
            };
            if sender.send(Message::text(text)).await.is_err() {
                break;
            }
            tokio::select! {
                _ = tick.tick() => {}
                _ = receiver.next() => break,
            }
        }
    })
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/market", get(api_market))
        .route("/api/sentiment", get(api_sentiment))
        .route("/api/sentiment/summary", get(api_sentiment_summary))
        .route("/api/sessions", get(api_sessions))
        .route("/api/news", get(api_news))
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/refresh", post(api_refresh))
        .route("/api/health", get(api_health))
        .route("/ws", get(ws_handler))
        .fallback(crate::assets::serve)
        .with_state(state)
}