use readycheck_core::realm::{self, Realm};

use super::{Context, Error, autocomplete_realm, realm_list, reply_private};

/// Server settings (admins).
#[poise::command(
    slash_command,
    guild_only,
    default_member_permissions = "MANAGE_GUILD",
    subcommands("realm")
)]
pub async fn settings(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// Default realm for /char add, so most players only type their character's name.
#[poise::command(slash_command)]
async fn realm(
    ctx: Context<'_>,
    #[description = "Realm most characters are on (leave empty to see the current one)"]
    #[autocomplete = "autocomplete_realm"]
    realm: Option<String>,
    #[description = "Remove the default realm"] clear: Option<bool>,
) -> Result<(), Error> {
    let app = ctx.data();
    let Some(guild_id) = ctx.guild_id().map(|g| g.get()) else {
        return reply_private(ctx, "Settings only work in a server.").await;
    };

    if clear == Some(true) {
        app.store.set_guild_default_realm(guild_id, None).await?;
        return reply_private(
            ctx,
            "Default realm removed. `/char add` needs a realm again.",
        )
        .await;
    }

    let Some(input) = realm else {
        let text = match app.store.guild_default_realm(guild_id).await? {
            Some(r) => format!(
                "Default realm: **{}**. `/char add` uses it when no realm is given.",
                r.name
            ),
            None => "No default realm set. Set one with `/settings realm realm:<name>`.".to_owned(),
        };
        return reply_private(ctx, text).await;
    };

    let known = realm_list(app).await?;
    let chosen = match realm::resolve(&known, &input) {
        Some(r) => r.clone(),
        // With the full realm list loaded, an unknown name is a typo.
        None if !app.realms.read().await.is_empty() => {
            let hints: Vec<String> = realm::search(&known, &input, 5)
                .into_iter()
                .map(|r| format!("**{}**", r.name))
                .collect();
            let hint = if hints.is_empty() {
                String::new()
            } else {
                format!(" Did you mean {}?", hints.join(", "))
            };
            return reply_private(ctx, format!("I don't know the realm **{input}**.{hint}")).await;
        }
        None => Realm::from_input(&input),
    };
    if chosen.slug.is_empty() {
        return reply_private(ctx, "Please give a realm name.").await;
    }
    app.store
        .set_guild_default_realm(guild_id, Some(&chosen))
        .await?;
    tracing::info!(realm = %chosen.slug, "default realm set");
    reply_private(
        ctx,
        format!(
            "Default realm set to **{}**. `/char add names: Name1, Name2` now uses it; \
             `Name-Realm` still works for characters elsewhere.",
            chosen.name
        ),
    )
    .await
}
