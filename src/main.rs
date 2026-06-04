mod commands;
mod config;
mod detector;
mod enforcement;
mod error;
mod handler;

use anyhow::Context as _;
use serenity::all::GatewayIntents;
use serenity::Client;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("coyote=info,serenity=warn")))
        .init();

    let token = std::env::var("DISCORD_TOKEN").context("DISCORD_TOKEN env var is required")?;
    let database_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://coyote.db".to_string());

    info!(%database_url, "starting coyote");

    let store = config::ConfigStore::connect(&database_url).await?;
    let detector = detector::Detector::new();

    let intents = GatewayIntents::GUILDS | GatewayIntents::GUILD_MESSAGES | GatewayIntents::MESSAGE_CONTENT;

    let handler = handler::Handler { store, detector };

    let mut client = Client::builder(&token, intents)
        .event_handler(handler)
        .await
        .context("failed to build serenity client")?;

    tokio::select! {
        res = client.start() => res.context("client exited")?,
        _ = tokio::signal::ctrl_c() => {
            info!("received ctrl-c, shutting down");
            client.shard_manager.shutdown_all().await;
        }
    }

    Ok(())
}
