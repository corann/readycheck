use jiff::Timestamp;

use crate::model::Region;

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;

/// Start of the current weekly lockout (the most recent reset at or before `now`).
///
/// EU resets Wednesday 04:00 UTC, US resets Tuesday 15:00 UTC.
pub fn last_weekly_reset(region: Region, now: Timestamp) -> Timestamp {
    // Resets are exactly a week apart, so any past one works as reference. 1970-01-01 was a
    // Thursday, which makes 1970-01-06 a Tuesday and 1970-01-07 a Wednesday.
    let reference = match region {
        Region::Eu => 6 * DAY + 4 * HOUR,
        Region::Us => 5 * DAY + 15 * HOUR,
    };
    let now_s = now.as_second();
    let reset = now_s - (now_s - reference).rem_euclid(WEEK);
    Timestamp::from_second(reset).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Timestamp {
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

    #[test]
    fn us_reset() {
        // 2026-12-15 is a Tuesday.
        assert_eq!(
            last_weekly_reset(Region::Us, at("2026-12-15T15:00:00Z")),
            at("2026-12-15T15:00:00Z")
        );
        assert_eq!(
            last_weekly_reset(Region::Us, at("2026-12-15T14:59:59Z")),
            at("2026-12-08T15:00:00Z")
        );
    }
}
