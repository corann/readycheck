use readycheck_core::Region;
use std::fmt::Display;
use std::str::FromStr;

use serde::{Deserialize, Deserializer};

/// Runtime configuration, read from environment variables (see `.env.example`).
#[derive(Deserialize)]
pub struct Config {
    pub discord_token: String,
    pub database_url: String,
    /// Optional: without Blizzard credentials quests and achievements are not synced.
    #[serde(default, deserialize_with = "empty_as_none")]
    pub blizzard_client_id: Option<String>,
    #[serde(default, deserialize_with = "empty_as_none")]
    pub blizzard_client_secret: Option<String>,
    #[serde(default)]
    pub wow_region: Region,
    /// Raider.IO expansion id used to find the current season (11 = Midnight).
    #[serde(default = "default_expansion")]
    pub raiderio_expansion_id: u32,
    #[serde(default = "default_sync_interval")]
    pub sync_interval_minutes: u64,
    /// Register slash commands in this guild only (instant), instead of globally.
    #[serde(default, deserialize_with = "empty_as_none")]
    pub dev_guild_id: Option<u64>,
}

/// Treat unset and blank variables (`FOO=` in `.env`) as `None`.
fn empty_as_none<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr,
    T::Err: Display,
{
    match Option::<String>::deserialize(d)?.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) => v.parse().map(Some).map_err(serde::de::Error::custom),
    }
}

fn default_expansion() -> u32 {
    11
}

fn default_sync_interval() -> u64 {
    60
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(envy::from_env::<Config>()?)
    }
}

// Manual Debug so secrets never end up in logs.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("discord_token", &"<redacted>")
            .field("database_url", &"<redacted>")
            .field("blizzard_configured", &self.blizzard_client_id.is_some())
            .field("wow_region", &self.wow_region)
            .field("raiderio_expansion_id", &self.raiderio_expansion_id)
            .field("sync_interval_minutes", &self.sync_interval_minutes)
            .field("dev_guild_id", &self.dev_guild_id.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(vars: &[(&str, &str)]) -> Result<Config, envy::Error> {
        let base = [("DISCORD_TOKEN", "t"), ("DATABASE_URL", "postgres://x")];
        envy::from_iter(
            base.iter()
                .chain(vars)
                .map(|(k, v)| (k.to_string(), v.to_string())),
        )
    }

    #[test]
    fn blank_optionals_are_none() {
        let c = parse(&[
            ("DEV_GUILD_ID", ""),
            ("BLIZZARD_CLIENT_ID", " "),
            ("WOW_REGION", "eu"),
        ])
        .unwrap();
        assert_eq!(c.dev_guild_id, None);
        assert_eq!(c.blizzard_client_id, None);
        assert_eq!(c.raiderio_expansion_id, 11);
    }

    #[test]
    fn values_parse() {
        let c = parse(&[("DEV_GUILD_ID", "123"), ("BLIZZARD_CLIENT_ID", "abc")]).unwrap();
        assert_eq!(c.dev_guild_id, Some(123));
        assert_eq!(c.blizzard_client_id.as_deref(), Some("abc"));
        assert!(parse(&[("DEV_GUILD_ID", "nope")]).is_err());
    }
}
