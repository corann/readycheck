use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Game region. Determines API hosts and the weekly reset time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    #[default]
    Eu,
    Us,
}

impl Region {
    pub fn as_str(self) -> &'static str {
        match self {
            Region::Eu => "eu",
            Region::Us => "us",
        }
    }
}

impl FromStr for Region {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "eu" => Ok(Region::Eu),
            "us" => Ok(Region::Us),
            other => Err(format!("unknown region `{other}`")),
        }
    }
}

/// Combat role a character can fill in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Tank,
    Healer,
    Dps,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Tank => "tank",
            Role::Healer => "healer",
            Role::Dps => "dps",
        }
    }

    /// Join roles for display, e.g. `"tank, dps"`.
    pub fn join(roles: &[Role], sep: &str) -> String {
        roles
            .iter()
            .map(|r| r.as_str())
            .collect::<Vec<_>>()
            .join(sep)
    }

    /// Parse a comma/space separated list such as `"tank, dps"`. Duplicates are removed.
    pub fn parse_list(input: &str) -> Result<Vec<Role>, String> {
        let mut roles: Vec<Role> = input
            .split([',', ' ', '/', '+'])
            .filter(|s| !s.trim().is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        roles.sort();
        roles.dedup();
        if roles.is_empty() {
            return Err("no role given (use tank, healer and/or dps)".to_owned());
        }
        Ok(roles)
    }
}

impl FromStr for Role {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tank" => Ok(Role::Tank),
            "healer" | "healing" | "heal" => Ok(Role::Healer),
            "dps" | "damage" => Ok(Role::Dps),
            other => Err(format!("unknown role `{other}` (use tank, healer or dps)")),
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Regulars are awaited by a readycheck, guests may join but are not waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerKind {
    #[default]
    Regular,
    Guest,
}

impl PlayerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PlayerKind::Regular => "regular",
            PlayerKind::Guest => "guest",
        }
    }
}

impl FromStr for PlayerKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "regular" => Ok(PlayerKind::Regular),
            "guest" => Ok(PlayerKind::Guest),
            other => Err(format!("unknown player kind `{other}`")),
        }
    }
}

/// A Discord user taking part in game nights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    /// Discord user id.
    pub discord_id: u64,
    pub display_name: String,
    pub kind: PlayerKind,
}

/// Database id of a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CharacterId(pub i64);

/// A WoW character owned by a player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Character {
    pub id: CharacterId,
    pub owner_discord_id: u64,
    pub name: String,
    /// Realm slug as used by the APIs, e.g. `argent-dawn`.
    pub realm_slug: String,
    /// Realm name for display, e.g. `Argent Dawn`.
    pub realm_name: String,
    pub region: Region,
    pub class: String,
    /// Roles the player is willing to play on this character.
    pub roles: Vec<Role>,
}

impl Character {
    pub fn display_name(&self) -> String {
        format!("{}-{}", self.name, self.realm_name)
    }
}

/// A character about to be registered (no database id yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCharacter {
    pub owner_discord_id: u64,
    pub name: String,
    pub realm_slug: String,
    pub realm_name: String,
    pub region: Region,
    pub class: String,
    pub roles: Vec<Role>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_roles() {
        assert_eq!(
            Role::parse_list("DPS, tank,dps").unwrap(),
            vec![Role::Tank, Role::Dps]
        );
        assert_eq!(Role::parse_list("healing").unwrap(), vec![Role::Healer]);
        assert!(Role::parse_list("").is_err());
        assert!(Role::parse_list("tank, wizard").is_err());
    }
}
