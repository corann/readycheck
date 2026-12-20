use serde::{Deserialize, Deserializer, Serialize};

/// One step of a quest chain: any of these quest ids completes it (e.g. Alliance and Horde
/// versions of the same quest).
pub type QuestStep = Vec<u32>;

/// At most this many steps per quest chain.
pub const MAX_QUEST_STEPS: usize = 50;

/// Something the group wants its characters to achieve. Goals are configured per group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Goal {
    /// Complete every current-season dungeon at (at least) this key level.
    DungeonLevel { level: u8, timed: bool },
    /// Reach this Mythic+ rating.
    Rating { target: u32 },
    /// Fill Great Vault Mythic+ slots (1/4/8 runs) at the given minimum key level.
    WeeklyVaultMythicPlus { runs: u8, min_level: u8 },
    /// Fill Great Vault delve slots at the given minimum tier.
    WeeklyVaultDelves { runs: u8, min_tier: u8 },
    /// Complete a quest chain. Progress counts completed steps; once the last step is done the
    /// chain is complete even if earlier ids were skipped (breadcrumbs, wrong ids).
    QuestChain {
        name: String,
        /// Goals saved before steps existed had a single `final_quest_id`.
        #[serde(alias = "final_quest_id", deserialize_with = "quest_steps")]
        steps: Vec<QuestStep>,
        /// The game's quest line the steps were taken from, if any (`/goals questline`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quest_line: Option<u32>,
    },
    /// Earn an achievement (also used for campaign chapters).
    Achievement { name: String, achievement_id: u32 },
}

impl Goal {
    /// Goals of which a group has at most one (setting a new one replaces the old one).
    pub fn is_singleton(&self) -> bool {
        !matches!(self, Goal::QuestChain { .. } | Goal::Achievement { .. })
    }

    /// The name of a quest chain or achievement goal.
    pub fn name(&self) -> Option<&str> {
        match self {
            Goal::QuestChain { name, .. } | Goal::Achievement { name, .. } => Some(name),
            _ => None,
        }
    }

    /// Whether `other` is the same kind of singleton goal.
    pub fn same_kind(&self, other: &Goal) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Default goals for a new group.
    pub fn defaults() -> Vec<Goal> {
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
            Goal::WeeklyVaultDelves {
                runs: 8,
                min_tier: 8,
            },
        ]
    }
}

impl std::fmt::Display for Goal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Goal::DungeonLevel { level, timed: true } => {
                write!(f, "+{level} timed in every dungeon")
            }
            Goal::DungeonLevel {
                level,
                timed: false,
            } => write!(f, "+{level} in every dungeon"),
            Goal::Rating { target } => write!(f, "{target} rating"),
            Goal::WeeklyVaultMythicPlus { runs, min_level } => {
                write!(f, "Vault: {runs} keys at +{min_level}")
            }
            Goal::WeeklyVaultDelves { runs, min_tier } => {
                write!(f, "Vault: {runs} delves at tier {min_tier}")
            }
            Goal::QuestChain {
                name,
                steps,
                quest_line: Some(line),
            } => write!(
                f,
                "Quests: {name} (quest line {line}, {} quests)",
                steps.len()
            ),
            Goal::QuestChain { name, steps, .. } => match steps.as_slice() {
                [only] => write!(f, "Quests: {name} (quest {})", step_label(only)),
                _ => write!(f, "Quests: {name} ({} steps)", steps.len()),
            },
            Goal::Achievement {
                name,
                achievement_id,
            } => write!(f, "Achievement: {name} ({achievement_id})"),
        }
    }
}

/// `"1001/2001"` for a step with alternatives.
pub fn step_label(step: &QuestStep) -> String {
    step.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join("/")
}

/// Accept either a single quest id (old format) or a list of steps.
fn quest_steps<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<QuestStep>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Repr {
        Single(u32),
        Steps(Vec<QuestStep>),
    }
    Ok(match Repr::deserialize(d)? {
        Repr::Single(id) => vec![vec![id]],
        Repr::Steps(steps) => steps,
    })
}

/// Parse `"1001, 1002|2002, 1003"`: commas separate steps, `|` or `/` separate alternatives
/// for one step. Wowhead links (`…/quest=1001/…`) are accepted too.
pub fn parse_quest_steps(input: &str) -> Result<Vec<QuestStep>, String> {
    let mut steps = Vec::new();
    for raw_step in input
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut step = Vec::new();
        for alt in raw_step
            .split(['|', ' '])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let digits = match alt.find("quest=") {
                Some(i) => &alt[i + "quest=".len()..],
                None => alt,
            };
            let digits: String = digits.chars().take_while(char::is_ascii_digit).collect();
            let looks_like_url = alt.contains("quest=");
            // Without a link, the token must be a plain number (also allow "1001/2001").
            let ids: Vec<&str> = if looks_like_url {
                vec![digits.as_str()]
            } else {
                alt.split('/').collect()
            };
            for id in ids {
                match id.parse::<u32>() {
                    Ok(id) if id > 0 => {
                        if !step.contains(&id) {
                            step.push(id);
                        }
                    }
                    _ => return Err(format!("**{alt}** is not a quest id.")),
                }
            }
        }
        if !step.is_empty() {
            steps.push(step);
        }
    }
    if steps.is_empty() {
        return Err("Please give at least one quest id.".to_owned());
    }
    if steps.len() > MAX_QUEST_STEPS {
        return Err(format!("At most {MAX_QUEST_STEPS} steps per chain."));
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_single_id_goals() {
        let old = r#"{"kind":"quest_chain","name":"Story","final_quest_id":123}"#;
        let g: Goal = serde_json::from_str(old).unwrap();
        assert_eq!(
            g,
            Goal::QuestChain {
                name: "Story".into(),
                steps: vec![vec![123]],
                quest_line: None,
            }
        );
        let new = serde_json::to_string(&g).unwrap();
        assert_eq!(serde_json::from_str::<Goal>(&new).unwrap(), g);
    }

    #[test]
    fn parses_steps_and_alternatives() {
        assert_eq!(
            parse_quest_steps(
                "1001, 1002|2002 ; 1003/2003\nhttps://www.wowhead.com/quest=1004/some-name"
            )
            .unwrap(),
            vec![vec![1001], vec![1002, 2002], vec![1003, 2003], vec![1004]]
        );
        assert!(parse_quest_steps("abc").is_err());
        assert!(parse_quest_steps(" , ").is_err());
    }

    #[test]
    fn defaults_have_one_goal_per_kind() {
        let d = Goal::defaults();
        assert_eq!(d.len(), 4);
        assert!(
            d.iter()
                .any(|g| matches!(g, Goal::WeeklyVaultDelves { .. }))
        );
        assert!(d.iter().all(Goal::is_singleton));
        for (i, a) in d.iter().enumerate() {
            assert!(d.iter().skip(i + 1).all(|b| !a.same_kind(b)));
        }
    }
}
