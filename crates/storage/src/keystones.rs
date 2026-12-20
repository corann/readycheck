use std::collections::HashMap;

use chrono::{DateTime, Utc};
use readycheck_core::{CharacterId, Keystone};
use sqlx::Row;

use crate::{Result, Store};

/// A keystone report with the time it was made.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredKeystone {
    pub keystone: Keystone,
    pub reported_at: DateTime<Utc>,
}

impl Store {
    /// Store the keystone a character holds in the week starting at `week_start`.
    pub async fn set_keystone(
        &self,
        character: CharacterId,
        week_start: DateTime<Utc>,
        keystone: &Keystone,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO keystones (character_id, week_start, dungeon, level) VALUES ($1, $2, $3, $4)
             ON CONFLICT (character_id) DO UPDATE SET
               week_start = EXCLUDED.week_start, dungeon = EXCLUDED.dungeon,
               level = EXCLUDED.level, reported_at = now()",
        )
        .bind(character.0)
        .bind(week_start)
        .bind(&keystone.dungeon)
        .bind(i16::from(keystone.level))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Forget a character's keystone. Returns whether there was one.
    pub async fn clear_keystone(&self, character: CharacterId) -> Result<bool> {
        let done = sqlx::query("DELETE FROM keystones WHERE character_id = $1")
            .bind(character.0)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Keystones reported for the week starting at `week_start`; older reports are ignored.
    pub async fn keystones(
        &self,
        ids: &[CharacterId],
        week_start: DateTime<Utc>,
    ) -> Result<HashMap<CharacterId, StoredKeystone>> {
        let raw: Vec<i64> = ids.iter().map(|i| i.0).collect();
        let rows = sqlx::query(
            "SELECT character_id, dungeon, level, reported_at FROM keystones
             WHERE character_id = ANY($1) AND week_start = $2",
        )
        .bind(raw)
        .bind(week_start)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let level: i16 = r.try_get("level")?;
                Ok((
                    CharacterId(r.try_get("character_id")?),
                    StoredKeystone {
                        keystone: Keystone {
                            dungeon: r.try_get("dungeon")?,
                            level: u8::try_from(level).unwrap_or(u8::MAX),
                        },
                        reported_at: r.try_get("reported_at")?,
                    },
                ))
            })
            .collect()
    }
}
