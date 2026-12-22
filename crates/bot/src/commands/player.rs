use poise::serenity_prelude as serenity;
use readycheck_core::PlayerKind;

use super::{Context, Error, reply_private};

#[derive(Debug, Clone, Copy, poise::ChoiceParameter)]
enum KindChoice {
    #[name = "regular"]
    Regular,
    #[name = "guest"]
    Guest,
}

impl From<KindChoice> for PlayerKind {
    fn from(k: KindChoice) -> Self {
        match k {
            KindChoice::Regular => PlayerKind::Regular,
            KindChoice::Guest => PlayerKind::Guest,
        }
    }
}

/// Manage players of the group.
#[poise::command(slash_command, subcommands("kind", "list"))]
pub async fn player(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// Mark a player as regular (awaited by readychecks) or guest.
// Discord ignores `default_member_permissions` on subcommands, so the bot has to check itself.
#[poise::command(slash_command, guild_only, required_permissions = "MANAGE_GUILD")]
async fn kind(
    ctx: Context<'_>,
    #[description = "Player"] user: serenity::User,
    #[description = "Regular or guest"] kind: KindChoice,
) -> Result<(), Error> {
    let kind = PlayerKind::from(kind);
    ctx.data()
        .store
        .set_player_kind(user.id.get(), user.display_name(), kind)
        .await?;
    let mut msg = format!("{} is now a **{}**.", user.display_name(), kind.as_str());
    if kind == PlayerKind::Regular
        && ctx
            .data()
            .store
            .characters_of(user.id.get())
            .await?
            .is_empty()
    {
        msg.push_str(" Readychecks wait for them once they have added a character.");
    }
    reply_private(ctx, msg).await
}

/// List all players and whether they are regulars or guests.
#[poise::command(slash_command)]
async fn list(ctx: Context<'_>) -> Result<(), Error> {
    let players = ctx.data().store.list_players().await?;
    if players.is_empty() {
        return reply_private(
            ctx,
            "No players yet. They appear once they add a character.",
        )
        .await;
    }
    let lines: Vec<String> = players
        .iter()
        .map(|p| format!("• {} – {}", p.display_name, p.kind.as_str()))
        .collect();
    reply_private(ctx, lines.join("\n")).await
}
