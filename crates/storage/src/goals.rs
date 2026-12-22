use std::collections::HashMap;

use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use readycheck_core::{CharacterId, Goal};
use sqlx::Row;
use sqlx::types::Json;

use crate::{Result, Store, id_to_db};

impl Store {
    /// Goals configured for a guild, in insertion order. `None` if the guild never configured any
    /// (callers then use [`Goal::defaults`]).
    pub async fn guild_goals(&self, guild_id: u64) -> Result<Option<Vec<Goal>>> {
        let rows = sqlx::query("SELECT goal FROM goals WHERE guild_id = $1 ORDER BY id")
            .bind(id_to_db(guild_id))
            .fetch_all(&self.pool)
            .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let goals = rows
            .into_iter()
            .map(|r| r.try_get::<Json<Goal>, _>("goal").map(|Json(g)| g))
            .collect::<std::result::Result<_, _>>()?;
        Ok(Some(goals))
    }

    /// Replace all goals of a guild. An empty list is the same as unconfigured (defaults apply).
    pub async fn set_guild_goals(&self, guild_id: u64, goals: &[Goal]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM goals WHERE guild_id = $1")
            .bind(id_to_db(guild_id))
            .execute(&mut *tx)
            .await?;
        for goal in goals {
            sqlx::query("INSERT INTO goals (guild_id, goal) VALUES ($1, $2)")
                .bind(id_to_db(guild_id))
                .bind(Json(goal))
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Forget a guild's goals, so defaults apply again.
    pub async fn reset_guild_goals(&self, guild_id: u64) -> Result<()> {
        sqlx::query("DELETE FROM goals WHERE guild_id = $1")
            .bind(id_to_db(guild_id))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Store a character's delve runs for the week starting at `week_start`.
    pub async fn set_delve_runs(
        &self,
        character: CharacterId,
        week_start: Timestamp,
        runs: u8,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO delve_reports (character_id, week_start, runs) VALUES ($1, $2, $3)
             ON CONFLICT (character_id) DO UPDATE SET
               week_start = EXCLUDED.week_start, runs = EXCLUDED.runs, reported_at = now()",
        )
        .bind(character.0)
        .bind(week_start.to_sqlx())
        .bind(i16::from(runs))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Delve runs reported for the week starting at `week_start`; older reports are ignored.
    pub async fn delve_runs(
        &self,
        ids: &[CharacterId],
        week_start: Timestamp,
    ) -> Result<HashMap<CharacterId, u8>> {
        let raw: Vec<i64> = ids.iter().map(|i| i.0).collect();
        let rows = sqlx::query(
            "SELECT character_id, runs FROM delve_reports WHERE character_id = ANY($1) AND week_start = $2",
        )
        .bind(raw)
        .bind(week_start.to_sqlx())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let runs: i16 = r.try_get("runs")?;
                Ok((
                    CharacterId(r.try_get("character_id")?),
                    u8::try_from(runs).unwrap_or(u8::MAX),
                ))
            })
            .collect()
    }
}
