//! Handle button clicks and select menus of readycheck messages.

use jiff::{SignedDuration, Timestamp};
use poise::serenity_prelude as serenity;
use readycheck_core::{
    Answer, Character, CharacterId, CloseReason, Preference, ReadyCheck, Response, Role,
};

use super::flow::{after_answer, close, load_view};
use super::{Action, custom_id, max_characters, may_close, parse_custom_id};
use crate::app::{App, Data};

/// poise event handler entry point.
pub async fn on_event(
    fctx: poise::FrameworkContext<'_, Data, anyhow::Error>,
    event: &serenity::FullEvent,
) -> anyhow::Result<()> {
    let serenity::FullEvent::InteractionCreate { interaction } = event else {
        return Ok(());
    };
    let Some(component) = interaction.as_message_component() else {
        return Ok(());
    };
    let Some((id, action)) = parse_custom_id(&component.data.custom_id) else {
        return Ok(());
    };
    let http = &fctx.serenity_context.http;
    let app: &Data = fctx.user_data;
    if let Err(e) = handle(http, app, component, id, action).await {
        tracing::error!(error = %e, custom_id = %component.data.custom_id, "readycheck interaction failed");
        let _ = reply(http, component, "Something went wrong, please try again.").await;
    }
    Ok(())
}

async fn handle(
    http: &serenity::Http,
    app: &Data,
    component: &serenity::ComponentInteraction,
    id: readycheck_core::ReadyCheckId,
    action: Action,
) -> anyhow::Result<()> {
    let Some(rc) = app.store.readycheck(id).await? else {
        return reply(http, component, "This readycheck no longer exists.").await;
    };
    if !rc.is_open() {
        return reply(http, component, "This readycheck is already closed.").await;
    }
    let user = &component.user;
    let user_id = user.id.get();

    match action {
        Action::Join => {
            app.store
                .upsert_player(user_id, user.display_name())
                .await?;
            let chars = app.store.characters_of(user_id).await?;
            let previous = previous_characters(app, &rc, user_id).await?;
            match chars.as_slice() {
                [] => {
                    reply(
                        http,
                        component,
                        "Add a character first with `/char add`, then click **I'm in** again.",
                    )
                    .await
                }
                [only] => {
                    let msg = preference_step(&rc, &[only.id], &chars);
                    respond(
                        http,
                        component,
                        serenity::CreateInteractionResponse::Message(msg.ephemeral(true)),
                    )
                    .await
                }
                _ => {
                    let msg = character_step(&rc, &chars, &previous);
                    respond(
                        http,
                        component,
                        serenity::CreateInteractionResponse::Message(msg.ephemeral(true)),
                    )
                    .await
                }
            }
        }
        Action::Characters => {
            let own = app.store.characters_of(user_id).await?;
            let chosen = selected_characters(component, &own);
            if chosen.is_empty() {
                return reply(
                    http,
                    component,
                    "Please pick at least one of your characters.",
                )
                .await;
            }
            let msg = preference_step(&rc, &chosen, &own);
            respond(
                http,
                component,
                serenity::CreateInteractionResponse::UpdateMessage(msg),
            )
            .await
        }
        Action::Preferences(chosen) => {
            let own = app.store.characters_of(user_id).await?;
            let characters: Vec<CharacterId> = chosen
                .into_iter()
                .filter(|c| own.iter().any(|o| o.id == *c))
                .collect();
            if characters.is_empty() {
                return reply(
                    http,
                    component,
                    "Those characters are not yours anymore, click **I'm in** again.",
                )
                .await;
            }
            let preferences = selected_preferences(component);
            // Make sure tonight's suggestions use fresh data.
            let refresh = (app.clone(), characters.clone());
            tokio::spawn(async move {
                crate::sync::refresh_stale(&refresh.0, &refresh.1, SignedDuration::from_mins(15))
                    .await;
            });
            let names = names_of(&own, &characters);
            let prefs = preferences
                .iter()
                .map(|p| p.label())
                .collect::<Vec<_>>()
                .join(", ");
            app.store
                .save_response(
                    rc.id,
                    &Response {
                        player_id: user_id,
                        answer: Answer::Join {
                            characters,
                            preferences,
                        },
                        answered_at: Timestamp::now(),
                    },
                )
                .await?;
            let done = serenity::CreateInteractionResponseMessage::new()
                .content(format!(
                    "You're in with **{names}** · {prefs}. Click **I'm in** again to change it.\n\
                     Holding a Mythic+ key? Report it with `/key set` so the suggestions can use it."
                ))
                .components(Vec::new());
            respond(
                http,
                component,
                serenity::CreateInteractionResponse::UpdateMessage(done),
            )
            .await?;
            after_answer(http, app, rc).await
        }
        Action::Decline => {
            app.store
                .upsert_player(user_id, user.display_name())
                .await?;
            app.store
                .save_response(
                    rc.id,
                    &Response {
                        player_id: user_id,
                        answer: Answer::Decline,
                        answered_at: Timestamp::now(),
                    },
                )
                .await?;
            reply(http, component, "Okay, maybe next time! 👋").await?;
            after_answer(http, app, rc).await
        }
        Action::Close => {
            let permissions = component.member.as_ref().and_then(|m| m.permissions);
            if !may_close(&rc, user_id, permissions) {
                return reply(
                    http,
                    component,
                    "Only the person who started the readycheck can close it.",
                )
                .await;
            }
            respond(
                http,
                component,
                serenity::CreateInteractionResponse::Acknowledge,
            )
            .await?;
            let view = load_view(app, rc).await?;
            close(http, app, view, CloseReason::Manual).await
        }
    }
}

