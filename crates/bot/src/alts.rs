//! Find other characters of the same WoW account in a character's guild.

use std::collections::HashSet;

use futures::{StreamExt, stream};
use readycheck_core::account::{is_same_account, same_account_score};
use readycheck_wowapi::Error as ApiError;

use crate::app::App;

/// Roster members below this level are ignored.
const MIN_LEVEL: u32 = 10;
/// Upper bound of roster members checked, to keep big guilds polite.
const MAX_SCAN: usize = 200;
/// Parallel achievement requests.
const CONCURRENCY: usize = 4;
/// A select menu holds at most 25 options.
pub const MAX_CANDIDATES: usize = 25;

/// A guild member that is probably on the same account.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub name: String,
    pub realm_slug: String,
    pub level: u32,
    /// Share of common achievements with the same timestamp (0..=1).
    pub score: f32,
}

#[derive(Debug)]
pub struct Discovery {
    pub guild: String,
    /// Roster members whose achievements were compared.
    pub scanned: usize,
    /// Best match first.
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, thiserror::Error)]
pub enum DiscoverError {
    /// Something the player should be told, such as "not in a guild".
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl From<ApiError> for DiscoverError {
    fn from(e: ApiError) -> Self {
        DiscoverError::Other(e.into())
    }
}

/// Compare the achievements of `name` with every member of its guild.
pub async fn discover(app: &App, realm_slug: &str, name: &str) -> Result<Discovery, DiscoverError> {
    let Some(bnet) = &app.blizzard else {
        return Err(DiscoverError::Message(
            "Finding other characters of your account needs the Blizzard API, which this bot is not configured for."
                .to_owned(),
        ));
    };
    let profile = match bnet.profile(realm_slug, name).await {
        Ok(p) => p,
        Err(ApiError::NotFound) => {
            return Err(DiscoverError::Message(format!(
                "The Blizzard API does not know **{name}** (yet)."
            )));
        }
        Err(e) => return Err(e.into()),
    };
    let Some(guild) = profile.guild else {
        return Err(DiscoverError::Message(format!(
            "**{}** is not in a guild, so there is nobody to compare with.",
            profile.name
        )));
    };
    let guild_realm = guild
        .realm
        .slug
        .clone()
        .unwrap_or_else(|| realm_slug.to_owned());
    let roster = bnet.guild_roster(&guild_realm, &guild.slug()).await?;

    let registered: HashSet<(String, String)> = app
        .store
        .all_characters()
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|c| c.region == app.region)
        .map(|c| (c.realm_slug, c.name.to_lowercase()))
        .collect();
    let source_key = (realm_slug.to_owned(), name.to_lowercase());
    let members: Vec<_> = roster
        .into_iter()
        .filter(|m| m.level >= MIN_LEVEL)
        .filter(|m| {
            let key = (m.realm.slug.clone(), m.name.to_lowercase());
            key != source_key && !registered.contains(&key)
        })
        .take(MAX_SCAN)
        .collect();

    let source = bnet.achievement_timestamps(realm_slug, name).await?;
    let scanned = members.len();
    let mut candidates: Vec<Candidate> = stream::iter(members)
        .map(|m| async move {
            let result = bnet.achievement_timestamps(&m.realm.slug, &m.name).await;
            (m, result)
        })
        .buffer_unordered(CONCURRENCY)
        .filter_map(|(m, result)| {
            let source = &source;
            async move {
                match result {
                    Ok(fp) => {
                        let score = same_account_score(source, &fp);
                        is_same_account(score).then_some(Candidate {
                            name: m.name,
                            realm_slug: m.realm.slug,
                            level: m.level,
                            score,
                        })
                    }
                    // Characters that have not logged in for a long time have no profile.
                    Err(ApiError::NotFound) => None,
                    Err(e) => {
                        tracing::warn!(error = %e, "achievements of a guild member unavailable");
                        None
                    }
                }
            }
        })
        .collect()
        .await;
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    candidates.truncate(MAX_CANDIDATES);
    Ok(Discovery {
        guild: guild.name,
        scanned,
        candidates,
    })
}
