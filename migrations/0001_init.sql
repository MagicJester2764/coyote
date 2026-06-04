CREATE TABLE IF NOT EXISTS guild_config (
    guild_id       INTEGER PRIMARY KEY NOT NULL,
    log_channel_id INTEGER,
    enabled        INTEGER NOT NULL DEFAULT 1
);
