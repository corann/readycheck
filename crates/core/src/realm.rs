//! Realm name helpers.

/// Convert a realm name as typed by a player into the slug used by the APIs.
///
/// `"Argent Dawn"` → `"argent-dawn"`, `"Kel'Thuzad"` → `"kelthuzad"`,
/// `"Confrérie du Thorium"` → `"confrerie-du-thorium"`.
pub fn slugify(realm: &str) -> String {
    let mut out = String::with_capacity(realm.len());
    for c in realm.trim().chars().flat_map(char::to_lowercase) {
        match c {
            '\'' | '’' | '(' | ')' => {}
            ' ' | '-' | '_' => {
                if !out.ends_with('-') && !out.is_empty() {
                    out.push('-');
                }
            }
            'à' | 'á' | 'â' | 'ã' | 'å' => out.push('a'),
            'ä' => out.push('a'),
            'ç' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ñ' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => out.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Argent Dawn"), "argent-dawn");
        assert_eq!(slugify("Kel'Thuzad"), "kelthuzad");
        assert_eq!(slugify("  Die Aldor "), "die-aldor");
        assert_eq!(slugify("Confrérie du Thorium"), "confrerie-du-thorium");
        assert_eq!(slugify("argent-dawn"), "argent-dawn");
    }
}
