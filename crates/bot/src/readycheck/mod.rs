//! Readycheck flow: rendering, component interactions, closing and the timeout sweep.

pub mod flow;
pub mod interactions;
mod render;
pub mod suggestions;

use poise::serenity_prelude as serenity;
use readycheck_core::{Character, CharacterId, ReadyCheck, ReadyCheckId};

/// What a message component (button or select) of a readycheck does.
/// Encoded in the component's custom id so the bot stays stateless across restarts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Join,
    Decline,
    Close,
    /// Character select submitted.
    Characters,
    /// Preference select submitted, carrying the characters chosen in the previous step.
    Preferences(Vec<CharacterId>),
}

const PREFIX: &str = "rc";

pub fn custom_id(id: ReadyCheckId, action: &Action) -> String {
    let base = format!("{PREFIX}:{}", id.0);
    match action {
        Action::Join => format!("{base}:join"),
        Action::Decline => format!("{base}:decline"),
        Action::Close => format!("{base}:close"),
        Action::Characters => format!("{base}:chars"),
        Action::Preferences(chars) => {
            let ids: Vec<String> = chars.iter().map(|c| c.0.to_string()).collect();
            format!("{base}:prefs:{}", ids.join("."))
        }
    }
}

/// Discord's limit for custom ids.
const MAX_CUSTOM_ID: usize = 100;

/// How many of `chars` can be picked at once: the next step's custom id carries their ids.
pub fn max_characters(id: ReadyCheckId, chars: &[Character]) -> usize {
    let base = custom_id(id, &Action::Preferences(Vec::new())).len();
    let longest = chars.iter().map(|c| c.id.0.to_string().len()).max();
    // Each id takes its digits plus a separator, except that the last needs none.
    ((MAX_CUSTOM_ID + 1 - base) / (longest.unwrap_or(1) + 1)).max(1)
}

pub fn parse_custom_id(s: &str) -> Option<(ReadyCheckId, Action)> {
    let mut parts = s.splitn(4, ':');
    if parts.next()? != PREFIX {
        return None;
    }
    let id = ReadyCheckId(parts.next()?.parse().ok()?);
    let action = match (parts.next()?, parts.next()) {
        ("join", None) => Action::Join,
        ("decline", None) => Action::Decline,
        ("close", None) => Action::Close,
        ("chars", None) => Action::Characters,
        ("prefs", Some(list)) => Action::Preferences(
            list.split('.')
                .map(|c| c.parse().map(CharacterId))
                .collect::<Result<_, _>>()
                .ok()?,
        ),
        _ => return None,
    };
    Some((id, action))
}

/// Only the initiator and members with Manage Server may close a readycheck early.
pub fn may_close(
    rc: &ReadyCheck,
    user_id: u64,
    permissions: Option<serenity::Permissions>,
) -> bool {
    user_id == rc.initiator_id || permissions.is_some_and(|p| p.manage_guild())
}

/// Link to a message, for "there is already an open readycheck" replies.
pub fn message_link(guild_id: u64, channel_id: u64, message_id: u64) -> String {
    format!("https://discord.com/channels/{guild_id}/{channel_id}/{message_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_id_roundtrip() {
        let id = ReadyCheckId(42);
        for action in [
            Action::Join,
            Action::Decline,
            Action::Close,
            Action::Characters,
            Action::Preferences(vec![CharacterId(1), CharacterId(23)]),
        ] {
            let s = custom_id(id, &action);
            assert!(s.len() <= 100, "Discord limit");
            assert_eq!(parse_custom_id(&s), Some((id, action)));
        }
    }

    #[test]
    fn picked_characters_fit_the_custom_id() {
        let character = |id| Character {
            id: CharacterId(id),
            owner_discord_id: 1,
            name: "Testchar".into(),
            realm_slug: "argent-dawn".into(),
            realm_name: "Argent Dawn".into(),
            region: readycheck_core::Region::Eu,
            class: "Paladin".into(),
            roles: vec![],
        };
        let rc = ReadyCheckId(1234);
        for (first, at_least) in [(1, 25), (100, 20), (99_990, 12)] {
            let chars: Vec<_> = (first..first + 25).map(character).collect();
            let max = max_characters(rc, &chars);
            assert!(max >= at_least, "{max}");
            let ids = chars.iter().rev().take(max).map(|c| c.id).collect();
            assert!(custom_id(rc, &Action::Preferences(ids)).len() <= MAX_CUSTOM_ID);
        }
    }

    #[test]
    fn rejects_foreign_ids() {
        assert_eq!(parse_custom_id("other:1:join"), None);
        assert_eq!(parse_custom_id("rc:x:join"), None);
        assert_eq!(parse_custom_id("rc:1:prefs:1.x"), None);
        assert_eq!(parse_custom_id("rc:1:join:extra"), None);
    }
}
