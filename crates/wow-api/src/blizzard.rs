//! Blizzard WoW API client: profile, completed quests, achievements.
//! Authenticates with the OAuth client-credentials flow and caches the token.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use readycheck_core::Region;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

use crate::{Error, Result, check_status};

const API: &str = "blizzard";
const TOKEN_URL: &str = "https://oauth.battle.net/token";

#[derive(Clone)]
pub struct BlizzardCredentials {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for BlizzardCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlizzardCredentials")
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct BlizzardClient {
    http: reqwest::Client,
    region: Region,
    credentials: BlizzardCredentials,
    token: Arc<Mutex<Option<(String, Instant)>>>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

impl BlizzardClient {
    pub fn new(http: reqwest::Client, region: Region, credentials: BlizzardCredentials) -> Self {
        Self {
            http,
            region,
            credentials,
            token: Arc::new(Mutex::new(None)),
        }
    }

    async fn token(&self) -> Result<String> {
        let mut guard = self.token.lock().await;
        if let Some((token, valid_until)) = guard.as_ref()
            && Instant::now() < *valid_until
        {
            return Ok(token.clone());
        }
        let resp = self
            .http
            .post(TOKEN_URL)
            .basic_auth(
                &self.credentials.client_id,
                Some(&self.credentials.client_secret),
            )
            .form(&[("grant_type", "client_credentials")])
            .send()
            .await?;
        let token: TokenResponse = check_status(API, resp, &[])?.json().await?;
        // Renew a minute early.
        let valid_until = Instant::now() + Duration::from_secs(token.expires_in.saturating_sub(60));
        *guard = Some((token.access_token.clone(), valid_until));
        Ok(token.access_token)
    }

    /// GET `https://{region}.api.blizzard.com/{segments}` in the profile namespace.
    async fn get<T: DeserializeOwned>(&self, segments: &[&str]) -> Result<T> {
        self.get_in("profile", segments).await
    }

    /// GET `https://{region}.api.blizzard.com/{segments}` in `{namespace}-{region}`.
    async fn get_in<T: DeserializeOwned>(&self, namespace: &str, segments: &[&str]) -> Result<T> {
        let mut url = reqwest::Url::parse(&format!(
            "https://{}.api.blizzard.com",
            self.region.as_str()
        ))
        .map_err(|e| Error::Url(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|()| Error::Url("cannot be a base".to_owned()))?
            .extend(segments);
        let token = self.token().await?;
        let resp = self
            .http
            .get(url)
            .bearer_auth(token)
            .query(&[
                ("namespace", format!("{namespace}-{}", self.region.as_str())),
                ("locale", "en_GB".to_owned()),
            ])
            .send()
            .await?;
        Ok(check_status(API, resp, &[404])?.json().await?)
    }

    /// GET `/profile/wow/character/{realm}/{name}{suffix}`.
    async fn character_get<T: DeserializeOwned>(
        &self,
        realm_slug: &str,
        name: &str,
        suffix: &[&str],
    ) -> Result<T> {
        let name = name.to_lowercase();
        let mut segments = vec!["profile", "wow", "character", realm_slug, &name];
        segments.extend_from_slice(suffix);
        self.get(&segments).await
    }

    pub async fn profile(&self, realm_slug: &str, name: &str) -> Result<Profile> {
        self.character_get(realm_slug, name, &[]).await
    }

    pub async fn completed_quests(&self, realm_slug: &str, name: &str) -> Result<BTreeSet<u32>> {
        let resp: CompletedQuests = self
            .character_get(realm_slug, name, &["quests", "completed"])
            .await?;
        Ok(resp.quest_ids())
    }

    pub async fn achievements(&self, realm_slug: &str, name: &str) -> Result<BTreeSet<u32>> {
        let resp: Achievements = self
            .character_get(realm_slug, name, &["achievements"])
            .await?;
        Ok(resp.completed_ids())
    }

    /// Completion timestamps of all completed achievements, to recognise characters of the
    /// same account (see `readycheck_core::account`).
    pub async fn achievement_timestamps(
        &self,
        realm_slug: &str,
        name: &str,
    ) -> Result<HashMap<u32, i64>> {
        let resp: Achievements = self
            .character_get(realm_slug, name, &["achievements"])
            .await?;
        Ok(resp.timestamps())
    }

    /// All realms of the region, sorted by name (dynamic namespace: the list changes when
    /// realms are added or merged).
    pub async fn realms(&self) -> Result<Vec<readycheck_core::realm::Realm>> {
        let resp: RealmIndex = self
            .get_in("dynamic", &["data", "wow", "realm", "index"])
            .await?;
        Ok(resp.into_realms())
    }

    /// Members of a guild.
    pub async fn guild_roster(
        &self,
        realm_slug: &str,
        guild_slug: &str,
    ) -> Result<Vec<RosterMember>> {
        let resp: GuildRoster = self
            .get(&["data", "wow", "guild", realm_slug, guild_slug, "roster"])
            .await?;
        Ok(resp.members.into_iter().map(|m| m.character).collect())
    }
}

/// Response of `/data/wow/realm/index`.
#[derive(Debug, Clone, Deserialize)]
pub struct RealmIndex {
    #[serde(default)]
    realms: Vec<RealmEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct RealmEntry {
    name: String,
    slug: String,
}

impl RealmIndex {
    /// The realms, sorted by name.
    pub fn into_realms(self) -> Vec<readycheck_core::realm::Realm> {
        let mut realms: Vec<_> = self
            .realms
            .into_iter()
            .map(|r| readycheck_core::realm::Realm {
                name: r.name,
                slug: r.slug,
            })
            .collect();
        realms.sort_by(|a, b| a.name.cmp(&b.name));
        realms
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Profile {
    pub name: String,
    pub level: u32,
    pub realm: NamedRef,
    pub character_class: NamedRef,
    #[serde(default)]
    pub guild: Option<GuildRef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GuildRef {
    pub name: String,
    #[serde(default)]
    pub slug: Option<String>,
    pub realm: NamedRef,
}

impl GuildRef {
    /// The guild's URL slug, derived from its name if the API leaves it out.
    pub fn slug(&self) -> String {
        self.slug
            .clone()
            .unwrap_or_else(|| readycheck_core::realm::slugify(&self.name))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct GuildRoster {
    #[serde(default)]
    pub members: Vec<GuildMember>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GuildMember {
    pub character: RosterMember,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RosterMember {
    pub name: String,
    pub level: u32,
    pub realm: RealmRef,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RealmRef {
    pub slug: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NamedRef {
    #[serde(default)]
    pub id: Option<u32>,
    pub name: String,
    #[serde(default)]
    pub slug: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CompletedQuests {
    #[serde(default)]
    pub quests: Vec<IdRef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IdRef {
    pub id: u32,
}

impl CompletedQuests {
    pub fn quest_ids(&self) -> BTreeSet<u32> {
        self.quests.iter().map(|q| q.id).collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Achievements {
    #[serde(default)]
    pub achievements: Vec<AchievementEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AchievementEntry {
    pub id: u32,
    #[serde(default)]
    pub completed_timestamp: Option<i64>,
}

impl Achievements {
    /// Ids of achievements that are actually completed (in-progress ones have no timestamp).
    pub fn completed_ids(&self) -> BTreeSet<u32> {
        self.achievements
            .iter()
            .filter(|a| a.completed_timestamp.is_some())
            .map(|a| a.id)
            .collect()
    }

    /// Achievement id → completion timestamp, for completed achievements only.
    pub fn timestamps(&self) -> HashMap<u32, i64> {
        self.achievements
            .iter()
            .filter_map(|a| a.completed_timestamp.map(|t| (a.id, t)))
            .collect()
    }
}
