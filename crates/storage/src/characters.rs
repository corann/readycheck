use readycheck_core::{Character, CharacterId, NewCharacter, Role};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::{Error, Result, Store, id_from_db, id_to_db};

macro_rules! columns {
    () => {
        "id, owner_discord_id, name, realm_slug, realm_name, region, class, roles"
    };
}

fn roles_to_db(roles: &[Role]) -> Vec<String> {
    roles.iter().map(|r| r.as_str().to_owned()).collect()
}

fn from_row(row: PgRow) -> Result<Character> {
    let region: String = row.try_get("region")?;
    let roles: Vec<String> = row.try_get("roles")?;
    Ok(Character {
        id: CharacterId(row.try_get("id")?),
        owner_discord_id: id_from_db(row.try_get("owner_discord_id")?),
        name: row.try_get("name")?,
        realm_slug: row.try_get("realm_slug")?,
        realm_name: row.try_get("realm_name")?,
        region: region.parse().map_err(Error::Corrupt)?,
        class: row.try_get("class")?,
        roles: roles
            .iter()
            .map(|r| r.parse())
            .collect::<std::result::Result<_, _>>()
            .map_err(Error::Corrupt)?,
    })
}

impl Store {
    /// Register a character. The owner must exist (see [`Store::upsert_player`]).
    pub async fn add_character(&self, new: &NewCharacter) -> Result<Character> {
        let row = sqlx::query(concat!(
            "INSERT INTO characters (owner_discord_id, name, realm_slug, realm_name, region, class, roles)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING ",
            columns!(),
            ""
        ))
        .bind(id_to_db(new.owner_discord_id))
        .bind(&new.name)
        .bind(&new.realm_slug)
        .bind(&new.realm_name)
        .bind(new.region.as_str())
        .bind(&new.class)
        .bind(roles_to_db(&new.roles))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_unique_violation() => Error::AlreadyExists,
            _ => Error::Db(e),
        })?;
        from_row(row)
    }

    /// Remove a character owned by `owner`. Returns whether a row was deleted.
    pub async fn remove_character(&self, owner: u64, id: CharacterId) -> Result<bool> {
        let res = sqlx::query("DELETE FROM characters WHERE id = $1 AND owner_discord_id = $2")
            .bind(id.0)
            .bind(id_to_db(owner))
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Replace the roles of a character owned by `owner`. Returns whether it exists.
    pub async fn set_character_roles(
        &self,
        owner: u64,
        id: CharacterId,
        roles: &[Role],
    ) -> Result<bool> {
        let res =
            sqlx::query("UPDATE characters SET roles = $1 WHERE id = $2 AND owner_discord_id = $3")
                .bind(roles_to_db(roles))
                .bind(id.0)
                .bind(id_to_db(owner))
                .execute(&self.pool)
                .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn characters_of(&self, owner: u64) -> Result<Vec<Character>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM characters WHERE owner_discord_id = $1 ORDER BY name"
        ))
        .bind(id_to_db(owner))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(from_row).collect()
    }

    pub async fn all_characters(&self) -> Result<Vec<Character>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM characters ORDER BY id"
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(from_row).collect()
    }
}
