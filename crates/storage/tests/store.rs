//! Integration tests against a real Postgres. Run with DATABASE_URL set:
//!   cargo test -p readycheck-storage -- --include-ignored

use std::collections::{BTreeMap, BTreeSet};

use readycheck_core::{CharacterProgress, DungeonBest, NewCharacter, PlayerKind, Region, Role};
use readycheck_storage::{Error, Store, StoredProgress};
use sqlx::PgPool;

fn new_char(owner: u64, name: &str) -> NewCharacter {
    NewCharacter {
        owner_discord_id: owner,
        name: name.to_owned(),
        realm_slug: "argent-dawn".to_owned(),
        realm_name: "Argent Dawn".to_owned(),
        region: Region::Eu,
        class: "Paladin".to_owned(),
        roles: vec![Role::Tank, Role::Dps],
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn players_and_characters(pool: PgPool) {
    let store = Store::from_pool(pool).await.unwrap();
    // Ids above i64::MAX must survive the bit-cast.
    let owner = u64::MAX - 7;
    store.upsert_player(owner, "Player One").await.unwrap();
    store
        .set_player_kind(owner, "ignored", PlayerKind::Guest)
        .await
        .unwrap();
    store.upsert_player(owner, "Player Renamed").await.unwrap();
    let players = store.list_players().await.unwrap();
    assert_eq!(players.len(), 1);
    assert_eq!(players[0].discord_id, owner);
    assert_eq!(players[0].display_name, "Player Renamed");
    assert_eq!(players[0].kind, PlayerKind::Guest, "upsert keeps kind");

    let c = store
        .add_character(&new_char(owner, "Testchar"))
        .await
        .unwrap();
    assert_eq!(c.roles, vec![Role::Tank, Role::Dps]);
    assert!(matches!(
        store.add_character(&new_char(owner, "testchar")).await,
        Err(Error::AlreadyExists)
    ));

    assert!(
        store
            .set_character_roles(owner, c.id, &[Role::Healer])
            .await
            .unwrap()
    );
    assert!(
        !store
            .set_character_roles(1, c.id, &[Role::Healer])
            .await
            .unwrap(),
        "foreign owner"
    );
    assert_eq!(
        store.characters_of(owner).await.unwrap()[0].roles,
        vec![Role::Healer]
    );

    assert!(!store.remove_character(1, c.id).await.unwrap());
    assert!(store.remove_character(owner, c.id).await.unwrap());
    assert!(store.all_characters().await.unwrap().is_empty());
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn progress_roundtrip(pool: PgPool) {
    let store = Store::from_pool(pool).await.unwrap();
    store.upsert_player(42, "Player").await.unwrap();
    let c = store
        .add_character(&new_char(42, "Fixturemage"))
        .await
        .unwrap();

    let stored = StoredProgress {
        progress: CharacterProgress {
            character: c.id,
            fetched_at: "2026-12-19T10:00:00Z".parse().unwrap(),
            rating: 2050.5,
            dungeon_best: BTreeMap::from([(
                "AOF".to_owned(),
                DungeonBest {
                    level: 11,
                    timed: true,
                },
            )]),
            weekly_runs: vec![12, 10],
            completed_quests: BTreeSet::from([1, 2, 3]),
            achievements: BTreeSet::from([4000]),
        },
        has_blizzard: true,
    };
    store.save_progress(&stored).await.unwrap();
    store.save_progress(&stored).await.unwrap(); // upsert
    let loaded = store.load_progress(&[c.id]).await.unwrap();
    assert_eq!(loaded[&c.id], stored);
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn readycheck_lifecycle(pool: PgPool) {
    use readycheck_core::{Answer, CharacterId, CloseReason, Preference, Response};
    use readycheck_storage::NewReadyCheck;

    let store = Store::from_pool(pool).await.unwrap();
    let guild = u64::MAX - 1;
    let new = NewReadyCheck {
        guild_id: guild,
        channel_id: 5,
        initiator_id: 10,
        note: Some("tonight 20:00".to_owned()),
        deadline: "2026-12-19T20:00:00Z".parse().unwrap(),
    };
    let rc = store.create_readycheck(&new).await.unwrap();
    assert!(rc.is_open());
    assert!(
        matches!(
            store.create_readycheck(&new).await,
            Err(Error::AlreadyExists)
        ),
        "one open per guild"
    );
    store
        .set_readycheck_message(rc.id, u64::MAX - 2)
        .await
        .unwrap();
    let loaded = store
        .open_readycheck_in_guild(guild)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded.message_id, Some(u64::MAX - 2));
    assert_eq!(loaded.guild_id, guild);

    store.upsert_player(10, "Player A").await.unwrap();
    store.upsert_player(11, "Player B").await.unwrap();
    let join = Response {
        player_id: 10,
        answer: Answer::Join {
            characters: vec![CharacterId(3), CharacterId(4)],
            preferences: vec![Preference::MythicPlus, Preference::Delves],
        },
        answered_at: "2026-12-19T19:05:00Z".parse().unwrap(),
    };
    store.save_response(rc.id, &join).await.unwrap();
    let decline = Response {
        player_id: 11,
        answer: Answer::Decline,
        answered_at: "2026-12-19T19:06:00Z".parse().unwrap(),
    };
    store.save_response(rc.id, &decline).await.unwrap();
    // Changing an answer replaces it.
    let changed = Response {
        answered_at: "2026-12-19T19:07:00Z".parse().unwrap(),
        ..decline.clone()
    };
    store.save_response(rc.id, &changed).await.unwrap();
    assert_eq!(store.responses(rc.id).await.unwrap(), vec![join, changed]);

    assert!(store.mark_readycheck_reminded(rc.id).await.unwrap());
    assert!(!store.mark_readycheck_reminded(rc.id).await.unwrap());

    let at = "2026-12-19T19:30:00Z".parse().unwrap();
    assert!(
        store
            .close_readycheck(rc.id, CloseReason::AllAnswered, at)
            .await
            .unwrap()
    );
    assert!(
        !store
            .close_readycheck(rc.id, CloseReason::Timeout, at)
            .await
            .unwrap(),
        "only one close wins"
    );
    assert!(store.open_readychecks().await.unwrap().is_empty());
    let closed = store.readycheck(rc.id).await.unwrap().unwrap();
    assert_eq!(closed.closed, Some((at, CloseReason::AllAnswered)));

    // The summary stays pending until it is posted.
    let from = "2026-12-19T19:00:00Z".parse().unwrap();
    let pending = store.unposted_summaries(from, at).await.unwrap();
    assert_eq!(pending, vec![closed]);
    let earlier = "2026-12-19T19:29:00Z".parse().unwrap();
    assert!(
        store
            .unposted_summaries(from, earlier)
            .await
            .unwrap()
            .is_empty()
    );
    store.mark_summary_posted(rc.id).await.unwrap();
    assert!(store.unposted_summaries(from, at).await.unwrap().is_empty());
    // A new one may be opened after closing.
    store.create_readycheck(&new).await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn goals_and_delves(pool: PgPool) {
    use readycheck_core::Goal;

    let store = Store::from_pool(pool).await.unwrap();
    let guild = 77;
    assert_eq!(store.guild_goals(guild).await.unwrap(), None);
    let goals = vec![
        Goal::DungeonLevel {
            level: 12,
            timed: true,
        },
        Goal::QuestChain {
            name: "Story".into(),
            steps: vec![vec![121], vec![122, 222], vec![123]],
            quest_line: Some(42),
        },
    ];
    store.set_guild_goals(guild, &goals).await.unwrap();
    assert_eq!(store.guild_goals(guild).await.unwrap(), Some(goals));
    store.set_guild_goals(guild, &[]).await.unwrap();
    assert_eq!(
        store.guild_goals(guild).await.unwrap(),
        None,
        "empty list behaves like unconfigured"
    );
    store.reset_guild_goals(guild).await.unwrap();

    store.upsert_player(1, "Player").await.unwrap();
    let c = store.add_character(&new_char(1, "Testchar")).await.unwrap();
    let this_week = "2026-12-16T04:00:00Z".parse().unwrap();
    let last_week = "2026-12-09T04:00:00Z".parse().unwrap();
    store.set_delve_runs(c.id, last_week, 8).await.unwrap();
    assert!(
        store
            .delve_runs(&[c.id], this_week)
            .await
            .unwrap()
            .is_empty(),
        "stale report ignored"
    );
    store.set_delve_runs(c.id, this_week, 3).await.unwrap();
    assert_eq!(
        store.delve_runs(&[c.id], this_week).await.unwrap()[&c.id],
        3
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn delete_readycheck_frees_the_guild(pool: PgPool) {
    use readycheck_storage::NewReadyCheck;

    let store = Store::from_pool(pool).await.unwrap();
    let new = NewReadyCheck {
        guild_id: 9,
        channel_id: 5,
        initiator_id: 10,
        note: None,
        deadline: "2026-12-19T20:00:00Z".parse().unwrap(),
    };
    let rc = store.create_readycheck(&new).await.unwrap();
    store.delete_readycheck(rc.id).await.unwrap();
    assert!(store.open_readycheck_in_guild(9).await.unwrap().is_none());
    store.create_readycheck(&new).await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn keystones_per_week(pool: PgPool) {
    use readycheck_core::Keystone;

    let store = Store::from_pool(pool).await.unwrap();
    store.upsert_player(1, "Player").await.unwrap();
    let c = store.add_character(&new_char(1, "Testchar")).await.unwrap();
    let this_week = "2026-12-16T04:00:00Z".parse().unwrap();
    let last_week = "2026-12-09T04:00:00Z".parse().unwrap();
    let key = |dungeon: &str, level| Keystone {
        dungeon: dungeon.into(),
        level,
    };

    store
        .set_keystone(c.id, last_week, &key("AOF", 12))
        .await
        .unwrap();
    assert!(
        store
            .keystones(&[c.id], this_week)
            .await
            .unwrap()
            .is_empty(),
        "last week's key is gone after the reset"
    );
    store
        .set_keystone(c.id, this_week, &key("MR", 10))
        .await
        .unwrap();
    let keys = store.keystones(&[c.id], this_week).await.unwrap();
    assert_eq!(keys[&c.id].keystone, key("MR", 10));

    assert!(store.clear_keystone(c.id).await.unwrap());
    assert!(!store.clear_keystone(c.id).await.unwrap());
    assert!(
        store
            .keystones(&[c.id], this_week)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "needs DATABASE_URL"]
async fn guild_default_realm(pool: PgPool) {
    use readycheck_core::realm::Realm;
    let store = Store::from_pool(pool).await.unwrap();
    let guild = u64::MAX - 3;
    assert_eq!(store.guild_default_realm(guild).await.unwrap(), None);

    let realm = Realm {
        name: "Argent Dawn".to_owned(),
        slug: "argent-dawn".to_owned(),
    };
    store
        .set_guild_default_realm(guild, Some(&realm))
        .await
        .unwrap();
    assert_eq!(store.guild_default_realm(guild).await.unwrap(), Some(realm));
    assert_eq!(
        store.guild_default_realm(1).await.unwrap(),
        None,
        "per guild"
    );

    store.set_guild_default_realm(guild, None).await.unwrap();
    assert_eq!(store.guild_default_realm(guild).await.unwrap(), None);

    // Known realms come from registered characters.
    store.upsert_player(7, "Player").await.unwrap();
    store.add_character(&new_char(7, "Testchar")).await.unwrap();
    let known = store.known_realms().await.unwrap();
    assert_eq!(known.len(), 1);
    assert_eq!(known[0].name, "Argent Dawn");
}
