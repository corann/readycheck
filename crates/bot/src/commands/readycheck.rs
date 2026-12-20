use chrono::{Duration, Utc};
use poise::serenity_prelude as serenity;
use readycheck_storage::{Error as StoreError, NewReadyCheck};

use super::{Context, Error, reply_private};
use crate::readycheck::flow::load_view;
use crate::readycheck::message_link;

/// Ask who is in for game night.
#[poise::command(slash_command, guild_only)]
pub async fn readycheck(
    ctx: Context<'_>,
    #[description = "Minutes until it closes (default 60)"]
    #[min = 5]
    #[max = 720]
    minutes: Option<u32>,
    #[description = "e.g. 'Keys at 20:00?'"]
    #[max_length = 200]
    note: Option<String>,
) -> Result<(), Error> {
    let app = ctx.data();
    let Some(guild_id) = ctx.guild_id() else {
        return reply_private(ctx, "Readychecks only work in a server.").await;
    };

    if let Some(open) = app.store.open_readycheck_in_guild(guild_id.get()).await? {
        let link = open
            .message_id
            .map(|m| message_link(open.guild_id, open.channel_id, m))
            .unwrap_or_default();
        return reply_private(ctx, format!("There is already an open readycheck: {link}")).await;
    }

    let author = ctx.author();
    app.store
        .upsert_player(author.id.get(), author.display_name())
        .await?;
    let new = NewReadyCheck {
        guild_id: guild_id.get(),
        channel_id: ctx.channel_id().get(),
        initiator_id: author.id.get(),
        note,
        deadline: Utc::now() + Duration::minutes(i64::from(minutes.unwrap_or(60))),
    };
    let rc = match app.store.create_readycheck(&new).await {
        Ok(rc) => rc,
        Err(StoreError::AlreadyExists) => {
            return reply_private(ctx, "Someone just started a readycheck, use that one.").await;
        }
        Err(e) => return Err(e.into()),
    };

    let view = load_view(app, rc).await?;
    let mentions: Vec<String> = view.regulars.iter().map(|id| format!("<@{id}>")).collect();
    let mut message = serenity::CreateMessage::new()
        .embed(view.embed())
        .components(view.components());
    if !mentions.is_empty() {
        message = message.content(format!("Readycheck! {}", mentions.join(" ")));
    }
    let posted = match ctx.channel_id().send_message(ctx.http(), message).await {
        Ok(m) => m,
        Err(e) => {
            // Roll back, otherwise the guild is stuck with an open readycheck nobody can see.
            app.store.delete_readycheck(view.rc.id).await?;
            if is_permission_error(&e) {
                return reply_private(
                    ctx,
                    "I can't post in this channel. Please give me **View Channel**, **Send Messages** \
                     and **Embed Links** here (channel settings → Permissions), or use another channel.",
                )
                .await;
            }
            return Err(e.into());
        }
    };
    app.store
        .set_readycheck_message(view.rc.id, posted.id.get())
        .await?;
    tracing::info!(readycheck = view.rc.id.0, "readycheck started");
    reply_private(ctx, "Readycheck started.").await
}

/// Discord "Missing Access" (50001) or "Missing Permissions" (50013).
fn is_permission_error(e: &serenity::Error) -> bool {
    matches!(
        e,
        serenity::Error::Http(serenity::HttpError::UnsuccessfulRequest(r))
            if matches!(r.error.code, 50001 | 50013)
    )
}
