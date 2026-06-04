use serenity::all::{CreateEmbed, CreateEmbedFooter, CreateMessage, Timestamp};
use serenity::http::Http;
use serenity::model::channel::{ChannelType, GuildChannel};
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use serenity::model::user::User;
use std::sync::Arc;
use tracing::{info, warn};

use crate::config::GuildConfig;
use crate::detector::SpamWindow;

const PURGE_WINDOW_HOURS: i64 = 24;
const BULK_DELETE_AGE_LIMIT_DAYS: i64 = 14;
const MESSAGE_HISTORY_PAGE: u8 = 100;
const SAMPLE_LEN: usize = 280;

#[derive(Debug, Default)]
pub struct PurgeReport {
    pub per_channel: Vec<(ChannelId, String, usize)>,
    pub sample: Option<String>,
}

impl PurgeReport {
    pub fn total(&self) -> usize {
        self.per_channel.iter().map(|(_, _, n)| n).sum()
    }
}

pub struct EnforcementOutcome {
    pub purge: PurgeReport,
    pub purge_error: Option<String>,
    pub banned: bool,
    pub ban_error: Option<String>,
}

pub async fn run(
    http: Arc<Http>,
    guild_id: GuildId,
    offender: UserId,
    window: SpamWindow,
    config: GuildConfig,
) -> EnforcementOutcome {
    let purge_result = purge_messages(http.clone(), guild_id, offender).await;
    let (purge, purge_error) = match purge_result {
        Ok(report) => (report, None),
        Err(err) => {
            warn!(?err, "purge failed");
            (PurgeReport::default(), Some(err.to_string()))
        }
    };

    let ban_error = match ban_user(http.clone(), guild_id, offender).await {
        Ok(()) => None,
        Err(err) => {
            warn!(?err, "ban failed");
            Some(err.to_string())
        }
    };

    let outcome = EnforcementOutcome {
        purge,
        purge_error,
        banned: ban_error.is_none(),
        ban_error,
    };

    if let Some(log_channel) = config.log_channel_id {
        if let Err(err) =
            send_report(http, log_channel, guild_id, offender, &window, &outcome).await
        {
            warn!(?err, "failed to send report to log channel");
        }
    }

    outcome
}

async fn purge_messages(
    http: Arc<Http>,
    guild_id: GuildId,
    offender: UserId,
) -> Result<PurgeReport, serenity::Error> {
    let channels = http.get_channels(guild_id).await?;
    let now_unix = serenity::all::Timestamp::now().unix_timestamp();
    let cutoff = now_unix - PURGE_WINDOW_HOURS * 3600;
    let bulk_cutoff = now_unix - BULK_DELETE_AGE_LIMIT_DAYS * 24 * 3600;

    let mut report = PurgeReport::default();

    for channel in channels {
        if !is_text_like(&channel) {
            continue;
        }

        let mut deleted_here = 0usize;
        let mut before: Option<MessageId> = None;

        'page: loop {
            let builder = serenity::builder::GetMessages::new().limit(MESSAGE_HISTORY_PAGE);
            let builder = match before {
                Some(b) => builder.before(b),
                None => builder,
            };
            let messages = match channel.id.messages(http.as_ref(), builder).await {
                Ok(m) => m,
                Err(err) => {
                    warn!(?err, channel = %channel.id, "failed to fetch messages");
                    break 'page;
                }
            };

            if messages.is_empty() {
                break;
            }

            let oldest = messages.last().map(|m| m.id);
            let mut bulk: Vec<MessageId> = Vec::new();
            let mut singles: Vec<MessageId> = Vec::new();

            for msg in &messages {
                let ts = msg.timestamp.unix_timestamp();
                if msg.author.id != offender {
                    continue;
                }
                if ts < cutoff {
                    continue;
                }
                if report.sample.is_none() && !msg.content.is_empty() {
                    report.sample = Some(truncate(&msg.content, SAMPLE_LEN));
                }
                if ts >= bulk_cutoff {
                    bulk.push(msg.id);
                } else {
                    singles.push(msg.id);
                }
            }

            if bulk.len() >= 2 {
                if let Err(err) = channel.id.delete_messages(http.as_ref(), &bulk).await {
                    warn!(?err, channel = %channel.id, "bulk delete failed");
                } else {
                    deleted_here += bulk.len();
                }
            } else if let Some(id) = bulk.first() {
                if let Err(err) = channel.id.delete_message(http.as_ref(), *id).await {
                    warn!(?err, channel = %channel.id, "single delete failed");
                } else {
                    deleted_here += 1;
                }
            }

            for id in singles {
                if let Err(err) = channel.id.delete_message(http.as_ref(), id).await {
                    warn!(?err, channel = %channel.id, "single delete failed");
                } else {
                    deleted_here += 1;
                }
            }

            let crossed_cutoff = messages
                .last()
                .map(|m| m.timestamp.unix_timestamp() < cutoff)
                .unwrap_or(true);
            if crossed_cutoff || messages.len() < MESSAGE_HISTORY_PAGE as usize {
                break;
            }
            before = oldest;
        }

        if deleted_here > 0 {
            report.per_channel.push((channel.id, channel.name.clone(), deleted_here));
        }
    }

    info!(total = report.total(), "purge complete");
    Ok(report)
}

