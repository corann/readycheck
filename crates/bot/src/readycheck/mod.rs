//! Readycheck flow: rendering, component interactions, closing and the timeout sweep.

pub mod flow;
pub mod interactions;
mod render;
pub mod suggestions;

use poise::serenity_prelude as serenity;
use readycheck_core::{CharacterId, ReadyCheck, ReadyCheckId};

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
    fn rejects_foreign_ids() {
        assert_eq!(parse_custom_id("other:1:join"), None);
        assert_eq!(parse_custom_id("rc:x:join"), None);
        assert_eq!(parse_custom_id("rc:1:prefs:1.x"), None);
        assert_eq!(parse_custom_id("rc:1:join:extra"), None);
    }
}