async fn previous_characters(
    app: &App,
    rc: &ReadyCheck,
    user_id: u64,
) -> anyhow::Result<Vec<CharacterId>> {
    let responses = app.store.responses(rc.id).await?;
    Ok(responses
        .into_iter()
        .find(|r| r.player_id == user_id)
        .and_then(|r| match r.answer {
            Answer::Join { characters, .. } => Some(characters),
            Answer::Decline => None,
        })
        .unwrap_or_default())
}

fn character_step(
    rc: &ReadyCheck,
    chars: &[Character],
    previous: &[CharacterId],
) -> serenity::CreateInteractionResponseMessage {
    let max = max_characters(rc.id, chars);
    let previous = &previous[..previous.len().min(max)];
    let options: Vec<_> = chars
        .iter()
        .take(25)
        .map(|c| {
            serenity::CreateSelectMenuOption::new(c.display_name(), c.id.0.to_string())
                .description(format!("{} · {}", c.class, Role::join(&c.roles, "/")))
                .default_selection(previous.contains(&c.id))
        })
        .collect();
    let max = options.len().min(max) as u8;
    let menu = serenity::CreateSelectMenu::new(
        custom_id(rc.id, &Action::Characters),
        serenity::CreateSelectMenuKind::String { options },
    )
    .placeholder("Characters you'd play tonight")
    .min_values(1)
    .max_values(max);
    serenity::CreateInteractionResponseMessage::new()
        .content("**Step 1/2** – which characters would you play tonight?")
        .components(vec![serenity::CreateActionRow::SelectMenu(menu)])
}

fn preference_step(
    rc: &ReadyCheck,
    chosen: &[CharacterId],
    own: &[Character],
) -> serenity::CreateInteractionResponseMessage {
    let options: Vec<_> = Preference::ALL
        .iter()
        .map(|p| serenity::CreateSelectMenuOption::new(p.label(), p.as_str()))
        .collect();
    let max = options.len() as u8;
    let menu = serenity::CreateSelectMenu::new(
        custom_id(rc.id, &Action::Preferences(chosen.to_vec())),
        serenity::CreateSelectMenuKind::String { options },
    )
    .placeholder("What would you like to do?")
    .min_values(1)
    .max_values(max);
    serenity::CreateInteractionResponseMessage::new()
        .content(format!(
            "**Step 2/2** – with **{}**, what would you like to do?",
            names_of(own, chosen)
        ))
        .components(vec![serenity::CreateActionRow::SelectMenu(menu)])
}

fn selected_values(component: &serenity::ComponentInteraction) -> &[String] {
    match &component.data.kind {
        serenity::ComponentInteractionDataKind::StringSelect { values } => values,
        _ => &[],
    }
}

fn selected_characters(
    component: &serenity::ComponentInteraction,
    own: &[Character],
) -> Vec<CharacterId> {
    selected_values(component)
        .iter()
        .filter_map(|v| v.parse().ok().map(CharacterId))
        .filter(|id| own.iter().any(|c| c.id == *id))
        .collect()
}

fn selected_preferences(component: &serenity::ComponentInteraction) -> Vec<Preference> {
    let mut prefs: Vec<Preference> = selected_values(component)
        .iter()
        .filter_map(|v| v.parse().ok())
        .collect();
    if prefs.is_empty() {
        prefs.push(Preference::Anything);
    }
    prefs.sort();
    prefs
}

fn names_of(own: &[Character], ids: &[CharacterId]) -> String {
    own.iter()
        .filter(|c| ids.contains(&c.id))
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

async fn respond(
    http: &serenity::Http,
    component: &serenity::ComponentInteraction,
    response: serenity::CreateInteractionResponse,
) -> anyhow::Result<()> {
    component.create_response(http, response).await?;
    Ok(())
}

async fn reply(
    http: &serenity::Http,
    component: &serenity::ComponentInteraction,
    text: &str,
) -> anyhow::Result<()> {
    let msg = serenity::CreateInteractionResponseMessage::new()
        .content(text)
        .ephemeral(true);
    respond(
        http,
        component,
        serenity::CreateInteractionResponse::Message(msg),
    )
    .await
}
