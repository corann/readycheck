//! Planned start time of a readycheck: parse what players type ("20:00", "8pm") and find the
//! next time that clock time happens in the group's time zone.

use jiff::ZonedDateTime;
use jiff::civil::Time;

/// Parse a clock time as typed in Discord: `20`, `20:30`, `20.30`, `2030`, `20h`, `8pm`,
/// `8:30 pm`, `12am`. Case and surrounding spaces don't matter.
pub fn parse_clock(input: &str) -> Option<Time> {
    let s = input.trim().to_ascii_lowercase().replace(' ', "");
    let (s, meridiem) = if let Some(rest) = s.strip_suffix("am") {
        (rest, Some(false))
    } else if let Some(rest) = s.strip_suffix("pm") {
        (rest, Some(true))
    } else {
        (s.strip_suffix('h').unwrap_or(&s), None)
    };

    // Also guarantees one byte per character for the slicing below.
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || c == ':' || c == '.')
    {
        return None;
    }
    let (hour, minute): (i8, i8) = if let Some((h, m)) = s.split_once([':', '.']) {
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

    let hour = match meridiem {
        None => hour,
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(false) => hour % 12,
        Some(true) => hour % 12 + 12,
    };
    Time::new(hour, minute, 0, 0).ok()
}

/// The next moment after `now` at which the local clock shows `time`: today if that is still
/// ahead, otherwise tomorrow. A time skipped by a daylight-saving jump moves forward an hour.
pub fn next_occurrence(time: Time, now: &ZonedDateTime) -> ZonedDateTime {
    let mut day = now.date();
    loop {
        // Skipped times resolve to an hour later, repeated ones to the first occurrence.
        if let Ok(candidate) = day
            .to_datetime(time)
            .to_zoned_datetime(now.time_zone().clone())
            && candidate > *now
        {
            return candidate;
        }
        // Not ahead of `now`: try the next day; at most two iterations.
        day = day.tomorrow().unwrap_or(day);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(h: i8, m: i8) -> Option<Time> {
        Time::new(h, m, 0, 0).ok()
    }

    fn at(s: &str) -> ZonedDateTime {
        s.parse().unwrap()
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
            "", "24:00", "20:60", "20:5", "13pm", "0am", "tonight", "20:00:00", "-1", "2x", "€1",
            "1é1", "20€",
        ] {
            assert_eq!(parse_clock(input), None, "{input}");
        }
    }

    #[test]
    fn today_if_ahead_else_tomorrow() {
        let now = at("2026-12-20T18:00:00+01:00[+01:00]");
        assert_eq!(
            next_occurrence(hm(20, 0).unwrap(), &now),
            at("2026-12-20T20:00:00+01:00[+01:00]")
        );
        assert_eq!(
            next_occurrence(hm(17, 30).unwrap(), &now),
            at("2026-12-21T17:30:00+01:00[+01:00]")
        );
        // Exactly now counts as passed.
        assert_eq!(
            next_occurrence(hm(18, 0).unwrap(), &now),
            at("2026-12-21T18:00:00+01:00[+01:00]")
        );
    }

    #[test]
    fn works_in_utc_across_midnight() {
        let now = at("2026-12-31T23:50:00+00:00[UTC]");
        assert_eq!(
            next_occurrence(hm(0, 30).unwrap(), &now),
            at("2027-01-01T00:30:00+00:00[UTC]")
        );
    }
}
