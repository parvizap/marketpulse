//! MarketPulse binary: Axum API, WebSocket broadcast, SQLite persistence and
//! embedded Leptos assets.

mod api;
mod assets;
mod db;
mod market;
mod settings;
mod state;

use std::sync::Arc;

use anyhow::Context;
use marketpulse_providers::{HistoricalDataProvider, MarketDataProvider, UnavailableCalendar, YahooProvider};
use tokio::sync::RwLock;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8080);
    let db_path = std::env::var("MARKETPULSE_DB").unwrap_or_else(|_| "marketpulse.db".to_string());

    let db = Arc::new(db::Db::open(std::path::Path::new(&db_path)).context("open database")?);
    let settings = db.load_settings().unwrap_or_default().normalized();

    let yahoo = Arc::new(YahooProvider::new());
    let market = Arc::new(market::MarketService::new(
        Arc::clone(&yahoo) as Arc<dyn MarketDataProvider>,
        yahoo as Arc<dyn HistoricalDataProvider>,
        Arc::clone(&db),
    ));
    let calendar = Arc::new(UnavailableCalendar::default());

    let state = Arc::new(state::AppState {
        db,
        settings: RwLock::new(settings),
        market,
        calendar,
    });

    let app = api::router(state);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .with_context(|| format!("bind {host}:{port}"))?;
    tracing::info!(%host, port, db = %db_path, "MarketPulse listening");
    axum::serve(listener, app).await.context("serve HTTP")?;
    Ok(())
}