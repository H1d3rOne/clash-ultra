use super::{
    auth,
    control::{App, Control},
    scoped::{Access, Op},
};
use crate::{
    cmd,
    config::{Config, IProfiles},
    core::handle::Handle,
};
use rmcp::{ErrorData, RoleServer, ServerHandler, model::*, service::RequestContext};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Instant;
use tauri_plugin_mihomo::models::ProxyType;

#[derive(Clone, Default)]
pub(super) struct McpTools {
    #[cfg(test)]
    pub control: Option<std::sync::Arc<super::tests::Fixture>>,
    #[cfg(test)]
    pub profiles: Option<std::sync::Arc<IProfiles>>,
}

#[derive(Clone, Copy)]
enum Read {
    Profiles,
    ClashInfo,
    ProxyMode,
    RunningMode,
    Nodes,
}

impl Read {
    const ALL: [Self; 5] = [
        Self::Profiles,
        Self::ClashInfo,
        Self::ProxyMode,
        Self::RunningMode,
        Self::Nodes,
    ];

    fn description(self) -> (&'static str, &'static str) {
        match self {
            Self::Profiles => (
                "get_profiles",
                "List local and remote profiles and indicate the active one.",
            ),
            Self::ClashInfo => (
                "get_clash_info",
                "Read configured proxy ports (not a reachability probe).",
            ),
            Self::ProxyMode => ("get_proxy_mode", "Read the current traffic routing mode."),
            Self::RunningMode => ("get_running_mode", "Read the core process running mode."),
            Self::Nodes => ("list_nodes", "List node names without testing them."),
        }
    }

    fn paged(self) -> bool {
        matches!(self, Self::Profiles | Self::Nodes)
    }

    fn schema(self) -> Tool {
        let properties = if self.paged() {
            json!({
                "offset":{"type":"integer","minimum":0,"default":0},
                "limit":{"type":"integer","minimum":1,"maximum":100,"default":50}
            })
        } else {
            json!({})
        };
        let schema = JsonObject::from_iter([
            ("type".into(), json!("object")),
            ("properties".into(), properties),
            ("additionalProperties".into(), json!(false)),
        ]);
        let (name, desc) = self.description();
        Tool::new(name, desc, schema)
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Page {
    offset: usize,
    limit: usize,
}

impl Default for Page {
    fn default() -> Self {
        Self { offset: 0, limit: 50 }
    }
}

impl Page {
    fn select(&self, rows: impl Iterator<Item = Value>) -> Value {
        let mut rows = rows.skip(self.offset);
        let items: Vec<_> = rows.by_ref().take(self.limit).collect();
        let next = rows.next().and_then(|_| self.offset.checked_add(self.limit));
        json!({"items":items, "nextOffset":next})
    }
}

pub(super) fn label(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let lower = clean.to_ascii_lowercase();
    if ["://", "token=", "secret=", "password=", "bearer ", "@"]
        .iter()
        .any(|p| lower.contains(p))
    {
        return "[redacted]".into();
    }
    clean.chars().take(96).collect()
}

fn profiles(snapshot: &IProfiles, page: &Page) -> Value {
    page.select(snapshot.items.iter().flatten().filter_map(|item| {
        if !matches!(item.itype.as_deref(), Some("local" | "remote" | "combo")) { return None }
        let uid = item.uid.as_deref()?;
        // UIDs are identifiers, never file paths or URLs.
        if uid.is_empty() || uid.len() > 96 || !uid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) { return None }
        Some(json!({"uid":uid, "name":label(item.name.as_deref().unwrap_or("")), "isCurrent":snapshot.current.as_deref() == Some(uid)}))
    }))
}

impl McpTools {
    async fn allows(&self, access: Access) -> bool {
        match access {
            Access::Read => true,
            Access::Control => self.control_allowed().await,
            Access::Test | Access::TestAndControl => {
                if access == Access::TestAndControl && !self.control_allowed().await {
                    return false;
                }
                #[cfg(test)]
                if let Some(fixture) = &self.control {
                    return fixture.tests.load(std::sync::atomic::Ordering::Acquire);
                }
                auth::tests_allowed().await
            }
        }
    }

    async fn control_allowed(&self) -> bool {
        #[cfg(test)]
        if let Some(control) = &self.control {
            return control.allowed.load(std::sync::atomic::Ordering::Acquire);
        }
        auth::control_allowed().await
    }

