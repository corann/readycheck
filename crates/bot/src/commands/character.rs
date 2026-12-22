use std::time::Duration;

use jiff::Timestamp;
use poise::serenity_prelude as serenity;
use readycheck_core::reset::last_weekly_reset;
use readycheck_core::{Character, CharacterId, NewCharacter, Role, realm};
use readycheck_storage::Error as StoreError;
use readycheck_wowapi::Error as ApiError;

use super::{
    Context, Error, autocomplete_own_character, autocomplete_realm, realm_list, reply_private,
};
use crate::alts::{self, DiscoverError};
use crate::app::{App, Data};
use crate::sync;

/// At most this many names per `/char add`.
const MAX_NAMES: usize = 10;
/// How long the "add these characters?" menu stays usable.
const ALTS_TIMEOUT: Duration = Duration::from_secs(600);

/// Manage your characters.
#[poise::command(
    slash_command,
    rename = "char",
    subcommands("add", "alts", "remove", "list", "roles", "delves")
)]
pub async fn char(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// Register one or more of your characters.
#[poise::command(slash_command)]
async fn add(
    ctx: Context<'_>,
    #[description = "Name(s), comma separated; Name-Realm for another realm"] names: String,
    #[description = "Realm (default: the server's, see /settings realm)"]
    #[autocomplete = "autocomplete_realm"]
    realm: Option<String>,
    #[description = "Roles you play, e.g. tank,dps (default: current spec)"] roles: Option<String>,
    #[description = "Also look for your other characters in the guild (same account)"]
    same_account: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let app = ctx.data();

    let explicit_roles = match roles.as_deref().map(Role::parse_list).transpose() {
        Ok(r) => r,
        Err(msg) => return reply_private(ctx, msg).await,
    };
    let default_realm = match realm {
        Some(r) => Some(r),
        None => match ctx.guild_id() {
            Some(g) => app
                .store
                .guild_default_realm(g.get())
                .await?
                .map(|r| r.name),
            None => None,
        },
    };
    let entries = match parse_names(&names, default_realm.as_deref()) {
        Ok(e) => e,
        Err(msg) => return reply_private(ctx, msg).await,
    };
    // Correct the spelling of realms against the known list ("argentdawn" → Argent Dawn).
    let known = realm_list(app).await?;

    let author = ctx.author();
    app.store
        .upsert_player(author.id.get(), author.display_name())
        .await?;
    let mut lines = Vec::new();
    let mut added = Vec::new();
    // First character that is (now) registered to the author, to search its account from.
    let mut source: Option<(String, String)> = None;
    for (name, realm) in &entries {
        let realm_slug =
            realm::resolve(&known, realm).map_or_else(|| realm::slugify(realm), |r| r.slug.clone());
        let outcome = add_one(
            app,
            author.id.get(),
            name,
            &realm_slug,
            explicit_roles.as_deref(),
        )
        .await?;
        match &outcome {
            AddOutcome::Added(c) | AddOutcome::AlreadyYours(c) => {
                source.get_or_insert_with(|| (c.realm_slug.clone(), c.name.clone()));
            }
            _ => {}
        }
        lines.push(outcome.line(name, realm, app));
        if let AddOutcome::Added(c) = outcome {
            added.push(c);
        }
    }
    if !added.is_empty() {
        lines.push("Fetching progress in the background, see `/progress` shortly.".to_owned());
        spawn_sync(app, added);
    }
    reply_private(ctx, lines.join("\n")).await?;

    if same_account == Some(true) {
        match source {
            Some((realm_slug, name)) => offer_alts(ctx, &realm_slug, &name).await?,
            None => {
                reply_private(
                    ctx,
                    "None of these characters is yours, so I can't look for your other ones.",
                )
                .await?
            }
        }
    }
    Ok(())
}

/// Find and add other characters of the same account from the character's guild.
#[poise::command(slash_command)]
async fn alts(
    ctx: Context<'_>,
    #[description = "One of your characters; its guild is searched"]
    #[autocomplete = "autocomplete_own_character"]
    character: i64,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let owned = ctx
        .data()
        .store
        .characters_of(ctx.author().id.get())
        .await?;
    let Some(c) = owned.into_iter().find(|c| c.id == CharacterId(character)) else {
        return reply_private(ctx, "That is not one of your characters.").await;
    };
    offer_alts(ctx, &c.realm_slug, &c.name).await
}

/// Split `"A, B-Other Realm"` into `(name, realm)` pairs, defaulting to `default_realm`.
fn parse_names(input: &str, default_realm: Option<&str>) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for entry in input
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        // Character names cannot contain '-', so the first one separates the realm.
        let (name, realm) = match entry.split_once('-') {
            Some((n, r)) => (n.trim(), r.trim()),
            None => match default_realm.map(str::trim).filter(|r| !r.is_empty()) {
                Some(r) => (entry, r),
                None => {
                    return Err(format!(
                        "Which realm is **{entry}** on? Add `realm:` or write `{entry}-Realm`. \
                         An admin can set a default with `/settings realm`."
                    ));
                }
            },
        };
        if name.is_empty() || name.contains(char::is_whitespace) || realm.is_empty() {
            return Err(format!(
                "I don't understand **{entry}**. Use `Name` or `Name-Realm`, separated by commas."
            ));
        }
        let duplicate = out.iter().any(|(n, r)| {
            n.eq_ignore_ascii_case(name) && realm::slugify(r) == realm::slugify(realm)
        });
        if !duplicate {
            out.push((name.to_owned(), realm.to_owned()));
        }
    }
    if out.is_empty() {
        return Err("Please give at least one character name.".to_owned());
    }
    if out.len() > MAX_NAMES {
        return Err(format!("At most {MAX_NAMES} characters at once, please."));
    }
    Ok(out)
}

