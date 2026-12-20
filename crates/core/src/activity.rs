use std::fmt;

use serde::{Deserialize, Serialize};

use crate::readycheck::Preference;
use crate::season::Dungeon;

/// Something the group can do tonight. Produced and ranked by the suggestion engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Activity {
    /// A specific dungeon at the dungeon goal's level.
    MythicPlus {
        dungeon: Dungeon,
        level: u8,
    },
    /// Any keys at or above `min_level`, for the vault and rating.
    Keys {
        min_level: u8,
    },
    Delves {
        min_tier: u8,
    },
    QuestChain {
        name: String,
    },
    Achievement {
        name: String,
    },
}

impl Activity {
    /// The preference this activity satisfies.
    pub fn preference(&self) -> Preference {
        match self {
            Activity::MythicPlus { .. } | Activity::Keys { .. } => Preference::MythicPlus,
            Activity::Delves { .. } => Preference::Delves,
            Activity::QuestChain { .. } => Preference::Campaign,
            Activity::Achievement { .. } => Preference::Achievements,
        }
    }

    /// Whether this is a 5-player Mythic+ activity with role requirements.
    pub fn is_mythic_plus(&self) -> bool {
        matches!(self, Activity::MythicPlus { .. } | Activity::Keys { .. })
    }
}

impl fmt::Display for Activity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Activity::MythicPlus { dungeon, level } => write!(f, "{} +{level}", dungeon.name),
            Activity::Keys { min_level } => write!(f, "Mythic+ keys +{min_level} or higher"),
            Activity::Delves { min_tier } => write!(f, "Delves tier {min_tier}+"),
            Activity::QuestChain { name } => write!(f, "Quests: {name}"),
            Activity::Achievement { name } => write!(f, "Achievement: {name}"),
        }
    }
}
