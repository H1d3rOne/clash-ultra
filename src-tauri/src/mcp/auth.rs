use super::credential::{Action, NativeToken};
use crate::config::{Config, IVerge};
use serde::Serialize;
use std::sync::LazyLock;
use tauri_plugin_clipboard_manager::ClipboardExt as _;
use tokio::sync::Mutex;

use std::sync::atomic::{AtomicBool, Ordering};

// The in-memory grant changes before it reaches disk. Keep the route
// closed during that window and after a failed save, until settings are saved again.
pub(super) static SETTINGS_LOCK: Mutex<()> = Mutex::const_new(());
static SETTINGS_BLOCKED: AtomicBool = AtomicBool::new(false);

static TOKEN: LazyLock<NativeToken> = LazyLock::new(|| {
    NativeToken::new(
        "app.clash-ultra.desktop.mcp",
        format!("port-{}", IVerge::get_singleton_port()),
    )
});

fn permitted(cfg: &IVerge) -> bool {
    cfg.mcp_enabled == Some(true)
        && matches!(cfg.mcp_permission.as_deref(), None | Some("read-only" | "control"))
        && !cfg.mcp_allow_dangerous.unwrap_or(false)
}

pub(super) async fn enabled() -> bool {
    !SETTINGS_BLOCKED.load(Ordering::Acquire) && permitted(&Config::app_config().await.data_arc())
}

pub(super) async fn matches(candidate: &str) -> bool {
    TOKEN.matches(candidate).await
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
        TOKEN.get(Action::ReadOrCreate).await?;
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
    let config = Config::app_config().await;
    config
        .with_clean_data_modify(|mut cfg| async move {
            update_access(&mut cfg, enabled, control, tests);
            Ok((cfg, ()))
        })
        .await
        .map_err(|_| "Settings changed concurrently; retry the MCP settings update")?;
    config
        .data_arc()
        .save_file()
        .await
        .map_err(|_| "Failed to save MCP settings")?;
    SETTINGS_BLOCKED.store(false, Ordering::Release);
    Ok(mcp_status().await)
}

fn update_access(cfg: &mut IVerge, enabled: bool, control: bool, tests: bool) {
    cfg.mcp_enabled = Some(enabled);
    cfg.mcp_permission = Some(if enabled && control { "control" } else { "read-only" }.into());
    cfg.mcp_allow_tests = Some(enabled && tests);
    cfg.mcp_allow_dangerous = Some(false);
}

#[tauri::command]
pub(crate) async fn copy_mcp_token(app: tauri::AppHandle) -> Result<(), &'static str> {
    let _change = SETTINGS_LOCK.lock().await;
    if !enabled().await {
        return Err("MCP is disabled");
    }
    app.clipboard()
        .write_text(TOKEN.get(Action::Read).await?)
        .map_err(|_| "Clipboard unavailable")
}

#[tauri::command]
pub(crate) async fn rotate_mcp_token() -> Result<(), &'static str> {
    let _change = SETTINGS_LOCK.lock().await;
    if !enabled().await {
        return Err("MCP is disabled");
    }
    super::scoped::jobs::clear();
    TOKEN.get(Action::Rotate).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_general_patch_cannot_restore_revoked_grants() {
        let stale = IVerge {
            mcp_enabled: Some(true),
            mcp_permission: Some("control".into()),
            mcp_allow_tests: Some(true),
            mcp_allow_dangerous: Some(true),
            language: Some("zh".into()),
            ..Default::default()
        };
        for enabled in [false, true] {
            let mut cfg = IVerge::default();
            update_access(&mut cfg, true, true, true);
            assert!(permits_control(&cfg));
            assert_eq!(cfg.mcp_allow_tests, Some(true));
            update_access(&mut cfg, enabled, false, false);
            cfg.patch_config(&stale);
            assert_eq!(cfg.language.as_deref(), Some("zh"));
            assert_eq!(cfg.mcp_enabled, Some(enabled));
            assert_eq!(cfg.mcp_permission.as_deref(), Some("read-only"));
            assert_eq!(cfg.mcp_allow_tests, Some(false));
            assert_eq!(cfg.mcp_allow_dangerous, Some(false));
        }
    }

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
