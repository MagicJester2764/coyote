use serenity::all::{
    CommandInteraction, CommandOptionType, CreateCommand, CreateCommandOption,
    CreateInteractionResponse, CreateInteractionResponseMessage, Permissions, ResolvedOption,
    ResolvedValue,
};
use serenity::http::Http;
use serenity::model::id::ChannelId;

use crate::config::ConfigStore;

pub fn definitions() -> Vec<CreateCommand> {
    let set_log = CreateCommand::new("coyote-set-log-channel")
        .description("Set the channel where coyote posts spam-removal reports")
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(
            CreateCommandOption::new(
                CommandOptionType::Channel,
                "channel",
                "Channel for coyote reports",
            )
            .required(true),
        );

    let clear_log = CreateCommand::new("coyote-clear-log-channel")
        .description("Stop posting coyote reports (no log channel)")
        .default_member_permissions(Permissions::MANAGE_GUILD);

    let status = CreateCommand::new("coyote-status")
        .description("Show coyote's configuration for this guild")
        .default_member_permissions(Permissions::MANAGE_GUILD);

    let enable = CreateCommand::new("coyote-enable")
        .description("Enable spam detection in this guild")
        .default_member_permissions(Permissions::MANAGE_GUILD);

    let disable = CreateCommand::new("coyote-disable")
        .description("Disable spam detection in this guild")
        .default_member_permissions(Permissions::MANAGE_GUILD);

    vec![set_log, clear_log, status, enable, disable]
}

pub async fn handle(store: &ConfigStore, interaction: &CommandInteraction) -> String {
    let Some(guild_id) = interaction.guild_id else {
        return "This command must be used in a server.".into();
    };

    match interaction.data.name.as_str() {
        "coyote-set-log-channel" => {
            let channel = interaction
                .data
                .options()
                .into_iter()
                .find_map(|ResolvedOption { name, value, .. }| {
                    if name == "channel" {
                        if let ResolvedValue::Channel(c) = value {
                            return Some(c.id);
                        }
                    }
                    None
                });
            match channel {
                Some(c) => match store.set_log_channel(guild_id, Some(c)).await {
                    Ok(()) => format!("Log channel set to <#{}>.", c),
                    Err(e) => format!("Failed: {}", e),
                },
                None => "Missing channel option.".into(),
            }
        }
        "coyote-clear-log-channel" => match store.set_log_channel(guild_id, None).await {
            Ok(()) => "Log channel cleared.".into(),
            Err(e) => format!("Failed: {}", e),
        },
        "coyote-status" => match store.get(guild_id).await {
            Ok(cfg) => {
                let log = cfg
                    .log_channel_id
                    .map(|c: ChannelId| format!("<#{}>", c))
                    .unwrap_or_else(|| "_unset_".into());
                let state = if cfg.enabled { "enabled" } else { "disabled" };
                format!("coyote: **{}**\nlog channel: {}", state, log)
            }
            Err(e) => format!("Failed: {}", e),
        },
        "coyote-enable" => match store.set_enabled(guild_id, true).await {
            Ok(()) => "coyote enabled.".into(),
            Err(e) => format!("Failed: {}", e),
        },
        "coyote-disable" => match store.set_enabled(guild_id, false).await {
            Ok(()) => "coyote disabled.".into(),
            Err(e) => format!("Failed: {}", e),
        },
        other => format!("Unknown command: {}", other),
    }
}

pub async fn reply(
    http: &Http,
    interaction: &CommandInteraction,
    content: String,
) -> Result<(), serenity::Error> {
    interaction
        .create_response(
            http,
            CreateInteractionResponse::Message(
                CreateInteractionResponseMessage::new()
                    .content(content)
                    .ephemeral(true),
            ),
        )
        .await
}
