//! Readycheck Discord bot entry point.

mod alts;
mod app;
mod commands;
mod config;
mod goals;
mod health;
mod readycheck;
mod sync;
mod text;

use std::sync::Arc;
use std::time::Duration;

use poise::serenity_prelude as serenity;
use readycheck_storage::Store;
use readycheck_wowapi::blizzard::{BlizzardClient, BlizzardCredentials};
use readycheck_wowapi::raiderio::RaiderIoClient;
use tokio::sync::{Mutex, Notify, RwLock};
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
        allowed_guilds: config.allowed_guild_ids,
        manual_sync: Mutex::new(()),
        refresh: Mutex::new(()),
        timezone: config.timezone,
        season: RwLock::new(None),
        quest_lines: RwLock::new(None),
        realms: RwLock::new(std::sync::Arc::new(Vec::new())),
        gateway_connected: std::sync::atomic::AtomicBool::new(false),
    });
    if let Some(addr) = config.health_addr {
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = health::serve(addr, app).await {
                tracing::error!(error = %e, %addr, "health endpoint failed");
            }
        });
    }

    let sync_interval = Duration::from_secs(config.sync_interval_minutes.max(5) * 60);
    let dev_guild = config.dev_guild_id.map(serenity::GuildId::new);

    let setup_failed = Arc::new(Notify::new());
    let notify_failed = setup_failed.clone();

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: commands::all(),
            command_check: Some(|ctx| Box::pin(commands::check_guild(ctx))),
            event_handler: |fctx, event| {
                Box::pin(async move {
                    health::on_event(fctx.user_data, event);
                    readycheck::interactions::on_event(fctx, event).await
                })
            },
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
                let registered = match dev_guild {
                    Some(guild) => poise::builtins::register_in_guild(ctx, commands, guild).await,
                    None => poise::builtins::register_globally(ctx, commands).await,
                };
                if let Err(e) = registered {
                    // poise would keep running without ever handling an event.
                    tracing::error!(error = %e, "registering commands failed");
                    notify_failed.notify_one();
                    return Err(e.into());
                }
                sync::spawn_background(app.clone(), sync_interval);
                sync::spawn_daily_data(app.clone());
                readycheck::flow::spawn_sweep(ctx.http.clone(), app.clone());
                Ok(app)
            })
        })
        .build();

    let intents = serenity::GatewayIntents::non_privileged();
    let mut client = serenity::ClientBuilder::new(&config.discord_token, intents)
        .framework(framework)
        .await?;

    let shard_manager = client.shard_manager.clone();
    tokio::select! {
        res = client.start() => res?,
        () = setup_failed.notified() => {
            shard_manager.shutdown_all().await;
            // Exit with an error so Kubernetes restarts the pod (with back-off).
            anyhow::bail!("startup failed: could not register the commands");
        }
        () = shutdown_signal() => {
            tracing::info!("shutting down");
            // Close the gateway connection cleanly so Discord marks the bot offline at once.
            shard_manager.shutdown_all().await;
        }
    }
    Ok(())
}

/// Ctrl-C locally, SIGTERM from Kubernetes.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot listen for SIGTERM");
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
