//! `/key`: report the Mythic+ keystone a character holds (no API exposes it).

use std::collections::BTreeMap;

use jiff::Timestamp;
use poise::serenity_prelude as serenity;
use readycheck_core::reset::last_weekly_reset;
use readycheck_core::{CharacterId, Keystone};

use super::{Context, Error, autocomplete_own_character, reply_private};
use crate::goals::keystones;

/// Report the Mythic+ keys your characters hold.
#[poise::command(slash_command, subcommands("set", "clear", "list"))]
pub async fn key(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// Autocomplete over the current season's dungeons; the value is the short name.
async fn autocomplete_dungeon(
    ctx: Context<'_>,
    partial: &str,
) -> serenity::CreateAutocompleteResponse {
    let partial = partial.to_lowercase();
    let season = ctx.data().season.read().await;
    let choices = season
        .iter()
        .flat_map(|s| &s.dungeons)
        .filter(|d| {
            d.name.to_lowercase().contains(&partial)
                || d.short_name.to_lowercase().contains(&partial)
        })
        .take(25)
        .map(|d| {
            serenity::AutocompleteChoice::new(
                format!("{} ({})", d.name, d.short_name),
                d.short_name.clone(),
            )
        })
        .collect();
    serenity::CreateAutocompleteResponse::new().set_choices(choices)
}

/// Set the key a character holds this week.
#[poise::command(slash_command)]
async fn set(
    ctx: Context<'_>,
    #[description = "Character"]
    #[autocomplete = "autocomplete_own_character"]
    character: i64,
    #[description = "Dungeon"]
    #[autocomplete = "autocomplete_dungeon"]
    dungeon: String,
    #[description = "Key level"]
    #[min = 2]
    #[max = 30]
    level: u8,
) -> Result<(), Error> {
    let app = ctx.data();
    let id = CharacterId(character);
    let owned = app.store.characters_of(ctx.author().id.get()).await?;
    let Some(c) = owned.iter().find(|c| c.id == id) else {
        return reply_private(ctx, "That is not one of your characters.").await;
    };
    // Accept the short name or the full name; check it against the season if known.
    let dungeon = {
        let season = app.season.read().await;
        match season.as_ref() {
            Some(s) => match s.dungeons.iter().find(|d| {
                d.short_name.eq_ignore_ascii_case(dungeon.trim())
                    || d.name.eq_ignore_ascii_case(dungeon.trim())
            }) {
                Some(d) => d.short_name.clone(),
                None => {
                    let known: Vec<_> = s.dungeons.iter().map(|d| d.short_name.as_str()).collect();
                    return reply_private(
                        ctx,
                        format!(
                            "**{dungeon}** is not in this season. Pick one of: {}",
                            known.join(", ")
                        ),
                    )
                    .await;
                }
            },
            None => dungeon.trim().to_uppercase(),
        }
    };
    let keystone = Keystone { dungeon, level };
    app.store
        .set_keystone(
            id,
            last_weekly_reset(app.region, Timestamp::now()),
            &keystone,
        )
        .await?;
    reply_private(
        ctx,
        format!(
            "🔑 Noted: **{}** holds **{keystone}**. Update it after a run; it's forgotten at the weekly reset.",
            c.name
        ),
    )
    .await
}

/// Forget a character's key (e.g. you used it up).
#[poise::command(slash_command)]
async fn clear(
    ctx: Context<'_>,
    #[description = "Character"]
    #[autocomplete = "autocomplete_own_character"]
    character: i64,
) -> Result<(), Error> {
    let app = ctx.data();
    let id = CharacterId(character);
    let owned = app.store.characters_of(ctx.author().id.get()).await?;
    if !owned.iter().any(|c| c.id == id) {
        return reply_private(ctx, "That is not one of your characters.").await;
    }
    let msg = if app.store.clear_keystone(id).await? {
        "Key removed."
    } else {
        "That character had no key reported."
    };
    reply_private(ctx, msg).await
}

/// Show everyone's reported keys for this week.
#[poise::command(slash_command)]
async fn list(
    ctx: Context<'_>,
    #[description = "Post it in the channel for everyone (default: only you see it)"]
    public: Option<bool>,
) -> Result<(), Error> {
    let app = ctx.data();
    let chars = app.store.all_characters().await?;
    let ids: Vec<CharacterId> = chars.iter().map(|c| c.id).collect();
    let keys = keystones(app, &ids).await?;

    let mut by_player: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for c in &chars {
        if let Some(k) = keys.get(&c.id) {
            by_player
                .entry(c.owner_discord_id)
                .or_default()
                .push(format!(
                    "**{}** {} <t:{}:R>",
                    c.name,
                    k.keystone,
                    k.reported_at.as_second()
                ));
        }
    }
    let text = if by_player.is_empty() {
        "No keys reported this week. Report yours with `/key set`.".to_owned()
    } else {
        let mut lines = vec!["🔑 **Keys this week**".to_owned()];
        lines.extend(
            by_player
                .into_iter()
                .map(|(player, keys)| format!("<@{player}>: {}", keys.join(" · "))),
        );
        lines.join("\n")
    };
    ctx.send(
        poise::CreateReply::default()
            .content(text)
            .ephemeral(!public.unwrap_or(false))
            .allowed_mentions(serenity::CreateAllowedMentions::new()),
    )
    .await?;
    Ok(())
}
