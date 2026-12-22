//! Keep texts within Discord's length limits.

/// Longest value of an embed field.
pub const FIELD_LIMIT: usize = 1024;

/// Length in UTF-16 units: never less than what Discord counts.
fn len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Cut `s` to `limit`, ending in `…` if something was removed.
pub fn truncate(s: &str, limit: usize) -> String {
    if len(s) <= limit {
        return s.to_owned();
    }
    let mut left = limit.saturating_sub(1);
    let mut out: String = s
        .chars()
        .take_while(|c| match left.checked_sub(c.len_utf16()) {
            Some(rest) => {
                left = rest;
                true
            }
            None => false,
        })
        .collect();
    out.push('…');
    out
}

/// Join lines within `limit`. If they don't fit, long lines are shortened, so that every line
/// (usually a player) stays visible.
pub fn fit_lines(lines: &[String], limit: usize) -> String {
    let joined = lines.join("\n");
    if len(&joined) <= limit {
        return joined;
    }
    let per_line = (limit.saturating_sub(lines.len()) / lines.len().max(1)).max(1);
    let short: Vec<String> = lines.iter().map(|l| truncate(l, per_line)).collect();
    truncate(&short.join("\n"), limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_at_characters() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("äöüß", 3), "äö…");
        // An emoji counts as two and is never split.
        assert_eq!(truncate("🔑🔑", 3), "🔑…");
    }

    #[test]
    fn every_line_stays_visible() {
        let lines: Vec<String> = (0..7)
            .map(|i| format!("✅ <@{i}> – {}", "Testchär (dps) 🔑, ".repeat(25)))
            .collect();
        let out = fit_lines(&lines, FIELD_LIMIT);
        assert!(len(&out) <= FIELD_LIMIT);
        for i in 0..7 {
            assert!(out.contains(&format!("<@{i}>")), "{out}");
        }
        assert_eq!(fit_lines(&["a".into(), "b".into()], 10), "a\nb");
        assert_eq!(fit_lines(&[], 10), "");
    }
}
