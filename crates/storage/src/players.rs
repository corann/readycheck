use readycheck_core::{Player, PlayerKind};
use sqlx::Row;

use crate::{Error, Result, Store, id_from_db, id_to_db};

impl Store {
    /// Create the player or refresh their display name. Keeps an existing `kind`.
    pub async fn upsert_player(&self, discord_id: u64, display_name: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO players (discord_id, display_name) VALUES ($1, $2)
             ON CONFLICT (discord_id) DO UPDATE SET display_name = EXCLUDED.display_name",
        )
        .bind(id_to_db(discord_id))
        .bind(display_name)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn set_player_kind(
        &self,
        discord_id: u64,
        display_name: &str,
        kind: PlayerKind,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO players (discord_id, display_name, kind) VALUES ($1, $2, $3)
             ON CONFLICT (discord_id) DO UPDATE SET kind = EXCLUDED.kind",
        )
        .bind(id_to_db(discord_id))
        .bind(display_name)
        .bind(kind.as_str())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_players(&self) -> Result<Vec<Player>> {
        let rows =
            sqlx::query("SELECT discord_id, display_name, kind FROM players ORDER BY display_name")
                .fetch_all(&self.pool)
                .await?;
        rows.into_iter()
            .map(|r| {
                let kind: String = r.try_get("kind")?;
                Ok(Player {
                    discord_id: id_from_db(r.try_get("discord_id")?),
                    display_name: r.try_get("display_name")?,
                    kind: kind.parse().map_err(Error::Corrupt)?,
                })
            })
            .collect()
    }
}
