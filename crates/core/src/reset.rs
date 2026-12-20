use chrono::{DateTime, Datelike, Duration, TimeZone, Utc, Weekday};

use crate::model::Region;

/// Start of the current weekly lockout (the most recent reset at or before `now`).
///
/// EU resets Wednesday 04:00 UTC, US resets Tuesday 15:00 UTC.
pub fn last_weekly_reset(region: Region, now: DateTime<Utc>) -> DateTime<Utc> {
    let (weekday, hour) = match region {
        Region::Eu => (Weekday::Wed, 4),
        Region::Us => (Weekday::Tue, 15),
    };
    let days_back = (7 + now.weekday().num_days_from_monday() as i64
        - weekday.num_days_from_monday() as i64)
        % 7;
    let day = now.date_naive() - Duration::days(days_back);
    let candidate = Utc.from_utc_datetime(&day.and_hms_opt(hour, 0, 0).unwrap_or_default());
    if candidate > now {
        candidate - Duration::days(7)
    } else {
        candidate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn eu_reset() {
        // 2026-12-19 is a Saturday -> last reset Wed 2026-12-16 04:00.
        assert_eq!(
            last_weekly_reset(Region::Eu, at("2026-12-19T20:00:00Z")),
            at("2026-12-16T04:00:00Z")
        );
        // Wednesday before reset -> previous week.
        assert_eq!(
            last_weekly_reset(Region::Eu, at("2026-12-16T03:59:00Z")),
            at("2026-12-09T04:00:00Z")
        );
        // Exactly at reset.
        assert_eq!(
            last_weekly_reset(Region::Eu, at("2026-12-16T04:00:00Z")),
            at("2026-12-16T04:00:00Z")
        );
    }
}
