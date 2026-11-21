//! `hindsight-daemon login`: device-code flow against the Hindsight server.

use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use hindsight_core::api::{
    DeviceCodeRequest, DeviceCodeResponse, DeviceErrorBody, DeviceTokenError, DeviceTokenRequest,
    DeviceTokenResponse,
};

use crate::config::{Config, Device};

pub async fn login(
    cfg: &Config,
    server_override: Option<String>,
    open_browser: bool,
) -> Result<()> {
    let server = server_override
        .map(|s| s.trim_end_matches('/').to_string())
        .unwrap_or_else(|| cfg.server_url.clone());
    let client = crate::sync::client()?;

    let code: DeviceCodeResponse = client
        .post(format!("{server}/device/code"))
        .json(&DeviceCodeRequest {
            device_name: hostname(),
            platform: std::env::consts::OS.to_string(),
        })
        .send()
        .await
        .with_context(|| format!("contacting {server}"))?
        .error_for_status()
        .context("server refused the device-code request")?
        .json()
        .await?;

    println!(
        "To link this device, open:\n\n    {}\n",
        code.verification_uri
    );
    println!("and enter the code:  {}\n", code.user_code);
    // Best effort: pre-filled link in the default browser.
    if open_browser && open::that(&code.verification_uri_complete).is_err() {
        println!("(could not open a browser automatically)");
    }
    println!("Waiting for approval...");

    let deadline = Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = Duration::from_secs(code.interval.max(1));
    loop {
        if Instant::now() >= deadline {
            bail!("the code expired before it was approved; run `login` again");
        }
        tokio::time::sleep(interval).await;

        let resp = client
            .post(format!("{server}/device/token"))
            .json(&DeviceTokenRequest {
                device_code: code.device_code.clone(),
            })
            .send()
            .await
            .context("polling for approval")?;

        if resp.status().is_success() {
            let tok: DeviceTokenResponse = resp.json().await?;
            Device {
                server_url: server,
                api_key: tok.api_key,
                device_id: tok.device_id,
                username: tok.username.clone(),
                slack_id: tok.slack_id.clone(),
            }
            .save(cfg)?;
            println!(
                "Logged in as {}. Syncing starts with `hindsight-daemon run`.",
                tok.username
            );
            return Ok(());
        }

        match resp.json::<DeviceErrorBody>().await.map(|b| b.error) {
            Ok(DeviceTokenError::AuthorizationPending) => {}
            Ok(DeviceTokenError::SlowDown) => interval += Duration::from_secs(5),
            Ok(DeviceTokenError::ExpiredToken) => bail!("the code expired; run `login` again"),
            Ok(DeviceTokenError::AccessDenied) => bail!("login was denied"),
            Err(e) => bail!("unexpected response from server: {e}"),
        }
    }
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::env::var("HOST"))
        .unwrap_or_else(|_| "unknown-device".to_string())
}
