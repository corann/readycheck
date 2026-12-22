//! Readycheck model and the rules for closing and reminding.

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::model::{Character, CharacterId, Player, PlayerKind};

/// Database id of a readycheck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReadyCheckId(pub i64);

/// What a player would like to do tonight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preference {
    MythicPlus,
    Delves,
    Achievements,
    Campaign,
    Anything,
}

impl Preference {
    pub const ALL: [Preference; 5] = [
        Preference::MythicPlus,
        Preference::Delves,
        Preference::Achievements,
        Preference::Campaign,
        Preference::Anything,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Preference::MythicPlus => "mythic_plus",
            Preference::Delves => "delves",
            Preference::Achievements => "achievements",
            Preference::Campaign => "campaign",
            Preference::Anything => "anything",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Preference::MythicPlus => "Mythic+",
            Preference::Delves => "Delves",
            Preference::Achievements => "Achievements",
            Preference::Campaign => "Campaign / quests",
            Preference::Anything => "Anything",
        }
    }
}

impl FromStr for Preference {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Preference::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or_else(|| format!("unknown preference `{s}`"))
    }
}

impl fmt::Display for Preference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Why a readycheck was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    AllAnswered,
    Timeout,
    Manual,
}

impl CloseReason {
    pub fn as_str(self) -> &'static str {
        match self {
            CloseReason::AllAnswered => "all_answered",
            CloseReason::Timeout => "timeout",
            CloseReason::Manual => "manual",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CloseReason::AllAnswered => "everyone answered",
            CloseReason::Timeout => "time is up",
            CloseReason::Manual => "closed by the initiator",
        }
    }
}

impl FromStr for CloseReason {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "all_answered" => Ok(CloseReason::AllAnswered),
            "timeout" => Ok(CloseReason::Timeout),
            "manual" => Ok(CloseReason::Manual),
            other => Err(format!("unknown close reason `{other}`")),
        }
    }
}

/// A readycheck posted in a Discord channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyCheck {
    pub id: ReadyCheckId,
    pub guild_id: u64,
    pub channel_id: u64,
    /// The bot's status message; set right after posting.
    pub message_id: Option<u64>,
    pub initiator_id: u64,
    pub note: Option<String>,
    pub created_at: Timestamp,
    pub deadline: Timestamp,
    pub closed: Option<(Timestamp, CloseReason)>,
    pub reminded: bool,
}

impl ReadyCheck {
    pub fn is_open(&self) -> bool {
        self.closed.is_none()
    }
}

/// A player's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Join {
        characters: Vec<CharacterId>,
        preferences: Vec<Preference>,
    },
    Decline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub player_id: u64,
    pub answer: Answer,
    pub answered_at: Timestamp,
}

/// Remind non-responders this long before the deadline…
pub const REMINDER_BEFORE_DEADLINE: SignedDuration = SignedDuration::from_mins(10);
/// …but only for readychecks that run at least this long.
pub const REMINDER_MIN_DURATION: SignedDuration = SignedDuration::from_mins(20);

/// Players a readycheck waits for: regulars with at least one character. Someone who only ever
/// pressed a button is stored as a player too, but should not be pinged from then on.
pub fn awaited(players: &[Player], characters: &[Character]) -> Vec<u64> {
    let owners: HashSet<u64> = characters.iter().map(|c| c.owner_discord_id).collect();
    players
        .iter()
        .filter(|p| p.kind == PlayerKind::Regular && owners.contains(&p.discord_id))
        .map(|p| p.discord_id)
        .collect()
}

/// Regulars who have not answered yet, in the order given.
pub fn waiting_for(regulars: &[u64], responses: &[Response]) -> Vec<u64> {
    let answered: HashSet<u64> = responses.iter().map(|r| r.player_id).collect();
    regulars
        .iter()
        .copied()
        .filter(|id| !answered.contains(id))
        .collect()
}

/// Whether an open readycheck should close now, and why.
pub fn close_reason(
    rc: &ReadyCheck,
    regulars: &[u64],
    responses: &[Response],
    now: Timestamp,
) -> Option<CloseReason> {
    if !rc.is_open() {
        return None;
    }
    if !regulars.is_empty() && waiting_for(regulars, responses).is_empty() {
        Some(CloseReason::AllAnswered)
    } else if now >= rc.deadline {
        Some(CloseReason::Timeout)
    } else {
        None
    }
}

