use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use readycheck_core::{Answer, CharacterId, CloseReason, ReadyCheck, ReadyCheckId, Response};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::{Error, Result, Store, id_from_db, id_to_db, time};

macro_rules! columns {
    () => {
        "id, guild_id, channel_id, message_id, initiator_id, note, created_at, deadline, \
         closed_at, close_reason, reminded"
    };
}

fn from_row(row: PgRow) -> Result<ReadyCheck> {
    let closed_at: Option<Timestamp> = row
        .try_get::<Option<jiff_sqlx::Timestamp>, _>("closed_at")?
        .map(|t| t.to_jiff());
    let reason: Option<String> = row.try_get("close_reason")?;
    let closed = match (closed_at, reason) {
        (Some(at), Some(reason)) => Some((at, reason.parse().map_err(Error::Corrupt)?)),
        _ => None,
    };
    let message_id: Option<i64> = row.try_get("message_id")?;
    Ok(ReadyCheck {
        id: ReadyCheckId(row.try_get("id")?),
        guild_id: id_from_db(row.try_get("guild_id")?),
        channel_id: id_from_db(row.try_get("channel_id")?),
        message_id: message_id.map(id_from_db),
        initiator_id: id_from_db(row.try_get("initiator_id")?),
        note: row.try_get("note")?,
        created_at: time(&row, "created_at")?,
        deadline: time(&row, "deadline")?,
        closed,
        reminded: row.try_get("reminded")?,
    })
}

/// Parameters for a new readycheck.
#[derive(Debug, Clone)]
pub struct NewReadyCheck {
    pub guild_id: u64,
    pub channel_id: u64,
    pub initiator_id: u64,
    pub note: Option<String>,
    pub deadline: Timestamp,
}

