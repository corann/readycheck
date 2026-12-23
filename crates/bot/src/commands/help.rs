//! `/help`: how the bot works and which commands exist.

use poise::serenity_prelude as serenity;

use super::{Context, Error};
use crate::app::Data;

const HOW_IT_WORKS: &str = "\
**1.** Register your characters with `/char add`. Several names at once are fine \
(`Name1, Name2`), and the realm is suggested as you type (admins can set a default with \
`/settings realm`); `same_account: True` also finds your other characters in the guild. \
Fix roles with `/char roles`.
**2.** Optional: report your Mythic+ key with `/key set` and your delves with `/char delves`.
**3.** Someone starts `/readycheck` with the time we aim to start \
(`start: 20:00`) and, optionally, a note. Press **I'm in**, pick the character(s) you'd play \
and what you feel like doing.
**4.** When everyone has answered (or at the start time), the bot suggests what helps the most \
characters. Once keys are reported, Mythic+ suggestions only use keys the group actually has.
**5.** `/progress` shows what each character still needs.";

/// Show how the bot works and which commands exist.
#[poise::command(slash_command)]
pub async fn help(
    ctx: Context<'_>,
    #[description = "Post it in the channel for everyone (default: only you see it)"]
    public: Option<bool>,
) -> Result<(), Error> {
    let commands = &ctx.framework().options().commands;
    let mut embed = serenity::CreateEmbed::new()
        .title("Readycheck – how it works")
        .description(HOW_IT_WORKS)
        .colour(serenity::Colour::BLURPLE);
    for cmd in commands.iter().filter(|c| !c.hide_in_help) {
        embed = embed.field(format!("/{}", cmd.name), command_lines(cmd), false);
    }
    embed = embed.footer(serenity::CreateEmbedFooter::new(
        "(admin) = needs the Manage Server permission",
    ));
    ctx.send(
        poise::CreateReply::default()
            .embed(embed)
            .ephemeral(!public.unwrap_or(false)),
    )
    .await?;
    Ok(())
}

/// One line per (sub)command: `` `/char add` – Register … ``.
fn command_lines(cmd: &poise::Command<Data, Error>) -> String {
    let admin = |c: &poise::Command<Data, Error>| {
        if c.default_member_permissions.is_empty() && c.required_permissions.is_empty() {
            ""
        } else {
            " (admin)"
        }
    };
    let line = |path: String, c: &poise::Command<Data, Error>, inherited: &str| {
        let description = c.description.as_deref().unwrap_or("");
        let marker = if inherited.is_empty() {
            admin(c)
        } else {
            inherited
        };
        format!("`/{path}` – {description}{marker}")
    };
    let mut value = if cmd.subcommands.is_empty() {
        line(cmd.name.to_string(), cmd, "")
    } else {
        let parent_admin = admin(cmd);
        cmd.subcommands
            .iter()
            .filter(|s| !s.hide_in_help)
            .map(|s| line(format!("{} {}", cmd.name, s.name), s, parent_admin))
            .collect::<Vec<_>>()
            .join("\n")
    };
    if value.len() > 1024 {
        let mut cut = 1020;
        while !value.is_char_boundary(cut) {
            cut -= 1;
        }
        value.truncate(cut);
        value.push_str(" …");
    }
    value
}
