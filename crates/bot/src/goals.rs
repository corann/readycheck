//! Goal lookup shared by commands and the readycheck flow.

use jiff::Timestamp;
use readycheck_core::reset::last_weekly_reset;
use readycheck_core::{CharacterId, EvalContext, Goal, Season};

use crate::app::App;

/// The guild's goals, or the defaults if it has none (or outside a guild).
pub async fn goals_for(app: &App, guild_id: Option<u64>) -> anyhow::Result<Vec<Goal>> {
    Ok(match guild_id {
        Some(g) => app
            .store
            .guild_goals(g)
            .await?
            .unwrap_or_else(Goal::defaults),
        None => Goal::defaults(),
    })
}

/// This week's self-reported delve runs for the given characters.
pub async fn delve_runs(
    app: &App,
    ids: &[CharacterId],
) -> anyhow::Result<std::collections::HashMap<CharacterId, u8>> {
    Ok(app
        .store
        .delve_runs(ids, last_weekly_reset(app.region, Timestamp::now()))
        .await?)
}

/// Evaluation context for "now".
pub fn eval_context<'a>(app: &App, season: Option<&'a Season>) -> EvalContext<'a> {
    EvalContext {
        season,
        region: app.region,
        now: Timestamp::now(),
    }
}

/// This week's self-reported keystones for the given characters.
pub async fn keystones(
    app: &App,
    ids: &[CharacterId],
) -> anyhow::Result<std::collections::HashMap<CharacterId, readycheck_storage::StoredKeystone>> {
    Ok(app
        .store
        .keystones(ids, last_weekly_reset(app.region, Timestamp::now()))
        .await?)
}
