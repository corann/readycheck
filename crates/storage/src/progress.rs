use std::collections::{BTreeMap, HashMap};

use jiff_sqlx::ToSqlx;
use readycheck_core::{CharacterId, CharacterProgress, DungeonBest};
use sqlx::Row;
use sqlx::types::Json;

use crate::{Error, Result, Store, time};

/// A progress snapshot plus whether Blizzard data (quests, achievements) was included.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredProgress {
    pub progress: CharacterProgress,
    pub has_blizzard: bool,
}

fn to_i32(ids: &std::collections::BTreeSet<u32>) -> Vec<i32> {
    ids.iter().map(|&i| i as i32).collect()
}

impl Store {
    /// Insert or replace the snapshot of a character.
    pub async fn save_progress(&self, stored: &StoredProgress) -> Result<()> {
        let p = &stored.progress;
        let weekly: Vec<i16> = p.weekly_runs.iter().map(|&l| i16::from(l)).collect();
        sqlx::query(
            "INSERT INTO progress_snapshots
               (character_id, fetched_at, rating, dungeon_best, weekly_runs, has_blizzard, completed_quests, achievements)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (character_id) DO UPDATE SET
               fetched_at = EXCLUDED.fetched_at, rating = EXCLUDED.rating,
               dungeon_best = EXCLUDED.dungeon_best, weekly_runs = EXCLUDED.weekly_runs,
               has_blizzard = EXCLUDED.has_blizzard, completed_quests = EXCLUDED.completed_quests,
               achievements = EXCLUDED.achievements",
        )
        .bind(p.character.0)
        .bind(p.fetched_at.to_sqlx())
        .bind(p.rating)
        .bind(Json(&p.dungeon_best))
        .bind(weekly)
        .bind(stored.has_blizzard)
        .bind(to_i32(&p.completed_quests))
        .bind(to_i32(&p.achievements))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Load snapshots for the given characters (missing ones are simply absent).
    pub async fn load_progress(
        &self,
        ids: &[CharacterId],
    ) -> Result<HashMap<CharacterId, StoredProgress>> {
        let raw: Vec<i64> = ids.iter().map(|i| i.0).collect();
        let rows = sqlx::query(
            "SELECT character_id, fetched_at, rating, dungeon_best, weekly_runs, has_blizzard,
                    completed_quests, achievements
             FROM progress_snapshots WHERE character_id = ANY($1)",
        )
        .bind(raw)
        .fetch_all(&self.pool)
        .await?;

        let mut out = HashMap::with_capacity(rows.len());
        for r in rows {
            let id = CharacterId(r.try_get("character_id")?);
            let Json(dungeon_best): Json<BTreeMap<String, DungeonBest>> =
                r.try_get("dungeon_best")?;
            let weekly: Vec<i16> = r.try_get("weekly_runs")?;
            let quests: Vec<i32> = r.try_get("completed_quests")?;
            let achievements: Vec<i32> = r.try_get("achievements")?;
            let weekly_runs = weekly
                .into_iter()
                .map(|l| u8::try_from(l).map_err(|_| Error::Corrupt(format!("key level {l}"))))
                .collect::<Result<_>>()?;
            out.insert(
                id,
                StoredProgress {
                    progress: CharacterProgress {
                        character: id,
                        fetched_at: time(&r, "fetched_at")?,
                        rating: r.try_get("rating")?,
                        dungeon_best,
                        weekly_runs,
                        completed_quests: quests.into_iter().map(|q| q as u32).collect(),
                        achievements: achievements.into_iter().map(|a| a as u32).collect(),
                    },
                    has_blizzard: r.try_get("has_blizzard")?,
                },
            );
        }
        Ok(out)
    }
}
