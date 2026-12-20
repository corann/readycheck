//! Suggestion engine: rank activities by how much the joined characters need them.
//!
//! Each player brings exactly one of the characters they offered. For Mythic+ the engine also
//! solves the 1 tank / 1 healer / 3 dps composition; other activities just pick each player's
//! most useful character.
//!
//! Keys: as soon as one offered character has a reported keystone, Mythic+ suggestions are
//! limited to the reported keys, and the key holder must be part of the group.

use crate::activity::Activity;
use crate::evaluate::{CharacterState, EvalContext, GoalStatus, evaluate};
use crate::goal::Goal;
use crate::keystone::Keystone;
use crate::model::{Character, CharacterId, Role};
use crate::readycheck::Preference;
use crate::season::Dungeon;

/// Benefit weights per kind of need.
const W_DUNGEON: f32 = 1.0;
const W_VAULT: f32 = 0.6;
const W_RATING: f32 = 0.3;
const W_DELVES: f32 = 0.6;
const W_QUEST: f32 = 0.8;
const W_ACHIEVEMENT: f32 = 0.5;
/// Bonus per assigned player whose wishes match the activity.
const PREFERENCE_BONUS: f32 = 0.5;
/// Penalties for incomplete Mythic+ groups (multiplied).
const MISSING_TANK: f32 = 0.6;
const MISSING_HEALER: f32 = 0.7;
const MISSING_DPS: f32 = 0.9;
const GROUP_SIZE: usize = 5;
const MAX_DPS: usize = 3;
/// At most this many Mythic+ entries in the result, so other options stay visible.
const MAX_MYTHIC_PLUS: usize = 2;

/// One character offered by a player, with everything known about it.
#[derive(Debug, Clone)]
pub struct Offered<'a> {
    pub character: &'a Character,
    pub state: CharacterState<'a>,
    /// The keystone it holds this week, if reported.
    pub keystone: Option<&'a Keystone>,
}

/// A player who joined the readycheck.
#[derive(Debug, Clone)]
pub struct Participant<'a> {
    pub player_id: u64,
    pub characters: Vec<Offered<'a>>,
    pub preferences: Vec<Preference>,
}

/// Who brings which character, and why it helps.
#[derive(Debug, Clone, PartialEq)]
pub struct Assignment {
    pub player_id: u64,
    pub character: CharacterId,
    pub role: Option<Role>,
    /// Short reasons such as `"AOF (not run)"` or `"vault 2/8"`; empty if it helps nobody.
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub activity: Activity,
    pub score: f32,
    pub assignments: Vec<Assignment>,
    /// Remarks such as "no healer" or "needs 2 more players".
    pub notes: Vec<String>,
    /// For a reported key: the character holding it (always among the assignments).
    pub key_holder: Option<CharacterId>,
}

impl Suggestion {
    /// Number of assigned characters that make progress.
    pub fn beneficiaries(&self) -> usize {
        self.assignments
            .iter()
            .filter(|a| !a.reasons.is_empty())
            .count()
    }
}

