use chrono::{Duration, Utc};
use poise::serenity_prelude as serenity;
use readycheck_core::starttime::{next_occurrence, parse_clock};
use readycheck_storage::{Error as StoreError, NewReadyCheck};

use super::{Context, Error, reply_private};
use crate::readycheck::flow::load_view;
use crate::readycheck::message_link;

/// Without a start time, a readycheck stays open this long.
const DEFAULT_OPEN: Duration = Duration::minutes(60);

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

    let now = Utc::now();
    let deadline = match start.as_deref() {
        None => now + DEFAULT_OPEN,
        Some(input) => match parse_clock(input) {
            Some(time) => next_occurrence(time, &now.with_timezone(&app.timezone)).to_utc(),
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
        deadline,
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
    reply_private(
        ctx,
        format!(
            "Readycheck started. Start time <t:{0}:F> (<t:{0}:R>); answers close then.",
            deadline.timestamp()
        ),
    )
    .await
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
    use chrono::{NaiveTime, TimeZone, Utc};
    use chrono_tz::Europe::Berlin;
    use readycheck_core::starttime::next_occurrence;

    fn at(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn start_time_in_the_configured_zone() {
        // 18:00 UTC is 19:00 in Berlin in winter, so "20:00" is one hour away.
        let now = Utc.with_ymd_and_hms(2026, 12, 20, 18, 0, 0).unwrap();
        let start = next_occurrence(at(20, 0), &now.with_timezone(&Berlin)).to_utc();
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 12, 20, 19, 0, 0).unwrap());
    }

    #[test]
    fn start_time_skipped_by_dst_moves_an_hour_later() {
        // 2027-03-28: Berlin jumps from 02:00 to 03:00, so 02:30 does not exist.
        let now = Utc.with_ymd_and_hms(2027, 3, 27, 22, 0, 0).unwrap();
        let start = next_occurrence(at(2, 30), &now.with_timezone(&Berlin));
        assert_eq!(
            start,
            Berlin.with_ymd_and_hms(2027, 3, 28, 3, 30, 0).unwrap()
        );
    }
}
