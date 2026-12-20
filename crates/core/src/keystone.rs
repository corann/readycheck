use std::fmt;

use serde::{Deserialize, Serialize};

/// A Mythic+ keystone a character holds, as reported by its player (no API exposes it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keystone {
    /// Dungeon short name as used by Raider.IO, e.g. `"AOF"`.
    pub dungeon: String,
    pub level: u8,
}

impl fmt::Display for Keystone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} +{}", self.dungeon, self.level)
    }
}
