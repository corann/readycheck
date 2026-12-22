mod character;
mod goals;
mod help;
mod key;
mod player;
mod progress;
mod readycheck;
mod settings;
mod suggest;
mod sync;

use std::sync::Arc;

use poise::serenity_prelude as serenity;
use readycheck_core::realm::{self, Realm};

use crate::app::{App, Data};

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
        readycheck::readycheck_close(),
        settings::settings(),
        suggest::suggest(),
        sync::sync(),
    ]
}

/// Global check: players are shared between servers, so with `ALLOWED_GUILD_IDS` set the bot
/// only answers there (and not in DMs, where the server is unknown).
pub async fn check_guild(ctx: Context<'_>) -> Result<bool, Error> {
    if guild_allowed(&ctx.data().allowed_guilds, ctx.guild_id().map(|g| g.get())) {
        return Ok(true);
    }
    // Autocomplete requests cannot be answered with a message.
    let is_command = matches!(ctx, poise::Context::Application(a)
        if a.interaction_type == poise::CommandInteractionType::Command);
    if is_command {
        reply_private(ctx, "This bot is private and only works in its own server.").await?;
    }
    Ok(false)
}

fn guild_allowed(allowed: &[u64], guild: Option<u64>) -> bool {
    allowed.is_empty() || guild.is_some_and(|g| allowed.contains(&g))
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

/// Realms to suggest and to correct spelling against: the region's realm list from Blizzard, or
/// without Blizzard credentials the realms of registered characters.
async fn realm_list(app: &App) -> Result<Arc<Vec<Realm>>, Error> {
    let realms = app.realms.read().await.clone();
    if !realms.is_empty() {
        return Ok(realms);
    }
    Ok(Arc::new(app.store.known_realms().await?))
}

/// Autocomplete for realm options; the server's default realm comes first. The value is the
/// realm's name, so typing a realm by hand keeps working.
async fn autocomplete_realm(
    ctx: Context<'_>,
    partial: &str,
) -> serenity::CreateAutocompleteResponse {
    let app = ctx.data();
    let default = match ctx.guild_id() {
        Some(g) => app.store.guild_default_realm(g.get()).await.ok().flatten(),
        None => None,
    };
    let realms = realm_list(app).await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "realm autocomplete failed");
        Arc::default()
    });
    let mut matches: Vec<&Realm> = realm::search(&realms, partial, 25);
    if let Some(default) = &default
        && (partial.trim().is_empty() || matches.iter().any(|r| r.slug == default.slug))
    {
        matches.retain(|r| r.slug != default.slug);
        matches.insert(0, default);
        matches.truncate(25);
    }
    let choices = matches
        .into_iter()
        .map(|r| serenity::AutocompleteChoice::new(r.name.clone(), r.name.clone()));
    serenity::CreateAutocompleteResponse::new().set_choices(choices.collect())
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

#[cfg(test)]
mod tests {
    #[test]
    fn guild_allowlist() {
        use super::guild_allowed;
        assert!(guild_allowed(&[], Some(1)));
        assert!(guild_allowed(&[], None));
        assert!(guild_allowed(&[1, 2], Some(2)));
        assert!(!guild_allowed(&[1, 2], Some(3)));
        assert!(!guild_allowed(&[1, 2], None), "DMs");
    }

    /// Discord only knows permissions of top-level commands; poise silently drops them on
    /// subcommands, which would leave an admin command open to everyone.
    #[test]
    fn subcommand_permissions_are_enforced_by_the_bot() {
        for cmd in super::all() {
            for sub in &cmd.subcommands {
                assert!(
                    sub.default_member_permissions.is_empty(),
                    "/{} {}: use required_permissions",
                    cmd.name,
                    sub.name
                );
            }
        }
        let all = super::all();
        let player = all.iter().find(|c| c.name == "player").unwrap();
        let kind = player
            .subcommands
            .iter()
            .find(|c| c.name == "kind")
            .unwrap();
        assert!(kind.required_permissions.manage_guild() && kind.guild_only);
    }

    /// Discord rejects the whole command registration if any of these limits is broken, which
    /// would only show up when the bot starts.
    #[test]
    fn commands_fit_discord_limits() {
        let commands = poise::builtins::create_application_commands(&super::all());
        let json = serde_json::to_value(&commands).unwrap();
        fn check(v: &serde_json::Value, path: &str) {
            let name = v["name"].as_str().unwrap_or_default();
            let path = format!("{path}/{name}");
            assert!(
                (1..=32).contains(&name.len())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c)),
                "bad name {path}"
            );
            if let Some(d) = v["description"].as_str() {
                assert!(
                    (1..=100).contains(&d.chars().count()),
                    "description of {path} is {} chars",
                    d.chars().count()
                );
            }
            for o in v["options"].as_array().into_iter().flatten() {
                check(o, &path);
            }
        }
        for c in json.as_array().unwrap() {
            check(c, "");
        }
    }
}
