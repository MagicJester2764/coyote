# Coyote — Discord Spam Hunter

## Purpose

Detect and remove cross-channel spammers in Discord servers. Catches compromised user accounts and bot accounts that join (or take over) and blast a link across many channels in seconds.

## Detection Rule

A user is flagged as a spammer when:

- They post a message in **3 or more distinct channels** within a **3-second sliding window** in the same guild.

The window is per-`(guild_id, user_id)` and tracks the most recent message timestamps per channel. Bots are subject to the same rule (compromised webhooks/integrations behave the same way). Guild owners and members with `Administrator` permission are exempt.

## Enforcement Actions (on flag)

Executed in order, best-effort (continue on individual failures, log each):

1. **Purge messages**: delete every message authored by the offender in the guild within the last 24 hours.
   - Iterate text channels the bot can read; use channel message history filtered by author.
   - Use bulk-delete for messages newer than 14 days, single-delete otherwise.
2. **Ban**: ban the user from the guild with reason `coyote: cross-channel spam`, deleting the last 1 day of messages as a backstop (Discord native flag).
3. **Report**: if a log channel is configured for the guild, post an embed describing:
   - Offender (tag, ID, account creation date, join date if known)
   - Trigger window (channels spammed, message count, timespan)
   - Counts of messages deleted per channel
   - Sample of the spam content (first message, truncated)
   - Per-action success/failure
   - Timestamp

## Configuration

Per-guild, stored in SQLite (`coyote.db`):

| Field            | Type    | Notes                                     |
|------------------|---------|-------------------------------------------|
| `guild_id`       | INTEGER | primary key                               |
| `log_channel_id` | INTEGER | nullable; report destination              |
| `enabled`        | BOOLEAN | default true                              |

Bot token loaded from `DISCORD_TOKEN` env var (or `.env` file).

## Slash Commands

- `/coyote set-log-channel <channel>` — set the system log channel (requires Manage Guild).
- `/coyote clear-log-channel` — remove the log channel.
- `/coyote status` — show current config for this guild.
- `/coyote enable` / `/coyote disable` — toggle enforcement.

## Required Discord Permissions / Intents

- Intents: `GUILDS`, `GUILD_MESSAGES`, `MESSAGE_CONTENT`.
- Permissions: `Ban Members`, `Manage Messages`, `Read Message History`, `View Channels`, `Send Messages` (in log channel), `Use Slash Commands`.

## Architecture

```
src/
  main.rs         — tokio runtime, env load, client build, register commands
  config.rs       — sqlx pool, guild config CRUD
  detector.rs     — in-memory sliding-window tracker (DashMap<(GuildId,UserId), VecDeque<Hit>>)
  enforcement.rs  — purge_messages, ban_user, send_report
  commands.rs     — slash command definitions and dispatch
  handler.rs      — serenity EventHandler: on_message, on_interaction, on_ready
  error.rs        — error type
```

### Detector internals

- Per `(guild, user)`: a small ring buffer of `(channel_id, timestamp)` capped at 16 entries.
- On each message: push, evict entries older than 3s, count distinct channels in the remaining set. If `>= 3`, fire enforcement and clear the buffer to prevent duplicate fires.
- Cleared entries (offender already being handled) are guarded by an `in_progress` set so concurrent messages from the same offender don't double-trigger.

### Concurrency

- `DashMap` for the tracker — lock-free per shard.
- Enforcement runs in a spawned task so the message handler returns fast.
- SQLite is wrapped in `sqlx::SqlitePool`.

## Non-Goals (v1)

- No appeals workflow.
- No ML/heuristic content scoring — purely behavioral.
- No cross-guild correlation.
- No metrics export.

## Testing

- Unit tests for `detector` covering: under-threshold, exact threshold, window expiry, single-channel flooding (must NOT fire), admin exemption (caller's responsibility but tested at handler layer with mocked perms).
- Manual integration via a test guild.
