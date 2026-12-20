//! Evaluate a goal against a character's state.

use chrono::{DateTime, Utc};

use crate::goal::Goal;
use crate::model::Region;
use crate::progress::CharacterProgress;
use crate::season::Season;

/// How far a character is towards a goal.
#[derive(Debug, Clone, PartialEq)]
pub enum GoalStatus {
    Complete,
    /// `done` out of `total` steps, `missing` names what is still open (may be empty).
    Partial {
        done: u32,
        total: u32,
        missing: Vec<String>,
    },
    /// No data (not synced yet, Blizzard API not configured, delves not reported, …).
    Unknown,
}

impl GoalStatus {
    pub fn is_complete(&self) -> bool {
        matches!(self, GoalStatus::Complete)
    }

    pub fn is_open(&self) -> bool {
        matches!(self, GoalStatus::Partial { .. })
    }

    fn from_counts(done: u32, total: u32, missing: Vec<String>) -> Self {
        if done >= total {
            GoalStatus::Complete
        } else {
            GoalStatus::Partial {
                done,
                total,
                missing,
            }
        }
    }
}

/// Shared inputs for evaluating goals.
#[derive(Debug, Clone, Copy)]
pub struct EvalContext<'a> {
    /// Current season; dungeon goals are unknown without it.
    pub season: Option<&'a Season>,
    pub region: Region,
    pub now: DateTime<Utc>,
}

/// What is known about one character.
#[derive(Debug, Clone, Copy, Default)]
pub struct CharacterState<'a> {
    /// Latest synced snapshot, if any.
    pub progress: Option<&'a CharacterProgress>,
    /// Whether the snapshot includes quests and achievements.
    pub has_blizzard: bool,
    /// Self-reported delve runs at the goal tier this week (no API exists for delves).
    pub delve_runs: Option<u8>,
}

