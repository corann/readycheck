//! Loading, refreshing and closing readychecks, plus the periodic sweep.

use std::time::Duration;

use jiff::Timestamp;
use poise::serenity_prelude as serenity;
use readycheck_core::readycheck::{close_reason, needs_reminder};
use readycheck_core::{CloseReason, PlayerKind, ReadyCheck};

use super::render::View;
use crate::app::{App, Data};

const SWEEP_INTERVAL: Duration = Duration::from_secs(30);

/// Load everything needed to render `rc`.
pub async fn load_view(app: &App, rc: ReadyCheck) -> anyhow::Result<View> {
    let players = app.store.list_players().await?;
    let regulars = players
        .iter()
        .filter(|p| p.kind == PlayerKind::Regular)
        .map(|p| p.discord_id)
        .collect();
    let characters = app.store.all_characters().await?;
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
    update_message(http, &view).await?;
    let suggestions = if view.joined().next().is_none() {
        None
    } else {
        match super::suggestions::compute(app, &view).await {
            Ok(list) => Some(super::suggestions::embed(&view, &list)),
            Err(e) => {
                tracing::error!(error = %e, "computing suggestions failed");
                None
            }
        }
    };
    serenity::ChannelId::new(view.rc.channel_id)
        .send_message(http, view.summary(suggestions))
        .await?;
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

/// One pass over all open readychecks: close expired ones, send due reminders.
async fn sweep_once(http: &serenity::Http, app: &App) -> anyhow::Result<()> {
    let now = Timestamp::now();
    for rc in app.store.open_readychecks().await? {
        let view = load_view(app, rc).await?;
        if let Some(reason) = close_reason(&view.rc, &view.regulars, &view.responses, now) {
            close(http, app, view, reason).await?;
        } else if needs_reminder(&view.rc, now)
            && app.store.mark_readycheck_reminded(view.rc.id).await?
        {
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
