use serenity::model::id::{ChannelId, GuildId};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::str::FromStr;

use crate::error::Result;

#[derive(Debug, Clone)]
pub struct GuildConfig {
    #[allow(dead_code)]
    pub guild_id: GuildId,
    pub log_channel_id: Option<ChannelId>,
    pub enabled: bool,
}

#[derive(Clone)]
pub struct ConfigStore {
    pool: SqlitePool,
}

impl ConfigStore {
    pub async fn connect(database_url: &str) -> Result<Self> {
        let options = SqliteConnectOptions::from_str(database_url)?
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await?;

        sqlx::migrate!("./migrations").run(&pool).await?;

        Ok(Self { pool })
    }

    pub async fn get(&self, guild_id: GuildId) -> Result<GuildConfig> {
        let row = sqlx::query(
            "SELECT guild_id, log_channel_id, enabled FROM guild_config WHERE guild_id = ?",
        )
        .bind(guild_id.get() as i64)
        .fetch_optional(&self.pool)
        .await?;

        Ok(match row {
            Some(r) => GuildConfig {
                guild_id,
                log_channel_id: r
                    .get::<Option<i64>, _>("log_channel_id")
                    .map(|v| ChannelId::new(v as u64)),
                enabled: r.get::<i64, _>("enabled") != 0,
            },
            None => GuildConfig {
                guild_id,
                log_channel_id: None,
                enabled: true,
            },
        })
    }

    pub async fn set_log_channel(
        &self,
        guild_id: GuildId,
        channel_id: Option<ChannelId>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO guild_config (guild_id, log_channel_id, enabled) VALUES (?, ?, 1)
             ON CONFLICT(guild_id) DO UPDATE SET log_channel_id = excluded.log_channel_id",
        )
        .bind(guild_id.get() as i64)
        .bind(channel_id.map(|c| c.get() as i64))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn set_enabled(&self, guild_id: GuildId, enabled: bool) -> Result<()> {
        sqlx::query(
            "INSERT INTO guild_config (guild_id, log_channel_id, enabled) VALUES (?, NULL, ?)
             ON CONFLICT(guild_id) DO UPDATE SET enabled = excluded.enabled",
        )
        .bind(guild_id.get() as i64)
        .bind(if enabled { 1i64 } else { 0i64 })
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
