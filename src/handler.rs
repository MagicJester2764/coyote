use serenity::all::{Interaction, Permissions};
use serenity::async_trait;
use serenity::client::{Context, EventHandler};
use serenity::model::channel::Message;
use serenity::model::gateway::Ready;
use tracing::{error, info, warn};

use crate::commands;
use crate::config::ConfigStore;
use crate::detector::Detector;
use crate::enforcement;

pub struct Handler {
    pub store: ConfigStore,
    pub detector: Detector,
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        info!(user = %ready.user.tag(), guilds = ready.guilds.len(), "coyote ready");
        let defs = commands::definitions();
        match serenity::all::Command::set_global_commands(&ctx.http, defs).await {
            Ok(cmds) => info!(count = cmds.len(), "registered global commands"),
            Err(err) => error!(?err, "failed to register commands"),
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        if let Interaction::Command(cmd) = interaction {
            let content = commands::handle(&self.store, &cmd).await;
            if let Err(err) = commands::reply(&ctx.http, &cmd, content).await {
                warn!(?err, "failed to reply to interaction");
            }
        }
    }

    async fn message(&self, ctx: Context, msg: Message) {
        let Some(guild_id) = msg.guild_id else { return };
        if msg.author.id == ctx.cache.current_user().id {
            return;
        }

        let cfg = match self.store.get(guild_id).await {
            Ok(c) => c,
            Err(err) => {
                warn!(?err, "failed to load guild config");
                return;
            }
        };
        if !cfg.enabled {
            return;
        }

        if let Some(guild) = ctx.cache.guild(guild_id) {
            if guild.owner_id == msg.author.id {
                return;
            }
        }
        if let Some(perms) = msg.member.as_ref().and_then(|m| m.permissions) {
            if perms.contains(Permissions::ADMINISTRATOR) {
                return;
            }
        }

        let Some(window) = self.detector.record(guild_id, msg.author.id, msg.channel_id) else {
            return;
        };

        info!(
            guild = %guild_id,
            user = %msg.author.id,
            channels = window.channels.len(),
            messages = window.message_count,
            span_ms = window.span_ms,
            "spam threshold crossed — running enforcement"
        );

        let http = ctx.http.clone();
        let detector = self.detector.clone();
        let offender = msg.author.id;
        tokio::spawn(async move {
            let outcome = enforcement::run(http, guild_id, offender, window, cfg).await;
            info!(
                guild = %guild_id,
                user = %offender,
                banned = outcome.banned,
                deleted = outcome.purge.total(),
                "enforcement complete"
            );
            detector.release(guild_id, offender);
        });
    }
}
