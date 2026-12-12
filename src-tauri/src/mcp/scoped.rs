//! Scoped node operations. Raw group/member names never serve as cross-scope identifiers.
use super::{
    control::{App, Backend as _},
    tools::label,
};
use crate::{
    config::{Config, IProfiles, IVerge, PrfSelected, runtime::IRuntime},
    core::handle::Handle,
};
use rmcp::{
    ErrorData,
    model::{CallToolResult, Content, JsonObject, Tool},
};
use serde_json::{Value, json};
use std::{
    hash::{BuildHasher, Hash, RandomState},
    sync::LazyLock,
};
use tauri_plugin_mihomo::models::{Proxies, Proxy, ProxyType};

pub(super) mod jobs;
mod port_mode;
mod ports;
mod presets;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Read,
    Test,
    Control,
    TestAndControl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Ports,
    Explain,
    GetRules,
    SetRules,
    SetPortMode,
    Preview,
    RebindDisabled,
    Presets,
    SetPreset,
    Groups,
    Nodes,
    SetSort,
    Test,
    Job,
    Cancel,
    Select,
    SelectFastest,
}

impl Op {
    pub const ALL: [Self; 17] = [
        Self::Ports,
        Self::Explain,
        Self::GetRules,
        Self::SetRules,
        Self::SetPortMode,
        Self::Preview,
        Self::RebindDisabled,
        Self::Presets,
        Self::SetPreset,
        Self::Groups,
        Self::Nodes,
        Self::SetSort,
        Self::Test,
        Self::Job,
        Self::Cancel,
        Self::Select,
        Self::SelectFastest,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::GetRules => "get_port_rule_overrides",
            Self::SetRules => "set_port_rule_overrides",
            Self::SetPortMode => "set_port_route_mode",
            Self::Ports => "list_port_proxies",
            Self::Explain => "explain_port_route",
            Self::RebindDisabled => "rebind_disabled_port",
            Self::Preview => "preview_port_rebind",
            Self::Presets => "list_profile_presets",
            Self::SetPreset => "set_profile_preset",
            Self::Groups => "list_proxy_groups",
            Self::SetSort => "set_group_sort_preference",
            Self::Nodes => "list_group_nodes",
            Self::Test => "test_group_nodes",
            Self::Job => "get_node_test_job",
            Self::Cancel => "cancel_node_test",
            Self::Select => "select_group_node",
            Self::SelectFastest => "select_fastest_tested_node",
        }
    }
    pub fn access(self) -> Access {
        match self {
            Self::Select
            | Self::SetPreset
            | Self::RebindDisabled
            | Self::SetSort
            | Self::SetRules
            | Self::SetPortMode => Access::Control,
            Self::Test | Self::Job | Self::Cancel => Access::Test,
            Self::SelectFastest => Access::TestAndControl,
            _ => Access::Read,
        }
    }
    fn requires_port(self) -> bool {
        matches!(
            self,
            Self::Explain | Self::Preview | Self::RebindDisabled | Self::GetRules | Self::SetRules | Self::SetPortMode
        )
    }
    fn fields(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Presets => (&["profileUid"], &["groupId", "offset", "limit"]),
            Self::SetPreset => (&["profileUid", "groupId", "nodeId", "revision"], &[]),
            Self::GetRules => (&["scope"], &[]),
            Self::SetPortMode => (&["scope", "revision", "mode", "applyNow"], &[]),
            Self::SetRules => (&["scope", "revision", "rules"], &[]),
            Self::Explain => (&["scope"], &["domain", "destinationIp", "destinationPort", "network"]),
            Self::RebindDisabled => (&["scope", "targetProfileUid", "revision", "resetPortOverrides"], &[]),
            Self::Preview => (&["scope", "targetProfileUid"], &[]),
            Self::Ports => (&[], &["offset", "limit"]),
            Self::Groups => (&["scope"], &["offset", "limit"]),
            Self::SetSort => (&["scope", "groupId", "revision", "sortBy"], &[]),
            Self::Nodes => (&["scope", "groupId"], &["offset", "limit", "sortBy", "sortOrder"]),
            Self::Test => (&["scope", "groupId", "revision"], &["nodeIds"]),
            Self::SelectFastest => (&["scope", "groupId", "revision", "jobId"], &[]),
            Self::Select => (&["scope", "groupId", "revision", "nodeId"], &[]),
            Self::Job => (&["jobId"], &["offset", "limit"]),
            Self::Cancel => (&["jobId"], &[]),
        }
    }
    pub fn schema(self) -> Tool {
        let (required, optional) = self.fields();
        let mut props = JsonObject::new();
        for &k in required.iter().chain(optional) {
            let id = json!({"type":"string","minLength":1,"maxLength":128});
            let scope_required = if self.requires_port() {
                vec!["profileUid", "portId"]
            } else {
                vec!["profileUid"]
            };
            props.insert(k.into(),match k {
                "mode"=>json!({"enum":["rule","global","direct"]}),
                "applyNow"=>json!({"type":"boolean","description":"Reload the full core configuration now; may interrupt connections."}),
                "rules"=>ports::rules_schema(),
                "destinationIp"=>json!({"type":"string","anyOf":[{"format":"ipv4"},{"format":"ipv6"}],"description":"Known destination IP literal. No DNS is performed."}),
                "destinationPort"=>json!({"type":"integer","minimum":1,"maximum":65535}),
                "network"=>json!({"enum":["tcp","udp"]}),
                "resetPortOverrides"=>json!({"type":"boolean","description":"Confirm clearing port-specific references to the previous subscription"}),
                "domain"=>json!({"type":"string","minLength":1,"maxLength":253,"description":"ASCII DNS hostname, not a URL or IP address"}),
                "scope"=>json!({"type":"object","properties":{"profileUid":id,"portId":id},"required":scope_required,"additionalProperties":false}),
                "offset"=>json!({"type":"integer","minimum":0}), "limit"=>json!({"type":"integer","minimum":1,"maximum":100}),
                "sortOrder"=>json!({"enum":["asc","desc"],"description":"Only with name or latency; unknown latencies always sort last."}),
                "sortBy" if self == Self::SetSort=>json!({"enum":["default","name","latency","speed"]}),
                "sortBy"=>json!({"enum":["default","name","latency"]}),
                "nodeIds"=>json!({"type":"array","items":id,"minItems":1,"maxItems":64,"uniqueItems":true}),
                _=>id });
        }
        let desc = match self {
            Self::Presets => "List offline manual groups, or their explicit members, for one inactive profile.",
            Self::SetPreset => {
                "Save a selection for an inactive profile without activating it or changing any live selector."
            }
            Self::RebindDisabled => {
                "Save a previewed binding for a disabled port only, without restarting listeners or activating a subscription."
            }
            Self::SetPortMode => {
                "Save one port route mode; applyNow requests a guarded full core reload, never a restart."
            }
            Self::GetRules => "Read saved port-local rule overrides and revision. Not proof of live routing.",
            Self::SetRules => {
                "Replace one port's saved ordered rule overrides. No reload; takes effect after a normal rule-mode configuration load."
            }
            Self::Preview => "Preview subscription rebinding impact without changing configuration.",
            Self::Explain => {
                "Explain the generated port route offline; unsupported earlier rules produce an indeterminate result."
            }
            Self::Ports => "List configured port proxies and bound profiles (not proof of listening).",
            Self::Groups => "List live groups for a profile or its independent port view.",
            Self::SetSort => "Persist node-page sort order for one scoped group. Does not probe or select nodes.",
            Self::Nodes => "List members, last known latency, saved selection and live selection without probing.",
            Self::Test => "Start a bounded latency test of up to 64 group members. Does not select a node.",
            Self::Job => "Read latency results sorted fastest first, failures last.",
            Self::Cancel => "Cancel the active node test without changing node selections.",
            Self::SelectFastest => {
                "Explicitly select the lowest-latency successful member of this completed test job. Does not probe."
            }
            Self::Select => "Select and save a member in exactly one scoped selector; rejects stale revisions.",
        };
        let mut tool = Tool::new(
            self.name(),
            desc,
            JsonObject::from_iter([
                ("type".into(), json!("object")),
                ("properties".into(), json!(props)),
                ("required".into(), json!(required)),
                ("additionalProperties".into(), json!(false)),
            ]),
        );
        if self == Self::Explain {
            std::sync::Arc::make_mut(&mut tool.input_schema).insert(
                "anyOf".into(),
                json!([{"required":["domain"]},{"required":["destinationIp"]}]),
            );
        }
        tool
    }
    fn valid(self, args: &JsonObject) -> bool {
        let (req, opt) = self.fields();
        let id = |v: &Value| {
            v.as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        };
        (self != Self::Explain || args.contains_key("domain") || args.contains_key("destinationIp"))
            && req.iter().all(|&k| args.contains_key(k))
            && args.iter().all(|(k, v)| {
                (req.contains(&k.as_str()) || opt.contains(&k.as_str()))
                    && match k.as_str() {
                        "scope" => v.as_object().is_some_and(|s| {
                            s.contains_key("profileUid")
                                && (!self.requires_port() || s.contains_key("portId"))
                                && s.iter()
                                    .all(|(k, v)| matches!(k.as_str(), "profileUid" | "portId") && id(v))
                        }),
                        "applyNow" | "resetPortOverrides" => v.is_boolean(),
                        "mode" => matches!(v.as_str(), Some("rule" | "global" | "direct")),
                        "rules" => ports::parsed_rules(v).is_some(),
                        "destinationIp" => v.as_str().is_some_and(|s| s.parse::<std::net::IpAddr>().is_ok()),
                        "destinationPort" => v.as_u64().is_some_and(|p| (1..=65535).contains(&p)),
                        "network" => matches!(v.as_str(), Some("tcp" | "udp")),
                        "domain" => v.as_str().is_some_and(ports::valid_domain),
                        "targetProfileUid" | "profileUid" => v.as_str().is_some_and(safe_id),
                        "offset" => v.as_u64().is_some_and(|n| usize::try_from(n).is_ok()),
                        "limit" => v.as_u64().is_some_and(|n| (1..=100).contains(&n)),
                        "sortOrder" => {
                            matches!(v.as_str(), Some("asc" | "desc"))
                                && matches!(args.get("sortBy").and_then(Value::as_str), Some("name" | "latency"))
                        }
                        "sortBy" if self == Self::SetSort => v.as_str().is_some_and(crate::config::node_sort::valid),
                        "sortBy" => matches!(v.as_str(), Some("default" | "name" | "latency")),
                        "nodeIds" => v.as_array().is_some_and(|a| {
                            (1..=64).contains(&a.len())
                                && a.iter().enumerate().all(|(i, x)| id(x) && !a[..i].contains(x))
                        }),
                        _ => id(v),
                    }
            })
    }
    pub async fn call(self, args: JsonObject) -> Result<CallToolResult, ErrorData> {
        if !self.valid(&args) {
            return Err(ErrorData::invalid_params("Invalid tool arguments", None));
        }
        Ok(match self.run(&Value::Object(args)).await {
            Ok(v) => CallToolResult::structured(v),
            Err(e) => CallToolResult::error(vec![Content::text(e)]),
        })
    }
    async fn run(self, args: &Value) -> Result<Value, &'static str> {
        if matches!(self, Self::Job | Self::Cancel) {
            return jobs::inspect(args, self == Self::Cancel);
        }
        let _reload_guard = if matches!(
            self,
            Self::Select
                | Self::SelectFastest
                | Self::SetPreset
                | Self::RebindDisabled
                | Self::SetSort
                | Self::SetRules
                | Self::SetPortMode
        ) {
            Some(
                crate::core::CoreManager::global()
                    .try_hold_config_update()
                    .ok_or("Core configuration busy; retry")?,
            )
        } else {
            None
        };
        let app = Config::app_config().await.data_arc();
        if self == Self::Ports {
            return Ok(page(args,app.port_proxies.iter().flatten().filter_map(|p| {
                let id=p.id.as_deref().filter(|s|safe_id(s))?;
                Some(json!({"portId":id,"portRevision":port_mode::revision(p).ok()?,"name":label(p.name.as_deref().unwrap_or("")),"port":p.port,"configuredEnabled":p.enabled.unwrap_or(true),"profileUid":p.subscription_uid.as_deref().filter(|s|safe_id(s)),"routeMode":match p.route_mode.as_deref(){Some("global")=>"global",Some("direct")=>"direct",_=>"rule"}}))
            })));
        }
        if matches!(self, Self::Presets | Self::SetPreset) {
            return presets::run(self == Self::SetPreset, args, &app).await;
        }
        let uid = args["scope"]["profileUid"].as_str().ok_or("Missing scope")?;
        let port = args["scope"]["portId"].as_str();
        let profiles = Config::profiles().await.data_arc();
        if self.requires_port() {
            let id = port.ok_or("Missing portId")?;
            let entry = ports::bound_port(&app, uid, id)?;
            if self == Self::SetPortMode {
                return port_mode::set(uid, id, args).await;
            }
            if self == Self::GetRules {
                return ports::rule_view(entry);
            }
            if self == Self::SetRules {
                return ports::save_rules(uid, id, args).await;
            }
            if self == Self::RebindDisabled {
                return ports::rebind_disabled(uid, id, args).await;
            }
            if self == Self::Preview {
                return ports::preview(
                    &app,
                    &profiles,
                    entry,
                    args["targetProfileUid"].as_str().ok_or("Missing target")?,
                );
            }
            let runtime = Config::runtime().await.data_arc();
            return ports::explain(
                &runtime,
                entry,
                args["domain"].as_str(),
                args["destinationIp"].as_str().and_then(|s| s.parse().ok()),
                args["destinationPort"].as_u64().and_then(|p| u16::try_from(p).ok()),
                args["network"].as_str(),
            );
        }
        let saved = scope_selection(&app, &profiles, uid, port)?;
        let runtime = Config::runtime().await.data_arc();
        let proxies = Handle::mihomo()
            .await
            .get_proxies()
            .await
            .map_err(|_| "Core unavailable")?;
        let mut groups = runtime
            .group_owners
            .iter()
            .filter(|(_, owner)| owner.0 == uid && owner.1.as_deref() == port)
            .filter_map(|(name, _)| {
                proxies
                    .proxies
                    .get(name.as_str())
                    .filter(|p| p.name == name.as_str() && p.all.is_some())
            })
            .collect::<Vec<_>>();
        groups.sort_by(|a, b| a.name.cmp(&b.name));
        let gid = |g: &Proxy| opaque((uid, port, &g.name));
        if self == Self::Groups {
            return Ok(page(
                args,
                groups.iter().map(
                    |g| json!({"groupId":gid(g),"name":label(&g.name),"type":g.proxy_type,"selectable":selectable(g)}),
                ),
            ));
        }
        let group = groups
            .into_iter()
            .find(|g| Some(gid(g).as_str()) == args["groupId"].as_str())
            .ok_or("Group not in this live scope")?;
        let all = group.all.as_deref().ok_or("Group unavailable")?;
        let revision = revision(&runtime, uid, port, group, &proxies);
        let nid = |n: &str| opaque((&revision, n));
        if self == Self::Nodes {
            let mut rows: Vec<_> = all
                .iter()
                .map(|n| {
                    (
                        n,
                        proxies
                            .proxies
                            .get(n)
                            .and_then(|p| p.history.last())
                            .and_then(|h| (h.delay > 0).then_some(h.delay)),
                    )
                })
                .collect();
            sort_nodes(&mut rows, args["sortBy"].as_str(), args["sortOrder"] == "desc");
            let mut out=page(args,rows.into_iter().map(|(n,d)|json!({"nodeId":nid(n),"name":label(n),"latencyMs":d,"selected":group.now.as_ref()==Some(n)})));
            out["revision"] = json!(revision);
            out["savedUiSort"] = json!(crate::config::node_sort::saved(&app, uid, port, &group.name));
            out["liveSelection"] = json!(group.now.as_deref().map(label));
            out["savedSelection"] = json!(
                saved
                    .iter()
                    .find(|x| x.name.as_deref() == Some(&group.name))
                    .and_then(|x| x.now.as_deref())
                    .map(label)
            );
            return Ok(out);
        }
        if args["revision"].as_str() != Some(&revision) {
            return Err("Scope changed; refresh members and retest");
        }
        if self == Self::SetSort {
            let sort = args["sortBy"].as_str().ok_or("Missing sort order")?;
            crate::config::node_sort::save(uid, port, &group.name, sort).await?;
            return Ok(json!({"groupId":gid(group),"savedUiSort":sort,"saved":true}));
        }
        if self == Self::Test {
            let ids = args["nodeIds"].as_array();
            if ids.is_none() && all.len() > 64 {
                return Err("Choose at most 64 members per test");
            }
            let nodes = all
                .iter()
                .filter_map(|n| {
                    let id = nid(n);
                    ids.is_none_or(|a| a.iter().any(|x| x.as_str() == Some(&id)))
                        .then(|| (id, n.clone()))
                })
                .collect::<Vec<_>>();
            if nodes.is_empty() || nodes.len() > 64 || ids.is_some_and(|a| a.len() != nodes.len()) {
                return Err("Unknown or empty member selection");
            }
            if nodes.iter().any(|(_, n)| matches!(n.as_str(), "." | "..")) {
                return Err("Unsupported node name");
            }
            return jobs::start(
                revision,
                nodes,
                runtime.generation.to_string(),
                uid.to_owned(),
                port.map(str::to_owned),
            );
        }
        if !selectable(group) {
            return Err("Only manual selectors support saved selection");
        }
        let fastest = if self == Self::SelectFastest {
            Some(jobs::fastest(
                args["jobId"].as_str().ok_or("Missing jobId")?,
                &revision,
            )?)
        } else {
            None
        };
        let requested = fastest.as_ref().map(|(id, _)| id.as_str()).or(args["nodeId"].as_str());
        let node = all
            .iter()
            .find(|n| Some(nid(n).as_str()) == requested)
            .ok_or("Node not in this group")?;
        if matches!(group.name.as_str(), "." | "..") {
            return Err("Unsupported group name");
        }
        // Never translate a stale name to another scope. The existing command verifies live membership and reads back now.
        if Config::runtime().await.data_arc().generation != runtime.generation {
            return Err("Runtime changed; refresh group");
        }
        App.select_node(&group.name, node).await?;
        if Config::runtime().await.data_arc().generation != runtime.generation {
            return Err("Runtime changed during selection; refresh state");
        }
        save_selection(uid, port, &group.name, node).await?;
        let mut out = json!({"groupId":gid(group),"nodeId":nid(node),"name":label(node),"saved":true});
        if let Some((_, ms)) = fastest {
            out["jobId"] = args["jobId"].clone();
            out["latencyMs"] = json!(ms);
        }
        Ok(out)
    }
}

