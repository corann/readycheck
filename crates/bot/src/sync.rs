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

/// Fetch and store the progress of one character. What an API does not deliver this time is kept
/// from the previous snapshot.
pub async fn sync_character(app: &App, c: &Character) -> anyhow::Result<StoredProgress> {
    let rio = match app.raiderio.profile(&c.realm_slug, &c.name).await {
        Ok(p) => Some(p),
        // Raider.IO does not know everyone (e.g. never ran a key); Blizzard may still.
        Err(ApiError::NotFound) if app.blizzard.is_some() => None,
        Err(e) => return Err(e.into()),
    };
    let (quests, achievements) = match &app.blizzard {
        Some(bnet) => {
            let log = |e: &ApiError| {
                tracing::warn!(character = c.id.0, error = %e, "blizzard data unavailable");
            };
            let quests = bnet.completed_quests(&c.realm_slug, &c.name).await;
            let achievements = bnet.achievements(&c.realm_slug, &c.name).await;
            (
                quests.inspect_err(log).ok(),
                achievements.inspect_err(log).ok(),
            )
        }
        None => (None, None),
    };
    if rio.is_none() && quests.is_none() && achievements.is_none() {
        anyhow::bail!("neither Raider.IO nor Blizzard has data");
    }

    let previous = app.store.load_progress(&[c.id]).await?.remove(&c.id);
    let now = Timestamp::now();
    let (rating, dungeon_best, weekly_runs) = match (rio, &previous) {
        (Some(p), _) => (p.rating(), p.dungeon_best(), p.weekly_levels()),
        (None, Some(StoredProgress { progress: p, .. })) => (
            p.rating,
            p.dungeon_best.clone(),
            p.current_weekly_runs(app.region, now).to_vec(),
        ),
        (None, None) => Default::default(),
    };
    let previous = previous.filter(|_| app.blizzard.is_some());
    let (has_blizzard, completed_quests, achievements) =
        blizzard_data(quests, achievements, previous);

    let stored = StoredProgress {
        progress: CharacterProgress {
            character: c.id,
            fetched_at: now,
            rating,
            dungeon_best,
            weekly_runs,
            completed_quests,
            achievements,
        },
        has_blizzard,
    };
    app.store.save_progress(&stored).await?;
    Ok(stored)
}

/// Fresh quests and achievements, each falling back to the previous snapshot. The flag says
/// whether both are known.
fn blizzard_data(
    quests: Option<BTreeSet<u32>>,
    achievements: Option<BTreeSet<u32>>,
    previous: Option<StoredProgress>,
) -> (bool, BTreeSet<u32>, BTreeSet<u32>) {
    let (old_quests, old_achievements) = previous
        .filter(|p| p.has_blizzard)
        .map(|p| (p.progress.completed_quests, p.progress.achievements))
        .unzip();
    match (quests.or(old_quests), achievements.or(old_achievements)) {
        (Some(q), Some(a)) => (true, q, a),
        _ => (false, BTreeSet::new(), BTreeSet::new()),
    }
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
    let _guard = app.refresh.lock().await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_blizzard_requests_keep_old_data() {
        let set = |id| BTreeSet::from([id]);
        let previous = |has_blizzard| {
            Some(StoredProgress {
                progress: CharacterProgress {
                    character: readycheck_core::CharacterId(1),
                    fetched_at: Timestamp::now(),
                    rating: 0.0,
                    dungeon_best: Default::default(),
                    weekly_runs: vec![],
                    completed_quests: if has_blizzard {
                        set(1)
                    } else {
                        BTreeSet::new()
                    },
                    achievements: if has_blizzard {
                        set(2)
                    } else {
                        BTreeSet::new()
                    },
                },
                has_blizzard,
            })
        };
        let unknown = (false, BTreeSet::new(), BTreeSet::new());
        assert_eq!(
            blizzard_data(None, None, previous(true)),
            (true, set(1), set(2))
        );
        assert_eq!(
            blizzard_data(Some(set(3)), None, previous(true)),
            (true, set(3), set(2))
        );
        assert_eq!(blizzard_data(Some(set(3)), None, previous(false)), unknown);
        assert_eq!(blizzard_data(None, None, None), unknown);
        assert_eq!(
            blizzard_data(Some(set(3)), Some(set(4)), None),
            (true, set(3), set(4))
        );
    }
}