enum AddOutcome {
    Added(Character),
    AlreadyYours(Character),
    TakenByOther,
    NotFound,
}

impl AddOutcome {
    fn line(&self, name: &str, realm: &str, app: &App) -> String {
        match self {
            AddOutcome::Added(c) => format!(
                "✅ Added **{}** ({}, {}).",
                c.display_name(),
                c.class,
                Role::join(&c.roles, ", ")
            ),
            AddOutcome::AlreadyYours(c) => format!("☑️ **{}** is already yours.", c.display_name()),
            AddOutcome::TakenByOther => {
                format!("⚠️ **{name}-{realm}** is already registered by someone else.")
            }
            AddOutcome::NotFound => format!(
                "❌ Could not find **{name}** on **{realm}** ({}).",
                app.region.as_str()
            ),
        }
    }
}

/// Look a character up and register it to `owner`.
async fn add_one(
    app: &App,
    owner: u64,
    name: &str,
    realm_slug: &str,
    roles: Option<&[Role]>,
) -> Result<AddOutcome, Error> {
    let own = app.store.characters_of(owner).await?;
    if let Some(c) = own
        .into_iter()
        .find(|c| c.realm_slug == realm_slug && c.name.eq_ignore_ascii_case(name))
    {
        return Ok(AddOutcome::AlreadyYours(c));
    }
    let found = match sync::lookup(app, realm_slug, name).await {
        Ok(f) => f,
        Err(ApiError::NotFound) => return Ok(AddOutcome::NotFound),
        Err(e) => return Err(e.into()),
    };
    let roles = roles
        .map(<[Role]>::to_vec)
        .or_else(|| found.active_role.map(|r| vec![r]))
        .unwrap_or(vec![Role::Dps]);
    let new = NewCharacter {
        owner_discord_id: owner,
        name: found.name,
        realm_slug: realm_slug.to_owned(),
        realm_name: found.realm_name,
        region: app.region,
        class: found.class,
        roles,
    };
    match app.store.add_character(&new).await {
        Ok(c) => Ok(AddOutcome::Added(c)),
        Err(StoreError::AlreadyExists) => Ok(AddOutcome::TakenByOther),
        Err(e) => Err(e.into()),
    }
}

fn spawn_sync(app: &Data, characters: Vec<Character>) {
    let app = app.clone();
    tokio::spawn(async move {
        let (ok, failed) = sync::sync_many(&app, &characters).await;
        tracing::info!(ok, failed, "initial sync of new characters done");
    });
}

