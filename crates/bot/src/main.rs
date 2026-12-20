//! Readycheck Discord bot entry point.

mod alts;
mod app;
mod commands;
mod config;
mod goals;
mod readycheck;
mod sync;

use std::sync::Arc;
use std::time::Duration;

use poise::serenity_prelude as serenity;
use readycheck_storage::Store;
use readycheck_wowapi::blizzard::{BlizzardClient, BlizzardCredentials};
use readycheck_wowapi::raiderio::RaiderIoClient;
use tokio::sync::RwLock;
use tracing_subscriber::EnvFilter;

use crate::app::App;
use crate::config::Config;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .json()
        .init();

    let config = Config::from_env()?;
    tracing::info!(?config, "starting readycheck");

    let store = Store::connect(&config.database_url).await?;
    let http = reqwest::Client::builder()
        .user_agent(readycheck_wowapi::USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()?;
    let blizzard = match (&config.blizzard_client_id, &config.blizzard_client_secret) {
        (Some(id), Some(secret)) => Some(BlizzardClient::new(
            http.clone(),
            config.wow_region,
            BlizzardCredentials {
                client_id: id.clone(),
                client_secret: secret.clone(),
            },
        )),
        _ => {
            tracing::warn!(
                "Blizzard API not configured: quests and achievements will not be synced"
            );
            None
        }
    };
    let app = Arc::new(App {
        store,
        raiderio: RaiderIoClient::new(http.clone(), config.wow_region),
        http,
        blizzard,
        region: config.wow_region,
        expansion_id: config.raiderio_expansion_id,
        season: RwLock::new(None),
        quest_lines: RwLock::new(None),
    });

    let sync_interval = Duration::from_secs(config.sync_interval_minutes.max(5) * 60);
    let dev_guild = config.dev_guild_id.map(serenity::GuildId::new);

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: commands::all(),
            event_handler: |fctx, event| Box::pin(readycheck::interactions::on_event(fctx, event)),
            on_error: |err| {
                Box::pin(async move {
                    if let poise::FrameworkError::Command { error, ctx, .. } = &err {
                        tracing::error!(command = %ctx.command().qualified_name, error = %error, "command failed");
                    }
                    if let Err(e) = poise::builtins::on_error(err).await {
                        tracing::error!(error = %e, "error handler failed");
                    }
                })
            },
            ..Default::default()
        })
        .setup(move |ctx, _ready, framework| {
            Box::pin(async move {
                let commands = &framework.options().commands;
                match dev_guild {
                    Some(guild) => poise::builtins::register_in_guild(ctx, commands, guild).await?,
                    None => poise::builtins::register_globally(ctx, commands).await?,
                }
                sync::spawn_background(app.clone(), sync_interval);
                sync::spawn_quest_lines(app.clone());
                readycheck::flow::spawn_sweep(ctx.http.clone(), app.clone());
                Ok(app)
            })
        })
        .build();

    let intents = serenity::GatewayIntents::non_privileged();
    let mut client = serenity::ClientBuilder::new(&config.discord_token, intents)
        .framework(framework)
        .await?;

    tokio::select! {
        res = client.start() => res?,
        _ = tokio::signal::ctrl_c() => tracing::info!("shutting down"),
    }
    Ok(())
}
