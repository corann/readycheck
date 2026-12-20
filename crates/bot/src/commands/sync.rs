use super::{Context, Error, reply_private};
use crate::sync::{refresh_season, sync_many};

/// Refresh progress data now.
#[poise::command(slash_command)]
pub async fn sync(
    ctx: Context<'_>,
    #[description = "Sync all players' characters, not just yours"] all: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let app = ctx.data();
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
