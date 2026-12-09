use super::tools::label;
use crate::{
    cmd,
    config::Config,
    core::{handle::Handle, validate::ValidationOutcome},
};
use rmcp::{
    ErrorData,
    model::{CallToolResult, Content, JsonObject, Tool},
};
use serde_json::{Value, json};
use tauri::Emitter as _;
use tauri_plugin_mihomo::models::ProxyType;

#[derive(Clone, Copy)]
pub(super) enum Control {
    Node,
    Profile,
    Mode,
}

impl Control {
    pub const ALL: [Self; 3] = [Self::Node, Self::Profile, Self::Mode];
    pub fn name(self) -> &'static str {
        match self {
            Self::Node => "select_node",
            Self::Profile => "switch_profile",
            Self::Mode => "set_mode",
        }
    }
    pub fn schema(self) -> Tool {
        let name = json!({"type":"string","minLength":1,"maxLength":256});
        let (desc, fields, required) = match self {
            Self::Node => (
                "Select an existing member of a selectable proxy group.",
                json!({"group":name,"node":name}),
                json!(["group", "node"]),
            ),
            Self::Profile => (
                "Activate an existing local or remote profile.",
                json!({"uid":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,96}$"}}),
                json!(["uid"]),
            ),
            Self::Mode => (
                "Change the routing mode and verify the effective mode.",
                json!({"mode":{"type":"string","enum":["rule","global","direct"]}}),
                json!(["mode"]),
            ),
        };
        Tool::new(
            self.name(),
            desc,
            JsonObject::from_iter([
                ("type".into(), json!("object")),
                ("properties".into(), fields),
                ("required".into(), required),
                ("additionalProperties".into(), json!(false)),
            ]),
        )
    }
    pub async fn call(self, args: JsonObject, backend: &impl Backend) -> Result<CallToolResult, ErrorData> {
        let invalid = || ErrorData::invalid_params("Invalid tool arguments", None);
        let field = |key| args.get(key).and_then(Value::as_str).ok_or_else(invalid);
        let result = match self {
            Self::Node if args.len() == 2 => {
                let (group, node) = (field("group")?, field("node")?);
                if matches!(group, "." | "..")
                    || ![group, node]
                        .iter()
                        .all(|s| !s.trim().is_empty() && s.chars().count() <= 256 && !s.chars().any(char::is_control))
                {
                    return Err(invalid());
                }
                backend.select_node(group, node).await
            }
            Self::Profile if args.len() == 1 => {
                let uid = field("uid")?;
                if uid.is_empty()
                    || uid.len() > 96
                    || !uid
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                {
                    return Err(invalid());
                }
                backend.switch_profile(uid).await
            }
            Self::Mode if args.len() == 1 => {
                let mode = field("mode")?;
                if !matches!(mode, "rule" | "direct" | "global") {
                    return Err(invalid());
                }
                backend.set_mode(mode).await
            }
            _ => return Err(invalid()),
        };
        Ok(match result {
            Ok(value) => CallToolResult::structured(value),
            Err(msg) => CallToolResult::error(vec![Content::text(msg)]),
        })
    }
}

#[async_trait::async_trait]
pub(super) trait Backend: Sync {
    async fn select_node(&self, group: &str, node: &str) -> Result<Value, &'static str>;
    async fn switch_profile(&self, uid: &str) -> Result<Value, &'static str>;
    async fn set_mode(&self, mode: &str) -> Result<Value, &'static str>;
}

pub(super) struct App;
#[async_trait::async_trait]
impl Backend for App {
    async fn select_node(&self, group: &str, node: &str) -> Result<Value, &'static str> {
        let core = Handle::mihomo().await;
        let proxy = core.get_proxy_by_name(group).await.map_err(|_| "Group unavailable")?;
        if !matches!(
            proxy.proxy_type,
            ProxyType::Selector | ProxyType::Fallback | ProxyType::URLTest
        ) || !proxy.all.iter().flatten().any(|s| s == node)
        {
            return Err("Not a selectable group member");
        }
        core.select_node_for_group(group, node)
            .await
            .map_err(|_| "Selection failed")?;
        let actual = core.get_proxy_by_name(group).await;
        drop(core);
        let _ = Handle::app_handle().emit("ultra://refresh-proxy-config", ());
        let _ = cmd::sync_tray_proxy_selection().await;
        if actual.map_err(|_| "Cannot verify selection")?.now.as_deref() != Some(node) {
            return Err("Selection did not take effect");
        }
        Ok(json!({"group":label(group),"node":label(node)}))
    }

    async fn switch_profile(&self, uid: &str) -> Result<Value, &'static str> {
        let profiles = Config::profiles().await.data_arc();
        if !profiles
            .get_item(uid)
            .is_ok_and(|p| matches!(p.itype.as_deref(), Some("local" | "remote")))
        {
            return Err("Unknown profile");
        }
        match cmd::patch_profiles_config_by_profile_index(uid.into()).await {
            Ok(ValidationOutcome::Valid) => (),
            Ok(ValidationOutcome::Busy) => return Err("Profile switch busy"),
            _ => return Err("Profile switch not confirmed"),
        }
        if Config::profiles().await.data_arc().current.as_deref() != Some(uid) {
            return Err("Profile switch did not take effect");
        }
        Ok(json!({"uid":uid}))
    }

    async fn set_mode(&self, mode: &str) -> Result<Value, &'static str> {
        cmd::patch_clash_mode(mode.into())
            .await
            .map_err(|_| "Mode update failed")?;
        let actual = Handle::mihomo()
            .await
            .get_base_config()
            .await
            .map_err(|_| "Cannot verify effective mode")?
            .mode;
        if actual.to_string() != mode {
            return Err("Requested mode did not take effect; check get_proxy_mode");
        }
        Ok(json!({"mode":actual}))
    }
}