fn sort_nodes<N: Ord, D: Ord>(rows: &mut [(N, Option<D>)], key: Option<&str>, descending: bool) {
    use std::cmp::Ordering;
    let direction = |o: Ordering| if descending { o.reverse() } else { o };
    match key {
        Some("name") => rows.sort_by(|a, b| direction(a.0.cmp(&b.0))),
        Some("latency") => rows.sort_by(|a, b| match (&a.1, &b.1) {
            (Some(x), Some(y)) => direction(x.cmp(y)),
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (None, None) => Ordering::Equal,
        }),
        _ => {}
    }
}

fn safe_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn selectable(p: &Proxy) -> bool {
    p.proxy_type == ProxyType::Selector
}
fn opaque(value: impl Hash) -> String {
    static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    format!("{:016x}", KEY.hash_one(value))
}
fn revision(rt: &IRuntime, uid: &str, port: Option<&str>, g: &Proxy, proxies: &Proxies) -> String {
    let members = g
        .all
        .iter()
        .flatten()
        .map(|n| (n, proxies.proxies.get(n).and_then(|p| p.id.as_deref())))
        .collect::<Vec<_>>();
    opaque((&rt.generation, uid, port, &g.name, members))
}
fn page(args: &Value, rows: impl Iterator<Item = Value>) -> Value {
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let limit = args["limit"].as_u64().unwrap_or(50) as usize;
    let mut it = rows.skip(offset);
    let items = it.by_ref().take(limit).collect::<Vec<_>>();
    json!({"items":items,"nextOffset":it.next().and_then(|_|offset.checked_add(limit))})
}
fn scope_selection<'a>(
    app: &'a IVerge,
    profiles: &'a IProfiles,
    uid: &str,
    port: Option<&str>,
) -> Result<&'a [PrfSelected], &'static str> {
    let profile = profiles.get_item(uid).map_err(|_| "Unknown profile")?;
    if !matches!(profile.itype.as_deref(), Some("remote" | "local" | "combo")) {
        return Err("Not a main profile");
    }
    let subscription_enabled = app.enabled_profile_uids.iter().flatten().any(|u| u == uid);
    if let Some(id) = port {
        if !subscription_enabled {
            return Err("Port subscription disabled");
        }
        let mut entries = app
            .port_proxies
            .iter()
            .flatten()
            .filter(|p| p.id.as_deref() == Some(id));
        let p = entries.next().ok_or("Unknown port")?;
        if entries.next().is_some() || !p.enabled.unwrap_or(true) || p.subscription_uid.as_deref() != Some(uid) {
            return Err("Port disabled, ambiguous or rebound");
        }
        Ok(p.selected.as_deref().unwrap_or_default())
    } else {
        if profiles.current.as_deref() != Some(uid) {
            return Err("Profile not active; provide its portId if bound");
        }
        if subscription_enabled
            && app
                .port_proxies
                .iter()
                .flatten()
                .any(|p| p.enabled.unwrap_or(true) && p.subscription_uid.as_deref() == Some(uid))
        {
            return Err("Provide portId for a port-bound profile");
        }
        Ok(profile.selected.as_deref().unwrap_or_default())
    }
}
fn store(entries: &mut Option<Vec<PrfSelected>>, g: &str, n: &str) {
    let v = entries.get_or_insert_with(Vec::new);
    v.retain(|x| x.name.as_deref() != Some(g));
    v.push(PrfSelected {
        name: Some(g.into()),
        now: Some(n.into()),
    });
}
fn store_port_selection(cfg: &mut IVerge, uid: &str, id: &str, group: &str, node: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        cfg.enabled_profile_uids.iter().flatten().any(|u| u == uid),
        "Port subscription disabled"
    );
    let mut entries = cfg
        .port_proxies
        .iter_mut()
        .flatten()
        .filter(|p| p.id.as_deref() == Some(id));
    let entry = entries.next().ok_or_else(|| anyhow::anyhow!("Unknown port"))?;
    anyhow::ensure!(
        entries.next().is_none() && entry.enabled.unwrap_or(true) && entry.subscription_uid.as_deref() == Some(uid),
        "Port binding changed"
    );
    store(&mut entry.selected, group, node);
    Ok(())
}

