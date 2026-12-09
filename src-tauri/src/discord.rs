use anyhow::{Context, Result, anyhow};
use reqwest::Client;
use std::time::Duration;

const COLOR_STARTED: u32 = 0x22c55e;
const COLOR_STOPPED: u32 = 0x64748b;
const COLOR_UNLOCKED: u32 = 0xf59e0b;

const ALLOWED_PREFIXES: &[&str] = &[
    "https://discord.com/api/webhooks/",
    "https://discordapp.com/api/webhooks/",
    "https://ptb.discord.com/api/webhooks/",
    "https://canary.discord.com/api/webhooks/",
];

pub fn validate_webhook_url(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if ALLOWED_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
        Ok(trimmed.to_string())
    } else {
        Err(anyhow!(
            "有効な Discord Webhook URL を入力してください (https://discord.com/api/webhooks/...)"
        ))
    }
}

pub fn is_server_ready_log(line: &str) -> bool {
    line.contains("Done (") && line.contains("For help, type \"help\"")
}

async fn send_embed(webhook_url: &str, title: &str, description: &str, color: u32) -> Result<()> {
    let url = validate_webhook_url(webhook_url)?;
    if url.is_empty() {
        return Ok(());
    }

    let client = Client::builder()
        .user_agent("mine-server-craft")
        .timeout(Duration::from_secs(10))
        .build()?;

    let mut embed = serde_json::json!({
        "title": title,
        "color": color
    });
    if !description.is_empty() {
        embed["description"] = serde_json::Value::String(description.to_string());
    }
    let payload = serde_json::json!({
        "embeds": [embed]
    });

    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .context("Discord への送信に失敗しました")?;

    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Discord 通知エラー ({}): {}", code, body));
    }

    Ok(())
}

pub async fn send_test(webhook_url: &str, server_name: &str) -> Result<()> {
    let url = validate_webhook_url(webhook_url)?;
    if url.is_empty() {
        return Err(anyhow!("Discord Webhook URL を入力してください"));
    }
    let name = if server_name.trim().is_empty() {
        "Minecraft Server"
    } else {
        server_name.trim()
    };
    send_embed(&url, name, "通知テスト", COLOR_STARTED).await
}

pub async fn notify_started(
    webhook_url: &str,
    server_name: &str,
    host: &str,
    address: &str,
) -> Result<()> {
    let title = format!("{} が起動しました", server_name);
    let desc = format!("ホスト: {}\nアドレス: `{}`", host, address);
    send_embed(webhook_url, &title, &desc, COLOR_STARTED).await
}

pub async fn notify_stopped(webhook_url: &str, server_name: &str) -> Result<()> {
    let title = format!("{} が停止しました", server_name);
    send_embed(webhook_url, &title, "", COLOR_STOPPED).await
}

pub async fn notify_unlocked(
    webhook_url: &str,
    server_name: &str,
    unlocked_by: &str,
) -> Result<()> {
    let title = format!("{} のロックが解除されました", server_name);
    let desc = format!("実行: {}", unlocked_by);
    send_embed(webhook_url, &title, &desc, COLOR_UNLOCKED).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_discord_webhook_urls() {
        assert_eq!(validate_webhook_url("   ").unwrap(), "");
        assert_eq!(
            validate_webhook_url("  https://discord.com/api/webhooks/123/abc  ").unwrap(),
            "https://discord.com/api/webhooks/123/abc"
        );
        assert!(validate_webhook_url("https://discordapp.com/api/webhooks/123/abc").is_ok());
        assert!(validate_webhook_url("https://example.com/webhooks/123").is_err());
        assert!(validate_webhook_url("http://discord.com/api/webhooks/123/abc").is_err());
    }

    #[test]
    fn detects_minecraft_server_ready_log() {
        assert!(is_server_ready_log(
            "[19:00:00] [Server thread/INFO]: Done (14.231s)! For help, type \"help\""
        ));
        assert!(is_server_ready_log(
            "[19:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Done (8.512s)! For help, type \"help\""
        ));
        assert!(!is_server_ready_log(
            "[19:00:00] [Server thread/INFO]: Preparing spawn area: 80%"
        ));
    }
}