/// Search the guild for characters of the same account and let the author pick which to add.
async fn offer_alts(ctx: Context<'_>, realm_slug: &str, name: &str) -> Result<(), Error> {
    let app = ctx.data();
    let status = ctx
        .send(
            poise::CreateReply::default()
                .ephemeral(true)
                .content(format!(
                    "🔎 Looking for other characters of **{name}**'s account in its guild …"
                )),
        )
        .await?;
    let edit_text = |text: String| {
        poise::CreateReply::default()
            .content(text)
            .components(vec![])
    };

    let found = match alts::discover(app, realm_slug, name).await {
        Ok(d) => d,
        Err(DiscoverError::Message(msg)) => {
            status.edit(ctx, edit_text(msg)).await?;
            return Ok(());
        }
        Err(DiscoverError::Other(e)) => {
            status
                .edit(
                    ctx,
                    edit_text("Searching the guild failed, please try again later.".to_owned()),
                )
                .await?;
            return Err(e);
        }
    };
    if found.candidates.is_empty() {
        let text = format!(
            "No other characters of this account found among {} members of **{}**.",
            found.scanned, found.guild
        );
        status.edit(ctx, edit_text(text)).await?;
        return Ok(());
    }

    // Unique per invocation, so that two open menus do not react to each other.
    let poise::Context::Application(command) = ctx else {
        anyhow::bail!("only available as a slash command");
    };
    let prefix = format!("alts:{}", command.interaction.id);
    let (select_id, add_id, skip_id) = (
        format!("{prefix}:select"),
        format!("{prefix}:add"),
        format!("{prefix}:skip"),
    );
    let options: Vec<_> = found
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            serenity::CreateSelectMenuOption::new(
                format!("{} ({}) · level {}", c.name, c.realm_slug, c.level),
                i.to_string(),
            )
            .description(format!("{:.0} % matching achievements", c.score * 100.0))
            .default_selection(true)
        })
        .collect();
    let count = found.candidates.len();
    let menu = serenity::CreateSelectMenu::new(
        select_id.clone(),
        serenity::CreateSelectMenuKind::String { options },
    )
    .min_values(0)
    .max_values(u8::try_from(count).unwrap_or(25))
    .placeholder("Characters to add");
    let buttons = vec![
        serenity::CreateButton::new(add_id.clone())
            .label("Add selected")
            .style(serenity::ButtonStyle::Success),
        serenity::CreateButton::new(skip_id.clone())
            .label("Skip")
            .style(serenity::ButtonStyle::Secondary),
    ];
    status
        .edit(
            ctx,
            poise::CreateReply::default()
                .content(format!(
                    "Found {count} character(s) in **{}** that look like your account ({} members checked). \
                     Untick any that aren't yours, then press **Add selected**.",
                    found.guild, found.scanned
                ))
                .components(vec![
                    serenity::CreateActionRow::SelectMenu(menu),
                    serenity::CreateActionRow::Buttons(buttons),
                ]),
        )
        .await?;

    let mut chosen: Vec<usize> = (0..count).collect();
    let press = loop {
        let filter_prefix = prefix.clone();
        let Some(press) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
            .author_id(ctx.author().id)
            .filter(move |i| i.data.custom_id.starts_with(&filter_prefix))
            .timeout(ALTS_TIMEOUT)
            .await
        else {
            status
                .edit(
                    ctx,
                    edit_text(
                        "Timed out, nothing added. Run `/char alts` to try again.".to_owned(),
                    ),
                )
                .await?;
            return Ok(());
        };
        match &press.data.kind {
            serenity::ComponentInteractionDataKind::StringSelect { values }
                if press.data.custom_id == select_id =>
            {
                chosen = values.iter().filter_map(|v| v.parse().ok()).collect();
                press
                    .create_response(ctx, serenity::CreateInteractionResponse::Acknowledge)
                    .await?;
            }
            _ if press.data.custom_id == skip_id => {
                press
                    .create_response(
                        ctx,
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .content("Okay, nothing added.")
                                .components(vec![]),
                        ),
                    )
                    .await?;
                return Ok(());
            }
            _ if press.data.custom_id == add_id => break press,
            _ => {}
        }
    };

    press
        .create_response(
            ctx,
            serenity::CreateInteractionResponse::UpdateMessage(
                serenity::CreateInteractionResponseMessage::new()
                    .content(format!("Adding {} character(s) …", chosen.len()))
                    .components(vec![]),
            ),
        )
        .await?;
    let owner = ctx.author().id.get();
    let mut lines = Vec::new();
    let mut added = Vec::new();
    for c in chosen.iter().filter_map(|&i| found.candidates.get(i)) {
        let outcome = add_one(app, owner, &c.name, &c.realm_slug, None).await?;
        lines.push(outcome.line(&c.name, &c.realm_slug, app));
        if let AddOutcome::Added(c) = outcome {
            added.push(c);
        }
    }
    if lines.is_empty() {
        lines.push("Nothing selected, nothing added.".to_owned());
    }
    if !added.is_empty() {
        lines.push(
            "Fetching progress in the background. Fix roles with `/char roles` if needed."
                .to_owned(),
        );
        spawn_sync(app, added);
    }
    press
        .edit_response(
            ctx,
            serenity::EditInteractionResponse::new().content(lines.join("\n")),
        )
        .await?;
    Ok(())
}

