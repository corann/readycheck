//! Keep texts within Discord's length limits.

/// Longest value of an embed field.
pub const FIELD_LIMIT: usize = 1024;

/// Discord allows 6000 for a whole embed; the rest is for its title and footer.
const FIELDS_LIMIT: usize = 5700;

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

/// Render an embed's fields (title, lines). If they are too long together, each gets an equal
/// share, so that every field stays visible.
pub fn fit_fields(fields: Vec<(String, Vec<String>)>) -> Vec<(String, String)> {
    let render = |limit: usize| -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(title, lines)| {
                let room = limit.saturating_sub(len(title)).clamp(1, FIELD_LIMIT);
                (title.clone(), fit_lines(lines, room))
            })
            .collect()
    };
    let full = render(usize::MAX);
    if full.iter().map(|(t, v)| len(t) + len(v)).sum::<usize>() <= FIELDS_LIMIT {
        return full;
    }
    render(FIELDS_LIMIT / fields.len().max(1))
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
    fn fields_share_the_embed_limit() {
        let field = |i| {
            let lines = vec![format!("goal {i}: {}", "ä".repeat(80)); 6];
            (format!("Testchar{i}-Argent Dawn – Paladin (dps)"), lines)
        };
        let out = fit_fields((0..25).map(field).collect());
        assert_eq!(out.len(), 25);
        let total: usize = out.iter().map(|(t, v)| len(t) + len(v)).sum();
        assert!(total <= FIELDS_LIMIT, "{total}");
        assert!(out.iter().all(|(_, v)| v.contains("goal")));
        // Few characters are shown in full.
        let (_, lines) = field(1);
        assert_eq!(fit_fields(vec![field(1)])[0].1, lines.join("\n"));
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
