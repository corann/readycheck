use super::{Context, Error, reply_private};
use crate::readycheck::flow::load_view;
use crate::readycheck::suggestions;

/// Suggest activities for the current (or last) readycheck.
#[poise::command(slash_command, guild_only)]
pub async fn suggest(ctx: Context<'_>) -> Result<(), Error> {
    let app = ctx.data();
    let guild = ctx.guild_id().map(|g| g.get()).unwrap_or_default();
    let Some(rc) = app.store.latest_readycheck_in_guild(guild).await? else {
        return reply_private(ctx, "No readycheck yet. Start one with `/readycheck`.").await;
    };
    let view = load_view(app, rc).await?;
    if view.joined().next().is_none() {
        return reply_private(ctx, "Nobody has joined the readycheck yet.").await;
    }
    let list = suggestions::compute(app, &view).await?;
    ctx.send(poise::CreateReply::default().embed(suggestions::embed(&view, &list)))
        .await?;
    Ok(())
}
