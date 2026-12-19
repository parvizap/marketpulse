//! Market-session clocks using IANA time zones (chrono-tz), so daylight saving
//! transitions are handled by the timezone database rather than fixed offsets.

use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

#[derive(Clone, Debug)]
pub struct SessionDef {
    pub key: &'static str,
    pub name: &'static str,
    pub country: &'static str,
    pub tz: Tz,
    pub open: NaiveTime,
    pub close: NaiveTime,
    pub note: &'static str,
}

pub fn london_def() -> SessionDef {
    SessionDef {
        key: "london",
        name: "London",
        country: "United Kingdom",
        tz: Tz::Europe__London,
        open: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
        close: NaiveTime::from_hms_opt(17, 0, 0).unwrap(),
        note: "FX liquidity session 08:00–17:00 London time; the London Stock Exchange trades 08:00–16:30.",
    }
}

pub fn new_york_def() -> SessionDef {
    SessionDef {
        key: "new_york",
        name: "New York",
        country: "United States",
        tz: Tz::America__New_York,
        open: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
        close: NaiveTime::from_hms_opt(17, 0, 0).unwrap(),
        note: "FX liquidity session 08:00–17:00 New York time; the US equity cash session is 09:30–16:00.",
    }
}

pub fn tokyo_def() -> SessionDef {
    SessionDef {
        key: "tokyo",
        name: "Tokyo",
        country: "Japan",
        tz: Tz::Asia__Tokyo,
        open: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
        close: NaiveTime::from_hms_opt(15, 0, 0).unwrap(),
        note: "FX liquidity session 09:00–15:00 Japan time; Tokyo Stock Exchange hours are separate.",
    }
}

fn local_at(tz: Tz, date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let mut candidate = time;
    for _ in 0..3 {
        match tz.with_ymd_and_hms(
            date.year(),
            date.month(),
            date.day(),
            candidate.hour(),
            candidate.minute(),
            candidate.second(),
        ) {
            LocalResult::Single(datetime) => return datetime.with_timezone(&Utc),
            LocalResult::Ambiguous(first, _) => return first.with_timezone(&Utc),
            LocalResult::None => candidate = candidate + Duration::hours(1),
        }
    }
    panic!("could not resolve local session time for {date} {time:?} in {tz:?}");
}

/// Today's (or a given date's) session window in UTC.
pub fn session_window(def: &SessionDef, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    (
        local_at(def.tz, date, def.open),
        local_at(def.tz, date, def.close),
    )
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct MarketSession {
    pub key: String,
    pub name: String,
    pub country: String,
    pub timezone: String,
    pub local_time: String,
    pub open_local: String,
    pub close_local: String,
    pub is_open: bool,
    pub status: String,
    pub session_start: DateTime<Utc>,
    pub session_end: DateTime<Utc>,
    pub next_transition: DateTime<Utc>,
    pub next_transition_local: String,
    pub seconds_to_transition: i64,
    pub progress: f64,
    pub note: String,
}

impl MarketSession {
    pub fn status_label(&self) -> &'static str {
        if self.is_open {
            "OPEN"
        } else {
            "CLOSED"
        }
    }
}

