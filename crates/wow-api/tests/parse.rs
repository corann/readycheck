//! Parse recorded API responses (invented characters only).

use readycheck_core::{DungeonBest, Region, Role};
use readycheck_wowapi::{blizzard, raiderio};

const RIO_PROFILE: &str = include_str!("fixtures/raiderio_profile.json");
const RIO_STATIC: &str = include_str!("fixtures/raiderio_static.json");
const BNET_ACHIEVEMENTS: &str = include_str!("fixtures/blizzard_achievements.json");
const BNET_PROFILE: &str = include_str!("fixtures/blizzard_profile.json");
const BNET_ROSTER: &str = include_str!("fixtures/blizzard_roster.json");

#[test]
fn raiderio_profile() {
    let p: raiderio::Profile = serde_json::from_str(RIO_PROFILE).unwrap();
    assert_eq!(p.active_role(), Some(Role::Tank));
    assert_eq!(p.rating(), 2134.5);
    let best = p.dungeon_best();
    assert_eq!(
        best["AOF"],
        DungeonBest {
            level: 12,
            timed: true
        }
    );
    // A timed +10 beats an untimed +11.
    assert_eq!(
        best["MR"],
        DungeonBest {
            level: 10,
            timed: true
        }
    );
    assert_eq!(p.weekly_levels(), vec![12, 9]);
}

#[test]
fn raiderio_current_season() {
    let data: raiderio::StaticData = serde_json::from_str(RIO_STATIC).unwrap();
    let season = data
        .current_season(Region::Eu, "2026-12-19T12:00:00Z".parse().unwrap())
        .unwrap();
    assert_eq!(season.slug, "season-tst-2");
    assert_eq!(season.dungeons.len(), 2);
    let old = data
        .current_season(Region::Eu, "2026-05-01T12:00:00Z".parse().unwrap())
        .unwrap();
    assert_eq!(old.slug, "season-tst-1");
}

#[test]
fn blizzard_parsing() {
    let a: blizzard::Achievements = serde_json::from_str(BNET_ACHIEVEMENTS).unwrap();
    assert_eq!(
        a.completed_ids().into_iter().collect::<Vec<_>>(),
        vec![1001, 1003]
    );
    let p: blizzard::Profile = serde_json::from_str(BNET_PROFILE).unwrap();
    assert_eq!(p.character_class.name, "Paladin");
    assert_eq!(p.realm.slug.as_deref(), Some("argent-dawn"));
    assert_eq!(a.timestamps()[&1003], 1_765_000_001_000);
    assert!(!a.timestamps().contains_key(&1002));
    let guild = p.guild.unwrap();
    assert_eq!(guild.slug(), "example-guild");
    assert_eq!(guild.realm.slug.as_deref(), Some("argent-dawn"));
}

#[test]
fn blizzard_roster() {
    let r: blizzard::GuildRoster = serde_json::from_str(BNET_ROSTER).unwrap();
    let names: Vec<_> = r
        .members
        .iter()
        .map(|m| m.character.name.as_str())
        .collect();
    assert_eq!(names, vec!["Testchar", "Fixturemage"]);
    assert_eq!(r.members[1].character.realm.slug, "kazzak");
    assert_eq!(r.members[1].character.level, 80);
}

#[test]
fn wago_quest_lines() {
    use readycheck_wowapi::wago::QuestLines;
    let lines = QuestLines::from_csv(
        include_str!("fixtures/wago_questline.csv"),
        include_str!("fixtures/wago_questlinexquest.csv"),
    )
    .unwrap();
    let first = lines.get(1).unwrap();
    assert_eq!(first.name, "Example Story, Part One");
    assert_eq!(first.quests, vec![5001, 5002, 5003], "sorted by OrderIndex");
    assert_eq!(lines.get(2).unwrap().name, "The \"Quoted\" Chapter");
    assert_eq!(lines.get(3).unwrap().name, "Quest line 3", "unnamed line");
    assert!(lines.get(9).is_none(), "lines without quests are dropped");
    assert_eq!(lines.search("part one").count(), 1);
    assert_eq!(lines.search("2").map(|l| l.id).collect::<Vec<_>>(), vec![2]);
}

#[test]
fn blizzard_realm_index() {
    let index: blizzard::RealmIndex =
        serde_json::from_str(include_str!("fixtures/blizzard_realm_index.json")).unwrap();
    let realms = index.into_realms();
    let names: Vec<&str> = realms.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Argent Dawn", "Kazzak", "Kel'Thuzad"]);
    assert_eq!(realms[2].slug, "kelthuzad");
}
