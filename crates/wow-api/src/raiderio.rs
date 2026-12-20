//! Raider.IO client: Mythic+ best runs, rating, weekly runs and season data. No auth required.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use readycheck_core::{Dungeon, DungeonBest, Region, Role, Season};
use serde::Deserialize;

use crate::{Result, check_status};

const API: &str = "raider.io";
const BASE_URL: &str = "https://raider.io/api/v1";
const PROFILE_FIELDS: &str = "mythic_plus_scores_by_season:current,mythic_plus_best_runs,mythic_plus_weekly_highest_level_runs";

#[derive(Debug, Clone)]
pub struct RaiderIoClient {
    http: reqwest::Client,
    region: Region,
}

impl RaiderIoClient {
    pub fn new(http: reqwest::Client, region: Region) -> Self {
        Self { http, region }
    }

    /// Fetch a character's Mythic+ profile. Unknown characters yield [`crate::Error::NotFound`].
    pub async fn profile(&self, realm_slug: &str, name: &str) -> Result<Profile> {
        let resp = self
            .http
            .get(format!("{BASE_URL}/characters/profile"))
            .query(&[
                ("region", self.region.as_str()),
                ("realm", realm_slug),
                ("name", name),
                ("fields", PROFILE_FIELDS),
            ])
            .send()
            .await?;
        // Raider.IO answers 400 "Could not find requested character" for unknown characters.
        Ok(check_status(API, resp, &[400, 404])?.json().await?)
    }

    /// The current main Mythic+ season of `expansion_id`, if one is running at `now`.
    pub async fn current_season(
        &self,
        expansion_id: u32,
        now: DateTime<Utc>,
    ) -> Result<Option<Season>> {
        let resp = self
            .http
            .get(format!("{BASE_URL}/mythic-plus/static-data"))
            .query(&[("expansion_id", expansion_id)])
            .send()
            .await?;
        let data: StaticData = check_status(API, resp, &[])?.json().await?;
        Ok(data.current_season(self.region, now))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Profile {
    pub name: String,
    pub class: String,
    /// Realm display name, e.g. `Argent Dawn`.
    pub realm: String,
    #[serde(default)]
    pub active_spec_role: Option<String>,
    #[serde(default)]
    pub mythic_plus_scores_by_season: Vec<SeasonScores>,
    #[serde(default)]
    pub mythic_plus_best_runs: Vec<Run>,
    #[serde(default)]
    pub mythic_plus_weekly_highest_level_runs: Vec<Run>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonScores {
    pub season: String,
    pub scores: Scores,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Scores {
    #[serde(default)]
    pub all: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Run {
    pub short_name: String,
    pub mythic_level: u8,
    #[serde(default)]
    pub num_keystone_upgrades: u8,
}

impl Profile {
    /// Role of the currently active spec, if Raider.IO reports one.
    pub fn active_role(&self) -> Option<Role> {
        self.active_spec_role
            .as_deref()
            .and_then(|r| r.parse().ok())
    }

    /// Overall rating of the current season.
    pub fn rating(&self) -> f32 {
        self.mythic_plus_scores_by_season
            .first()
            .map(|s| s.scores.all)
            .unwrap_or(0.0)
    }

    /// Best run per dungeon. A run counts as timed if it upgraded the key.
    pub fn dungeon_best(&self) -> BTreeMap<String, DungeonBest> {
        let mut best: BTreeMap<String, DungeonBest> = BTreeMap::new();
        for run in &self.mythic_plus_best_runs {
            let candidate = DungeonBest {
                level: run.mythic_level,
                timed: run.num_keystone_upgrades > 0,
            };
            best.entry(run.short_name.clone())
                .and_modify(|b| {
                    if (candidate.timed, candidate.level) > (b.timed, b.level) {
                        *b = candidate;
                    }
                })
                .or_insert(candidate);
        }
        best
    }

    /// Key levels of this week's highest runs.
    pub fn weekly_levels(&self) -> Vec<u8> {
        self.mythic_plus_weekly_highest_level_runs
            .iter()
            .map(|r| r.mythic_level)
            .collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct StaticData {
    pub seasons: Vec<StaticSeason>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StaticSeason {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub is_main_season: bool,
    pub starts: BTreeMap<String, Option<DateTime<Utc>>>,
    pub ends: BTreeMap<String, Option<DateTime<Utc>>>,
    pub dungeons: Vec<StaticDungeon>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StaticDungeon {
    pub short_name: String,
    pub name: String,
}

impl StaticData {
    pub fn current_season(&self, region: Region, now: DateTime<Utc>) -> Option<Season> {
        let key = region.as_str();
        self.seasons
            .iter()
            .filter(|s| s.is_main_season)
            .find(|s| {
                let started = s
                    .starts
                    .get(key)
                    .copied()
                    .flatten()
                    .is_some_and(|t| t <= now);
                let ended = s.ends.get(key).copied().flatten().is_some_and(|t| t <= now);
                started && !ended
            })
            .map(|s| Season {
                slug: s.slug.clone(),
                name: s.name.clone(),
                dungeons: s
                    .dungeons
                    .iter()
                    .map(|d| Dungeon {
                        short_name: d.short_name.clone(),
                        name: d.name.clone(),
                    })
                    .collect(),
            })
    }
}
