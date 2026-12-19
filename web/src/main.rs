use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Utc};
use gloo_net::http::Request;
use gloo_timers::callback::Interval;
use leptos::prelude::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Debug, Deserialize)]
struct Quote {
    symbol: String,
    name: String,
    asset_class: String,
    bid: Option<f64>,
    ask: Option<f64>,
    spread: Option<f64>,
    price: f64,
    previous_close: Option<f64>,
    change: f64,
    change_pct: f64,
    trend: String,
    updated_at: String,
    source: String,
    delayed: bool,
    stale: bool,
    note: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct ProviderStatus {
    name: String,
    available: bool,
    message: String,
    last_success: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct WeightComponent {
    id: String,
    label: String,
    score: f64,
    weight: f64,
    contribution: f64,
    available: bool,
    kind: Option<String>,
    note: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Sentiment {
    symbol: String,
    timeframe: String,
    score: f64,
    bullish_pct: f64,
    bearish_pct: f64,
    state: String,
    components: Vec<WeightComponent>,
    indicators: Value,
    adx_trend_strength: f64,
    candle_count: usize,
    sufficient: bool,
    error: Option<String>,
    as_of: String,
    #[serde(default)]
    warnings: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct SentimentSummary {
    symbol: String,
    #[serde(default)]
    timeframes: Vec<Sentiment>,
}

#[derive(Clone, Debug, Deserialize)]
struct MarketSnapshot {
    generated_at: String,
    provider: ProviderStatus,
    quotes: Vec<Quote>,
    sentiments: Vec<Sentiment>,
    #[serde(default)]
    last_error: Option<String>,
    #[serde(default)]
    watchlist: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Weights {
    rsi: f64,
    macd: f64,
    ema: f64,
    momentum: f64,
    ma_cross: f64,
    adx: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Settings {
    theme: String,
    refresh_interval_secs: u64,
    selected_symbol: String,
    selected_tf: String,
    watchlist: Vec<String>,
    weights: Weights,
    news_importance: String,
    news_currency: String,
    auto_refresh: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct MarketSession {
    name: String,
    country: String,
    timezone: String,
    local_time: String,
    status: String,
    session_start: String,
    session_end: String,
    #[serde(rename = "next_transition")]
    next_transition_at: String,
    seconds_to_transition: i64,
    progress: f64,
    is_open: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Overlap {
    start: String,
    end: String,
    #[serde(rename = "is_active")]
    active: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct SessionResponse {
    generated_at: String,
    sessions: Vec<MarketSession>,
    overlap: Option<Overlap>,
    #[serde(default)]
    disclaimer: String,
}

#[derive(Clone, Debug, Deserialize)]
struct EconomicEvent {
    title: String,
    currency: String,
    country: String,
    event_time: String,
    importance: String,
    status: String,
    previous: Option<String>,
    forecast: Option<String>,
    actual: Option<String>,
    impact_direction: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct NewsResponse {
    provider: ProviderStatus,
    #[serde(default)]
    events: Vec<EconomicEvent>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    count: usize,
}

async fn get_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let response = Request::get(url)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if response.status() >= 400 {
        return Err(format!("HTTP {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

async fn put_json<T: Serialize, R: DeserializeOwned>(url: &str, body: &T) -> Result<R, String> {
    let response = Request::put(url)
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if response.status() >= 400 {
        return Err(format!("HTTP {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

async fn post_json<T: Serialize, R: DeserializeOwned>(url: &str, body: &T) -> Result<R, String> {
    let response = Request::post(url)
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if response.status() >= 400 {
        return Err(format!("HTTP {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

fn settings_from_dom(fallback: &Settings) -> Settings {
    let fallback_json = serde_json::to_string(fallback).unwrap_or_else(|_| "{}".to_string());
    let template = r#"(() => {
        const fb = __FALLBACK__;
        const inputs = {
            theme: document.getElementById('mp-theme'),
            refresh: document.getElementById('mp-refresh'),
            symbol: document.getElementById('mp-symbol'),
            timeframe: document.getElementById('mp-timeframe'),
            watchlist: document.getElementById('mp-watchlist'),
            rsi: document.getElementById('mp-weight-rsi'),
            macd: document.getElementById('mp-weight-macd'),
            ema: document.getElementById('mp-weight-ema'),
            momentum: document.getElementById('mp-weight-momentum'),
            ma_cross: document.getElementById('mp-weight-ma-cross'),
            adx: document.getElementById('mp-weight-adx'),
            importance: document.getElementById('mp-importance'),
            currency: document.getElementById('mp-news-currency'),
            auto: document.getElementById('mp-auto-refresh'),
        };
        const num = (element, fallback) => {
            const value = parseFloat(element?.value);
            return Number.isFinite(value) ? value : fallback;
        };
        const watchlist = (inputs.watchlist?.value || '')
            .split(',')
            .map((symbol) => symbol.trim())
            .filter((symbol) => symbol.length > 0);
        return JSON.stringify({
            theme: inputs.theme?.value || fb.theme,
            refresh_interval_secs: num(inputs.refresh, fb.refresh_interval_secs),
            selected_symbol: inputs.symbol?.value || fb.selected_symbol,
            selected_tf: inputs.timeframe?.value || fb.selected_tf,
            watchlist: watchlist.length ? watchlist : fb.watchlist,
            weights: {
                rsi: num(inputs.rsi, fb.weights.rsi),
                macd: num(inputs.macd, fb.weights.macd),
                ema: num(inputs.ema, fb.weights.ema),
                momentum: num(inputs.momentum, fb.weights.momentum),
                ma_cross: num(inputs.ma_cross, fb.weights.ma_cross),
                adx: num(inputs.adx, fb.weights.adx),
            },
            news_importance: inputs.importance?.value || fb.news_importance,
            news_currency: inputs.currency?.value || fb.news_currency || "",
            auto_refresh: inputs.auto?.checked ?? fb.auto_refresh,
        });
    })()"#;
    let script = template.replace("__FALLBACK__", &fallback_json);
    let parsed = js_sys::eval(&script)
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_else(|| "{}".to_string());
    serde_json::from_str::<Settings>(&parsed).unwrap_or_else(|_| fallback.clone())
}

fn decimals_for(symbol: &str) -> usize {
    if symbol.contains("JPY") {
        3
    } else if symbol.contains("XAU") || symbol == "GC=F" {
        2
    } else {
        5
    }
}

fn fmt_price(value: f64, symbol: &str) -> String {
    format!("{:.*}", decimals_for(symbol), value)
}

fn fmt_opt(value: Option<f64>, symbol: &str) -> String {
    value
        .map(|price| fmt_price(price, symbol))
        .unwrap_or_else(|| "n/a".to_string())
}

fn fmt_pct(value: f64) -> String {
    format!("{value:+.3}%")
}

fn fmt_ts(value: &str) -> String {
    DateTime::parse_from_rfc3339(value)
        .map(|time| time.with_timezone(&Utc).format("%d %b %Y %H:%M:%S UTC").to_string())
        .unwrap_or_else(|_| value.to_string())
}

fn fmt_clock(value: &str) -> String {
    DateTime::parse_from_rfc3339(value)
        .map(|time| time.with_timezone(&Utc).format("%H:%M:%S UTC").to_string())
        .unwrap_or_else(|_| value.to_string())
}

fn now_utc() -> DateTime<Utc> {
    DateTime::from_timestamp_millis(js_sys::Date::now() as i64).unwrap_or_else(Utc::now)
}

fn today_utc() -> String {
    now_utc().format("%a, %d %b %Y").to_string()
}

fn countdown(seconds: i64) -> String {
    if seconds <= 0 {
        return "now".to_string();
    }
    let minutes = seconds / 60;
    if minutes >= 60 {
        format!("in {}h {:02}m", minutes / 60, minutes % 60)
    } else {
        format!("in {minutes}m")
    }
}

fn event_countdown(target: &str, status: &str) -> String {
    if status.eq_ignore_ascii_case("released") {
        return "released".to_string();
    }
    let Ok(target) = DateTime::parse_from_rfc3339(target) else {
        return String::new();
    };
    let seconds = (target.with_timezone(&Utc) - now_utc()).num_seconds();
    countdown(seconds)
}

fn state_label(state: &str) -> &'static str {
    match state {
        "strong_bullish" => "Strong Bullish",
        "bullish" => "Bullish",
        "neutral" => "Neutral",
        "bearish" => "Bearish",
        "strong_bearish" => "Strong Bearish",
        _ => "No data",
    }
}

fn state_class(state: &str) -> &'static str {
    match state {
        "strong_bullish" | "bullish" => "up",
        "strong_bearish" | "bearish" => "down",
        _ => "flat",
    }
}

fn polarity_class(score: f64) -> &'static str {
    if score > 0.5 {
        "positive"
    } else if score < -0.5 {
        "negative"
    } else {
        ""
    }
}

fn polar(cx: f64, cy: f64, radius: f64, degrees: f64) -> (f64, f64) {
    let angle = degrees.to_radians();
    (cx + radius * angle.sin(), cy - radius * angle.cos())
}

fn arc_path(cx: f64, cy: f64, radius: f64, start: f64, end: f64) -> String {
    let (x1, y1) = polar(cx, cy, radius, start);
    let (x2, y2) = polar(cx, cy, radius, end);
    let sweep = end - start;
    let large = if sweep > 180.0 { 1 } else { 0 };
    format!(
        "M {x1:.2} {y1:.2} A {radius:.2} {radius:.2} 0 {large} 1 {x2:.2} {y2:.2}"
    )
}

#[component]
fn Gauge(score: f64, bullish: f64, bearish: f64, state: String, available: bool) -> impl IntoView {
    let score = if available {
        score.clamp(-100.0, 100.0)
    } else {
        0.0
    };
    let start = 135.0_f64;
    let end = 405.0_f64;
    let score_angle = start + (score + 100.0) / 200.0 * (end - start);
    let green_end = score_angle;
    let (needle_x, needle_y) = polar(100.0, 100.0, 60.0, score_angle);
    let label = if available {
        state_label(&state).to_string()
    } else {
        "NO DATA".to_string()
    };
    let score_text = if available {
        format!("{score:.0}")
    } else {
        "—".to_string()
    };
    let _ = (bullish, bearish);
    view! {
        <div class="gauge-wrap">
            <svg
                viewBox="0 0 200 200"
                class="gauge"
                role="img"
                aria-label=format!("Technical sentiment score {score:.0} out of 100")
            >
                <path
                    d={arc_path(100.0, 100.0, 76.0, start, end)}
                    fill="none"
                    stroke="var(--gauge-track)"
                    stroke-width="15"
                    stroke-linecap="round"
                />
                <path
                    d={arc_path(100.0, 100.0, 76.0, start, green_end)}
                    fill="none"
                    stroke={if available { "var(--green)" } else { "var(--muted-2)" }}
                    stroke-width="15"
                    stroke-linecap="round"
                    opacity="0.95"
                />
                <path
                    d={arc_path(100.0, 100.0, 76.0, green_end, end)}
                    fill="none"
                    stroke={if available { "var(--red)" } else { "var(--muted-2)" }}
                    stroke-width="15"
                    stroke-linecap="round"
                    opacity="0.95"
                />
                <line
                    x1="100"
                    y1="100"
                    x2={needle_x}
                    y2={needle_y}
                    stroke={if available { "var(--text)" } else { "var(--muted-2)" }}
                    stroke-width="3"
                    stroke-linecap="round"
                />
                <circle cx="100" cy="100" r="7" fill="var(--panel)" stroke="var(--text)" stroke-width="2" />
                <text x="100" y="110" text-anchor="middle" class="gauge-score">{score_text}</text>
                <text x="100" y="128" text-anchor="middle" class="gauge-state">{label}</text>
            </svg>
        </div>
    }
}

#[component]
fn InstrumentCard(
    quote: Quote,
    sentiment: Option<Sentiment>,
    selected: bool,
    on_select: Callback<String>,
) -> impl IntoView {
    let valid = sentiment
        .as_ref()
        .map(|item| item.sufficient && item.error.is_none())
        .unwrap_or(false);
    let (score, bullish, bearish, state) = sentiment
        .as_ref()
        .filter(|_| valid)
        .map(|item| (item.score, item.bullish_pct, item.bearish_pct, item.state.clone()))
        .unwrap_or((0.0, 50.0, 50.0, "neutral".to_string()));
    let change_class = if quote.change_pct > 0.0005 {
        "up"
    } else if quote.change_pct < -0.0005 {
        "down"
    } else {
        "flat"
    };
    let asset_class = if quote.asset_class.contains("gold") { "GOLD" } else { "FX" };
    let mini_text = format!("B {bullish:.0}% / S {bearish:.0}%");
    let card_class = if selected { "card selected" } else { "card" };
    let note = quote.note.clone();
    view! {
        <article class=card_class on:click=move |_| on_select.run(quote.symbol.clone())>
            <div class="card-top">
                <span class="symbol">{quote.symbol.clone()}</span>
                <span class=format!("asset {}", asset_class.to_lowercase())>{asset_class}</span>
            </div>
            <div class="price-row">
                <span class="price">{fmt_price(quote.price, &quote.symbol)}</span>
                <span class=format!("change {}", change_class)>{fmt_pct(quote.change_pct)}</span>
            </div>
            <div class="quote-meta">
                Bid {fmt_opt(quote.bid, &quote.symbol)}- Ask {fmt_opt(quote.ask, &quote.symbol)}- Spread {fmt_opt(quote.spread, &quote.symbol)}
            </div>
            <div class="card-lower">
                <Gauge score bullish bearish state=state.clone() available=valid />
                <div class="gauge-readout">
                    <div class=state>{state_label(&state)}</div>
                    <div class="mini">{mini_text}</div>
                    <div class="tf">H1- {if quote.stale { "STALE" } else { "LIVE" }}</div>
                </div>
            </div>
            <div class="updated">Updated {fmt_ts(&quote.updated_at)}</div>
            {note.map(|note| view! { <div class="tiny muted" style="margin-top:3px">{note}</div> })}
        </article>
    }
}

#[component]
fn SessionPanel(response: SessionResponse) -> impl IntoView {
    let overlap_active = response.overlap.as_ref().map(|item| item.active).unwrap_or(false);
    let overlap_text = response.overlap.as_ref().map(|item| {
        format!(
            "London/New York overlap: {} – {} UTC",
            item.start,
            item.end
        )
    }).unwrap_or_else(|| "No London/New York overlap now".to_string());
    view! {
        <div>
            <div class="sessions">
                {response.sessions.iter().map(|session| view! {
                    <div class="session-card">
                        <div class="session-head">
                            <span class="session-name">{session.name.clone()}</span>
                            <span class="session-country">{session.country.clone()}</span>
                        </div>
                        <div class="session-time">{session.local_time.clone()}</div>
                        <div>
                            <span class=format!("session-status {}", if session.is_open { "status-open" } else { "status-closed" })>
                                {if session.is_open { "OPEN" } else { "CLOSED" }}
                            </span>
                            <span class="session-countdown">{countdown(session.seconds_to_transition)}</span>
                        </div>
                        <div class="progress">
                            <span style=format!("width:{:.1}%", session.progress.clamp(0.0, 100.0))></span>
                        </div>
                        <div class="tiny muted" style="margin-top:3px">
                            {session.session_start.clone()} -> {session.session_end.clone()}
                        </div>
                    </div>
                }).collect::<Vec<_>>()}
            </div>
            <div class=format!("overlap {}", if overlap_active { "active" } else { "" })>{overlap_text}</div>
        </div>
    }
}

#[component]
fn DetailPanel(
    quote: Quote,
    detail: Option<Sentiment>,
    summary: Vec<Sentiment>,
    selected_tf: String,
    on_tf: Callback<String>,
) -> impl IntoView {
    let valid = detail
        .as_ref()
        .map(|item| item.sufficient && item.error.is_none())
        .unwrap_or(false);
    let (score, bullish, bearish, state) = detail
        .as_ref()
        .filter(|_| valid)
        .map(|item| (item.score, item.bullish_pct, item.bearish_pct, item.state.clone()))
        .unwrap_or((0.0, 50.0, 50.0, "neutral".to_string()));
    let change_class = if quote.change_pct > 0.0005 {
        "up"
    } else if quote.change_pct < -0.0005 {
        "down"
    } else {
        "flat"
    };
    let asset_class = if quote.asset_class.contains("gold") { "GOLD" } else { "FX" };
    let error = detail.as_ref().and_then(|item| item.error.clone());
    let note = quote.note.clone();
    let timeframes = ["M5", "M15", "M30", "H1", "H4", "D1"];
    let buttons = timeframes.map(|timeframe| {
        let active = timeframe == selected_tf;
        let class = if active { "tf-bar button active" } else { "tf-bar button" };
        view! {
            <button class=class on:click=move |_| on_tf.run(timeframe.to_string())>{timeframe}</button>
        }
    });
    let indicators = detail.as_ref().map(|item| {
        let value = |key: &str| item.indicators.get(key).and_then(Value::as_f64);
        view! {
            <div class="kv"><span class="k">RSI (14)</span><span class="v">{value("rsi").map(|v| v.round() as i64).map(|v| v.to_string()).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">MACD line</span><span class="v">{value("macd_line").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">MACD signal</span><span class="v">{value("macd_signal").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">MACD histogram</span><span class="v">{value("macd_hist").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">EMA 20</span><span class="v">{value("ema20").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">EMA 50</span><span class="v">{value("ema50").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">EMA 200</span><span class="v">{value("ema200").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">ADX (14)</span><span class="v">{value("adx").map(|v| v.round() as i64).map(|v| v.to_string()).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">Momentum (10)</span><span class="v">{value("momentum").map(|v| format!("{v:.5}")).unwrap_or_else(|| "n/a".into())}</span></div>
            <div class="kv"><span class="k">EMA gap</span><span class="v">{value("ema_gap_pct").map(|v| format!("{v:+.4}%")).unwrap_or_else(|| "n/a".into())}</span></div>
        }
    });
    let components = detail.as_ref().map(|item| item.components.clone());
    let selected_tf_key = selected_tf.clone();
    let on_tf_key = on_tf.clone();
    let summary_rows = summary.clone();
    let warnings = detail.as_ref().map(|item| item.warnings.clone()).unwrap_or_default();
    view! {
        <aside class="panel detail-panel">
            <div class="detail-head">
                <div class="detail-title">
                    <div>
                        <h2>{quote.symbol.clone()}</h2>
                        <div class="name">{quote.name.clone()}- {asset_class}</div>
                    </div>
                    <span class="tiny muted">{selected_tf}</span>
                </div>
                <div class="detail-price">
                    <span class="big">{fmt_price(quote.price, &quote.symbol)}</span>
                    <span class=format!("change {}", change_class)>{fmt_pct(quote.change_pct)}</span>
                    <span class="detail-meta">{fmt_pct(quote.change)}- {fmt_opt(quote.previous_close, &quote.symbol)} prev</span>
                </div>
                <div class="tf-bar">{buttons}</div>
            </div>
            <div class="detail-body">
                <div class="gauge-large">
                    <Gauge score bullish bearish state=state.clone() available=valid />
                </div>
                <div class="detail-cols">
                    <div class="mini-panel">
                        <h4>Price structure</h4>
                        <div class="kv"><span class="k">Bid</span><span class="v">{fmt_opt(quote.bid, &quote.symbol)}</span></div>
                        <div class="kv"><span class="k">Ask</span><span class="v">{fmt_opt(quote.ask, &quote.symbol)}</span></div>
                        <div class="kv"><span class="k">Spread</span><span class="v">{fmt_opt(quote.spread, &quote.symbol)}</span></div>
                        <div class="kv"><span class="k">Source</span><span class="v">{quote.source.clone()}</span></div>
                        <div class="kv"><span class="k">Status</span><span class="v">{if quote.stale { "STALE" } else if quote.delayed { "DELAYED" } else { "LIVE" }}</span></div>
                        <div class="kv"><span class="k">Updated</span><span class="v">{fmt_ts(&quote.updated_at)}</span></div>
                        {note.map(|note| view! { <div class="tiny muted" style="margin-top:5px">{note}</div> })}
                    </div>
                    <div class="mini-panel">
                        <h4>Indicators</h4>
                        {indicators}
                    </div>
                </div>
                <div class="mini-panel" style="margin-top:8px">
                    <h4>Weighted components</h4>
                    <div class="component-list">
                        <For each=move || components.clone().unwrap_or_default() key=|component| component.id.clone() children=|component| view! {
                            <div class="component">
                                <span>{component.label.clone()}</span>
                                <span class="muted">{format!("{:.0}", component.score)}- w {format!("{:.2}", component.weight)}</span>
                                <div class="bar"><span class=polarity_class(component.score) style=format!("width:{:.1}%", ((component.score + 100.0) / 2.0).clamp(0.0, 100.0))></span></div>
                            </div>
                        } />
                    </div>
                    <div class="warnings">{warnings.join(" ")}</div>
                </div>
                <div class="mini-panel" style="margin-top:8px">
                    <h4>Multi-timeframe summary</h4>
                    <div class="summary-list">
                        <For each=move || summary_rows.clone() key=|item| item.timeframe.clone() children=move |item| view! {
                            <button
                                class=if item.timeframe == selected_tf_key { "summary-row active" } else { "summary-row" }
                                on:click=move |_| on_tf_key.run(item.timeframe.clone())
                            >
                                <span>{item.timeframe.clone()}</span>
                                <span class="summary-bar">
                                    <span style=format!("width:{:.1}%", ((item.score + 100.0) / 2.0).clamp(0.0, 100.0))></span>
                                </span>
                                <span class="muted">{format!("{:.0}", item.score)}</span>
                            </button>
                        } />
                    </div>
                </div>
                <p class="disclaimer">
                    Technical Sentiment combines RSI, MACD, EMAs, ADX, momentum and MA crossover into a
                    -100..+100 score. It is not the probability that a trade will win. ADX measures trend
                    strength and modulates confidence; it does not vote direction.
                </p>
                {error.map(|error| view! { <div class="warnings">{error}</div> })}
            </div>
        </aside>
    }
}

fn today_date() -> String {
    today_utc()
}

#[component]
fn App() -> impl IntoView {
    let (quotes, set_quotes) = create_signal(Vec::<Quote>::new());
    let (sentiments, set_sentiments) = create_signal(Vec::<Sentiment>::new());
    let (provider, set_provider) = create_signal(ProviderStatus {
        name: "Loading".to_string(),
        available: false,
        message: "Waiting for market data".to_string(),
        last_success: None,
    });
    let (sessions, set_sessions) = create_signal(SessionResponse {
        generated_at: String::new(),
        sessions: Vec::new(),
        overlap: None,
        disclaimer: String::new(),
    });
    let (news, set_news) = create_signal(NewsResponse {
        provider: ProviderStatus {
            name: "Loading".to_string(),
            available: false,
            message: "Waiting for news provider".to_string(),
            last_success: None,
        },
        events: Vec::new(),
        error: None,
        count: 0,
    });
    let (settings, set_settings) = create_signal(Settings {
        theme: "dark".to_string(),
        refresh_interval_secs: 20,
        selected_symbol: "EUR/USD".to_string(),
        selected_tf: "H1".to_string(),
        watchlist: vec![
            "XAU/USD".to_string(),
            "EUR/USD".to_string(),
            "GBP/USD".to_string(),
            "USD/JPY".to_string(),
            "USD/CHF".to_string(),
            "USD/CAD".to_string(),
            "AUD/USD".to_string(),
        ],
        weights: Weights {
            rsi: 0.25,
            macd: 0.20,
            ema: 0.20,
            momentum: 0.15,
            ma_cross: 0.10,
            adx: 1.0,
        },
        news_importance: "high".to_string(),
        news_currency: String::new(),
        auto_refresh: true,
    });
    let (draft, set_draft) = create_signal(settings.get_untracked());
    let (selected_symbol, set_selected_symbol) = create_signal(settings.get_untracked().selected_symbol.clone());
    let (selected_tf, set_selected_tf) = create_signal(settings.get_untracked().selected_tf.clone());
    let (detail, set_detail) = create_signal(Option::<Sentiment>::None);
    let (summary, set_summary) = create_signal(Vec::<Sentiment>::new());
    let (detail_error, set_detail_error) = create_signal(String::new());
    let (market_error, set_market_error) = create_signal(String::new());
    let (session_error, set_session_error) = create_signal(String::new());
    let (connected, set_connected) = create_signal(false);
    let (last_update, set_last_update) = create_signal(String::new());
    let (show_settings, set_show_settings) = create_signal(false);
    let (news_importance, set_news_importance) = create_signal(settings.get_untracked().news_importance.clone());
    let (news_currency, set_news_currency) = create_signal(settings.get_untracked().news_currency.clone());
    let (form_error, set_form_error) = create_signal(String::new());
    let interval_slot = Rc::new(RefCell::new(None::<Interval>));
    let quotes_for_cards = quotes.clone();
    let sentiments_for_cards = sentiments.clone();
    let selected_symbol_for_cards = selected_symbol.clone();
    let draft_for_settings = draft.clone();
    let set_draft_for_settings = set_draft.clone();

    let load_settings = {
        let set_settings = set_settings.clone();
        let set_draft = set_draft.clone();
        let set_selected_symbol = set_selected_symbol.clone();
        let set_selected_tf = set_selected_tf.clone();
        let set_news_importance = set_news_importance.clone();
        let set_news_currency = set_news_currency.clone();
        move || {
            spawn_local(async move {
                if let Ok(saved) = get_json::<Settings>("/api/settings").await {
                    set_settings.set(saved.clone());
                    set_draft.set(saved.clone());
                    set_selected_symbol.set(saved.selected_symbol.clone());
                    set_selected_tf.set(saved.selected_tf.clone());
                    set_news_importance.set(saved.news_importance.clone());
                    set_news_currency.set(saved.news_currency.clone());
                }
            });
        }
    };

    let refresh = {
        let set_quotes = set_quotes.clone();
        let set_sentiments = set_sentiments.clone();
        let set_provider = set_provider.clone();
        let set_connected = set_connected.clone();
        let set_last_update = set_last_update.clone();
        let set_market_error = set_market_error.clone();
        let set_detail = set_detail.clone();
        let set_selected_symbol = set_selected_symbol.clone();
        let set_selected_tf = set_selected_tf.clone();
        move || {
            let (set_quotes, set_sentiments, set_provider, set_connected, set_last_update) =
                (set_quotes.clone(), set_sentiments.clone(), set_provider.clone(), set_connected.clone(), set_last_update.clone());
            let (set_market_error, set_detail, set_selected_symbol, set_selected_tf) =
                (set_market_error.clone(), set_detail.clone(), set_selected_symbol.clone(), set_selected_tf.clone());
            spawn_local(async move {
                match get_json::<MarketSnapshot>("/api/market").await {
                    Ok(snapshot) => {
                        set_quotes.set(snapshot.quotes.clone());
                        set_sentiments.set(snapshot.sentiments.clone());
                        set_provider.set(snapshot.provider.clone());
                        set_connected.set(true);
                        set_last_update.set(snapshot.generated_at.clone());
                        set_market_error.set(String::new());
                        if snapshot.quotes.is_empty() {
                            set_market_error.set("Market data returned no instruments".to_string());
                        }
                        if selected_tf.get() == "H1" {
                            if let Some(item) = snapshot
                                .sentiments
                                .iter()
                                .find(|item| item.symbol == selected_symbol.get())
                            {
                                set_detail.set(Some(item.clone()));
                            }
                        }
                    }
                    Err(error) => {
                        set_connected.set(false);
                        set_market_error.set(error);
                    }
                }
            });
        }
    };

    let load_sessions = {
        let set_sessions = set_sessions.clone();
        let set_session_error = set_session_error.clone();
        move || {
            spawn_local(async move {
                match get_json::<SessionResponse>("/api/sessions").await {
                    Ok(response) => set_sessions.set(response),
                    Err(error) => set_session_error.set(error),
                }
            });
        }
    };

    let load_news = {
        let set_news = set_news.clone();
        move || {
            let importance = news_importance.get();
            let currency = news_currency.get();
            spawn_local(async move {
                let url = format!(
                    "/api/news?importance={}&currency={}&limit=5",
                    importance, currency
                );
                match get_json::<NewsResponse>(&url).await {
                    Ok(response) => set_news.set(response),
                    Err(error) => set_news.update(|news| {
                        news.error = Some(error.clone());
                        news.count = 0;
                    }),
                }
            });
        }
    };

    let load_detail = {
        let set_detail = set_detail.clone();
        let set_detail_error = set_detail_error.clone();
        move || {
            let symbol = selected_symbol.get();
            let timeframe = selected_tf.get();
            spawn_local(async move {
                let url = format!("/api/sentiment?symbol={symbol}&tf={timeframe}");
                match get_json::<Sentiment>(&url).await {
                    Ok(value) => {
                        set_detail.set(Some(value));
                        set_detail_error.set(String::new());
                    }
                    Err(error) => {
                        set_detail.set(None);
                        set_detail_error.set(error);
                    }
                }
            });
        }
    };

    let load_summary = {
        let set_summary = set_summary.clone();
        move || {
            let symbol = selected_symbol.get();
            spawn_local(async move {
                let url = format!("/api/sentiment/summary?symbol={symbol}");
                match get_json::<SentimentSummary>(&url).await {
                    Ok(response) => set_summary.set(response.timeframes),
                    Err(_) => set_summary.set(Vec::new()),
                }
            });
        }
    };

    let on_select_symbol = Callback::new(move |symbol: String| {
        set_selected_symbol.set(symbol.clone());
        load_detail();
        load_summary();
    });
    let on_select_for_cards = on_select_symbol.clone();

    let on_select_tf = Callback::new(move |timeframe: String| {
        set_selected_tf.set(timeframe.clone());
        load_detail();
    });

    let open_settings = Callback::new(move |(): ()| {
        set_draft.set(settings.get_untracked());
        set_show_settings.set(true);
        let _ = js_sys::eval(r#"setTimeout(() => {
            fetch('/api/settings').then(r => r.json()).then(fb => {
                const set = (id, value) => {
                    const element = document.getElementById(id);
                    if (element) element.value = value;
                };
                set('mp-refresh', fb.refresh_interval_secs);
                set('mp-watchlist', fb.watchlist.join(', '));
                set('mp-weight-rsi', fb.weights.rsi);
                set('mp-weight-macd', fb.weights.macd);
                set('mp-weight-ema', fb.weights.ema);
                set('mp-weight-momentum', fb.weights.momentum);
                set('mp-weight-ma-cross', fb.weights.ma_cross);
                set('mp-weight-adx', fb.weights.adx);
                set('mp-news-currency', fb.news_currency || '');
                const auto = document.getElementById('mp-auto-refresh');
                if (auto) auto.checked = fb.auto_refresh;
            }).catch(() => {});
        }, 800);"#);
    });

    create_effect(move |_| {
        load_settings();
        refresh();
        load_sessions();
        load_news();
        load_detail();
        load_summary();
    });

    create_effect(move |_| {
        let theme = settings.get().theme.clone();
        let json = serde_json::to_string(&theme).unwrap_or_else(|_| "\"dark\"".to_string());
        let _ = js_sys::eval(&format!("document.body.dataset.theme = {json};"));
    });

    create_effect(move |_| {
        let interval_seconds = settings.get().refresh_interval_secs.clamp(5, 300);
        let refresh = refresh.clone();
        let slot = interval_slot.clone();
        if let Some(old) = slot.borrow_mut().take() {
            drop(old);
        }
        let interval = Interval::new((interval_seconds * 1000) as u32, move || refresh());
        *slot.borrow_mut() = Some(interval);
    });

    let news_view = {
        let load_news = load_news.clone();
        move || {
            let response = news.get();
            let importance = news_importance.get();
            let currency = news_currency.get();
            let filter = |value: &str| {
                let label = value.to_string();
                let label_text = label.clone();
                let active = label == *importance;
                let class = if active { "news-tools button active" } else { "news-tools button" };
                let load_news = load_news.clone();
                view! {
                    <button class=class on:click=move |_| {
                        set_news_importance.set(label.clone());
                        load_news();
                    }>{label_text}</button>
                }
            };
            let currency_select = view! {
                <select class="news-tools button" on:change=move |event| {
                    set_news_currency.set(event_target_value(&event));
                    load_news();
                }>
                    <option value="" selected={currency.is_empty()}>All currencies</option>
                    <option>USD</option>
                    <option>EUR</option>
                    <option>GBP</option>
                    <option>JPY</option>
                    <option>CHF</option>
                    <option>CAD</option>
                    <option>AUD</option>
                </select>
            };
            let content: AnyView = if response.events.is_empty() {
                            view! {
                                <div class="empty-news">
                                    <div class="big">No economic events returned</div>
                                    <div>{response.provider.message.clone()}</div>
                                    {response.error.as_ref().map(|error| view! { <div class="warn">{error.clone()}</div> })}
                                    <div class="warn">No events are fabricated when the calendar provider is unavailable.</div>
                                </div>
                            }.into_any()
                        } else {
                            view! {
                                <div class="news-grid">
                                                        <For each=move || response.events.clone() key=|event| format!("{}|{}", event.event_time, event.title) children=|event| view! {
                                                            <article class=format!("news-card {}", event.importance)>
                                                                <div class="news-title">{event.title.clone()}</div>
                                                                <div class="news-meta">
                                                                    {event.currency.clone()}- {event.country.clone()}- {fmt_ts(&event.event_time)}
                                                                    - <b>{event.importance.to_uppercase()}</b>- {event.status.clone()}
                                                                </div>
                                                                <div class="news-values">
                                                                    <span>Prev <b>{event.previous.clone().unwrap_or_else(|| "n/a".into())}</b></span>
                                                                    <span>Forecast <b>{event.forecast.clone().unwrap_or_else(|| "n/a".into())}</b></span>
                                                                    <span>Actual <b>{event.actual.clone().unwrap_or_else(|| "n/a".into())}</b></span>
                                                                    <span>{event_countdown(&event.event_time, &event.status)}</span>
                                                                    {event.impact_direction.as_ref().map(|direction| view! { <span>Direction <b>{direction.clone()}</b></span> })}
                                                                </div>
                                                            </article>
                                                        } />
                                                    </div>
                            }.into_any()
                        };
            view! {
                <section class="panel news-panel">
                    <div class="section-head">
                        <h2>Economic News Intelligence</h2>
                        <div class="news-tools">
                            {filter("high")}
                            {filter("medium")}
                            {filter("low")}
                            {currency_select}
                        </div>
                    </div>
                    {content}
                </section>
            }
        }
    };

    move || {
        let selected_quote = {
            let quotes = quotes.get();
            quotes.iter().find(|quote| quote.symbol == selected_symbol.get()).cloned()
        };

        let save_settings = Callback::new(move |(): ()| {
            let payload = settings_from_dom(&settings.get_untracked());
            spawn_local(async move {
                match put_json::<Settings, Settings>("/api/settings", &payload).await {
                    Ok(saved) => {
                        set_settings.set(saved.clone());
                        set_draft.set(saved.clone());
                        set_selected_symbol.set(saved.selected_symbol.clone());
                        set_selected_tf.set(saved.selected_tf.clone());
                        set_news_importance.set(saved.news_importance.clone());
                        set_news_currency.set(saved.news_currency.clone());
                        set_show_settings.set(false);
                        set_form_error.set(String::new());
                        refresh();
                        load_sessions();
                        load_news();
                        load_detail();
                        load_summary();
                    }
                    Err(error) => set_form_error.set(error),
                }
            });
        });

        view! {
        <div class="app" data-theme={settings.get().theme.clone()}>
            <header class="topbar">
                <div class="brand">
                    <div class="logo">MP</div>
                    <div>
                        <h1>MarketPulse</h1>
                        <p>Forex & Gold Intelligence</p>
                    </div>
                </div>
                <div class="top-center">
                    <div class="date">{today_date()}</div>
                    <div class="conn">
                        <span class=if connected.get() { "dot live" } else { "dot offline" }></span>
                        {if connected.get() { "Live feed" } else { "Provider unavailable / stale" }}
                    </div>
                </div>
                <div>
                    <SessionPanel response=sessions.get() />
                </div>
            </header>
            <div class="statusbar">
                <span class=format!("pill {}", if provider.get().available { "good" } else { "bad" })>
                    {provider.get().name.clone()}
                </span>
                <span class="strong">Last sync {if last_update.get().is_empty() { "—".to_string() } else { fmt_ts(&last_update.get()) }}</span>
                <span class=format!("pill {}", if market_error.get().is_empty() { "" } else { "bad" })>
                    {if market_error.get().is_empty() { "Market feed OK".to_string() } else { market_error.get().clone() }}
                </span>
                <span class=format!("pill {}", if session_error.get().is_empty() { "" } else { "bad" })>
                    {if session_error.get().is_empty() { "Sessions OK".to_string() } else { session_error.get().clone() }}
                </span>
                <span class="spacer"></span>
                <span class="tiny">Refresh {settings.get().refresh_interval_secs}s- {if settings.get().auto_refresh { "auto" } else { "manual" }}</span>
                <button on:click=move |_| refresh()>Refresh now</button>
                <button class="ghost" on:click=move |_| open_settings.run(())>Settings</button>
            </div>
            <main class="main">
                <section class="panel">
                    <div class="section-head">
                        <h2>Market Watchlist</h2>
                        <span class="sub">Bid/ask where published- mid price otherwise- H1 sentiment</span>
                    </div>
                    {if quotes.get().is_empty() {
                        view! { <div class="loading">Loading market data...</div> }.into_any()
                    } else {
                        view! {
                            <div class="cards">
                                <For each=move || {
                                    let watchlist = settings.get().watchlist.clone();
                                    quotes_for_cards
                                        .get()
                                        .iter()
                                        .filter(|quote| watchlist.is_empty() || watchlist.contains(&quote.symbol))
                                        .cloned()
                                        .collect::<Vec<_>>()
                                } key=|quote| quote.symbol.clone() children=move |quote| view! {
                                    <InstrumentCard
                                        quote=quote.clone()
                                        sentiment=sentiments_for_cards.get().iter().find(|item| item.symbol == quote.symbol).cloned()
                                        selected=selected_symbol_for_cards.get() == quote.symbol
                                        on_select=on_select_for_cards
                                    />
                                } />
                            </div>
                        }.into_any()
                    }}
                </section>
                {match selected_quote {
                    Some(quote) => view! {
                                            <DetailPanel
                                                quote=quote
                                                detail=detail.get()
                                                summary=summary.get()
                                                selected_tf=selected_tf.get()
                                                on_tf=on_select_tf
                                            />
                                        }.into_any(),
                                        None => view! { <aside class="panel detail-panel"><div class="loading">Select an instrument</div></aside> }.into_any(),
                }}
            </main>
            {news_view}
            <div class="footer">
                MarketPulse- local dashboard- market data via a replaceable provider- news provider status is never fabricated.
            </div>
            {show_settings.get().then(|| view! {
                <div class="modal-backdrop" role="dialog" aria-modal="true">
                    <div class="modal">
                        <h3>Settings</h3>
                        <div class="modal-grid">
                            <label class="field">Theme
                                <select id="mp-theme" on:change=move |event| {
                                    let mut value = draft.get_untracked();
                                    value.theme = event_target_value(&event);
                                    set_draft.set(value);
                                }>
                                    <option value="dark" selected={settings.get().theme == "dark"}>Dark</option>
                                    <option value="light" selected={settings.get().theme == "light"}>Light</option>
                                </select>
                            </label>
                            <label class="field">Refresh seconds
                                <input id="mp-refresh" type="number" min="5" max="300" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<u64>() {
                                        value.refresh_interval_secs = parsed;
                                    }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">Selected instrument
                                <select id="mp-symbol" on:change=move |event| {
                                    let mut value = draft.get_untracked();
                                    value.selected_symbol = event_target_value(&event);
                                    set_draft.set(value);
                                }>
                                    {settings.get().watchlist.iter().map(|symbol| view! {
                                        <option value=symbol.clone() selected={symbol == &settings.get().selected_symbol}>{symbol.clone()}</option>
                                    }).collect::<Vec<_>>()}
                                </select>
                            </label>
                            <label class="field">Selected timeframe
                                <select id="mp-timeframe" on:change=move |event| {
                                    let mut value = draft.get_untracked();
                                    value.selected_tf = event_target_value(&event);
                                    set_draft.set(value);
                                }>
                                    <option value="M5" selected={settings.get().selected_tf == "M5"}>M5</option>
                                    <option value="M15" selected={settings.get().selected_tf == "M15"}>M15</option>
                                    <option value="M30" selected={settings.get().selected_tf == "M30"}>M30</option>
                                    <option value="H1" selected={settings.get().selected_tf == "H1"}>H1</option>
                                    <option value="H4" selected={settings.get().selected_tf == "H4"}>H4</option>
                                    <option value="D1" selected={settings.get().selected_tf == "D1"}>D1</option>
                                </select>
                            </label>
                            <label class="field">Watchlist symbols
                                <input id="mp-watchlist" type="text" placeholder="XAU/USD, EUR/USD, GBP/USD, ..." on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    value.watchlist = event_target_value(&event)
                                        .split(',')
                                        .map(|item| item.trim().to_string())
                                        .filter(|item| !item.is_empty())
                                        .collect();
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">RSI weight
                                <input id="mp-weight-rsi" type="number" step="0.01" min="0" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<f64>() { value.weights.rsi = parsed; }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">MACD weight
                                <input id="mp-weight-macd" type="number" step="0.01" min="0" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<f64>() { value.weights.macd = parsed; }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">EMA weight
                                <input id="mp-weight-ema" type="number" step="0.01" min="0" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<f64>() { value.weights.ema = parsed; }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">Momentum weight
                                <input id="mp-weight-momentum" type="number" step="0.01" min="0" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<f64>() { value.weights.momentum = parsed; }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">MA cross weight
                                <input id="mp-weight-ma-cross" type="number" step="0.01" min="0" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<f64>() { value.weights.ma_cross = parsed; }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">ADX confidence
                                <input id="mp-weight-adx" type="number" step="0.1" min="0" max="1" on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    if let Ok(parsed) = event_target_value(&event).parse::<f64>() { value.weights.adx = parsed; }
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="field">News importance
                                <select id="mp-importance" on:change=move |event| {
                                    let mut value = draft.get_untracked();
                                    value.news_importance = event_target_value(&event);
                                    set_draft.set(value);
                                }>
                                    <option value="high" selected={settings.get().news_importance == "high"}>High</option>
                                    <option value="medium" selected={settings.get().news_importance == "medium"}>Medium</option>
                                    <option value="low" selected={settings.get().news_importance == "low"}>Low</option>
                                </select>
                            </label>
                            <label class="field">News currency
                                <input id="mp-news-currency" type="text" placeholder="All / USD / EUR..." on:input=move |event| {
                                    let mut value = draft.get_untracked();
                                    value.news_currency = event_target_value(&event);
                                    set_draft.set(value);
                                } />
                            </label>
                            <label class="checks">
                                <input id="mp-auto-refresh" type="checkbox"
                                    on:change=move |event| {
                                        let mut value = draft.get_untracked();
                                        value.auto_refresh = event_target_checked(&event);
                                        set_draft.set(value);
                                    } />
                                Automatic refresh
                            </label>
                        </div>
                        <div class="warnings">{form_error.get()}</div>
                        <div class="modal-actions">
                            <button class="ghost" on:click=move |_| set_show_settings.set(false)>Cancel</button>
                            <button class="primary" on:click=move |_| save_settings.run(())>Save settings</button>
                        </div>
                    </div>
                </div>
            })}
        </div>
        }
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App)
}