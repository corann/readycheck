use serde::{Deserialize, Serialize};

/// A Mythic+ dungeon of the current season.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dungeon {
    /// Short name as used by Raider.IO, e.g. `"AOF"`.
    pub short_name: String,
    pub name: String,
}

/// The current Mythic+ season and its dungeon pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Season {
    pub slug: String,
    pub name: String,
    pub dungeons: Vec<Dungeon>,
}
