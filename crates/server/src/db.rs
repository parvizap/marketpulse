//! SQLite persistence for settings and the candle cache.

use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use marketpulse_core::Candle;
use rusqlite::{params, Connection};

use crate::settings::Settings;

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS candle_cache (
                symbol TEXT NOT NULL,
                tf TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                candles TEXT NOT NULL,
                PRIMARY KEY (symbol, tf)
             );",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn load_settings(&self) -> Option<Settings> {
        let conn = self.conn.lock().ok()?;
        let value: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'app'", [], |row| row.get(0))
            .ok();
        value.and_then(|value| serde_json::from_str(&value).ok())
    }

    pub fn save_settings(&self, settings: &Settings) -> rusqlite::Result<()> {
        let conn = self.conn.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        let value = serde_json::to_string(settings)
            .map_err(|_| rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "settings serialization failed",
            ))))?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('app', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![value],
        )?;
        Ok(())
    }

    pub fn load_history(&self, symbol: &str, tf: &str) -> Option<(DateTime<Utc>, Vec<Candle>)> {
        let conn = self.conn.lock().ok()?;
        let mut statement = conn
            .prepare("SELECT fetched_at, candles FROM candle_cache WHERE symbol = ?1 AND tf = ?2")
            .ok()?;
        let row = statement
            .query_row(params![symbol, tf], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .ok()?;
        let fetched_at = DateTime::parse_from_rfc3339(&row.0).ok()?.with_timezone(&Utc);
        let candles = serde_json::from_str(&row.1).ok()?;
        Some((fetched_at, candles))
    }

    pub fn save_history(&self, symbol: &str, tf: &str, candles: &[Candle]) -> rusqlite::Result<()> {
        let conn = self.conn.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        let value = serde_json::to_string(candles)
            .map_err(|_| rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "candle serialization failed",
            ))))?;
        conn.execute(
            "INSERT INTO candle_cache (symbol, tf, fetched_at, candles) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(symbol, tf) DO UPDATE SET fetched_at = excluded.fetched_at, candles = excluded.candles",
            params![symbol, tf, Utc::now().to_rfc3339(), value],
        )?;
        Ok(())
    }
}


