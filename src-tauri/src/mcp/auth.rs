use crate::{
    config::{Config, IVerge},
    feat,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use subtle::ConstantTimeEq;
use tauri_plugin_clipboard_manager::ClipboardExt as _;
use tokio::sync::Mutex;

use std::sync::atomic::{AtomicBool, Ordering};

// patch_app_config applies the in-memory draft before saving it. Keep the route
// closed during that window and after a failed save, until settings are saved again.
static SETTINGS_LOCK: Mutex<()> = Mutex::const_new(());
static SETTINGS_BLOCKED: AtomicBool = AtomicBool::new(false);

const STORE_ERROR: &str = "MCP credential store unavailable";
// Keep secrets out of IVerge, backups, logs, generic IPC and the WebView.
static TOKEN: Mutex<Option<String>> = Mutex::const_new(None);

fn permitted(cfg: &IVerge) -> bool {
    cfg.mcp_enabled == Some(true)
        && cfg.mcp_permission.as_deref().unwrap_or("read-only") == "read-only"
        && !cfg.mcp_allow_dangerous.unwrap_or(false)
}

fn generate() -> Result<String, &'static str> {
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| STORE_ERROR)?;
    Ok(URL_SAFE_NO_PAD.encode(random))
}

async fn credential(create: bool, rotate: bool) -> Result<String, &'static str> {
    let mut cache = TOKEN.lock().await;
    if !rotate && let Some(token) = cache.as_ref() {
        return Ok(token.clone());
    }
    let token = tokio::task::spawn_blocking(move || {
        let entry = keyring::Entry::new(
            "app.clash-ultra.desktop.mcp",
            &format!("port-{}", IVerge::get_singleton_port()),
        )
        .map_err(|_| STORE_ERROR)?;
        if !rotate {
            match entry.get_password() {
                Ok(s) if URL_SAFE_NO_PAD.decode(&s).is_ok_and(|v| v.len() == 32) => return Ok(s),
                Err(keyring::Error::NoEntry) if create => (),
                _ => return Err(STORE_ERROR),
            }
        }
        let token = generate()?;
        entry.set_password(&token).map_err(|_| STORE_ERROR)?;
        Ok(token)
    })
    .await
    .map_err(|_| STORE_ERROR)??;
    *cache = Some(token.clone());
    Ok(token)
}

pub(super) async fn enabled() -> bool {
    !SETTINGS_BLOCKED.load(Ordering::Acquire) && permitted(&Config::app_config().await.data_arc())
}

pub(super) async fn matches(candidate: &str) -> bool {
    candidate.len() == 43
        && credential(false, false)
            .await
            .is_ok_and(|s| bool::from(s.as_bytes().ct_eq(candidate.as_bytes())))
}

#[derive(Serialize)]
pub(crate) struct Status {
    enabled: bool,
    endpoint: String,
}

#[tauri::command]
pub(crate) async fn mcp_status() -> Status {
    Status {
        enabled: enabled().await,
        endpoint: format!("http://127.0.0.1:{}/mcp", IVerge::get_singleton_port()),
    }
}

#[tauri::command]
pub(crate) async fn set_mcp_enabled(enabled: bool) -> Result<Status, &'static str> {
    let _change = SETTINGS_LOCK.lock().await;
    SETTINGS_BLOCKED.store(true, Ordering::Release);
    if enabled {
        credential(true, false).await?;
    }
    feat::patch_app_config(
        &IVerge {
            mcp_enabled: Some(enabled),
            mcp_permission: Some("read-only".into()),
            mcp_allow_dangerous: Some(false),
            ..Default::default()
        },
        false,
    )
    .await
    .map_err(|_| "Failed to save MCP settings")?;
    SETTINGS_BLOCKED.store(false, Ordering::Release);
    Ok(mcp_status().await)
}

#[tauri::command]
pub(crate) async fn copy_mcp_token(app: tauri::AppHandle) -> Result<(), &'static str> {
    if !enabled().await {
        return Err("MCP is disabled");
    }
    app.clipboard()
        .write_text(credential(false, false).await?)
        .map_err(|_| "Clipboard unavailable")
}

#[tauri::command]
pub(crate) async fn rotate_mcp_token() -> Result<(), &'static str> {
    if !enabled().await {
        return Err("MCP is disabled");
    }
    credential(false, true).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_is_opt_in_and_read_only() {
        let cfg = IVerge::default();
        assert!(!permitted(&cfg));
        let cfg = IVerge {
            mcp_enabled: Some(true),
            ..cfg
        };
        assert!(permitted(&cfg));
        assert!(!permitted(&IVerge {
            mcp_allow_dangerous: Some(true),
            ..cfg.clone()
        }));
        assert!(!permitted(&IVerge {
            mcp_permission: Some("full".into()),
            ..cfg
        }));
    }
}