fn is_text_like(channel: &GuildChannel) -> bool {
    matches!(
        channel.kind,
        ChannelType::Text | ChannelType::News | ChannelType::PublicThread | ChannelType::PrivateThread | ChannelType::NewsThread
    )
}

async fn ban_user(
    http: Arc<Http>,
    guild_id: GuildId,
    offender: UserId,
) -> Result<(), serenity::Error> {
    guild_id
        .ban_with_reason(http.as_ref(), offender, 1, "coyote: cross-channel spam")
        .await
}

async fn send_report(
    http: Arc<Http>,
    log_channel: ChannelId,
    guild_id: GuildId,
    offender: UserId,
    window: &SpamWindow,
    outcome: &EnforcementOutcome,
) -> Result<(), serenity::Error> {
    let user: Option<User> = http.get_user(offender).await.ok();

    let user_line = match &user {
        Some(u) => format!("**{}** (`{}`)", u.tag(), u.id),
        None => format!("`{}`", offender),
    };
    let account_created = user
        .as_ref()
        .map(|u| format!("<t:{}:R>", u.created_at().unix_timestamp()))
        .unwrap_or_else(|| "unknown".to_string());

    let channels_field = if outcome.purge.per_channel.is_empty() {
        "_none_".to_string()
    } else {
        outcome
            .purge
            .per_channel
            .iter()
            .map(|(id, name, n)| format!("• <#{}> `{}` — {} deleted", id, name, n))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let ban_line = if outcome.banned {
        "✅ banned".to_string()
    } else {
        format!("❌ ban failed: {}", outcome.ban_error.as_deref().unwrap_or("unknown"))
    };
    let purge_line = match &outcome.purge_error {
        Some(err) => format!("⚠️ partial — {}", err),
        None => format!("✅ {} messages deleted", outcome.purge.total()),
    };

    let sample = outcome
        .purge
        .sample
        .clone()
        .unwrap_or_else(|| "_no text captured_".into());

    let trigger_channels = window
        .channels
        .iter()
        .map(|c| format!("<#{}>", c))
        .collect::<Vec<_>>()
        .join(" ");
    let span_secs = window.span_ms as f64 / 1000.0;
    let trigger_field = format!(
        "{} messages across {} channels in {:.2}s\n{}",
        window.message_count,
        window.channels.len(),
        span_secs,
        trigger_channels,
    );

    let embed = CreateEmbed::new()
        .title("🐺 coyote: spammer removed")
        .colour(0xE03131)
        .description("Cross-channel spam detected in this guild.")
        .field("Offender", user_line, false)
        .field("Account created", account_created, true)
        .field("Guild", format!("`{}`", guild_id), true)
        .field("Trigger window", trigger_field, false)
        .field("Purge", purge_line, false)
        .field("Ban", ban_line, false)
        .field("Channels purged", channels_field, false)
        .field("Sample", format!("```\n{}\n```", sample), false)
        .footer(CreateEmbedFooter::new("coyote"))
        .timestamp(Timestamp::now());

    log_channel
        .send_message(http.as_ref(), CreateMessage::new().embed(embed))
        .await?;
    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}
