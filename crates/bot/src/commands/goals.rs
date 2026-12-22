use poise::serenity_prelude as serenity;
use readycheck_core::Goal;

use super::{Context, Error, reply_private};
use crate::goals::goals_for;

/// Configure what the group is working towards (needs Manage Server).
#[poise::command(
    slash_command,
    guild_only,
    default_member_permissions = "MANAGE_GUILD",
    subcommands(
        "list",
        "dungeons",
        "rating",
        "vault",
        "delves",
        "quest",
        "questline",
        "achievement",
        "remove",
        "reset"
    )
)]
pub async fn goals(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

fn guild(ctx: &Context<'_>) -> u64 {
    ctx.guild_id().map(|g| g.get()).unwrap_or_default()
}

fn render(goals: &[Goal]) -> String {
    if goals.is_empty() {
        return "No goals.".to_owned();
    }
    goals
        .iter()
        .enumerate()
        .map(|(i, g)| format!("{}. {g}", i + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Add a goal; singleton kinds (dungeons, rating, vault, delves) replace the existing one.
async fn upsert(ctx: Context<'_>, goal: Goal) -> Result<(), Error> {
    let app = ctx.data();
    let mut goals = goals_for(app, Some(guild(&ctx))).await?;
    if goal.is_singleton() {
        goals.retain(|g| !g.same_kind(&goal));
    } else {
        // Same kind and name: the new one replaces the old one (e.g. a corrected quest list).
        goals.retain(|g| !(g.same_kind(&goal) && g.name().is_some_and(|n| Some(n) == goal.name())));
    }
    goals.push(goal);
    app.store.set_guild_goals(guild(&ctx), &goals).await?;
    reply_private(ctx, format!("Goals updated:\n{}", render(&goals))).await
}

/// Show the current goals.
#[poise::command(slash_command)]
async fn list(ctx: Context<'_>) -> Result<(), Error> {
    let goals = goals_for(ctx.data(), Some(guild(&ctx))).await?;
    reply_private(ctx, render(&goals)).await
}

/// Key level every character should complete in every dungeon.
#[poise::command(slash_command)]
async fn dungeons(
    ctx: Context<'_>,
    #[description = "Key level, e.g. 10"]
    #[min = 2]
    #[max = 30]
    level: u8,
    #[description = "Must it be timed? (default yes)"] timed: Option<bool>,
) -> Result<(), Error> {
    upsert(
        ctx,
        Goal::DungeonLevel {
            level,
            timed: timed.unwrap_or(true),
        },
    )
    .await
}

/// Mythic+ rating target.
#[poise::command(slash_command)]
async fn rating(
    ctx: Context<'_>,
    #[description = "e.g. 2000"]
    #[min = 1]
    #[max = 6000]
    target: u32,
) -> Result<(), Error> {
    upsert(ctx, Goal::Rating { target }).await
}

/// Weekly Great Vault keys.
#[poise::command(slash_command)]
async fn vault(
    ctx: Context<'_>,
    #[description = "Keys per week (1, 4 or 8 fill the slots)"]
    #[min = 1]
    #[max = 8]
    runs: u8,
    #[description = "Minimum key level"]
    #[min = 2]
    #[max = 30]
    min_level: u8,
) -> Result<(), Error> {
    upsert(ctx, Goal::WeeklyVaultMythicPlus { runs, min_level }).await
}

/// Weekly Great Vault delves (players report them with /char delves).
#[poise::command(slash_command)]
async fn delves(
    ctx: Context<'_>,
    #[description = "Delves per week (2, 4 or 8 fill the slots)"]
    #[min = 1]
    #[max = 8]
    runs: u8,
    #[description = "Minimum tier"]
    #[min = 1]
    #[max = 20]
    min_tier: u8,
) -> Result<(), Error> {
    upsert(ctx, Goal::WeeklyVaultDelves { runs, min_tier }).await
}

/// Track a quest chain by its final quest id (e.g. from Wowhead).
#[poise::command(slash_command)]
async fn quest(
    ctx: Context<'_>,
    #[description = "Short name shown in suggestions"]
    #[max_length = 60]
    name: String,
    #[description = "Quest ids in order, e.g. 1001, 1002|2002, 1003 (| = faction variants)"]
    quest_ids: String,
) -> Result<(), Error> {
    let steps = match readycheck_core::goal::parse_quest_steps(&quest_ids) {
        Ok(s) => s,
        Err(msg) => return reply_private(ctx, msg).await,
    };
    upsert(
        ctx,
        Goal::QuestChain {
            name,
            steps,
            quest_line: None,
        },
    )
    .await
}

/// Autocomplete over the game's quest lines; the value is the quest line id.
async fn autocomplete_quest_line(
    ctx: Context<'_>,
    partial: &str,
) -> serenity::CreateAutocompleteResponse {
    let lines = ctx.data().quest_lines.read().await.clone();
    let choices = match lines {
        Some(lines) => lines
            .search(partial)
            .take(25)
            .map(|l| {
                let mut label = format!("{} · {} quests · #{}", l.name, l.quests.len(), l.id);
                if label.chars().count() > 100 {
                    label = label.chars().take(99).collect::<String>() + "…";
                }
                serenity::AutocompleteChoice::new(label, l.id)
            })
            .collect(),
        None => Vec::new(),
    };
    serenity::CreateAutocompleteResponse::new().set_choices(choices)
}

/// Track one of the game's quest lines (campaign chapters, story chains) by name.
#[poise::command(slash_command)]
async fn questline(
    ctx: Context<'_>,
    #[description = "Start typing the quest line's name"]
    #[autocomplete = "autocomplete_quest_line"]
    quest_line: u32,
    #[description = "Short name shown in suggestions (default: the quest line's name)"]
    #[max_length = 60]
    name: Option<String>,
) -> Result<(), Error> {
    let lines = ctx.data().quest_lines.read().await.clone();
    let Some(lines) = lines else {
        return reply_private(
            ctx,
            "The quest-line list is not loaded yet (it is downloaded at startup). Try again in a minute, \
             or use `/goals quest` with quest ids.",
        )
        .await;
    };
    let Some(line) = lines.get(quest_line) else {
        return reply_private(
            ctx,
            format!("There is no quest line #{quest_line}. Pick one from the list."),
        )
        .await;
    };
    let name = name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| line.name.chars().take(60).collect());
    upsert(
        ctx,
        Goal::QuestChain {
            name,
            steps: line.quests.iter().map(|&q| vec![q]).collect(),
            quest_line: Some(line.id),
        },
    )
    .await
}

/// Track an achievement (also for campaign chapters).
#[poise::command(slash_command)]
async fn achievement(
    ctx: Context<'_>,
    #[description = "Short name shown in suggestions"]
    #[max_length = 60]
    name: String,
    #[description = "Achievement id (e.g. from Wowhead)"] achievement_id: u32,
) -> Result<(), Error> {
    upsert(
        ctx,
        Goal::Achievement {
            name,
            achievement_id,
        },
    )
    .await
}

async fn autocomplete_goal(
    ctx: Context<'_>,
    partial: &str,
) -> serenity::CreateAutocompleteResponse {
    let partial = partial.to_lowercase();
    let goals = goals_for(ctx.data(), ctx.guild_id().map(|g| g.get()))
        .await
        .unwrap_or_default();
    let choices = goals
        .iter()
        .enumerate()
        .filter(|(_, g)| g.to_string().to_lowercase().contains(&partial))
        .take(25)
        .map(|(i, g)| serenity::AutocompleteChoice::new(g.to_string(), i as i64 + 1))
        .collect();
    serenity::CreateAutocompleteResponse::new().set_choices(choices)
}

/// Index of the goal with this number in `/goals list`, which counts from 1.
fn goal_index(number: i64, len: usize) -> Option<usize> {
    let index = usize::try_from(number).ok()?.checked_sub(1)?;
    (index < len).then_some(index)
}

/// Remove a goal.
#[poise::command(slash_command)]
async fn remove(
    ctx: Context<'_>,
    #[description = "Goal (or its number in /goals list)"]
    #[autocomplete = "autocomplete_goal"]
    goal: i64,
) -> Result<(), Error> {
    let app = ctx.data();
    let mut goals = goals_for(app, Some(guild(&ctx))).await?;
    let Some(index) = goal_index(goal, goals.len()) else {
        return reply_private(ctx, "Unknown goal, pick one from the list.").await;
    };
    let removed = goals.remove(index);
    app.store.set_guild_goals(guild(&ctx), &goals).await?;
    let note = if goals.is_empty() {
        "\n(No goals left, so the defaults apply again.)"
    } else {
        ""
    };
    reply_private(ctx, format!("Removed: {removed}{note}")).await
}

/// Go back to the default goals.
#[poise::command(slash_command)]
async fn reset(ctx: Context<'_>) -> Result<(), Error> {
    ctx.data().store.reset_guild_goals(guild(&ctx)).await?;
    reply_private(
        ctx,
        format!("Back to the defaults:\n{}", render(&Goal::defaults())),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::goal_index;

    #[test]
    fn goals_are_numbered_from_one() {
        assert_eq!(goal_index(1, 3), Some(0));
        assert_eq!(goal_index(3, 3), Some(2));
        assert_eq!(goal_index(0, 3), None);
        assert_eq!(goal_index(4, 3), None);
        assert_eq!(goal_index(-1, 3), None);
    }
}
