//! PostgreSQL persistence for Readycheck.

mod characters;
mod goals;
mod keystones;
mod players;
mod progress;
mod readychecks;
mod settings;

pub use keystones::StoredKeystone;
pub use progress::StoredProgress;
pub use readychecks::NewReadyCheck;

use sqlx::postgres::{PgPool, PgPoolOptions};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// Unique constraint hit: character already registered, or a readycheck already open.
    #[error("already exists")]
    AlreadyExists,
    #[error("invalid data in database: {0}")]
    Corrupt(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Shared database handle.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    /// Connect to Postgres and run pending migrations.
    pub async fn connect(database_url: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect(database_url)
            .await?;
        let store = Self::from_pool(pool).await?;
        tracing::info!("database connected, migrations applied");
        Ok(store)
    }

    /// Wrap an existing pool and run pending migrations.
    pub async fn from_pool(pool: PgPool) -> Result<Self> {
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Cheap round trip to check that the database answers.
    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }
}

/// Discord ids are u64; Postgres has no unsigned type, so they are bit-cast.
pub(crate) fn id_to_db(id: u64) -> i64 {
    id as i64
}

pub(crate) fn id_from_db(id: i64) -> u64 {
    id as u64
}

/// Read a non-null `TIMESTAMPTZ` column.
pub(crate) fn time(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> std::result::Result<jiff::Timestamp, sqlx::Error> {
    use sqlx::Row;
    Ok(row.try_get::<jiff_sqlx::Timestamp, _>(column)?.to_jiff())
}
