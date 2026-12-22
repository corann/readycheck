use poise::serenity_prelude as serenity;
use readycheck_core::{CharacterProgress, CharacterState, Goal, GoalStatus, Role, evaluate};

use crate::goals::{delve_runs, eval_context, goals_for};
use crate::text::fit_fields;

use super::{Context, Error, reply_private};

/// Show what a player's characters still need.
#[poise::command(slash_command)]
pub async fn progress(
    ctx: Context<'_>,
    #[description = "Player (default: you)"] player: Option<serenity::User>,
) -> Result<(), Error> {
    let app = ctx.data();
    let user = player.as_ref().unwrap_or_else(|| ctx.author());
    let chars = app.store.characters_of(user.id.get()).await?;
    if chars.is_empty() {
        return reply_private(
            ctx,
            format!("{} has no characters registered.", user.display_name()),
        )
        .await;
    }
    let ids: Vec<_> = chars.iter().map(|c| c.id).collect();
    let snapshots = app.store.load_progress(&ids).await?;
    let delves = delve_runs(app, &ids).await?;
    let goals = goals_for(app, ctx.guild_id().map(|g| g.get())).await?;
    let season = app.season.read().await.clone();
    let eval_ctx = eval_context(app, season.as_ref());

    let mut embed =
        serenity::CreateEmbed::new().title(format!("Progress of {}", user.display_name()));
    if let Some(s) = &season {
        embed = embed.footer(serenity::CreateEmbedFooter::new(s.name.clone()));
    }

    let mut fields = Vec::new();
    for c in chars.iter().take(25) {
        let title = format!(
            "{} – {} ({})",
            c.display_name(),
            c.class,
            Role::join(&c.roles, "/")
        );
        let Some(stored) = snapshots.get(&c.id) else {
            fields.push((title, vec!["not synced yet".to_owned()]));
            continue;
        };
        let state = CharacterState {
            progress: Some(&stored.progress),
            has_blizzard: stored.has_blizzard,
            delve_runs: delves.get(&c.id).copied(),
        };
        let mut lines: Vec<String> = goals
            .iter()
            .map(|goal| {
                let status = evaluate(goal, &state, &eval_ctx);
                format!(
                    "{}: {}",
                    goal_label(goal),
                    status_text(goal, &status, &stored.progress)
                )
            })
            .collect();
        lines.push(format!(
            "synced <t:{}:R>",
            stored.progress.fetched_at.as_second()
        ));
        fields.push((title, lines));
    }
    for (title, value) in fit_fields(fields) {
        embed = embed.field(title, value, false);
    }

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

fn goal_label(goal: &Goal) -> String {
    match goal {
        Goal::DungeonLevel { level, timed: true } => format!("+{level} timed"),
        Goal::DungeonLevel {
            level,
            timed: false,
        } => format!("+{level}"),
        Goal::Rating { target } => format!("Rating {target}"),
        Goal::WeeklyVaultMythicPlus { min_level, .. } => format!("Vault (+{min_level})"),
        Goal::WeeklyVaultDelves { min_tier, .. } => format!("Vault delves (T{min_tier})"),
        Goal::QuestChain { name, .. } | Goal::Achievement { name, .. } => name.clone(),
    }
}

fn status_text(goal: &Goal, status: &GoalStatus, progress: &CharacterProgress) -> String {
    let rating = progress.rating;
    match (goal, status) {
        (Goal::Rating { .. }, GoalStatus::Complete) => format!("✅ {rating:.0}"),
        (Goal::Rating { target }, _) => format!("{rating:.0} / {target}"),
        (_, GoalStatus::Complete) => "✅".to_owned(),
        (Goal::WeeklyVaultDelves { .. }, GoalStatus::Unknown) => {
            "not reported (`/char delves`)".to_owned()
        }
        (_, GoalStatus::Unknown) => "unknown".to_owned(),
        (
            _,
            GoalStatus::Partial {
                done,
                total,
                missing,
            },
        ) if missing.is_empty() => {
            format!("{done}/{total}")
        }
        (
            Goal::QuestChain { steps, .. },
            GoalStatus::Partial {
                done,
                total,
                missing,
            },
        ) => {
            // Link the first open step; alternatives are faction variants of the same quest.
            let next = missing
                .first()
                .and_then(|label| label.split('/').next())
                .map(|id| format!(" – next: [quest {id}](https://www.wowhead.com/quest={id})"))
                .unwrap_or_default();
            if steps.len() > 1 {
                format!("{done}/{total}{next}")
            } else {
                format!("not done{next}")
            }
        }
        (
            Goal::DungeonLevel { level, timed },
            GoalStatus::Partial {
                done,
                total,
                missing,
            },
        ) => {
            let reasons: Vec<String> = missing
                .iter()
                .map(|d| match progress.dungeon_shortfall(d, *level, *timed) {
                    Some(why) => format!("{d} ({why})"),
                    None => d.clone(),
                })
                .collect();
            format!("{done}/{total} – missing {}", reasons.join(", "))
        }
        (
            _,
            GoalStatus::Partial {
                done,
                total,
                missing,
            },
        ) => {
            format!("{done}/{total} – missing {}", missing.join(", "))
        }
    }
}