/// Evaluate `goal` for one character.
pub fn evaluate(goal: &Goal, state: &CharacterState<'_>, ctx: &EvalContext<'_>) -> GoalStatus {
    if let Goal::WeeklyVaultDelves { runs, .. } = goal {
        return match state.delve_runs {
            Some(done) => {
                GoalStatus::from_counts(u32::from(done.min(*runs)), u32::from(*runs), Vec::new())
            }
            None => GoalStatus::Unknown,
        };
    }
    let Some(progress) = state.progress else {
        return GoalStatus::Unknown;
    };
    match goal {
        Goal::DungeonLevel { level, timed } => {
            let Some(season) = ctx.season else {
                return GoalStatus::Unknown;
            };
            let missing = progress.missing_dungeons(season, *level, *timed);
            let total = season.dungeons.len() as u32;
            let done = total - missing.len() as u32;
            GoalStatus::from_counts(
                done,
                total,
                missing.iter().map(|d| d.short_name.clone()).collect(),
            )
        }
        Goal::Rating { target } => {
            GoalStatus::from_counts(progress.rating.floor() as u32, *target, Vec::new())
        }
        Goal::WeeklyVaultMythicPlus { runs, min_level } => {
            let done = progress.weekly_runs_at_least(*min_level, ctx.region, ctx.now) as u32;
            GoalStatus::from_counts(done.min(u32::from(*runs)), u32::from(*runs), Vec::new())
        }
        Goal::WeeklyVaultDelves { .. } => unreachable!("handled above"),
        Goal::QuestChain { steps, .. } => {
            if !state.has_blizzard || steps.is_empty() {
                return GoalStatus::Unknown;
            }
            let done = |step: &crate::goal::QuestStep| {
                step.iter().any(|id| progress.completed_quests.contains(id))
            };
            // The last step done means the chain is done, whatever happened before.
            if steps.last().is_some_and(done) {
                return GoalStatus::Complete;
            }
            let open: Vec<String> = steps
                .iter()
                .filter(|s| !done(s))
                .map(crate::goal::step_label)
                .collect();
            let total = steps.len() as u32;
            GoalStatus::from_counts(total - open.len() as u32, total, open)
        }
        Goal::Achievement { achievement_id, .. } => {
            if !state.has_blizzard {
                return GoalStatus::Unknown;
            }
            let done = progress.achievements.contains(achievement_id);
            GoalStatus::from_counts(u32::from(done), 1, Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::tests::{progress, season};

    fn eval_with(goal: Goal, blizzard: bool, delves: Option<u8>) -> GoalStatus {
        let p = progress("2026-12-19T10:00:00Z");
        let s = season();
        let ctx = EvalContext {
            season: Some(&s),
            region: Region::Eu,
            now: "2026-12-19T12:00:00Z".parse().unwrap(),
        };
        let state = CharacterState {
            progress: Some(&p),
            has_blizzard: blizzard,
            delve_runs: delves,
        };
        evaluate(&goal, &state, &ctx)
    }

    fn eval(goal: Goal, blizzard: bool) -> GoalStatus {
        eval_with(goal, blizzard, None)
    }

    #[test]
    fn quest_chain_steps() {
        // The fixture character completed quest 100 only.
        let chain = |steps: Vec<Vec<u32>>| Goal::QuestChain {
            name: "chain".into(),
            steps,
            quest_line: None,
        };
        assert_eq!(
            eval(
                chain(vec![vec![99], vec![100], vec![101, 102], vec![103]]),
                true
            ),
            GoalStatus::Partial {
                done: 1,
                total: 4,
                missing: vec!["99".into(), "101/102".into(), "103".into()]
            }
        );
        // Last step done: complete, even though step 1 is not.
        assert!(eval(chain(vec![vec![99], vec![100]]), true).is_complete());
        // Either faction's id counts.
        assert!(eval(chain(vec![vec![200, 100]]), true).is_complete());
        assert_eq!(eval(chain(vec![vec![100]]), false), GoalStatus::Unknown);
    }

    #[test]
    fn dungeons() {
        assert_eq!(
            eval(
                Goal::DungeonLevel {
                    level: 10,
                    timed: true
                },
                true
            ),
            GoalStatus::Partial {
                done: 1,
                total: 3,
                missing: vec!["BBB".into(), "CCC".into()]
            }
        );
    }

    #[test]
    fn rating_and_vault() {
        assert!(!eval(Goal::Rating { target: 2000 }, true).is_complete());
        assert!(eval(Goal::Rating { target: 1800 }, true).is_complete());
        assert_eq!(
            eval(
                Goal::WeeklyVaultMythicPlus {
                    runs: 8,
                    min_level: 10
                },
                true
            ),
            GoalStatus::Partial {
                done: 2,
                total: 8,
                missing: vec![]
            }
        );
        assert!(
            eval(
                Goal::WeeklyVaultMythicPlus {
                    runs: 1,
                    min_level: 10
                },
                true
            )
            .is_complete()
        );
    }

    #[test]
    fn blizzard_goals() {
        let quest = Goal::QuestChain {
            name: "q".into(),
            steps: vec![vec![100]],
            quest_line: None,
        };
        assert!(eval(quest.clone(), true).is_complete());
        assert_eq!(eval(quest, false), GoalStatus::Unknown);
        let ach = Goal::Achievement {
            name: "a".into(),
            achievement_id: 999,
        };
        assert!(!eval(ach, true).is_complete());
    }

    #[test]
    fn delves_are_self_reported() {
        let goal = Goal::WeeklyVaultDelves {
            runs: 8,
            min_tier: 8,
        };
        assert_eq!(eval(goal.clone(), true), GoalStatus::Unknown);
        assert_eq!(
            eval_with(goal.clone(), true, Some(3)),
            GoalStatus::Partial {
                done: 3,
                total: 8,
                missing: vec![]
            }
        );
        assert!(eval_with(goal, true, Some(9)).is_complete());
    }

    #[test]
    fn no_snapshot_is_unknown() {
        let ctx = EvalContext {
            season: None,
            region: Region::Eu,
            now: Utc::now(),
        };
        assert_eq!(
            evaluate(
                &Goal::Rating { target: 1 },
                &CharacterState::default(),
                &ctx
            ),
            GoalStatus::Unknown
        );
    }
}