/// Rank activities for the participants. Returns at most `limit` suggestions, best first.
pub fn suggest(
    participants: &[Participant<'_>],
    goals: &[Goal],
    ctx: &EvalContext<'_>,
    limit: usize,
) -> Vec<Suggestion> {
    let mut all: Vec<Suggestion> = candidates(goals, ctx, participants)
        .into_iter()
        .filter_map(|c| plan(c, participants, goals, ctx))
        .collect();
    all.sort_by(|a, b| b.score.total_cmp(&a.score));

    let mut out = Vec::new();
    let mut mythic_plus = 0;
    for s in all {
        if s.activity.is_mythic_plus() {
            if mythic_plus >= MAX_MYTHIC_PLUS {
                continue;
            }
            mythic_plus += 1;
        }
        out.push(s);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Whether any participant reported a keystone, which limits Mythic+ to the reported keys.
pub fn uses_reported_keys(participants: &[Participant<'_>]) -> bool {
    participants
        .iter()
        .flat_map(|p| &p.characters)
        .any(|o| o.keystone.is_some())
}

/// An activity to evaluate, possibly tied to the character holding the key for it.
struct Candidate {
    activity: Activity,
    key_holder: Option<CharacterId>,
}

impl From<Activity> for Candidate {
    fn from(activity: Activity) -> Self {
        Candidate {
            activity,
            key_holder: None,
        }
    }
}

/// One candidate per reported keystone (the same dungeon and level only once).
fn key_candidates(participants: &[Participant<'_>], ctx: &EvalContext<'_>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for o in participants.iter().flat_map(|p| &p.characters) {
        let Some(key) = o.keystone else { continue };
        let dungeon = ctx
            .season
            .and_then(|s| s.dungeons.iter().find(|d| d.short_name == key.dungeon))
            .cloned()
            .unwrap_or_else(|| Dungeon {
                short_name: key.dungeon.clone(),
                name: key.dungeon.clone(),
            });
        let activity = Activity::MythicPlus {
            dungeon,
            level: key.level,
        };
        if !out.iter().any(|c| c.activity == activity) {
            out.push(Candidate {
                activity,
                key_holder: Some(o.character.id),
            });
        }
    }
    out
}

/// Activities worth considering for these goals.
fn candidates(
    goals: &[Goal],
    ctx: &EvalContext<'_>,
    participants: &[Participant<'_>],
) -> Vec<Candidate> {
    let with_keys = uses_reported_keys(participants);
    let mut out: Vec<Candidate> = Vec::new();
    if with_keys {
        out.extend(key_candidates(participants, ctx));
    }
    for goal in goals {
        match goal {
            Goal::DungeonLevel { level, .. } => {
                if let Some(season) = ctx.season
                    && !with_keys
                {
                    out.extend(season.dungeons.iter().map(|d| {
                        Candidate::from(Activity::MythicPlus {
                            dungeon: d.clone(),
                            level: *level,
                        })
                    }));
                }
            }
            Goal::WeeklyVaultDelves { min_tier, .. } => out.push(
                Activity::Delves {
                    min_tier: *min_tier,
                }
                .into(),
            ),
            Goal::QuestChain { name, .. } => {
                out.push(Activity::QuestChain { name: name.clone() }.into())
            }
            Goal::Achievement { name, .. } => {
                out.push(Activity::Achievement { name: name.clone() }.into())
            }
            Goal::Rating { .. } | Goal::WeeklyVaultMythicPlus { .. } => {}
        }
    }
    let keys_level = goals.iter().find_map(|g| match g {
        Goal::WeeklyVaultMythicPlus { min_level, .. } => Some(*min_level),
        _ => None,
    });
    let has_rating = goals.iter().any(|g| matches!(g, Goal::Rating { .. }));
    let dungeon_level = goals.iter().find_map(|g| match g {
        Goal::DungeonLevel { level, .. } => Some(*level),
        _ => None,
    });
    // With reported keys, each key is its own candidate; "any keys" would promise keys nobody has.
    if (keys_level.is_some() || has_rating) && !with_keys {
        out.push(
            Activity::Keys {
                min_level: keys_level.or(dungeon_level).unwrap_or(10),
            }
            .into(),
        );
    }
    out
}

/// How much one character gains from an activity, and why.
fn benefit(
    activity: &Activity,
    goals: &[Goal],
    offered: &Offered<'_>,
    ctx: &EvalContext<'_>,
) -> (f32, Vec<String>) {
    let state = &offered.state;
    let mut score = 0.0;
    let mut reasons = Vec::new();
    let status = |goal: &Goal| evaluate(goal, state, ctx);

    let add_keys = |level: u8, score: &mut f32, reasons: &mut Vec<String>| {
        for goal in goals {
            match goal {
                Goal::WeeklyVaultMythicPlus { min_level, .. } if level >= *min_level => {
                    if let GoalStatus::Partial { done, total, .. } = status(goal) {
                        *score += W_VAULT;
                        reasons.push(format!("vault {done}/{total}"));
                    }
                }
                Goal::Rating { target } => {
                    if status(goal).is_open()
                        && let Some(p) = state.progress
                    {
                        *score += W_RATING;
                        reasons.push(format!("rating {:.0}/{target}", p.rating));
                    }
                }
                _ => {}
            }
        }
    };

    match activity {
        Activity::MythicPlus { dungeon, level } => {
            for goal in goals {
                if let Goal::DungeonLevel {
                    level: goal_level,
                    timed,
                } = goal
                    && level >= goal_level
                    && let Some(progress) = state.progress
                    && let Some(why) =
                        progress.dungeon_shortfall(&dungeon.short_name, *goal_level, *timed)
                {
                    score += W_DUNGEON;
                    reasons.push(format!("{} ({why})", dungeon.short_name));
                }
            }
            add_keys(*level, &mut score, &mut reasons);
        }
        Activity::Keys { min_level } => add_keys(*min_level, &mut score, &mut reasons),
        Activity::Delves { min_tier } => {
            for goal in goals {
                if let Goal::WeeklyVaultDelves { min_tier: t, .. } = goal
                    && t == min_tier
                {
                    match status(goal) {
                        GoalStatus::Partial { done, total, .. } => {
                            score += W_DELVES;
                            reasons.push(format!("delves {done}/{total}"));
                        }
                        GoalStatus::Unknown => {
                            score += W_DELVES / 2.0;
                            reasons.push("delves not reported".to_owned());
                        }
                        GoalStatus::Complete => {}
                    }
                }
            }
        }
        Activity::QuestChain { name } => {
            for goal in goals {
                if let Goal::QuestChain { name: n, steps, .. } = goal
                    && n == name
                    && let GoalStatus::Partial { done, total, .. } = status(goal)
                {
                    score += W_QUEST;
                    reasons.push(if steps.len() > 1 {
                        format!("{name} {done}/{total}")
                    } else {
                        name.clone()
                    });
                }
            }
        }
        Activity::Achievement { name } => {
            for goal in goals {
                if let Goal::Achievement { name: n, .. } = goal
                    && n == name
                    && status(goal).is_open()
                {
                    score += W_ACHIEVEMENT;
                    reasons.push(name.clone());
                }
            }
        }
    }
    (score, reasons)
}

/// A possible pick: player index, offered character index, role, benefit.
#[derive(Debug, Clone)]
struct Pick {
    player: usize,
    character: usize,
    role: Option<Role>,
    benefit: f32,
    reasons: Vec<String>,
}

fn plan(
    candidate: Candidate,
    participants: &[Participant<'_>],
    goals: &[Goal],
    ctx: &EvalContext<'_>,
) -> Option<Suggestion> {
    let Candidate {
        activity,
        key_holder,
    } = candidate;

    // The key holder's player has to bring that very character.
    let restricted: Vec<Participant<'_>>;
    let mut required = None;
    let participants = match key_holder {
        Some(holder) => {
            restricted = participants
                .iter()
                .enumerate()
                .map(
                    |(pi, p)| match p.characters.iter().find(|o| o.character.id == holder) {
                        Some(o) => {
                            required = Some(pi);
                            Participant {
                                characters: vec![o.clone()],
                                ..p.clone()
                            }
                        }
                        None => p.clone(),
                    },
                )
                .collect();
            &restricted[..]
        }
        None => participants,
    };

    // A specific dungeon is only worth naming if someone needs it; otherwise "any keys" covers it.
    // A reported key is worth it anyway (vault, rating).
    if let Activity::MythicPlus { dungeon, level } = &activity
        && key_holder.is_none()
    {
        let timed = goals.iter().find_map(|g| match g {
            Goal::DungeonLevel { level: l, timed } if l == level => Some(*timed),
            _ => None,
        })?;
        let needed = participants.iter().flat_map(|p| &p.characters).any(|o| {
            o.state
                .progress
                .is_some_and(|pr| pr.needs_dungeon(&dungeon.short_name, *level, timed))
        });
        if !needed {
            return None;
        }
    }

    // benefits[player][character]
    let benefits: Vec<Vec<(f32, Vec<String>)>> = participants
        .iter()
        .map(|p| {
            p.characters
                .iter()
                .map(|o| benefit(&activity, goals, o, ctx))
                .collect()
        })
        .collect();

    let (picks, factor, notes) = if activity.is_mythic_plus() {
        solve_mythic_plus(participants, &benefits, required)
    } else {
        let cap = if matches!(activity, Activity::Delves { .. }) {
            GROUP_SIZE
        } else {
            usize::MAX
        };
        let mut picks: Vec<Pick> = participants
            .iter()
            .enumerate()
            .filter_map(|(pi, _)| best_pick(pi, &benefits[pi], None, participants))
            .collect();
        picks.sort_by(|a, b| b.benefit.total_cmp(&a.benefit));
        let mut notes = Vec::new();
        if picks.len() > cap {
            notes.push(format!("{} players sit out (max {cap})", picks.len() - cap));
            picks.truncate(cap);
        }
        (picks, 1.0, notes)
    };

    let total: f32 = picks.iter().map(|p| p.benefit).sum();
    if total <= 0.0 {
        return None;
    }
    let wanted = activity.preference();
    let bonus: f32 = picks
        .iter()
        .filter(|p| participants[p.player].preferences.contains(&wanted))
        .count() as f32
        * PREFERENCE_BONUS;

    let assignments = picks
        .into_iter()
        .map(|p| Assignment {
            player_id: participants[p.player].player_id,
            character: participants[p.player].characters[p.character].character.id,
            role: p.role,
            reasons: p.reasons,
        })
        .collect();
    Some(Suggestion {
        activity,
        score: total * factor + bonus,
        assignments,
        notes,
        key_holder,
    })
}

/// The most useful character of a player, optionally restricted to a role.
fn best_pick(
    player: usize,
    benefits: &[(f32, Vec<String>)],
    role: Option<Role>,
    participants: &[Participant<'_>],
) -> Option<Pick> {
    participants[player]
        .characters
        .iter()
        .enumerate()
        .filter(|(_, o)| role.is_none_or(|r| o.character.roles.contains(&r)))
        .map(|(ci, _)| Pick {
            player,
            character: ci,
            role,
            benefit: benefits[ci].0,
            reasons: benefits[ci].1.clone(),
        })
        .reduce(|best, p| if p.benefit > best.benefit { p } else { best })
}

/// Choose tank, healer and up to three dps to maximise benefit × composition factor.
/// Enumerates every tank and healer choice; given those, the best dps are independent per player.
/// `required` is a player who must be in the group (the key holder).
fn solve_mythic_plus(
    participants: &[Participant<'_>],
    benefits: &[Vec<(f32, Vec<String>)>],
    required: Option<usize>,
) -> (Vec<Pick>, f32, Vec<String>) {
    let role_picks = |role: Role| -> Vec<Option<Pick>> {
        let mut v: Vec<Option<Pick>> = vec![None];
        for (pi, p) in participants.iter().enumerate() {
            for (ci, o) in p.characters.iter().enumerate() {
                if o.character.roles.contains(&role) {
                    v.push(Some(Pick {
                        player: pi,
                        character: ci,
                        role: Some(role),
                        benefit: benefits[pi][ci].0,
                        reasons: benefits[pi][ci].1.clone(),
                    }));
                }
            }
        }
        v
    };
    let tanks = role_picks(Role::Tank);
    let healers = role_picks(Role::Healer);

    let mut best: Option<(f32, Vec<Pick>, f32)> = None;
    for tank in &tanks {
        for healer in &healers {
            if let (Some(t), Some(h)) = (tank, healer)
                && t.player == h.player
            {
                continue;
            }
            let taken = |pi: usize| {
                tank.as_ref().is_some_and(|t| t.player == pi)
                    || healer.as_ref().is_some_and(|h| h.player == pi)
            };
            let must_dps = required.filter(|&r| !taken(r));
            let mut dps: Vec<Pick> = (0..participants.len())
                .filter(|&pi| !taken(pi) && Some(pi) != must_dps)
                .filter_map(|pi| best_pick(pi, &benefits[pi], Some(Role::Dps), participants))
                .collect();
            dps.sort_by(|a, b| b.benefit.total_cmp(&a.benefit));
            if let Some(r) = must_dps {
                // The key holder is neither tank nor healer here, so it has to fit in as dps.
                let Some(pick) = best_pick(r, &benefits[r], Some(Role::Dps), participants) else {
                    continue;
                };
                dps.truncate(MAX_DPS - 1);
                dps.insert(0, pick);
            } else {
                dps.truncate(MAX_DPS);
            }

            let mut factor = 1.0;
            if tank.is_none() {
                factor *= MISSING_TANK;
            }
            if healer.is_none() {
                factor *= MISSING_HEALER;
            }
            factor *= MISSING_DPS.powi((MAX_DPS - dps.len()) as i32);

            let mut picks: Vec<Pick> = tank.iter().chain(healer.iter()).cloned().collect();
            picks.extend(dps);
            let value: f32 = picks.iter().map(|p| p.benefit).sum::<f32>() * factor;
            if best.as_ref().is_none_or(|(v, _, _)| value > *v) {
                best = Some((value, picks, factor));
            }
        }
    }

    let (_, picks, factor) = best.unwrap_or((0.0, Vec::new(), 1.0));
    let mut notes = Vec::new();
    if !picks.iter().any(|p| p.role == Some(Role::Tank)) {
        notes.push("no tank".to_owned());
    }
    if !picks.iter().any(|p| p.role == Some(Role::Healer)) {
        notes.push("no healer".to_owned());
    }
    if picks.len() < GROUP_SIZE {
        let n = GROUP_SIZE - picks.len();
        notes.push(format!(
            "needs {n} more player{}",
            if n == 1 { "" } else { "s" }
        ));
    }
    let sitting_out = participants.len().saturating_sub(picks.len());
    if sitting_out > 0 && picks.len() == GROUP_SIZE {
        notes.push(format!(
            "{sitting_out} sit{} out",
            if sitting_out == 1 { "s" } else { "" }
        ));
    }
    (picks, factor, notes)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use chrono::{DateTime, Utc};

    use super::*;
    use crate::model::Region;
    use crate::progress::{CharacterProgress, DungeonBest};
    use crate::season::{Dungeon, Season};

    fn now() -> DateTime<Utc> {
        "2026-12-19T19:00:00Z".parse().unwrap()
    }

    fn season() -> Season {
        let d = |s: &str| Dungeon {
            short_name: s.to_owned(),
            name: format!("Dungeon {s}"),
        };
        Season {
            slug: "s".into(),
            name: "S".into(),
            dungeons: vec![d("AAA"), d("BBB"), d("CCC")],
        }
    }

    fn character(id: i64, roles: &[Role]) -> Character {
        Character {
            id: CharacterId(id),
            owner_discord_id: 0,
            name: format!("Testchar{id}"),
            realm_slug: "argent-dawn".into(),
            realm_name: "Argent Dawn".into(),
            region: Region::Eu,
            class: "Paladin".into(),
            roles: roles.to_vec(),
        }
    }

    /// Progress with timed +10s in the given dungeons, rating and weekly runs.
    fn progress(id: i64, done: &[&str], rating: f32, weekly: &[u8]) -> CharacterProgress {
        CharacterProgress {
            character: CharacterId(id),
            fetched_at: now(),
            rating,
            dungeon_best: done
                .iter()
                .map(|d| {
                    (
                        (*d).to_owned(),
                        DungeonBest {
                            level: 10,
                            timed: true,
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>(),
            weekly_runs: weekly.to_vec(),
            completed_quests: BTreeSet::new(),
            achievements: BTreeSet::new(),
        }
    }

    fn goals() -> Vec<Goal> {
        vec![
            Goal::DungeonLevel {
                level: 10,
                timed: true,
            },
            Goal::Rating { target: 2000 },
            Goal::WeeklyVaultMythicPlus {
                runs: 8,
                min_level: 10,
            },
        ]
    }

    struct Fixture {
        chars: Vec<Character>,
        progress: Vec<CharacterProgress>,
        keys: Vec<Option<Keystone>>,
    }

    impl Fixture {
        fn offered(&self, id: i64) -> Offered<'_> {
            let i = self.chars.iter().position(|c| c.id.0 == id).unwrap();
            Offered {
                character: &self.chars[i],
                state: CharacterState {
                    progress: Some(&self.progress[i]),
                    has_blizzard: true,
                    delve_runs: None,
                },
                keystone: self.keys[i].as_ref(),
            }
        }

        fn participant(
            &self,
            player_id: u64,
            ids: &[i64],
            prefs: &[Preference],
        ) -> Participant<'_> {
            Participant {
                player_id,
                characters: ids.iter().map(|&id| self.offered(id)).collect(),
                preferences: prefs.to_vec(),
            }
        }
    }

    /// Five players; everyone still needs CCC, most have AAA.
    fn fixture() -> Fixture {
        let all = ["AAA", "BBB"];
        Fixture {
            chars: vec![
                character(1, &[Role::Tank, Role::Dps]),
                character(2, &[Role::Healer]),
                character(3, &[Role::Dps]),
                character(4, &[Role::Dps]),
                character(5, &[Role::Dps]),
                character(6, &[Role::Dps]), // second char of player 3, already done everything
            ],
            progress: vec![
                progress(1, &all, 2100.0, &[10; 8]),
                progress(2, &["AAA"], 2100.0, &[10; 8]),
                progress(3, &all, 2100.0, &[10; 8]),
                progress(4, &all, 2100.0, &[10; 8]),
                progress(5, &["AAA"], 2100.0, &[10; 8]),
                progress(6, &["AAA", "BBB", "CCC"], 2100.0, &[10; 8]),
            ],
            keys: vec![None; 6],
        }
    }

    fn ctx(season: &Season) -> EvalContext<'_> {
        EvalContext {
            season: Some(season),
            region: Region::Eu,
            now: now(),
        }
    }

    #[test]
    fn picks_dungeon_most_need_with_full_comp() {
        let f = fixture();
        let s = season();
        let mp = [Preference::MythicPlus];
        let ps = vec![
            f.participant(10, &[1], &mp),
            f.participant(11, &[2], &mp),
            f.participant(12, &[3, 6], &mp),
            f.participant(13, &[4], &mp),
            f.participant(14, &[5], &mp),
        ];
        let out = suggest(&ps, &goals(), &ctx(&s), 3);
        let top = &out[0];
        assert_eq!(
            top.activity,
            Activity::MythicPlus {
                dungeon: s.dungeons[2].clone(),
                level: 10
            }
        );
        assert_eq!(top.beneficiaries(), 5);
        assert!(top.notes.is_empty(), "complete group: {:?}", top.notes);
        let role_of = |player| {
            top.assignments
                .iter()
                .find(|a| a.player_id == player)
                .unwrap()
                .role
        };
        assert_eq!(role_of(10), Some(Role::Tank));
        assert_eq!(role_of(11), Some(Role::Healer));
        // Player 12 brings the character that still needs CCC.
        let a12 = top.assignments.iter().find(|a| a.player_id == 12).unwrap();
        assert_eq!(a12.character, CharacterId(3));
        assert_eq!(a12.reasons, vec!["CCC (not run)".to_owned()]);
        // BBB is second (needed by 2), and at most two Mythic+ entries are returned.
        assert_eq!(
            out[1].activity,
            Activity::MythicPlus {
                dungeon: s.dungeons[1].clone(),
                level: 10
            }
        );
        assert_eq!(
            out.iter().filter(|s| s.activity.is_mythic_plus()).count(),
            2
        );
    }

    #[test]
    fn notes_missing_roles_and_players() {
        let f = fixture();
        let s = season();
        let ps = vec![f.participant(12, &[3], &[]), f.participant(13, &[4], &[])];
        let top = &suggest(&ps, &goals(), &ctx(&s), 1)[0];
        assert_eq!(
            top.notes,
            vec!["no tank", "no healer", "needs 3 more players"]
        );
    }

    #[test]
    fn vault_and_rating_make_keys_worthwhile() {
        let chars = vec![character(1, &[Role::Dps])];
        let all = ["AAA", "BBB", "CCC"];
        let progress = vec![progress(1, &all, 1500.0, &[10, 10])];
        let f = Fixture {
            chars,
            progress,
            keys: vec![None],
        };
        let s = season();
        let out = suggest(&[f.participant(1, &[1], &[])], &goals(), &ctx(&s), 3);
        assert_eq!(out.len(), 1, "no dungeon is needed, only keys");
        assert_eq!(out[0].activity, Activity::Keys { min_level: 10 });
        assert_eq!(
            out[0].assignments[0].reasons,
            vec!["rating 1500/2000", "vault 2/8"]
        );
    }

    #[test]
    fn preferences_and_delves() {
        let f = fixture();
        let s = season();
        let mut goals = goals();
        goals.push(Goal::WeeklyVaultDelves {
            runs: 8,
            min_tier: 8,
        });
        // Two players who only want delves; delves are unreported (half benefit each).
        let ps = vec![
            f.participant(12, &[3], &[Preference::Delves]),
            f.participant(13, &[4], &[Preference::Delves]),
        ];
        let out = suggest(&ps, &goals, &ctx(&s), 3);
        assert_eq!(out[0].activity, Activity::Delves { min_tier: 8 });
        assert_eq!(out[0].assignments[0].reasons, vec!["delves not reported"]);
    }

    #[test]
    fn nothing_needed_means_no_suggestions() {
        let f = fixture();
        let s = season();
        let goals = vec![Goal::DungeonLevel {
            level: 10,
            timed: true,
        }];
        let out = suggest(&[f.participant(12, &[6], &[])], &goals, &ctx(&s), 3);
        assert!(out.is_empty());
    }

    fn key(dungeon: &str, level: u8) -> Option<Keystone> {
        Some(Keystone {
            dungeon: dungeon.into(),
            level,
        })
    }

    fn five_players(f: &Fixture) -> Vec<Participant<'_>> {
        vec![
            f.participant(10, &[1], &[]),
            f.participant(11, &[2], &[]),
            f.participant(12, &[3, 6], &[]),
            f.participant(13, &[4], &[]),
            f.participant(14, &[5], &[]),
        ]
    }

    #[test]
    fn reported_keys_limit_mythic_plus() {
        let mut f = fixture();
        f.keys[3] = key("CCC", 12); // char 4, player 13
        f.keys[1] = key("BBB", 9); // below the goal level and nobody needs vault or rating
        let s = season();
        let out = suggest(&five_players(&f), &goals(), &ctx(&s), 3);
        let mythic: Vec<_> = out.iter().filter(|s| s.activity.is_mythic_plus()).collect();
        assert_eq!(mythic.len(), 1, "only keys someone holds: {out:?}");
        assert_eq!(
            mythic[0].activity,
            Activity::MythicPlus {
                dungeon: s.dungeons[2].clone(),
                level: 12
            }
        );
        assert_eq!(mythic[0].key_holder, Some(CharacterId(4)));
        assert_eq!(
            mythic[0].beneficiaries(),
            5,
            "a +12 counts for the +10 goal"
        );
        assert!(uses_reported_keys(&five_players(&f)));
    }

    #[test]
    fn key_holder_brings_the_key_character() {
        let mut f = fixture();
        // Player 12's second character holds the key, although the first would gain more.
        f.keys[5] = key("CCC", 10);
        let s = season();
        let out = suggest(&five_players(&f), &goals(), &ctx(&s), 3);
        let top = out.iter().find(|s| s.key_holder.is_some()).unwrap();
        let a12 = top.assignments.iter().find(|a| a.player_id == 12).unwrap();
        assert_eq!(a12.character, CharacterId(6));
        assert_eq!(top.key_holder, Some(CharacterId(6)));
    }

    #[test]
    fn without_keys_nothing_changes() {
        let f = fixture();
        assert!(!uses_reported_keys(&five_players(&f)));
        let s = season();
        let out = suggest(&five_players(&f), &goals(), &ctx(&s), 3);
        assert!(out.iter().all(|s| s.key_holder.is_none()));
    }
}
