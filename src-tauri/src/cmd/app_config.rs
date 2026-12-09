use super::CmdResult;
use crate::{cmd::StringifyErr as _, config::IVerge, feat};
use clash_ultra_draft::SharedDraft;

/// 获取 Clash Ultra 应用配置
#[tauri::command]
pub async fn get_ultra_config() -> CmdResult<SharedDraft<IVerge>> {
    feat::fetch_app_config().await.stringify_err()
}

/// 修改 Clash Ultra 应用配置
#[tauri::command]
pub async fn patch_ultra_config(payload: IVerge) -> CmdResult {
    feat::patch_app_config(&payload, false).await.stringify_err()
}

/// Presentation only; desktop UI and MCP update a single scoped preference.
#[tauri::command]
pub async fn save_node_sort_preference(
    profile_uid: std::string::String,
    port_id: Option<std::string::String>,
    group: std::string::String,
    sort_by: std::string::String,
) -> CmdResult {
    crate::config::node_sort::save(&profile_uid, port_id.as_deref(), &group, &sort_by)
        .await
        .map_err(Into::into)
}
