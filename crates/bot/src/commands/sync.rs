use super::{Context, Error, reply_private};
use crate::sync::{refresh_season, sync_many};

/// Refresh progress data now.
#[poise::command(slash_command, user_cooldown = 60)]
pub async fn sync(
    ctx: Context<'_>,
    #[description = "Sync all players' characters, not just yours"] all: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let app = ctx.data();
    let Ok(_running) = app.manual_sync.try_lock() else {
        return reply_private(ctx, "A sync is already running, please try again later.").await;
    };
    refresh_season(app).await;
    let chars = if all.unwrap_or(false) {
        app.store.all_characters().await?
    } else {
        app.store.characters_of(ctx.author().id.get()).await?
    };
    if chars.is_empty() {
        return reply_private(ctx, "No characters to sync.").await;
    }
    let (ok, failed) = sync_many(app, &chars).await;
    let mut msg = format!("Synced {ok} character(s).");
    if failed > 0 {
        msg.push_str(&format!(" {failed} failed, see logs."));
    }
    reply_private(ctx, msg).await
}
