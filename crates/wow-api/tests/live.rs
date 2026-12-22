//! Live API checks, ignored by default. The character comes from the environment so no real
//! character name is ever stored in this repository:
//!   LIVE_CHARACTER=realm-slug/Name cargo test -p readycheck-wowapi --test live -- --ignored

#![allow(clippy::unwrap_used, clippy::expect_used)]

use readycheck_core::Region;
use readycheck_wowapi::raiderio::RaiderIoClient;

fn client() -> RaiderIoClient {
    let http = reqwest::Client::builder()
        .user_agent(readycheck_wowapi::USER_AGENT)
        .build()
        .unwrap();
    RaiderIoClient::new(http, Region::Eu)
}

#[tokio::test]
#[ignore = "hits the live Raider.IO API"]
async fn live_current_season() {
    let season = client()
        .current_season(11, jiff::Timestamp::now())
        .await
        .unwrap()
        .expect("a running season");
    assert!(!season.dungeons.is_empty());
    println!("{} with {} dungeons", season.slug, season.dungeons.len());
}

#[tokio::test]
#[ignore = "hits the live Raider.IO API"]
async fn live_profile() {
    let Ok(spec) = std::env::var("LIVE_CHARACTER") else {
        eprintln!("LIVE_CHARACTER not set, skipping");
        return;
    };
    let (realm, name) = spec.split_once('/').expect("format realm-slug/Name");
    let p = client().profile(realm, name).await.unwrap();
    println!(
        "{} rating, {} dungeons, weekly {:?}, role {:?}",
        p.rating(),
        p.dungeon_best().len(),
        p.weekly_levels(),
        p.active_role()
    );
    assert!(matches!(
        client().profile(realm, "zzqxnotacharacter").await,
        Err(readycheck_wowapi::Error::NotFound)
    ));
}

#[tokio::test]
#[ignore = "hits wago.tools"]
async fn live_quest_lines() {
    let http = reqwest::Client::builder()
        .user_agent(readycheck_wowapi::USER_AGENT)
        .build()
        .unwrap();
    let lines = readycheck_wowapi::wago::fetch_quest_lines(&http)
        .await
        .unwrap();
    println!("{} quest lines", lines.lines.len());
    assert!(lines.lines.len() > 1000);
    let named = lines
        .lines
        .values()
        .filter(|l| !l.name.starts_with("Quest line "))
        .count();
    println!("{named} with a name");
    assert!(lines.lines.values().all(|l| !l.quests.is_empty()));
}

#[tokio::test]
#[ignore = "hits the live Blizzard API; needs BLIZZARD_CLIENT_ID and BLIZZARD_CLIENT_SECRET"]
async fn live_realms() {
    let (Ok(client_id), Ok(client_secret)) = (
        std::env::var("BLIZZARD_CLIENT_ID"),
        std::env::var("BLIZZARD_CLIENT_SECRET"),
    ) else {
        eprintln!("Blizzard credentials not set, skipping");
        return;
    };
    let http = reqwest::Client::builder()
        .user_agent(readycheck_wowapi::USER_AGENT)
        .build()
        .unwrap();
    let blizzard = readycheck_wowapi::blizzard::BlizzardClient::new(
        http,
        Region::Eu,
        readycheck_wowapi::blizzard::BlizzardCredentials {
            client_id,
            client_secret,
        },
    );
    let realms = blizzard.realms().await.unwrap();
    println!("{} realms, e.g. {:?}", realms.len(), &realms[..3]);
    assert!(realms.len() > 100);
    assert!(realms.iter().any(|r| r.slug == "argent-dawn"));
}