pub fn session_snapshot(def: &SessionDef, now: DateTime<Utc>) -> MarketSession {
    let local_now = now.with_timezone(&def.tz);
    let today = local_now.date_naive();
    let (open, close) = session_window(def, today);
    let (_start, _end, is_open, next, progress) = if now < open {
        (open, close, false, open, 0.0)
    } else if now >= close {
        let tomorrow = today
            .succ_opt()
            .expect("valid date");
        let (tomorrow_open, _) = session_window(def, tomorrow);
        (open, close, false, tomorrow_open, 1.0)
    } else {
        let fraction = (now - open).num_seconds() as f64 / (close - open).num_seconds() as f64;
        (open, close, true, close, fraction.clamp(0.0, 1.0))
    };

    MarketSession {
        key: def.key.to_string(),
        name: def.name.to_string(),
        country: def.country.to_string(),
        timezone: def.tz.to_string(),
        local_time: local_now.format("%H:%M:%S").to_string(),
        open_local: def.open.format("%H:%M").to_string(),
        close_local: def.close.format("%H:%M").to_string(),
        is_open,
        status: if is_open { "OPEN" } else { "CLOSED" }.to_string(),
        session_start: open,
        session_end: close,
        next_transition: next,
        next_transition_local: next.with_timezone(&def.tz).format("%H:%M").to_string(),
        seconds_to_transition: (next - now).num_seconds().max(0),
        progress,
        note: def.note.to_string(),
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SessionOverlap {
    pub label: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub is_active: bool,
    pub seconds_to_start: i64,
    pub seconds_to_end: i64,
}

fn overlap_window(
    london: &SessionDef,
    new_york: &SessionDef,
    date: NaiveDate,
) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let (london_open, london_close) = session_window(london, date);
    let (ny_open, ny_close) = session_window(new_york, date);
    let start = london_open.max(ny_open);
    let end = london_close.min(ny_close);
    if start < end {
        Some((start, end))
    } else {
        None
    }
}

pub fn london_ny_overlap(now: DateTime<Utc>) -> SessionOverlap {
    let london = london_def();
    let new_york = new_york_def();
    let utc_today = now.date_naive();
    let mut window = overlap_window(&london, &new_york, utc_today)
        .or_else(|| overlap_window(&london, &new_york, utc_today.succ_opt().unwrap()))
        .expect("London/New York overlap should exist every day");

    if now >= window.1 {
        let tomorrow = utc_today
            .succ_opt()
            .expect("valid date");
        window = overlap_window(&london, &new_york, tomorrow)
            .expect("London/New York overlap should exist tomorrow");
    }

    let (start, end) = window;
    SessionOverlap {
        label: "London / New York overlap".into(),
        start,
        end,
        is_active: now >= start && now < end,
        seconds_to_start: (start - now).num_seconds().max(0),
        seconds_to_end: (end - now).num_seconds().max(0),
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SessionResponse {
    pub generated_at: DateTime<Utc>,
    pub sessions: Vec<MarketSession>,
    pub overlap: SessionOverlap,
    pub disclaimer: String,
}

pub fn sessions_response(now: DateTime<Utc>) -> SessionResponse {
    let london = london_def();
    let new_york = new_york_def();
    let tokyo = tokyo_def();
    SessionResponse {
        generated_at: now,
        sessions: vec![
            session_snapshot(&london, now),
            session_snapshot(&new_york, now),
            session_snapshot(&tokyo, now),
        ],
        overlap: london_ny_overlap(now),
        disclaimer: "These are FX liquidity sessions, not local stock-exchange closing times. NYSE cash hours are 09:30–16:00 America/New_York; LSE hours are 08:00–16:30 Europe/London.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0).unwrap()
    }

    #[test]
    fn london_uses_winter_time() {
        let now = utc(2026, 1, 15, 12, 0);
        let session = session_snapshot(&london_def(), now);
        assert_eq!(session.session_start, utc(2026, 1, 15, 8, 0));
        assert_eq!(session.session_end, utc(2026, 1, 15, 17, 0));
        assert!(session.is_open);
        assert_eq!(session.local_time, "12:00:00");
    }

    #[test]
    fn london_uses_summer_time() {
        let now = utc(2026, 7, 15, 11, 0); // 12:00 BST
        let session = session_snapshot(&london_def(), now);
        assert_eq!(session.session_start, utc(2026, 7, 15, 7, 0));
        assert_eq!(session.session_end, utc(2026, 7, 15, 16, 0));
        assert!(session.is_open);
    }

    #[test]
    fn new_york_uses_est_and_edt() {
        let winter = session_snapshot(&new_york_def(), utc(2026, 1, 15, 14, 0));
        assert_eq!(winter.session_start, utc(2026, 1, 15, 13, 0));
        assert_eq!(winter.session_end, utc(2026, 1, 15, 22, 0));

        let summer = session_snapshot(&new_york_def(), utc(2026, 7, 15, 13, 0));
        assert_eq!(summer.session_start, utc(2026, 7, 15, 12, 0));
        assert_eq!(summer.session_end, utc(2026, 7, 15, 21, 0));
    }

    #[test]
    fn tokyo_has_no_dst() {
        let session = session_snapshot(&tokyo_def(), utc(2026, 1, 15, 1, 0)); // 10:00 JST
        assert_eq!(session.session_start, utc(2026, 1, 15, 0, 0));
        assert_eq!(session.session_end, utc(2026, 1, 15, 6, 0));
        assert!(session.is_open);
    }

    #[test]
    fn overlap_is_active_and_correct_in_both_summers() {
        let winter = london_ny_overlap(utc(2026, 1, 15, 14, 0));
        assert!(winter.is_active);
        assert_eq!(winter.start, utc(2026, 1, 15, 13, 0));
        assert_eq!(winter.end, utc(2026, 1, 15, 17, 0));

        let summer = london_ny_overlap(utc(2026, 7, 15, 14, 0));
        assert!(summer.is_active);
        assert_eq!(summer.start, utc(2026, 7, 15, 12, 0));
        assert_eq!(summer.end, utc(2026, 7, 15, 16, 0));
    }

    #[test]
    fn before_open_shows_next_open_countdown() {
        let session = session_snapshot(&london_def(), utc(2026, 1, 15, 2, 0));
        assert!(!session.is_open);
        assert_eq!(session.seconds_to_transition, 6 * 3600);
        assert_eq!(session.progress, 0.0);
    }

    #[test]
    fn after_close_shows_tomorrow_open() {
        let session = session_snapshot(&london_def(), utc(2026, 1, 15, 18, 0));
        assert!(!session.is_open);
        assert_eq!(session.progress, 1.0);
        assert_eq!(session.next_transition.date_naive(), utc(2026, 1, 16, 0, 0).date_naive());
        assert_eq!(session.next_transition.hour(), 8);
    }

    #[test]
    fn dst_transition_days_are_correct() {
        // London clocks go forward on 2026-03-29.
        let transition = session_snapshot(&london_def(), utc(2026, 3, 29, 11, 0)); // 12:00 BST
        assert_eq!(transition.session_start, utc(2026, 3, 29, 7, 0));

        // New York clocks go forward on 2026-03-08.
        let ny = session_snapshot(&new_york_def(), utc(2026, 3, 8, 12, 0)); // 08:00 EDT
        assert_eq!(ny.session_start, utc(2026, 3, 8, 12, 0));
    }

    #[test]
    fn sessions_response_contains_three_markets() {
        let response = sessions_response(utc(2026, 1, 15, 14, 0));
        assert_eq!(response.sessions.len(), 3);
        assert_eq!(response.sessions[0].key, "london");
        assert_eq!(response.sessions[1].key, "new_york");
        assert_eq!(response.sessions[2].key, "tokyo");
        assert!(response.overlap.is_active);
        assert!(response.disclaimer.contains("FX liquidity"));
    }
}