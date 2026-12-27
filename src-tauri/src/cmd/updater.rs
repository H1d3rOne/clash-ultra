use serde::Serialize;
use tauri::Manager as _;
use tauri_plugin_updater::UpdaterExt as _;

use crate::core::updater::{
    UPDATE_CHECK_TIMEOUT, accelerate_update, accelerated_endpoints, build_update_checker, normalize_update_accel_prefix,
};
use clash_ultra_logging::{Type, logging};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckMetadata {
    pub rid: u32,
    pub current_version: String,
    pub version: String,
    pub date: Option<String>,
    pub body: Option<String>,
    pub raw_json: serde_json::Value,
}

/// 检查更新，支持加速前缀改写更新清单与安装包下载地址。
/// 返回结构与 `@tauri-apps/plugin-updater` 的 `check()` 一致，
/// 前端可直接 `new Update(metadata)` 复用其下载与安装流程。
#[tauri::command]
pub async fn check_update_with_options(
    app_handle: tauri::AppHandle,
    webview: tauri::Webview,
    proxy: Option<String>,
    accel_prefix: Option<String>,
) -> Result<Option<UpdateCheckMetadata>, String> {
    let prefix = normalize_update_accel_prefix(accel_prefix.as_deref());

    let updater = if let Some(ref prefix) = prefix {
        let endpoints = accelerated_endpoints(&app_handle, prefix);
        if endpoints.is_empty() {
            return Err("default update endpoint is not configured".into());
        }
        webview
            .updater_builder()
            .timeout(UPDATE_CHECK_TIMEOUT)
            .endpoints(endpoints)
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?
    } else if let Some(proxy) = proxy.filter(|p| !p.trim().is_empty()) {
        let url = reqwest::Url::parse(&proxy).map_err(|e| e.to_string())?;
        webview
            .updater_builder()
            .timeout(UPDATE_CHECK_TIMEOUT)
            .proxy(url)
            .build()
            .map_err(|e| e.to_string())?
    } else {
        build_update_checker(&app_handle, true, None)
            .await
            .map_err(|e| e.to_string())?
    };

    let (mut update, used_accel) = match updater.check().await {
        Ok(Some(update)) => (update, prefix.is_some()),
        Ok(None) => return Ok(None),
        Err(e) if prefix.is_some() => {
            logging!(
                warn,
                Type::System,
                "Accelerated update check failed: {e}, falling back to default endpoint"
            );
            let fallback = webview
                .updater_builder()
                .timeout(UPDATE_CHECK_TIMEOUT)
                .build()
                .map_err(|e| e.to_string())?;
            match fallback.check().await {
                Ok(Some(update)) => (update, false),
                Ok(None) => return Ok(None),
                Err(e2) => {
                    return Err(format!("加速前缀请求失败（{e}），默认端点也失败（{e2}）"));
                }
            }
        }
        Err(e) => return Err(e.to_string()),
    };

    accelerate_update(&mut update, if used_accel { prefix.as_deref() } else { None });

    let current_version = update.current_version.clone();
    let version = update.version.clone();
    let date = update.date.map(|d| d.to_string());
    let body = update.body.clone();
    let raw_json = update.raw_json.clone();
    let rid = webview.resources_table().add(update);

    Ok(Some(UpdateCheckMetadata {
        rid,
        current_version,
        version,
        date,
        body,
        raw_json,
    }))
}
