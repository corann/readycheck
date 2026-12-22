//! Loading, refreshing and closing readychecks, plus the periodic sweep.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use poise::serenity_prelude as serenity;
use readycheck_core::readycheck::{awaited, close_reason, needs_reminder};
use readycheck_core::{CloseReason, ReadyCheck};

use super::render::View;
use crate::app::{App, Data};

const SWEEP_INTERVAL: Duration = Duration::from_secs(30);
/// Suggestions use progress at most this old, if the APIs answer within `REFRESH_TIMEOUT`.
pub const MAX_PROGRESS_AGE: SignedDuration = SignedDuration::from_mins(15);
const REFRESH_TIMEOUT: Duration = Duration::from_secs(30);
/// A summary still missing this long after closing failed to post (rather than being in progress).
const SUMMARY_RETRY_AFTER: SignedDuration = SignedDuration::from_mins(2);
/// Give up posting a summary after this long, e.g. if the channel is gone.
const SUMMARY_GIVE_UP: SignedDuration = SignedDuration::from_mins(30);

/// Load everything needed to render `rc`.
pub async fn load_view(app: &App, rc: ReadyCheck) -> anyhow::Result<View> {
    let players = app.store.list_players().await?;
    let characters = app.store.all_characters().await?;
    let regulars = awaited(&players, &characters);
    let responses = app.store.responses(rc.id).await?;
    let ids: Vec<_> = characters.iter().map(|c| c.id).collect();
    let keys = crate::goals::keystones(app, &ids)
        .await?
        .into_iter()
        .map(|(id, k)| (id, k.keystone))
        .collect();
    Ok(View {
        rc,
        players: players.into_iter().map(|p| (p.discord_id, p)).collect(),
        characters: characters.into_iter().map(|c| (c.id, c)).collect(),
        keys,
        responses,
        regulars,
    })
}

/// Re-render the status message of `view`.
pub async fn update_message(http: &serenity::Http, view: &View) -> anyhow::Result<()> {
    if let Some(message_id) = view.rc.message_id {
        serenity::ChannelId::new(view.rc.channel_id)
            .edit_message(
                http,
                serenity::MessageId::new(message_id),
                serenity::EditMessage::new()
                    .embed(view.embed())
                    .components(view.components()),
            )
            .await?;
    }
    Ok(())
}

/// Close the readycheck if it is still open: update the message and post the summary.
pub async fn close(
    http: &serenity::Http,
    app: &App,
    view: View,
    reason: CloseReason,
) -> anyhow::Result<()> {
    let now = Timestamp::now();
    if !app.store.close_readycheck(view.rc.id, reason, now).await? {
        return Ok(()); // someone else closed it first
    }
    let view = View {
        rc: ReadyCheck {
            closed: Some((now, reason)),
            ..view.rc
        },
        ..view
    };
    tracing::info!(
        readycheck = view.rc.id.0,
        reason = reason.as_str(),
        "readycheck closed"
    );
    post_summary(http, app, &view).await
}

/// Show the readycheck as closed and post the summary with suggestions. If this fails, the sweep
/// tries again.
async fn post_summary(http: &serenity::Http, app: &App, view: &View) -> anyhow::Result<()> {
    // The status message may have been deleted; the summary matters more.
    if let Err(e) = update_message(http, view).await {
        tracing::warn!(readycheck = view.rc.id.0, error = %e, "updating the closed readycheck failed");
    }
    let suggestions = if view.joined().next().is_none() {
        None
    } else {
        // Usually done already, but the last player's characters may still be syncing.
        let ids: Vec<_> = view.joined().flat_map(|(_, c, _)| c.to_vec()).collect();
        let refresh = crate::sync::refresh_stale(app, &ids, MAX_PROGRESS_AGE);
        if tokio::time::timeout(REFRESH_TIMEOUT, refresh)
            .await
            .is_err()
        {
            tracing::warn!("progress refresh too slow, suggesting with older data");
        }
        match super::suggestions::compute(app, view).await {
            Ok(list) => Some(super::suggestions::embed(view, &list)),
            Err(e) => {
                tracing::error!(error = %e, "computing suggestions failed");
                None
            }
        }
    };
    serenity::ChannelId::new(view.rc.channel_id)
        .send_message(http, view.summary(suggestions))
        .await?;
    app.store.mark_summary_posted(view.rc.id).await?;
    Ok(())
}

/// After an answer: refresh the message, and close if everyone answered (or time is up).
pub async fn after_answer(http: &serenity::Http, app: &App, rc: ReadyCheck) -> anyhow::Result<()> {
    let view = load_view(app, rc).await?;
    match close_reason(&view.rc, &view.regulars, &view.responses, Timestamp::now()) {
        Some(reason) => close(http, app, view, reason).await,
        None => update_message(http, &view).await,
    }
}

/// One pass: close expired readychecks, send due reminders, retry missing summaries. A failure
/// of one readycheck does not hold up the others.
async fn sweep_once(http: &serenity::Http, app: &App) -> anyhow::Result<()> {
    let now = Timestamp::now();
    for rc in app.store.open_readychecks().await? {
        let id = rc.id.0;
        if let Err(e) = sweep_open(http, app, rc, now).await {
            tracing::error!(readycheck = id, error = %e, "readycheck sweep failed");
        }
    }
    let unposted = app
        .store
        .unposted_summaries(now - SUMMARY_GIVE_UP, now - SUMMARY_RETRY_AFTER)
        .await?;
    for rc in unposted {
        let id = rc.id.0;
        let result = async { post_summary(http, app, &load_view(app, rc).await?).await }.await;
        if let Err(e) = result {
            tracing::error!(readycheck = id, error = %e, "posting the summary failed again");
        }
    }
    Ok(())
}

async fn sweep_open(
    http: &serenity::Http,
    app: &App,
    rc: ReadyCheck,
    now: Timestamp,
) -> anyhow::Result<()> {
    let view = load_view(app, rc).await?;
    if let Some(reason) = close_reason(&view.rc, &view.regulars, &view.responses, now) {
        return close(http, app, view, reason).await;
    }
    if needs_reminder(&view.rc, now) && app.store.mark_readycheck_reminded(view.rc.id).await? {
        let waiting = view.waiting();
        if !waiting.is_empty() {
            let mentions: Vec<String> = waiting.iter().map(|id| format!("<@{id}>")).collect();
            let text = format!(
                "{} – are you in tonight? We start <t:{1}:t> (<t:{1}:R>).",
                mentions.join(" "),
                view.rc.deadline.as_second()
            );
            serenity::ChannelId::new(view.rc.channel_id)
                .say(http, text)
                .await?;
        }
    }
    Ok(())
}

/// Background job. Because state lives in Postgres, this also resumes readychecks after a restart.
pub fn spawn_sweep(http: std::sync::Arc<serenity::Http>, app: Data) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(SWEEP_INTERVAL);
        loop {
            ticker.tick().await;
            if let Err(e) = sweep_once(&http, &app).await {
                tracing::error!(error = %e, "readycheck sweep failed");
            }
        }
    });
}
