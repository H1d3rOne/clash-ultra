use super::{CmdResult, StringifyErr as _};
use crate::utils::{
    dirs,
    network::{NetworkManager, ProxyType},
};
use serde::Serialize;
use serde_yaml_ng::Value;
use std::string::String as StdString;
use std::time::UNIX_EPOCH;
use tokio::{fs, io::AsyncWriteExt as _};

const BUILTIN_RULESET_BASE_URL: &str = "https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release";
const BUILTIN_RULESET_DIR: &str = "ruleset/builtin/loyalsoldier";

#[derive(Debug, Clone, Copy)]
struct BuiltinRuleSetDefinition {
    name: &'static str,
    target: &'static str,
    remote_file: &'static str,
    local_file: &'static str,
}

const BUILTIN_RULESETS: &[BuiltinRuleSetDefinition] = &[
    BuiltinRuleSetDefinition {
        name: "Reject",
        target: "全球拦截",
        remote_file: "reject.txt",
        local_file: "reject.yaml",
    },
    BuiltinRuleSetDefinition {
        name: "Direct",
        target: "全球直连",
        remote_file: "direct.txt",
        local_file: "direct.yaml",
    },
    BuiltinRuleSetDefinition {
        name: "Proxy",
        target: "节点选择",
        remote_file: "proxy.txt",
        local_file: "proxy.yaml",
    },
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinRuleSetStatus {
    name: StdString,
    target: StdString,
    file: StdString,
    url: StdString,
    path: StdString,
    exists: bool,
    rule_count: usize,
    updated_at: Option<u128>,
    error: Option<StdString>,
}

fn builtin_ruleset_url(definition: BuiltinRuleSetDefinition) -> StdString {
    format!("{BUILTIN_RULESET_BASE_URL}/{}", definition.remote_file)
}

fn builtin_ruleset_path(definition: BuiltinRuleSetDefinition) -> CmdResult<std::path::PathBuf> {
    Ok(dirs::app_home_dir()
        .stringify_err()?
        .join(BUILTIN_RULESET_DIR)
        .join(definition.local_file))
}

fn selected_builtin_rulesets(names: Option<Vec<StdString>>) -> CmdResult<Vec<BuiltinRuleSetDefinition>> {
    let Some(names) = names else {
        return Ok(BUILTIN_RULESETS.to_vec());
    };

    let mut selected = Vec::new();
    for name in names {
        let Some(definition) = BUILTIN_RULESETS
            .iter()
            .copied()
            .find(|definition| definition.name.eq_ignore_ascii_case(name.trim()))
        else {
            return Err(format!("Unknown builtin ruleset: {name}").into());
        };

        if !selected
            .iter()
            .any(|item: &BuiltinRuleSetDefinition| item.name == definition.name)
        {
            selected.push(definition);
        }
    }

    Ok(selected)
}

fn count_rule_payload(content: &str) -> CmdResult<usize> {
    let value: Value = serde_yaml_ng::from_str(content).stringify_err()?;
    let Value::Mapping(mapping) = value else {
        return Err("Ruleset content must be a YAML mapping".into());
    };

    let payload_key = Value::String("payload".into());
    let Some(Value::Sequence(payload)) = mapping.get(&payload_key) else {
        return Err("Ruleset content must contain a payload list".into());
    };

    if payload.is_empty() {
        return Err("Ruleset payload is empty".into());
    }

    Ok(payload.len())
}

async fn get_builtin_ruleset_status(definition: BuiltinRuleSetDefinition) -> BuiltinRuleSetStatus {
    let url = builtin_ruleset_url(definition);
    let path = match builtin_ruleset_path(definition) {
        Ok(path) => path,
        Err(error) => {
            return BuiltinRuleSetStatus {
                name: definition.name.into(),
                target: definition.target.into(),
                file: definition.local_file.into(),
                url,
                path: StdString::new(),
                exists: false,
                rule_count: 0,
                updated_at: None,
                error: Some(error.to_string()),
            };
        }
    };

    let exists = path.exists();
    let updated_at = fs::metadata(&path)
        .await
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis());

    let mut error = None;
    let rule_count = if exists {
        match fs::read_to_string(&path).await {
            Ok(content) => match count_rule_payload(&content) {
                Ok(count) => count,
                Err(err) => {
                    error = Some(err.to_string());
                    0
                }
            },
            Err(err) => {
                error = Some(err.to_string());
                0
            }
        }
    } else {
        0
    };

    BuiltinRuleSetStatus {
        name: definition.name.into(),
        target: definition.target.into(),
        file: definition.local_file.into(),
        url,
        path: path.to_string_lossy().into_owned(),
        exists,
        rule_count,
        updated_at,
        error,
    }
}

async fn download_builtin_ruleset_content(url: &str) -> CmdResult<StdString> {
    let network_manager = NetworkManager::new();
    let mut last_error = StdString::new();

    for proxy_type in [ProxyType::Localhost, ProxyType::System, ProxyType::None] {
        match network_manager
            .get_with_interrupt(url, proxy_type, Some(60), None, false)
            .await
        {
            Ok(response) if response.status().is_success() => {
                return response.text_with_charset().map(str::to_owned).stringify_err();
            }
            Ok(response) => {
                last_error = format!("HTTP {}", response.status());
            }
            Err(error) => {
                last_error = error.to_string();
            }
        }
    }

    Err(format!("Failed to download builtin ruleset {url}: {last_error}").into())
}

async fn update_builtin_ruleset_file(definition: BuiltinRuleSetDefinition) -> CmdResult<BuiltinRuleSetStatus> {
    let url = builtin_ruleset_url(definition);
    let content = download_builtin_ruleset_content(&url).await?;
    count_rule_payload(&content)?;

    let path = builtin_ruleset_path(definition)?;
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid builtin ruleset path".to_string())?;
    fs::create_dir_all(parent).await.stringify_err()?;

    let temp_path = path.with_file_name(format!("{}.downloading", definition.local_file));
    let backup_path = path.with_file_name(format!("{}.bak", definition.local_file));

    {
        let mut temp_file = fs::File::create(&temp_path).await.stringify_err()?;
        temp_file.write_all(content.as_bytes()).await.stringify_err()?;
        temp_file.flush().await.stringify_err()?;
    }

    if path.exists() {
        let _ = fs::copy(&path, &backup_path).await;
        fs::remove_file(&path).await.stringify_err()?;
    }

    if let Err(error) = fs::rename(&temp_path, &path).await {
        let _ = fs::remove_file(&temp_path).await;
        if backup_path.exists() && !path.exists() {
            let _ = fs::copy(&backup_path, &path).await;
        }
        return Err(error.to_string().into());
    }

    Ok(get_builtin_ruleset_status(definition).await)
}

#[tauri::command]
pub async fn get_builtin_rule_sets() -> CmdResult<Vec<BuiltinRuleSetStatus>> {
    let mut result = Vec::with_capacity(BUILTIN_RULESETS.len());
    for definition in BUILTIN_RULESETS {
        result.push(get_builtin_ruleset_status(*definition).await);
    }
    Ok(result)
}

#[tauri::command]
pub async fn update_builtin_rule_sets(names: Option<Vec<StdString>>) -> CmdResult<Vec<BuiltinRuleSetStatus>> {
    let selected = selected_builtin_rulesets(names)?;
    for definition in selected {
        update_builtin_ruleset_file(definition).await?;
    }

    get_builtin_rule_sets().await
}
