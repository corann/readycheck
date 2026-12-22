use jiff::tz::TimeZone;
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
    /// Servers the bot answers in, comma separated; empty means every server (and DMs).
    #[serde(default, deserialize_with = "id_list")]
    pub allowed_guild_ids: Vec<u64>,
    /// Address of the health endpoint for Kubernetes probes; set it empty to disable.
    #[serde(default = "default_health_addr", deserialize_with = "empty_as_none")]
    pub health_addr: Option<std::net::SocketAddr>,
    /// Time zone in which `/readycheck start:20:00` is meant (IANA name, e.g. `Europe/Berlin`).
    #[serde(default = "default_timezone", deserialize_with = "parse_timezone")]
    pub timezone: TimeZone,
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

/// Comma-separated Discord ids; blank means none.
fn id_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u64>, D::Error> {
    String::deserialize(d)?
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().map_err(serde::de::Error::custom))
        .collect()
}

fn default_expansion() -> u32 {
    11
}

fn default_sync_interval() -> u64 {
    60
}

fn default_timezone() -> TimeZone {
    // The database is compiled in, so this zone always exists.
    TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)
}

fn parse_timezone<'de, D: Deserializer<'de>>(d: D) -> Result<TimeZone, D::Error> {
    let name = String::deserialize(d)?;
    let name = name.trim();
    if name.is_empty() {
        return Ok(default_timezone());
    }
    TimeZone::get(name).map_err(|_| serde::de::Error::custom(format!("unknown time zone {name:?}")))
}

fn default_health_addr() -> Option<std::net::SocketAddr> {
    Some(std::net::SocketAddr::from(([0, 0, 0, 0], 8080)))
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
            .field("allowed_guilds", &self.allowed_guild_ids.len())
            .field("health_addr", &self.health_addr)
            .field("timezone", &self.timezone.iana_name())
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

    #[test]
    fn allowed_guilds_are_a_list() {
        assert!(parse(&[]).unwrap().allowed_guild_ids.is_empty());
        let list = |v| parse(&[("ALLOWED_GUILD_IDS", v)]);
        assert!(list("").unwrap().allowed_guild_ids.is_empty());
        assert_eq!(list("1, 23,").unwrap().allowed_guild_ids, [1, 23]);
        // A typo must not silently open the bot to everyone.
        assert!(list("1,x").is_err());
    }

    #[test]
    fn timezone_defaults_and_parses() {
        let zone = |vars| parse(vars).unwrap().timezone;
        assert_eq!(zone(&[]).iana_name(), Some("Europe/Berlin"));
        assert_eq!(zone(&[("TIMEZONE", "")]).iana_name(), Some("Europe/Berlin"));
        assert_eq!(
            zone(&[("TIMEZONE", "America/New_York")]).iana_name(),
            Some("America/New_York")
        );
        assert!(parse(&[("TIMEZONE", "Mars/Olympus")]).is_err());
    }

    #[test]
    fn health_addr_defaults_and_can_be_disabled() {
        assert_eq!(
            parse(&[]).unwrap().health_addr,
            Some(([0, 0, 0, 0], 8080).into())
        );
        assert_eq!(parse(&[("HEALTH_ADDR", "")]).unwrap().health_addr, None);
        assert_eq!(
            parse(&[("HEALTH_ADDR", "127.0.0.1:9090")])
                .unwrap()
                .health_addr,
            Some(([127, 0, 0, 1], 9090).into())
        );
    }
}
