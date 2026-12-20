//! Planned start time of a readycheck: parse what players type ("20:00", "8pm") and find the
//! next time that clock time happens in the group's time zone.

use chrono::{DateTime, Duration, NaiveTime, TimeZone};

/// Parse a clock time as typed in Discord: `20`, `20:30`, `20.30`, `2030`, `20h`, `8pm`,
/// `8:30 pm`, `12am`. Case and surrounding spaces don't matter.
pub fn parse_clock(input: &str) -> Option<NaiveTime> {
    let s = input.trim().to_ascii_lowercase().replace(' ', "");
    let (s, meridiem) = if let Some(rest) = s.strip_suffix("am") {
        (rest, Some(false))
    } else if let Some(rest) = s.strip_suffix("pm") {
        (rest, Some(true))
    } else {
        (s.strip_suffix('h').unwrap_or(&s), None)
    };

    let (hour, minute): (u32, u32) = if let Some((h, m)) = s.split_once([':', '.']) {
        if m.len() != 2 {
            return None;
        }
        (h.parse().ok()?, m.parse().ok()?)
    } else if s.len() == 4 && meridiem.is_none() {
        (s[..2].parse().ok()?, s[2..].parse().ok()?)
    } else if (1..=2).contains(&s.len()) {
        (s.parse().ok()?, 0)
    } else {
        return None;
    };
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || c == ':' || c == '.')
    {
        return None;
    }

    let hour = match meridiem {
        None => hour,
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(false) => hour % 12,
        Some(true) => hour % 12 + 12,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

/// The next moment after `now` at which the local clock shows `time`: today if that is still
/// ahead, otherwise tomorrow. A time skipped by a daylight-saving jump moves forward an hour.
pub fn next_occurrence<Tz: TimeZone>(time: NaiveTime, now: &DateTime<Tz>) -> DateTime<Tz> {
    let tz = now.timezone();
    let mut day = now.date_naive();
    loop {
        let local = day.and_time(time);
        let candidate = tz.from_local_datetime(&local).earliest().or_else(|| {
            tz.from_local_datetime(&(local + Duration::hours(1)))
                .earliest()
        });
        if let Some(candidate) = candidate.filter(|c| c > now) {
            return candidate;
        }
        // Not ahead of `now` (or unresolvable): try the next day; at most two iterations.
        day = day.succ_opt().unwrap_or(day);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, Utc};

    fn hm(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }

    #[test]
    fn parses_common_formats() {
        for (input, expected) in [
            ("20:00", hm(20, 0)),
            ("20:30", hm(20, 30)),
            (" 20.30 ", hm(20, 30)),
            ("2030", hm(20, 30)),
            ("20", hm(20, 0)),
            ("20h", hm(20, 0)),
            ("8pm", hm(20, 0)),
            ("8:30 PM", hm(20, 30)),
            ("12pm", hm(12, 0)),
            ("12am", hm(0, 0)),
            ("0:15", hm(0, 15)),
            ("7", hm(7, 0)),
        ] {
            assert_eq!(parse_clock(input), expected, "{input}");
        }
    }

    #[test]
    fn rejects_nonsense() {
        for input in [
            "", "24:00", "20:60", "20:5", "13pm", "0am", "tonight", "20:00:00", "-1", "2x",
        ] {
            assert_eq!(parse_clock(input), None, "{input}");
        }
    }

    #[test]
    fn today_if_ahead_else_tomorrow() {
        let tz = FixedOffset::east_opt(3600).unwrap();
        let now = tz.with_ymd_and_hms(2026, 12, 20, 18, 0, 0).unwrap();
        assert_eq!(
            next_occurrence(hm(20, 0).unwrap(), &now),
            tz.with_ymd_and_hms(2026, 12, 20, 20, 0, 0).unwrap()
        );
        assert_eq!(
            next_occurrence(hm(17, 30).unwrap(), &now),
            tz.with_ymd_and_hms(2026, 12, 21, 17, 30, 0).unwrap()
        );
        // Exactly now counts as passed.
        assert_eq!(
            next_occurrence(hm(18, 0).unwrap(), &now),
            tz.with_ymd_and_hms(2026, 12, 21, 18, 0, 0).unwrap()
        );
    }

    #[test]
    fn works_in_utc_across_midnight() {
        let now = Utc.with_ymd_and_hms(2026, 12, 31, 23, 50, 0).unwrap();
        assert_eq!(
            next_occurrence(hm(0, 30).unwrap(), &now),
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 30, 0).unwrap()
        );
    }
}
