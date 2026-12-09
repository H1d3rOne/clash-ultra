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
pub(super) static SETTINGS_LOCK: Mutex<()> = Mutex::const_new(());
static SETTINGS_BLOCKED: AtomicBool = AtomicBool::new(false);

const STORE_ERROR: &str = "MCP credential store unavailable";
// Keep secrets out of IVerge, backups, logs, generic IPC and the WebView.
static TOKEN: Mutex<Option<String>> = Mutex::const_new(None);

fn permitted(cfg: &IVerge) -> bool {
    cfg.mcp_enabled == Some(true)
        && matches!(cfg.mcp_permission.as_deref(), None | Some("read-only" | "control"))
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

fn permits_control(cfg: &IVerge) -> bool {
    permitted(cfg) && cfg.mcp_permission.as_deref() == Some("control")
}

pub(super) async fn control_allowed() -> bool {
    let cfg = Config::app_config().await.data_arc();
    permits_control(&cfg) && !SETTINGS_BLOCKED.load(Ordering::Acquire)
}

pub(super) async fn tests_allowed() -> bool {
    let cfg = Config::app_config().await.data_arc();
    permitted(&cfg) && cfg.mcp_allow_tests == Some(true) && !SETTINGS_BLOCKED.load(Ordering::Acquire)
}

#[tauri::command]
pub(crate) async fn set_mcp_tests(allow: bool) -> Result<Status, &'static str> {
    let _change = SETTINGS_LOCK.lock().await;
    if !enabled().await {
        return Err("MCP is disabled");
    }
    let control = control_allowed().await;
    SETTINGS_BLOCKED.store(true, Ordering::Release);
    save_access(true, control, allow).await
}

#[derive(Serialize)]
pub(crate) struct Status {
    enabled: bool,
    control: bool,
    tests: bool,
    endpoint: String,
}

#[tauri::command]
pub(crate) async fn mcp_status() -> Status {
    Status {
        enabled: enabled().await,
        control: control_allowed().await,
        tests: tests_allowed().await,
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
    save_access(enabled, false, false).await
}

#[tauri::command]
pub(crate) async fn set_mcp_control(allow: bool) -> Result<Status, &'static str> {
    let _change = SETTINGS_LOCK.lock().await;
    if !enabled().await {
        return Err("MCP is disabled");
    }
    let tests = tests_allowed().await;
    SETTINGS_BLOCKED.store(true, Ordering::Release);
    save_access(true, allow, tests).await
}

async fn save_access(enabled: bool, control: bool, tests: bool) -> Result<Status, &'static str> {
    if !tests {
        super::scoped::jobs::clear();
    }
    feat::patch_app_config(
        &IVerge {
            mcp_enabled: Some(enabled),
            mcp_allow_tests: Some(tests),
            mcp_permission: Some(if control { "control" } else { "read-only" }.into()),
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
    let _change = SETTINGS_LOCK.lock().await;
    super::scoped::jobs::clear();
    credential(false, true).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_requires_explicit_limited_permission() {
        let cfg = IVerge::default();
        assert!(!permitted(&cfg));
        let cfg = IVerge {
            mcp_enabled: Some(true),
            ..cfg
        };
        assert!(permitted(&cfg));
        assert!(!permits_control(&cfg));
        let control = IVerge {
            mcp_permission: Some("control".into()),
            ..cfg.clone()
        };
        assert!(permits_control(&control));
        assert!(!permits_control(&IVerge {
            mcp_enabled: Some(false),
            ..control.clone()
        }));
        assert!(!permits_control(&IVerge {
            mcp_allow_dangerous: Some(true),
            ..control
        }));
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
