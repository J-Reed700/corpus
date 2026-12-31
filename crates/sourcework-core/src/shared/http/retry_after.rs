//! RFC 9110 §10.2.3 `Retry-After` header parsing shared across HTTP clients.
//!
//! Supports both `delay-seconds` (non-negative integer seconds) and `HTTP-date`
//! (RFC 9110 §5.6.7: IMF-fixdate / RFC 2822, plus obsolete RFC 850 and ANSI C
//! `asctime()` formats). A date already in the past resolves to
//! [`Duration::ZERO`].

use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};
use reqwest::header::{HeaderMap, RETRY_AFTER};

/// Parses the `Retry-After` header relative to `now`.
///
/// Returns `None` when the header is absent, non-ASCII, or malformed. No
/// default or upper cap is applied — callers enforce their own policy bounds.
pub fn parse_retry_after(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    parse_retry_after_value(value, now)
}

/// Convenience wrapper calling [`parse_retry_after`] against [`Utc::now()`].
pub fn parse_retry_after_now(headers: &HeaderMap) -> Option<Duration> {
    parse_retry_after(headers, Utc::now())
}

/// Parses a raw `Retry-After` header value relative to `now`.
pub fn parse_retry_after_value(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let date = parse_http_date(trimmed)?;
    Some((date - now).to_std().unwrap_or(Duration::ZERO))
}

/// Parses an RFC 9110 §5.6.7 `HTTP-date` into a UTC [`DateTime`].
fn parse_http_date(value: &str) -> Option<DateTime<Utc>> {
    // 1. IMF-fixdate (preferred): e.g. `Sun, 06 Nov 1994 08:49:37 GMT`
    if let Ok(date) = DateTime::parse_from_rfc2822(value) {
        return Some(date.with_timezone(&Utc));
    }
    // 2. Obsolete RFC 850: e.g. `Sunday, 06-Nov-94 08:49:37 GMT`
    if let Ok(naive) = NaiveDateTime::parse_from_str(value, "%A, %d-%b-%y %H:%M:%S GMT") {
        return Some(naive.and_utc());
    }
    // 3. ANSI C asctime(): e.g. `Sun Nov  6 08:49:37 1994`
    if let Ok(naive) = NaiveDateTime::parse_from_str(value, "%a %b %e %H:%M:%S %Y") {
        return Some(naive.and_utc());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use reqwest::header::HeaderValue;

    fn utc(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, min, sec)
            .single()
            .expect("valid test timestamp")
    }

    #[test]
    fn parses_delay_seconds_and_whitespace() {
        let now = utc(2026, 10, 12, 12, 0, 0);
        assert_eq!(parse_retry_after_value("0", now), Some(Duration::ZERO));
        assert_eq!(
            parse_retry_after_value(" 120 ", now),
            Some(Duration::from_secs(120))
        );
        assert_eq!(parse_retry_after_value("-5", now), None);
        assert_eq!(parse_retry_after_value("", now), None);
        assert_eq!(parse_retry_after_value("not-a-date", now), None);
    }

    #[test]
    fn parses_imf_fixdate_future_exact_and_past() {
        let now = utc(2026, 10, 12, 12, 0, 0);
        assert_eq!(
            parse_retry_after_value("Mon, 12 Oct 2026 12:01:30 GMT", now),
            Some(Duration::from_secs(90))
        );
        assert_eq!(
            parse_retry_after_value("Mon, 12 Oct 2026 12:00:00 GMT", now),
            Some(Duration::ZERO)
        );
        assert_eq!(
            parse_retry_after_value("Mon, 12 Oct 2026 11:55:00 GMT", now),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn parses_obsolete_rfc850_and_asctime_http_dates() {
        let now = utc(2026, 10, 12, 12, 0, 0);
        assert_eq!(
            parse_retry_after_value("Monday, 12-Oct-26 12:00:45 GMT", now),
            Some(Duration::from_secs(45))
        );
        assert_eq!(
            parse_retry_after_value("Mon Oct 12 12:02:00 2026", now),
            Some(Duration::from_secs(120))
        );
    }

    #[test]
    fn reads_header_map_and_handles_missing_header() {
        let now = utc(2026, 10, 12, 12, 0, 0);
        let empty = HeaderMap::new();
        assert_eq!(parse_retry_after(&empty, now), None);

        let mut headers = HeaderMap::new();
        headers.insert(
            RETRY_AFTER,
            HeaderValue::from_static("Mon, 12 Oct 2026 12:00:30 GMT"),
        );
        assert_eq!(
            parse_retry_after(&headers, now),
            Some(Duration::from_secs(30))
        );
    }
}
