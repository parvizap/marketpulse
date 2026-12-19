//! Shared application state.

use std::sync::Arc;

use marketpulse_providers::EconomicCalendarProvider;
use tokio::sync::RwLock;

use crate::{
    db::Db,
    market::MarketService,
    settings::Settings,
};

pub struct AppState {
    pub db: Arc<Db>,
    pub settings: RwLock<Settings>,
    pub market: Arc<MarketService>,
    pub calendar: Arc<dyn EconomicCalendarProvider>,
}