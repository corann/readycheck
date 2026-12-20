//! Turn a readycheck's answers into ranked activity suggestions.

use poise::serenity_prelude as serenity;
use readycheck_core::suggest::{Offered, Participant, Suggestion, suggest, uses_reported_keys};
use readycheck_core::{CharacterId, CharacterState};

use super::render::View;
use crate::app::App;
use crate::goals::{delve_runs, eval_context, goals_for};

const LIMIT: usize = 3;

/// Compute suggestions for everyone who joined `view`.
pub async fn compute(app: &App, view: &View) -> anyhow::Result<Computed> {
    let joined: Vec<_> = view.joined().collect();
    let ids: Vec<CharacterId> = joined
        .iter()
        .flat_map(|(_, chars, _)| chars.iter().copied())
        .collect();
    let snapshots = app.store.load_progress(&ids).await?;
    let delves = delve_runs(app, &ids).await?;
    let goals = goals_for(app, Some(view.rc.guild_id)).await?;
    let season = app.season.read().await.clone();
    let ctx = eval_context(app, season.as_ref());

    let participants: Vec<Participant<'_>> = joined
        .iter()
        .map(|(r, chars, prefs)| Participant {
            player_id: r.player_id,
            characters: chars
                .iter()
                .filter_map(|id| {
                    let character = view.characters.get(id)?;
                    let stored = snapshots.get(id);
                    Some(Offered {
                        character,
                        state: CharacterState {
                            progress: stored.map(|s| &s.progress),
                            has_blizzard: stored.is_some_and(|s| s.has_blizzard),
                            delve_runs: delves.get(id).copied(),
                        },
                        keystone: view.keys.get(id),
                    })
                })
                .collect(),
            preferences: prefs.to_vec(),
        })
        .collect();
    Ok(Computed {
        with_keys: uses_reported_keys(&participants),
        suggestions: suggest(&participants, &goals, &ctx, LIMIT),
    })
}

/// Suggestions plus whether Mythic+ was limited to reported keys.
pub struct Computed {
    pub suggestions: Vec<Suggestion>,
    pub with_keys: bool,
}

/// Embed listing the suggestions with who brings what and why.
pub fn embed(view: &View, computed: &Computed) -> serenity::CreateEmbed {
    let suggestions = &computed.suggestions;
    let mut embed = serenity::CreateEmbed::new()
        .title("Suggestions")
        .colour(serenity::Colour::GOLD);
    if computed.with_keys {
        embed = embed.footer(serenity::CreateEmbedFooter::new(
            "🔑 Mythic+ only uses reported keys – report yours with /key set",
        ));
    } else {
        embed = embed.footer(serenity::CreateEmbedFooter::new(
            "Tip: report keys with /key set, then Mythic+ only suggests keys you have",
        ));
    }
    if suggestions.is_empty() {
        return embed.description(
            "Nothing on the goal list is needed by the joined characters – free choice! 🎉",
        );
    }
    let total = view.joined().count();
    for (i, s) in suggestions.iter().enumerate() {
        let name = format!(
            "{}. {} · {} of {total} progress",
            i + 1,
            s.activity,
            s.beneficiaries()
        );
        let mut lines: Vec<String> = s
            .assignments
            .iter()
            .map(|a| {
                let character = view
                    .characters
                    .get(&a.character)
                    .map(|c| c.name.as_str())
                    .unwrap_or("?");
                let role = a.role.map(|r| format!(" ({r})")).unwrap_or_default();
                let key = if s.key_holder == Some(a.character) {
                    " 🔑"
                } else {
                    ""
                };
                let why = if a.reasons.is_empty() {
                    "helps out".to_owned()
                } else {
                    a.reasons.join(", ")
                };
                format!("<@{}> **{character}**{key}{role} – {why}", a.player_id)
            })
            .collect();
        if !s.notes.is_empty() {
            lines.push(format!("⚠️ {}", s.notes.join(" · ")));
        }
        let mut value = lines.join("\n");
        if value.len() > 1024 {
            value.truncate(1020);
            value.push_str(" …");
        }
        embed = embed.field(name, value, false);
    }
    embed
}
