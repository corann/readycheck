use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{CharacterId, Region};
use crate::reset::last_weekly_reset;
use crate::season::{Dungeon, Season};

/// Best Mythic+ result for one dungeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DungeonBest {
    pub level: u8,
    pub timed: bool,
}

/// Cached snapshot of a character's progress, assembled from Raider.IO and the Blizzard API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterProgress {
    pub character: CharacterId,
    pub fetched_at: DateTime<Utc>,
    pub rating: f32,
    /// Best run per dungeon, keyed by dungeon short name (e.g. `"AOF"`).
    pub dungeon_best: BTreeMap<String, DungeonBest>,
    /// Key levels of the highest Mythic+ runs completed in the week of `fetched_at`.
    pub weekly_runs: Vec<u8>,
    /// Completed quest ids. Empty when the Blizzard API is not configured.
    pub completed_quests: BTreeSet<u32>,
    /// Earned achievement ids. Empty when the Blizzard API is not configured.
    pub achievements: BTreeSet<u32>,
}

/// Why a dungeon does not meet a level goal yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortfall {
    /// No run this season.
    NotRun,
    /// The level was reached, but only over time.
    NotTimed { level: u8 },
    /// The best run is below the required level.
    TooLow { best: u8, timed: bool },
}

impl std::fmt::Display for Shortfall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Shortfall::NotRun => f.write_str("not run"),
            Shortfall::NotTimed { level } => write!(f, "+{level} not timed"),
            Shortfall::TooLow { best, timed: true } => write!(f, "best +{best}"),
            Shortfall::TooLow { best, timed: false } => write!(f, "best +{best}, not timed"),
        }
    }
}

impl CharacterProgress {
    /// Why this character still needs `dungeon` at `level` (optionally timed), or `None` if done.
    pub fn dungeon_shortfall(&self, dungeon: &str, level: u8, timed: bool) -> Option<Shortfall> {
        match self.dungeon_best.get(dungeon) {
            None => Some(Shortfall::NotRun),
            Some(best) if best.level < level => Some(Shortfall::TooLow {
                best: best.level,
                timed: best.timed,
            }),
            Some(best) if timed && !best.timed => Some(Shortfall::NotTimed { level: best.level }),
            Some(_) => None,
        }
    }

    /// Whether this character still needs `dungeon` at `level` (optionally timed).
    pub fn needs_dungeon(&self, dungeon: &str, level: u8, timed: bool) -> bool {
        self.dungeon_shortfall(dungeon, level, timed).is_some()
    }

    /// Dungeons of `season` this character still needs at `level`.
    pub fn missing_dungeons<'s>(
        &self,
        season: &'s Season,
        level: u8,
        timed: bool,
    ) -> Vec<&'s Dungeon> {
        season
            .dungeons
            .iter()
            .filter(|d| self.needs_dungeon(&d.short_name, level, timed))
            .collect()
    }

    /// This week's run levels, or nothing if the snapshot predates the last weekly reset.
    pub fn current_weekly_runs(&self, region: Region, now: DateTime<Utc>) -> &[u8] {
        if self.fetched_at >= last_weekly_reset(region, now) {
            &self.weekly_runs
        } else {
            &[]
        }
    }

    /// Number of this week's runs at or above `min_level`.
    pub fn weekly_runs_at_least(&self, min_level: u8, region: Region, now: DateTime<Utc>) -> usize {
        self.current_weekly_runs(region, now)
            .iter()
            .filter(|&&l| l >= min_level)
            .count()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn season() -> Season {
        let d = |s: &str| Dungeon {
            short_name: s.to_owned(),
            name: format!("Dungeon {s}"),
        };
        Season {
            slug: "season-test-1".to_owned(),
            name: "Test Season 1".to_owned(),
            dungeons: vec![d("AAA"), d("BBB"), d("CCC")],
        }
    }

    pub fn progress(fetched_at: &str) -> CharacterProgress {
        CharacterProgress {
            character: CharacterId(1),
            fetched_at: fetched_at.parse().unwrap(),
            rating: 1850.0,
            dungeon_best: BTreeMap::from([
                (
                    "AAA".to_owned(),
                    DungeonBest {
                        level: 12,
                        timed: true,
                    },
                ),
                (
                    "BBB".to_owned(),
                    DungeonBest {
                        level: 10,
                        timed: false,
                    },
                ),
            ]),
            weekly_runs: vec![10, 8, 11],
            completed_quests: BTreeSet::from([100]),
            achievements: BTreeSet::from([200]),
        }
    }

    #[test]
    fn needs_dungeon() {
        let p = progress("2026-12-19T10:00:00Z");
        assert!(!p.needs_dungeon("AAA", 10, true));
        assert!(p.needs_dungeon("BBB", 10, true), "untimed does not count");
        assert!(!p.needs_dungeon("BBB", 10, false));
        assert!(p.needs_dungeon("CCC", 10, true), "never run");
        let missing: Vec<_> = p
            .missing_dungeons(&season(), 10, true)
            .iter()
            .map(|d| d.short_name.clone())
            .collect();
        assert_eq!(missing, ["BBB", "CCC"]);
    }

    #[test]
    fn shortfall_reasons() {
        let mut p = progress("2026-12-19T10:00:00Z");
        p.dungeon_best.insert(
            "DDD".to_owned(),
            DungeonBest {
                level: 8,
                timed: true,
            },
        );
        p.dungeon_best.insert(
            "EEE".to_owned(),
            DungeonBest {
                level: 9,
                timed: false,
            },
        );
        let reason = |d: &str| p.dungeon_shortfall(d, 10, true).map(|s| s.to_string());
        assert_eq!(reason("AAA"), None);
        assert_eq!(reason("BBB").as_deref(), Some("+10 not timed"));
        assert_eq!(reason("CCC").as_deref(), Some("not run"));
        assert_eq!(reason("DDD").as_deref(), Some("best +8"));
        assert_eq!(reason("EEE").as_deref(), Some("best +9, not timed"));
        assert_eq!(
            p.dungeon_shortfall("BBB", 10, false),
            None,
            "untimed ok when not required"
        );
    }

    #[test]
    fn weekly_runs_expire_at_reset() {
        let p = progress("2026-12-19T10:00:00Z");
        let same_week = "2026-12-20T10:00:00Z".parse().unwrap();
        let next_week = "2026-12-23T05:00:00Z".parse().unwrap();
        assert_eq!(p.weekly_runs_at_least(10, Region::Eu, same_week), 2);
        assert_eq!(p.weekly_runs_at_least(10, Region::Eu, next_week), 0);
    }
}
