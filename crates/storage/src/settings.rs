use readycheck_core::realm::Realm;
use sqlx::Row;

use crate::{Result, Store, id_to_db};

impl Store {
    /// The realm `/char add` uses in this guild when none is given.
    pub async fn guild_default_realm(&self, guild_id: u64) -> Result<Option<Realm>> {
        let row = sqlx::query(
            "SELECT default_realm_slug, default_realm_name FROM guild_settings \
             WHERE guild_id = $1 AND default_realm_slug IS NOT NULL",
        )
        .bind(id_to_db(guild_id))
        .fetch_optional(&self.pool)
        .await?;
        row.map(|r| {
            Ok(Realm {
                slug: r.try_get("default_realm_slug")?,
                name: r.try_get("default_realm_name")?,
            })
        })
        .transpose()
    }

    /// Set or (with `None`) clear the guild's default realm.
    pub async fn set_guild_default_realm(
        &self,
        guild_id: u64,
        realm: Option<&Realm>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO guild_settings (guild_id, default_realm_slug, default_realm_name) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (guild_id) DO UPDATE SET default_realm_slug = EXCLUDED.default_realm_slug, \
             default_realm_name = EXCLUDED.default_realm_name, updated_at = now()",
        )
        .bind(id_to_db(guild_id))
        .bind(realm.map(|r| r.slug.as_str()))
        .bind(realm.map(|r| r.name.as_str()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Realms of registered characters, by name; the realm suggestions when the Blizzard realm
    /// list is not available.
    pub async fn known_realms(&self) -> Result<Vec<Realm>> {
        let rows = sqlx::query(
            "SELECT DISTINCT ON (realm_slug) realm_slug, realm_name FROM characters \
             ORDER BY realm_slug, created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut realms = rows
            .into_iter()
            .map(|r| {
                Ok(Realm {
                    slug: r.try_get("realm_slug")?,
                    name: r.try_get("realm_name")?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        realms.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(realms)
    }
}