/// Remove one of your characters.
#[poise::command(slash_command)]
async fn remove(
    ctx: Context<'_>,
    #[description = "Character"]
    #[autocomplete = "autocomplete_own_character"]
    character: i64,
) -> Result<(), Error> {
    let removed = ctx
        .data()
        .store
        .remove_character(ctx.author().id.get(), CharacterId(character))
        .await?;
    let msg = if removed {
        "Character removed."
    } else {
        "That is not one of your characters."
    };
    reply_private(ctx, msg).await
}

/// Set the roles you play on a character.
#[poise::command(slash_command)]
async fn roles(
    ctx: Context<'_>,
    #[description = "Character"]
    #[autocomplete = "autocomplete_own_character"]
    character: i64,
    #[description = "e.g. tank,dps"] roles: String,
) -> Result<(), Error> {
    let roles = match Role::parse_list(&roles) {
        Ok(r) => r,
        Err(msg) => return reply_private(ctx, msg).await,
    };
    let updated = ctx
        .data()
        .store
        .set_character_roles(ctx.author().id.get(), CharacterId(character), &roles)
        .await?;
    let msg = if updated {
        "Roles updated."
    } else {
        "That is not one of your characters."
    };
    reply_private(ctx, msg).await
}

/// List your registered characters.
#[poise::command(slash_command)]
async fn list(ctx: Context<'_>) -> Result<(), Error> {
    let chars = ctx
        .data()
        .store
        .characters_of(ctx.author().id.get())
        .await?;
    if chars.is_empty() {
        return reply_private(ctx, "No characters yet. Add one with `/char add`.").await;
    }
    let lines: Vec<String> = chars
        .iter()
        .map(|c| {
            let roles = Role::join(&c.roles, ", ");
            format!("• **{}** – {} ({roles})", c.display_name(), c.class)
        })
        .collect();
    reply_private(ctx, lines.join("\n")).await
}

/// Report this week's delves of a character (there is no API for them).
#[poise::command(slash_command)]
async fn delves(
    ctx: Context<'_>,
    #[description = "Character"]
    #[autocomplete = "autocomplete_own_character"]
    character: i64,
    #[description = "Delves done this week at the goal tier or higher"]
    #[max = 50]
    runs: u8,
) -> Result<(), Error> {
    let app = ctx.data();
    let id = CharacterId(character);
    let owned = app.store.characters_of(ctx.author().id.get()).await?;
    let Some(c) = owned.iter().find(|c| c.id == id) else {
        return reply_private(ctx, "That is not one of your characters.").await;
    };
    app.store
        .set_delve_runs(id, last_weekly_reset(app.region, Timestamp::now()), runs)
        .await?;
    reply_private(
        ctx,
        format!(
            "Noted: **{}** has {runs} delve(s) this week. This resets on the weekly reset.",
            c.name
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_and_realms() {
        let got = parse_names(
            "Testchar, Examplepriest-Kazzak ; testchar\nFixturemage",
            Some("Argent Dawn"),
        )
        .unwrap();
        assert_eq!(
            got,
            vec![
                ("Testchar".to_owned(), "Argent Dawn".to_owned()),
                ("Examplepriest".to_owned(), "Kazzak".to_owned()),
                ("Fixturemage".to_owned(), "Argent Dawn".to_owned()),
            ]
        );
        let realm_with_space = parse_names("Testchar-Argent Dawn", Some("Kazzak")).unwrap();
        assert_eq!(realm_with_space[0].1, "Argent Dawn");
        // Without a default realm every name needs its own.
        assert!(parse_names("Testchar-Kazzak", None).is_ok());
        let err = parse_names("Testchar", None).unwrap_err();
        assert!(err.contains("/settings realm"), "{err}");
    }

    #[test]
    fn rejects_bad_names() {
        assert!(parse_names(" , ", Some("Kazzak")).is_err());
        assert!(parse_names("Two Words", Some("Kazzak")).is_err());
        let many = (0..11)
            .map(|i| format!("Testchar{i}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_names(&many, Some("Kazzak")).is_err());
    }
}