impl Store {
    /// Create a readycheck. Fails with [`Error::AlreadyExists`] if the guild has an open one.
    pub async fn create_readycheck(&self, new: &NewReadyCheck) -> Result<ReadyCheck> {
        let row = sqlx::query(concat!(
            "INSERT INTO readychecks (guild_id, channel_id, initiator_id, note, deadline)
             VALUES ($1, $2, $3, $4, $5) RETURNING ",
            columns!()
        ))
        .bind(id_to_db(new.guild_id))
        .bind(id_to_db(new.channel_id))
        .bind(id_to_db(new.initiator_id))
        .bind(&new.note)
        .bind(new.deadline.to_sqlx())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_unique_violation() => Error::AlreadyExists,
            _ => Error::Db(e),
        })?;
        from_row(row)
    }

    /// Delete a readycheck, e.g. when its status message could not be posted.
    pub async fn delete_readycheck(&self, id: ReadyCheckId) -> Result<()> {
        sqlx::query("DELETE FROM readychecks WHERE id = $1")
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn set_readycheck_message(&self, id: ReadyCheckId, message_id: u64) -> Result<()> {
        sqlx::query("UPDATE readychecks SET message_id = $1 WHERE id = $2")
            .bind(id_to_db(message_id))
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn readycheck(&self, id: ReadyCheckId) -> Result<Option<ReadyCheck>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM readychecks WHERE id = $1"
        ))
        .bind(id.0)
        .fetch_optional(&self.pool)
        .await?;
        row.map(from_row).transpose()
    }

    pub async fn open_readycheck_in_guild(&self, guild_id: u64) -> Result<Option<ReadyCheck>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM readychecks WHERE guild_id = $1 AND closed_at IS NULL"
        ))
        .bind(id_to_db(guild_id))
        .fetch_optional(&self.pool)
        .await?;
        row.map(from_row).transpose()
    }

    /// The open readycheck of a guild, or else the most recently created one.
    pub async fn latest_readycheck_in_guild(&self, guild_id: u64) -> Result<Option<ReadyCheck>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM readychecks WHERE guild_id = $1 ORDER BY (closed_at IS NULL) DESC, id DESC LIMIT 1"
        ))
        .bind(id_to_db(guild_id))
        .fetch_optional(&self.pool)
        .await?;
        row.map(from_row).transpose()
    }

    pub async fn open_readychecks(&self) -> Result<Vec<ReadyCheck>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM readychecks WHERE closed_at IS NULL ORDER BY id"
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(from_row).collect()
    }

    /// Close an open readycheck. Returns `false` if it was already closed, so exactly one caller
    /// wins when a timeout and a last answer race. The winner posts the summary and then calls
    /// [`Store::mark_summary_posted`].
    pub async fn close_readycheck(
        &self,
        id: ReadyCheckId,
        reason: CloseReason,
        at: Timestamp,
    ) -> Result<bool> {
        let res = sqlx::query(
            "UPDATE readychecks SET closed_at = $1, close_reason = $2, summary_pending = true
             WHERE id = $3 AND closed_at IS NULL",
        )
        .bind(at.to_sqlx())
        .bind(reason.as_str())
        .bind(id.0)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn mark_summary_posted(&self, id: ReadyCheckId) -> Result<()> {
        sqlx::query("UPDATE readychecks SET summary_pending = false WHERE id = $1")
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Readychecks closed between `from` and `to` whose summary was never posted.
    pub async fn unposted_summaries(
        &self,
        from: Timestamp,
        to: Timestamp,
    ) -> Result<Vec<ReadyCheck>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM readychecks WHERE summary_pending AND closed_at BETWEEN $1 AND $2 ORDER BY id"
        ))
        .bind(from.to_sqlx())
        .bind(to.to_sqlx())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(from_row).collect()
    }

    /// Mark the reminder as sent. Returns `false` if it was already marked (or closed).
    pub async fn mark_readycheck_reminded(&self, id: ReadyCheckId) -> Result<bool> {
        let res = sqlx::query(
            "UPDATE readychecks SET reminded = true WHERE id = $1 AND NOT reminded AND closed_at IS NULL",
        )
        .bind(id.0)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Insert or replace a player's answer. The player must exist.
    pub async fn save_response(&self, id: ReadyCheckId, response: &Response) -> Result<()> {
        let (answer, characters, preferences): (&str, Vec<i64>, Vec<String>) =
            match &response.answer {
                Answer::Join {
                    characters,
                    preferences,
                } => (
                    "join",
                    characters.iter().map(|c| c.0).collect(),
                    preferences.iter().map(|p| p.as_str().to_owned()).collect(),
                ),
                Answer::Decline => ("decline", Vec::new(), Vec::new()),
            };
        sqlx::query(
            "INSERT INTO readycheck_responses (readycheck_id, player_id, answer, character_ids, preferences, answered_at)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (readycheck_id, player_id) DO UPDATE SET
               answer = EXCLUDED.answer, character_ids = EXCLUDED.character_ids,
               preferences = EXCLUDED.preferences, answered_at = EXCLUDED.answered_at",
        )
        .bind(id.0)
        .bind(id_to_db(response.player_id))
        .bind(answer)
        .bind(characters)
        .bind(preferences)
        .bind(response.answered_at.to_sqlx())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn responses(&self, id: ReadyCheckId) -> Result<Vec<Response>> {
        let rows = sqlx::query(
            "SELECT player_id, answer, character_ids, preferences, answered_at
             FROM readycheck_responses WHERE readycheck_id = $1 ORDER BY answered_at",
        )
        .bind(id.0)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let answer: String = r.try_get("answer")?;
                let answer = match answer.as_str() {
                    "join" => {
                        let chars: Vec<i64> = r.try_get("character_ids")?;
                        let prefs: Vec<String> = r.try_get("preferences")?;
                        Answer::Join {
                            characters: chars.into_iter().map(CharacterId).collect(),
                            preferences: prefs
                                .iter()
                                .map(|p| p.parse())
                                .collect::<std::result::Result<_, _>>()
                                .map_err(Error::Corrupt)?,
                        }
                    }
                    "decline" => Answer::Decline,
                    other => return Err(Error::Corrupt(format!("answer `{other}`"))),
                };
                Ok(Response {
                    player_id: id_from_db(r.try_get("player_id")?),
                    answer,
                    answered_at: time(&r, "answered_at")?,
                })
            })
            .collect()
    }
}