async fn save_selection(uid: &str, port: Option<&str>, g: &str, n: &str) -> Result<(), &'static str> {
    if let Some(id) = port {
        let config = Config::app_config().await;
        config
            .with_clean_data_modify(|mut cfg| async move {
                store_port_selection(&mut cfg, uid, id, g, n)?;
                Ok((cfg, ()))
            })
            .await
            .map_err(|_| "Selection applied but settings changed; refresh state")?;
        config
            .data_arc()
            .save_file()
            .await
            .map_err(|_| "Selection applied but not saved")?;
        Handle::refresh_verge();
    } else {
        let config = Config::profiles().await;
        config
            .with_clean_data_modify(|mut cfg| async move {
                anyhow::ensure!(cfg.current.as_deref() == Some(uid));
                let p = cfg
                    .items
                    .iter_mut()
                    .flatten()
                    .find(|p| p.uid.as_deref() == Some(uid))
                    .ok_or_else(|| anyhow::anyhow!("Unknown profile"))?;
                store(&mut p.selected, g, n);
                Ok((cfg, ()))
            })
            .await
            .map_err(|_| "Selection applied but profile changed; refresh state")?;
        config
            .data_arc()
            .save_file()
            .await
            .map_err(|_| "Selection applied but not saved")?;
        Handle::notify_profile_changed(&uid.into());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::config::IVergePortProxy;
    #[test]
    fn node_sort_is_stable_and_unknown_latency_is_always_last() {
        let original = [("b", Some(5)), ("unknown", None), ("a", Some(5)), ("slow", Some(80))];
        let mut rows = original;
        sort_nodes(&mut rows, Some("latency"), true);
        assert_eq!(rows.map(|r| r.0), ["slow", "b", "a", "unknown"]);
        sort_nodes(&mut rows, Some("latency"), false);
        assert_eq!(rows.map(|r| r.0), ["b", "a", "slow", "unknown"]);
        sort_nodes(&mut rows, Some("name"), true);
        assert_eq!(rows.map(|r| r.0), ["unknown", "slow", "b", "a"]);
        let mut args = json!({"scope":{"profileUid":"R"},"groupId":"G","sortOrder":"desc"});
        assert!(!Op::Nodes.valid(args.as_object().unwrap()));
        args["sortBy"] = json!("latency");
        assert!(Op::Nodes.valid(args.as_object().unwrap()));
    }
    #[test]
    fn port_selection_is_local_and_rebinding_is_rejected() {
        let profiles: IProfiles = serde_yaml_ng::from_str("current: R1\nitems: [{uid: R1, type: local}]").unwrap();
        let mut cfg = IVerge {
            enabled_profile_uids: Some(vec!["R1".into()]),
            port_proxies: Some(
                ["A", "B"]
                    .map(|id| IVergePortProxy {
                        id: Some(id.into()),
                        subscription_uid: Some("R1".into()),
                        ..Default::default()
                    })
                    .to_vec(),
            ),
            ..Default::default()
        };
        store_port_selection(&mut cfg, "R1", "B", "Pick", "second").unwrap();
        store_port_selection(&mut cfg, "R1", "A", "Pick", "first").unwrap();
        assert!(store_port_selection(&mut cfg, "R2", "B", "Pick", "first").is_err());
        let ports = cfg.port_proxies.as_ref().unwrap();
        assert_eq!(ports[0].selected.as_ref().unwrap()[0].now.as_deref(), Some("first"));
        assert_eq!(ports[1].selected.as_ref().unwrap()[0].now.as_deref(), Some("second"));
        assert!(scope_selection(&cfg, &profiles, "R1", Some("A")).is_ok());
        assert!(scope_selection(&cfg, &profiles, "R1", None).is_err());
        cfg.enabled_profile_uids = None;
        assert!(scope_selection(&cfg, &profiles, "R1", Some("A")).is_err());
        assert!(scope_selection(&cfg, &profiles, "R1", None).is_ok());
        assert!(store_port_selection(&mut cfg, "R1", "A", "Pick", "second").is_err());
    }
}
