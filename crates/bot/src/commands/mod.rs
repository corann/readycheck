mod character;
mod goals;
mod help;
mod key;
mod player;
mod progress;
mod readycheck;
mod suggest;
mod sync;

use poise::serenity_prelude as serenity;

use crate::app::Data;

pub type Error = anyhow::Error;
pub type Context<'a> = poise::Context<'a, Data, Error>;

pub fn all() -> Vec<poise::Command<Data, Error>> {
    vec![
        ping(),
        character::char(),
        goals::goals(),
        help::help(),
        key::key(),
        player::player(),
        progress::progress(),
        readycheck::readycheck(),
        suggest::suggest(),
        sync::sync(),
    ]
}

/// Check that the bot is alive.
#[poise::command(slash_command)]
async fn ping(ctx: Context<'_>) -> Result<(), Error> {
    ctx.say("Pong! Ready when you are.").await?;
    Ok(())
}

/// Send an ephemeral text reply.
async fn reply_private(ctx: Context<'_>, text: impl Into<String>) -> Result<(), Error> {
    ctx.send(poise::CreateReply::default().content(text).ephemeral(true))
        .await?;
    Ok(())
}

/// Autocomplete over the invoking user's characters; the value is the character id.
async fn autocomplete_own_character(
    ctx: Context<'_>,
    partial: &str,
) -> serenity::CreateAutocompleteResponse {
    let partial = partial.to_lowercase();
    let choices = match ctx.data().store.characters_of(ctx.author().id.get()).await {
        Ok(chars) => chars
            .into_iter()
            .filter(|c| c.display_name().to_lowercase().contains(&partial))
            .take(25)
            .map(|c| serenity::AutocompleteChoice::new(c.display_name(), c.id.0))
            .collect(),
        Err(e) => {
            tracing::warn!(error = %e, "autocomplete failed");
            Vec::new()
        }
    };
    serenity::CreateAutocompleteResponse::new().set_choices(choices)
}
