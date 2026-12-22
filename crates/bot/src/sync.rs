//! Fetch character progress from the APIs and store snapshots.

use std::collections::BTreeSet;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use readycheck_core::{Character, CharacterProgress, Role};
use readycheck_storage::StoredProgress;
use readycheck_wowapi::Error as ApiError;

use crate::app::{App, Data};

/// Pause between characters during a bulk sync, to be polite to the APIs.
const BULK_DELAY: Duration = Duration::from_millis(1500);

/// Result of looking up a character before registering it.
pub struct FoundCharacter {
    pub name: String,
    pub realm_name: String,
    pub class: String,
    pub active_role: Option<Role>,
}

/// Look a character up on Raider.IO, falling back to the Blizzard API.
pub async fn lookup(app: &App, realm_slug: &str, name: &str) -> Result<FoundCharacter, ApiError> {
    match app.raiderio.profile(realm_slug, name).await {
        Ok(p) => Ok(FoundCharacter {
            active_role: p.active_role(),
            name: p.name,
            realm_name: p.realm,
            class: p.class,
        }),
        Err(ApiError::NotFound) => match &app.blizzard {
            Some(bnet) => {
                let p = bnet.profile(realm_slug, name).await?;
                Ok(FoundCharacter {
                    name: p.name,
                    realm_name: p.realm.name,
                    class: p.character_class.name,
                    active_role: None,
                })
            }
            None => Err(ApiError::NotFound),
        },
        Err(e) => Err(e),
    }
}

/// Refresh the current season from Raider.IO.
pub async fn refresh_season(app: &App) {
    match app
        .raiderio
        .current_season(app.expansion_id, Timestamp::now())
        .await
    {
        Ok(Some(season)) => {
            tracing::info!(season = %season.slug, dungeons = season.dungeons.len(), "season refreshed");
            *app.season.write().await = Some(season);
        }
        Ok(None) => tracing::warn!(expansion = app.expansion_id, "no current season found"),
        Err(e) => tracing::warn!(error = %e, "season refresh failed"),
    }
}

/// Fetch and store the progress of one character.
pub async fn sync_character(app: &App, c: &Character) -> anyhow::Result<StoredProgress> {
    let rio = app.raiderio.profile(&c.realm_slug, &c.name).await?;

    let (has_blizzard, completed_quests, achievements) = match &app.blizzard {
        Some(bnet) => {
            let quests = bnet.completed_quests(&c.realm_slug, &c.name).await;
            let achievements = bnet.achievements(&c.realm_slug, &c.name).await;
            match (quests, achievements) {
                (Ok(q), Ok(a)) => (true, q, a),
                (q, a) => {
                    let err = q.err().or(a.err()).map(|e| e.to_string());
                    tracing::warn!(character = c.id.0, error = ?err, "blizzard data unavailable");
                    (false, BTreeSet::new(), BTreeSet::new())
                }
            }
        }
        None => (false, BTreeSet::new(), BTreeSet::new()),
    };

    let stored = StoredProgress {
        progress: CharacterProgress {
            character: c.id,
            fetched_at: Timestamp::now(),
            rating: rio.rating(),
            dungeon_best: rio.dungeon_best(),
            weekly_runs: rio.weekly_levels(),
            completed_quests,
            achievements,
        },
        has_blizzard,
    };
    app.store.save_progress(&stored).await?;
    Ok(stored)
}

/// Sync a list of characters sequentially. Returns (succeeded, failed).
pub async fn sync_many(app: &App, characters: &[Character]) -> (usize, usize) {
    let (mut ok, mut failed) = (0, 0);
    for (i, c) in characters.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(BULK_DELAY).await;
        }
        match sync_character(app, c).await {
            Ok(_) => ok += 1,
            Err(e) => {
                failed += 1;
                tracing::warn!(character = c.id.0, error = %e, "sync failed");
            }
        }
    }
    (ok, failed)
}

/// Re-sync those of `ids` whose snapshot is missing or older than `max_age`.
pub async fn refresh_stale(
    app: &App,
    ids: &[readycheck_core::CharacterId],
    max_age: SignedDuration,
) {
    let result = async {
        let snapshots = app.store.load_progress(ids).await?;
        let cutoff = Timestamp::now() - max_age;
        let stale: Vec<Character> = app
            .store
            .all_characters()
            .await?
            .into_iter()
            .filter(|c| ids.contains(&c.id))
            .filter(|c| {
                snapshots
                    .get(&c.id)
                    .is_none_or(|s| s.progress.fetched_at < cutoff)
            })
            .collect();
        let (ok, failed) = sync_many(app, &stale).await;
        anyhow::Ok((ok, failed))
    }
    .await;
    match result {
        Ok((ok, failed)) if ok + failed > 0 => {
            tracing::info!(ok, failed, "refreshed stale characters")
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "refreshing stale characters failed"),
    }
}

/// Background job: refresh the season and all characters every `interval`.
pub fn spawn_background(app: Data, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            refresh_season(&app).await;
            match app.store.all_characters().await {
                Ok(chars) => {
                    let (ok, failed) = sync_many(&app, &chars).await;
                    tracing::info!(ok, failed, "background sync done");
                }
                Err(e) => tracing::error!(error = %e, "loading characters failed"),
            }
        }
    });
}

/// How often game data that changes with patches (quest lines, realms) is downloaded again.
const DAILY_REFRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// Background job: load the game's quest lines and the realm list now and once a day.
pub fn spawn_daily_data(app: Data) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(DAILY_REFRESH);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Some(blizzard) = &app.blizzard {
                match blizzard.realms().await {
                    Ok(realms) => {
                        tracing::info!(realms = realms.len(), "realms loaded");
                        *app.realms.write().await = std::sync::Arc::new(realms);
                    }
                    Err(e) => tracing::warn!(error = %e, "loading realms failed"),
                }
            }
            match readycheck_wowapi::wago::fetch_quest_lines(&app.http).await {
                Ok(lines) => {
                    tracing::info!(quest_lines = lines.lines.len(), "quest lines loaded");
                    *app.quest_lines.write().await = Some(std::sync::Arc::new(lines));
                }
                Err(e) => tracing::warn!(error = %e, "loading quest lines failed"),
            }
        }
    });
}