/// Whether to ping the regulars who have not answered yet.
pub fn needs_reminder(rc: &ReadyCheck, now: Timestamp) -> bool {
    rc.is_open()
        && !rc.reminded
        && rc.deadline.duration_since(rc.created_at) >= REMINDER_MIN_DURATION
        && rc.deadline.duration_since(now) <= REMINDER_BEFORE_DEADLINE
        && now < rc.deadline
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Timestamp {
        format!("2026-12-19T{s}:00Z").parse().unwrap()
    }

    fn rc(minutes: i64) -> ReadyCheck {
        ReadyCheck {
            id: ReadyCheckId(1),
            guild_id: 1,
            channel_id: 2,
            message_id: Some(3),
            initiator_id: 10,
            note: None,
            created_at: t("19:00"),
            deadline: t("19:00") + SignedDuration::from_mins(minutes),
            closed: None,
            reminded: false,
        }
    }

    fn resp(player_id: u64, answer: Answer) -> Response {
        Response {
            player_id,
            answer,
            answered_at: t("19:05"),
        }
    }

    fn join() -> Answer {
        Answer::Join {
            characters: vec![CharacterId(1)],
            preferences: vec![Preference::MythicPlus],
        }
    }

    #[test]
    fn only_regulars_with_characters_are_awaited() {
        let player = |discord_id, kind| Player {
            discord_id,
            display_name: String::new(),
            kind,
        };
        let character = |owner_discord_id| Character {
            id: CharacterId(1),
            owner_discord_id,
            name: "Testchar".into(),
            realm_slug: "argent-dawn".into(),
            realm_name: "Argent Dawn".into(),
            region: crate::model::Region::Eu,
            class: "Paladin".into(),
            roles: vec![],
        };
        let players = [
            player(10, PlayerKind::Regular),
            player(11, PlayerKind::Regular), // only ever clicked "Not tonight"
            player(12, PlayerKind::Guest),
        ];
        assert_eq!(awaited(&players, &[character(10), character(12)]), [10]);
    }

    #[test]
    fn closes_when_all_regulars_answered() {
        let regulars = [10, 11, 12];
        let mut responses = vec![
            resp(10, join()),
            resp(11, Answer::Decline),
            resp(99, join()),
        ];
        assert_eq!(waiting_for(&regulars, &responses), vec![12]);
        assert_eq!(
            close_reason(&rc(60), &regulars, &responses, t("19:10")),
            None
        );
        responses.push(resp(12, join()));
        assert_eq!(
            close_reason(&rc(60), &regulars, &responses, t("19:10")),
            Some(CloseReason::AllAnswered)
        );
    }

    #[test]
    fn closes_on_timeout_and_not_twice() {
        assert_eq!(close_reason(&rc(30), &[10], &[], t("19:29")), None);
        assert_eq!(
            close_reason(&rc(30), &[10], &[], t("19:30")),
            Some(CloseReason::Timeout)
        );
        // Without regulars only the timeout closes it.
        assert_eq!(close_reason(&rc(30), &[], &[], t("19:10")), None);
        let mut closed = rc(30);
        closed.closed = Some((t("19:20"), CloseReason::Manual));
        assert_eq!(close_reason(&closed, &[10], &[], t("19:40")), None);
    }

    #[test]
    fn reminder_window() {
        let long = rc(60);
        assert!(!needs_reminder(&long, t("19:49")));
        assert!(needs_reminder(&long, t("19:50")));
        assert!(!needs_reminder(&long, t("20:00")), "deadline passed");
        let mut reminded = rc(60);
        reminded.reminded = true;
        assert!(!needs_reminder(&reminded, t("19:55")));
        assert!(
            !needs_reminder(&rc(15), t("19:10")),
            "too short for a reminder"
        );
    }

    #[test]
    fn preference_roundtrip() {
        for p in Preference::ALL {
            assert_eq!(p.as_str().parse::<Preference>().unwrap(), p);
        }
    }
}
