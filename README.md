# coyote

A Discord bot that hunts cross-channel spammers.

Compromised accounts and join-and-blast bots typically post the same link across many channels within seconds. Coyote watches for that pattern: any user who posts in **3 or more distinct channels within 3 seconds** gets flagged, has their last 24 hours of messages purged from the guild, gets banned, and a report is posted to a configured log channel.

Guild owners and members with `Administrator` are exempt.

---

## For Discord server admins

This section is for people running a Discord server who want to add coyote.

### 1. Invite the bot

You need an OAuth2 invite URL from the bot's owner. The URL must request:

- **Scopes:** `bot`, `applications.commands`
- **Permissions:** `Ban Members`, `Manage Messages`, `Read Message History`, `View Channels`, `Send Messages`, `Use Application Commands`

When you open the URL, pick your server and click **Authorize**. Coyote will appear in the member list immediately. There is nothing else to install — no extra setup, no agent, no script.

### 2. Set the log channel

Pick (or create) a channel only your moderation team can read — coyote will post a report there every time it bans someone. Then run:

```
/coyote-set-log-channel channel:#mod-log
```

Coyote replies privately to confirm. If you skip this step, coyote still detects and bans spammers — you just won't see reports.

### 3. Verify

```
/coyote-status
```

Should reply with `coyote: enabled` and the log channel you set.

### Commands

All `/coyote-*` commands are gated on the **Manage Server** permission. Discord enforces this — coyote does not need to check.

| Command | What it does |
|---|---|
| `/coyote-status` | Show the current enabled state and log channel |
| `/coyote-set-log-channel channel:<#chan>` | Route reports to a channel |
| `/coyote-clear-log-channel` | Stop posting reports (detection still runs) |
| `/coyote-disable` | Pause detection in this guild |
| `/coyote-enable` | Resume detection |

### How detection works

Coyote keeps a tiny per-user, per-guild sliding window of recent messages (just channel IDs and timestamps — no message content is stored long-term). The instant a user crosses the threshold of **3 distinct channels in 3 seconds**, three things happen:

1. **Purge** — coyote pages through every text channel it can read, deletes any message by that user from the last 24 hours. Bulk-delete is used for messages newer than 14 days; older messages are deleted one-by-one (Discord limitation, not ours).
2. **Ban** — the user is banned with reason `coyote: cross-channel spam`. Discord's "delete last 1 day of messages" flag is set as a backstop in case the purge missed anything.
3. **Report** — if a log channel is configured, an embed is posted listing the offender, account age, the trigger window (channels, message count, span), per-channel deletion counts, and a sample of the spam.

If any step partially fails (e.g. coyote lacks `View Channel` in one place), the rest still runs and the report calls out the failure.

### Tuning

There is intentionally nothing to tune. The 3-channels-in-3-seconds rule is conservative enough that normal users almost never trip it, and aggressive enough to catch the spam pattern the bot was built for. If you have a legitimate use case that gets caught (e.g. an announcement bot syndicating to many channels), give that bot **Administrator** in your server — coyote skips admins.

### What coyote does **not** do

- It does not scan message content. There is no link blocklist, no ML, no profanity filter.
- It does not correlate across servers. Each guild is independent.
- It does not warn or timeout — first offense is a ban. The pattern it watches for is virtually never a false positive.
- It does not handle appeals. If someone is banned wrongly, unban them through Discord's normal server settings.

---

## For sysadmins (running the bot)

This section is for the person hosting coyote. End-server-admins do not need any of this.

### Prerequisites

- A machine with Docker (or Podman) installed.
- A Discord bot token. Create one at https://discord.com/developers/applications → **New Application** → **Bot** → **Reset Token**. On the same page, enable the **MESSAGE CONTENT INTENT** toggle (privileged) — without it, the bot will connect but every message event will arrive empty and detection will silently fail.

### Deploy via docker compose (recommended)

On the server:

```sh
mkdir coyote && cd coyote
curl -O https://raw.githubusercontent.com/MagicJester2764/coyote/main/docker-compose.yml
echo "DISCORD_TOKEN=your-bot-token-here" > .env
docker compose up -d
```

Logs:

```sh
docker compose logs -f
```

Update to the latest image:

```sh
docker compose pull && docker compose up -d
```

The container persists its SQLite database in the `coyote-data` named volume. Per-guild config (which log channel is set, whether detection is enabled) survives restarts and upgrades.

### Deploy as a standalone binary

If you cannot run Docker, build a fully static binary:

```sh
rustup target add x86_64-unknown-linux-musl
sudo dnf install musl-gcc            # Fedora/RHEL
# or: sudo apt install musl-tools    # Debian/Ubuntu
cargo build --release --target x86_64-unknown-linux-musl
```

Copy `target/x86_64-unknown-linux-musl/release/coyote` to the server. The SQL migrations are embedded in the binary at compile time — you only need to ship the one file.

Run it:

```sh
DISCORD_TOKEN=your-token \
DATABASE_URL=sqlite:///var/lib/coyote/coyote.db \
RUST_LOG=coyote=info,serenity=warn \
/usr/local/bin/coyote
```

A minimal systemd unit:

```ini
[Unit]
Description=coyote Discord spam hunter
After=network-online.target

[Service]
User=coyote
EnvironmentFile=/etc/coyote/env
ExecStart=/usr/local/bin/coyote
Restart=on-failure
RestartSec=5s

[Install]
WantedBy=multi-user.target
```

With `/etc/coyote/env` containing the `DISCORD_TOKEN=...` etc. lines.

### Inviting the bot to a server

OAuth2 URL template (replace `<CLIENT_ID>`):

```
https://discord.com/api/oauth2/authorize
  ?client_id=<CLIENT_ID>
  &scope=bot+applications.commands
  &permissions=274877974020
```

That permissions integer corresponds to: View Channels + Send Messages + Manage Messages + Read Message History + Ban Members + Use Application Commands.

Hand this URL to server admins. Each server they invite the bot to becomes independently configurable via the slash commands.

### Configuration

| Env var | Default | Purpose |
|---|---|---|
| `DISCORD_TOKEN` | _required_ | Bot token from the Discord Developer Portal |
| `DATABASE_URL` | `sqlite://coyote.db` (binary), `sqlite:///data/coyote.db` (container) | Where per-guild config lives |
| `RUST_LOG` | `coyote=info,serenity=warn` | `tracing` filter |

### Troubleshooting

| Symptom | Likely cause |
|---|---|
| Bot connects but never reacts to messages | `MESSAGE CONTENT INTENT` is not enabled in the Developer Portal |
| Slash commands don't show up | Global command propagation can take up to an hour after first registration; refresh Discord |
| `coyote: cross-channel spam` ban appears but no log message | Log channel not configured (`/coyote-set-log-channel`), or the bot lacks `Send Messages` in it |
| Partial purge ("⚠️ partial" in report) | Bot lacks `View Channel` / `Read Message History` / `Manage Messages` in one or more channels |
| Owner or admin got flagged | Should be impossible — file a bug |

---

## Development

```sh
cargo test       # detector tests
cargo build --release
cargo run        # picks up .env via dotenvy
```

The spec lives in [`SPEC.md`](SPEC.md). Architecture, intents, schema, and non-goals are documented there.
