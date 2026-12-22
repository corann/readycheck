use jiff::{SignedDuration, Timestamp};
use poise::serenity_prelude as serenity;
use readycheck_core::CloseReason;
use readycheck_core::starttime::{next_occurrence, parse_clock};
use readycheck_storage::{Error as StoreError, NewReadyCheck};

use super::{Context, Error, reply_private};
use crate::readycheck::flow::{close, load_view};
use crate::readycheck::{may_close, message_link};

/// Without a start time, a readycheck stays open this long.
const DEFAULT_OPEN: SignedDuration = SignedDuration::from_mins(60);

/// Ask who is in for game night.
#[poise::command(slash_command, guild_only)]
pub async fn readycheck(
    ctx: Context<'_>,
    #[description = "When we aim to start, e.g. 20:00 or 8pm; closes then (default: in 60 min)"]
    #[max_length = 10]
    start: Option<String>,
    #[description = "e.g. 'Keys tonight?'"]
    #[max_length = 200]
    note: Option<String>,
) -> Result<(), Error> {
    let app = ctx.data();
    let Some(guild_id) = ctx.guild_id() else {
        return reply_private(ctx, "Readychecks only work in a server.").await;
    };

    let now = Timestamp::now();
    let deadline = match start.as_deref() {
        None => now + DEFAULT_OPEN,
        Some(input) => match parse_clock(input) {
            Some(time) => {
                next_occurrence(time, &now.to_zoned_datetime(app.timezone.clone())).timestamp()
            }
            None => {
                return reply_private(
                    ctx,
                    format!(
                        "I couldn't read the start time `{input}`. Use e.g. `20:00`, `20:30` or `8pm`."
                    ),
                )
                .await;
            }
        },
    };

    if let Some(open) = app.store.open_readycheck_in_guild(guild_id.get()).await? {
        let link = open
            .message_id
            .map(|m| message_link(open.guild_id, open.channel_id, m))
            .unwrap_or_default();
        return reply_private(
            ctx,
            format!(
                "There is already an open readycheck: {link}\n\
                 If its message is gone, end it with `/readycheck-close`."
            ),
        )
        .await;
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
        deadline,
    };
    let rc = match app.store.create_readycheck(&new).await {
        Ok(rc) => rc,
        Err(StoreError::AlreadyExists) => {
            return reply_private(ctx, "Someone just started a readycheck, use that one.").await;
        }
        Err(e) => return Err(e.into()),
    };

    let id = rc.id;
    let view = match load_view(app, rc).await {
        Ok(v) => v,
        Err(e) => {
            app.store.delete_readycheck(id).await?;
            return Err(e);
        }
    };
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
    reply_private(
        ctx,
        format!(
            "Readycheck started. Start time <t:{0}:F> (<t:{0}:R>); answers close then.",
            deadline.as_second()
        ),
    )
    .await
}

/// Close the open readycheck, e.g. if its message was deleted.
#[poise::command(slash_command, guild_only, rename = "readycheck-close")]
pub async fn readycheck_close(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let app = ctx.data();
    let guild = ctx.guild_id().map(|g| g.get()).unwrap_or_default();
    let Some(rc) = app.store.open_readycheck_in_guild(guild).await? else {
        return reply_private(ctx, "There is no open readycheck.").await;
    };
    let permissions = ctx.author_member().await.and_then(|m| m.permissions);
    if !may_close(&rc, ctx.author().id.get(), permissions) {
        return reply_private(
            ctx,
            "Only the person who started the readycheck or an admin can close it.",
        )
        .await;
    }
    let view = load_view(app, rc).await?;
    close(ctx.http(), app, view, CloseReason::Manual).await?;
    reply_private(ctx, "Readycheck closed.").await
}

/// Discord "Missing Access" (50001) or "Missing Permissions" (50013).
fn is_permission_error(e: &serenity::Error) -> bool {
    matches!(
        e,
        serenity::Error::Http(serenity::HttpError::UnsuccessfulRequest(r))
            if matches!(r.error.code, 50001 | 50013)
    )
}

#[cfg(test)]
mod tests {
    use jiff::civil::time;
    use jiff::{Timestamp, tz::TimeZone};
    use readycheck_core::starttime::next_occurrence;

    fn next_in_berlin(hour: i8, minute: i8, now: &str) -> Timestamp {
        let now: Timestamp = now.parse().unwrap();
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        next_occurrence(time(hour, minute, 0, 0), &now.to_zoned_datetime(berlin)).timestamp()
    }

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn start_time_in_the_configured_zone() {
        // 18:00 UTC is 19:00 in Berlin in winter, so "20:00" is one hour away.
        assert_eq!(
            next_in_berlin(20, 0, "2026-12-20T18:00:00Z"),
            at("2026-12-20T19:00:00Z")
        );
    }

    #[test]
    fn start_time_skipped_by_dst_moves_an_hour_later() {
        // 2027-03-28: Berlin jumps from 02:00 to 03:00, so 02:30 does not exist.
        assert_eq!(
            next_in_berlin(2, 30, "2027-03-27T22:00:00Z"),
            at("2027-03-28T03:30:00+02:00")
        );
    }

    #[test]
    fn start_time_repeated_by_dst_is_the_first() {
        // 2026-10-25: Berlin goes from 03:00 back to 02:00, so 02:30 happens twice.
        assert_eq!(
            next_in_berlin(2, 30, "2026-10-24T22:00:00Z"),
            at("2026-10-25T02:30:00+02:00")
        );
    }
}