    async fn execute(&self, tool: Read, page: &Page) -> Result<Value, &'static str> {
        match tool {
            Read::Profiles => {
                #[cfg(test)]
                if let Some(snapshot) = &self.profiles {
                    return Ok(profiles(snapshot, page));
                }
                Ok(profiles(&Config::profiles().await.data_arc(), page))
            }
            Read::ClashInfo => {
                let info = cmd::get_clash_info().await.map_err(|_| "Configuration unavailable")?;
                Ok(json!({"mixed_port":info.mixed_port,"socks_port":info.socks_port,"port":info.port}))
            }
            Read::RunningMode => {
                Ok(json!({"mode":cmd::get_running_mode().await.map_err(|_| "Core state unavailable")?}))
            }
            Read::ProxyMode => {
                // Hot mode changes go directly to mihomo; the generated YAML can lag.
                let base = Handle::mihomo()
                    .await
                    .get_base_config()
                    .await
                    .map_err(|_| "Core unavailable")?;
                Ok(json!({"mode":base.mode}))
            }
            Read::Nodes => {
                let proxies = Handle::mihomo()
                    .await
                    .get_proxies()
                    .await
                    .map_err(|_| "Core unavailable")?;
                let mut names: Vec<_> = proxies
                    .proxies
                    .into_values()
                    .filter(|p| {
                        p.all.is_none()
                            && !matches!(
                                p.proxy_type,
                                ProxyType::Direct
                                    | ProxyType::Reject
                                    | ProxyType::RejectDrop
                                    | ProxyType::Compatible
                                    | ProxyType::Pass
                                    | ProxyType::PassRule
                                    | ProxyType::Dns
                                    | ProxyType::Relay
                                    | ProxyType::Selector
                                    | ProxyType::Fallback
                                    | ProxyType::URLTest
                                    | ProxyType::LoadBalance
                            )
                    })
                    .map(|p| p.name)
                    .collect();
                names.sort_unstable();
                Ok(page.select(names.into_iter().map(|n| json!({"name":label(&n)}))))
            }
        }
    }
}

impl ServerHandler for McpTools {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_06_18)
            .with_server_info(Implementation::new("clash-ultra", env!("CARGO_PKG_VERSION")))
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut tools: Vec<_> = Read::ALL.into_iter().map(Read::schema).collect();
        if self.control_allowed().await {
            tools.extend(Control::ALL.into_iter().map(Control::schema));
        }
        for op in Op::ALL {
            if self.allows(op.access()).await {
                tools.push(op.schema());
            }
        }
        Ok(ListToolsResult::with_all_items(tools))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        let start = Instant::now();
        if let Some(op) = Op::ALL.into_iter().find(|op| op.name() == request.name) {
            let _guard = if op.access() != Access::Read {
                Some(auth::SETTINGS_LOCK.lock().await)
            } else {
                None
            };
            if !self.allows(op.access()).await {
                log::info!(target:"clash_ultra::mcp::audit","MCP scoped call denied");
                return Err(ErrorData::invalid_params("Unknown tool", None));
            }
            let result = op.call(request.arguments.unwrap_or_default()).await;
            log::info!(target:"clash_ultra::mcp::audit","MCP call: {} {} {}ms",op.name(),if result.as_ref().is_ok_and(|r|r.is_error!=Some(true)){"ok"}else{"failed"},start.elapsed().as_millis());
            return result;
        }
        if let Some(tool) = Control::ALL.into_iter().find(|t| t.name() == request.name) {
            // Serialize admission and execution with permission changes, including revocation.
            let _guard = auth::SETTINGS_LOCK.lock().await;
            if !self.control_allowed().await {
                log::info!(target: "clash_ultra::mcp::audit", "MCP control denied");
                return Err(ErrorData::invalid_params("Unknown tool", None));
            }
            let args = request.arguments.unwrap_or_default();
            #[cfg(test)]
            let result = match &self.control {
                Some(backend) => tool.call(args, backend.as_ref()).await,
                None => tool.call(args, &App).await,
            };
            #[cfg(not(test))]
            let result = tool.call(args, &App).await;
            log::info!(target: "clash_ultra::mcp::audit", "MCP call: {} {} {}ms", tool.name(),
                if result.as_ref().is_ok_and(|r| r.is_error != Some(true)) { "ok" } else { "failed" }, start.elapsed().as_millis());
            return result;
        }
        let Some(tool) = Read::ALL.into_iter().find(|t| t.description().0 == request.name) else {
            log::info!(target: "clash_ultra::mcp::audit", "MCP call: unknown tool denied");
            return Err(ErrorData::invalid_params("Unknown tool", None));
        };
        let args = request.arguments.unwrap_or_default();
        let page: Option<Page> = if tool.paged() || args.is_empty() {
            serde_json::from_value(Value::Object(args)).ok()
        } else {
            None
        };
        let name = tool.description().0;
        let Some(page) = page.filter(|p| (1..=100).contains(&p.limit)) else {
            log::info!(target: "clash_ultra::mcp::audit", "MCP call: {name} invalid arguments");
            return Err(ErrorData::invalid_params("Invalid tool arguments", None));
        };
        let result = self.execute(tool, &page).await;
        log::info!(target: "clash_ultra::mcp::audit",
            "MCP call: {} {} {}ms",
            name,
            if result.is_ok() { "ok" } else { "unavailable" },
            start.elapsed().as_millis()
        );
        Ok(match result {
            Ok(value) => CallToolResult::structured(value),
            Err(msg) => CallToolResult::error(vec![Content::text(msg)]),
        })
    }
}
