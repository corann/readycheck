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

/// A realm as players see it (`Argent Dawn`) and as the APIs address it (`argent-dawn`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Realm {
    pub name: String,
    pub slug: String,
}

impl Realm {
    /// A realm known only from what someone typed; the slug is derived from the name.
    pub fn from_input(input: &str) -> Self {
        Self {
            name: input.trim().to_owned(),
            slug: slugify(input),
        }
    }
}

/// The realm in `realms` that `input` means. Compares slugs, so case, spaces, apostrophes and
/// accents don't matter (`"argent dawn"`), and falls back to ignoring the dashes
/// (`"ArgentDawn"`). A mere prefix is not a match.
pub fn resolve<'a>(realms: &'a [Realm], input: &str) -> Option<&'a Realm> {
    let slug = slugify(input);
    if slug.is_empty() {
        return None;
    }
    let squashed = slug.replace('-', "");
    realms
        .iter()
        .find(|r| r.slug == slug)
        .or_else(|| realms.iter().find(|r| r.slug.replace('-', "") == squashed))
}

/// Realms matching what a player has typed so far, best first and at most `limit`: names that
/// start with it, then names with a word that starts with it, then names that contain it.
pub fn search<'a>(realms: &'a [Realm], partial: &str, limit: usize) -> Vec<&'a Realm> {
    let needle = slugify(partial).replace('-', "");
    let mut ranked: Vec<(u8, &Realm)> = realms
        .iter()
        .filter_map(|r| {
            let squashed = r.slug.replace('-', "");
            let rank = if squashed.starts_with(&needle) {
                0
            } else if r.slug.split('-').any(|w| w.starts_with(&needle)) {
                1
            } else if squashed.contains(&needle) {
                2
            } else {
                return None;
            };
            Some((rank, r))
        })
        .collect();
    ranked.sort_by(|(ra, a), (rb, b)| ra.cmp(rb).then_with(|| a.name.cmp(&b.name)));
    ranked.into_iter().take(limit).map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn realms() -> Vec<Realm> {
        [
            "Argent Dawn",
            "Kazzak",
            "Kel'Thuzad",
            "Die Aldor",
            "Defias Brotherhood",
            "Aggramar",
        ]
        .iter()
        .map(|n| Realm::from_input(n))
        .collect()
    }

    #[test]
    fn resolves_sloppy_spelling() {
        let realms = realms();
        for input in ["argent dawn", "Argent-Dawn", "ArgentDawn", " ARGENT DAWN "] {
            assert_eq!(
                resolve(&realms, input).map(|r| r.name.as_str()),
                Some("Argent Dawn")
            );
        }
        assert_eq!(
            resolve(&realms, "kelthuzad").map(|r| r.name.as_str()),
            Some("Kel'Thuzad")
        );
        assert_eq!(resolve(&realms, "Argent"), None, "prefix is not a match");
        assert_eq!(resolve(&realms, ""), None);
    }

    #[test]
    fn search_ranks_prefix_then_word_then_substring() {
        let realms = realms();
        let names = |p: &str| -> Vec<&str> {
            search(&realms, p, 25)
                .iter()
                .map(|r| r.name.as_str())
                .collect()
        };
        assert_eq!(names("ag"), ["Aggramar"]);
        assert_eq!(
            names("a"),
            [
                "Aggramar",
                "Argent Dawn",
                "Die Aldor",
                "Defias Brotherhood",
                "Kazzak",
                "Kel'Thuzad"
            ]
        );
        assert_eq!(names("dawn"), ["Argent Dawn"]);
        assert_eq!(names("zz"), ["Kazzak"]);
        assert_eq!(names("kel'th"), ["Kel'Thuzad"]);
        assert_eq!(names("").len(), realms.len());
        assert_eq!(search(&realms, "", 2).len(), 2);
    }

    #[test]
    fn slugs() {
        assert_eq!(slugify("Argent Dawn"), "argent-dawn");
        assert_eq!(slugify("Kel'Thuzad"), "kelthuzad");
        assert_eq!(slugify("  Die Aldor "), "die-aldor");
        assert_eq!(slugify("Confrérie du Thorium"), "confrerie-du-thorium");
        assert_eq!(slugify("argent-dawn"), "argent-dawn");
    }
}
