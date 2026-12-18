use super::{IClashTemp, IProfiles, IVerge, IVergePortProxy, PrfItem, PrfSelected};
use crate::{
    config::{
        profiles_append_item_safe,
        runtime::{GroupOwners, IRuntime, InheritedSelections},
    },
    constants::{files, timing},
    core::{CoreManager, handle, service, tray, validate::CoreConfigValidator},
    enhance,
    process::AsyncHandler,
    utils::{dirs, help, subscription::ensure_default_rule_template_with_template},
};
use anyhow::{Context as _, Result, anyhow};
use backon::{ExponentialBuilder, Retryable as _};
use clash_ultra_draft::Draft;
use clash_ultra_logging::{Type, logging, logging_error};
use serde_yaml_ng::{Mapping, Value};
use smartstring::alias::String;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
use tokio::sync::OnceCell;
use tokio::time::sleep;

pub struct Config {
    clash_config: Draft<IClashTemp>,
    app_config: Draft<IVerge>,
    profiles_config: Draft<IProfiles>,
    runtime_config: Draft<IRuntime>,
}

impl Config {
    pub async fn global() -> &'static Self {
        static CONFIG: OnceCell<Config> = OnceCell::const_new();
        CONFIG
            .get_or_init(|| async {
                Self {
                    clash_config: Draft::new(IClashTemp::new().await),
                    app_config: Draft::new(IVerge::new().await),
                    profiles_config: Draft::new(IProfiles::new().await),
                    runtime_config: Draft::new(IRuntime::new()),
                }
            })
            .await
    }

    pub async fn clash() -> Draft<IClashTemp> {
        Self::global().await.clash_config.clone()
    }

    pub async fn app_config() -> Draft<IVerge> {
        Self::global().await.app_config.clone()
    }

    pub async fn profiles() -> Draft<IProfiles> {
        Self::global().await.profiles_config.clone()
    }

    pub async fn runtime() -> Draft<IRuntime> {
        Self::global().await.runtime_config.clone()
    }

    /// 初始化订阅
    pub async fn init_config() -> Result<()> {
        Self::ensure_default_profile_items().await?;

        let verge = Self::app_config().await.latest_arc();
        clash_ultra_i18n::sync_locale(verge.language.as_deref());

        // init Tun mode
        // 与原项目保持一致：启动时不自动提权安装服务。
        // 如果当前不是管理员且服务不可用，则关闭遗留的 TUN 配置，用户可在设置中手动安装服务。
        let handle = handle::Handle::app_handle();
        let is_admin = tauri_plugin_clash_ultra_sysinfo::is_current_app_handle_admin(handle);
        let is_service_available = service::is_service_available().await.is_ok();
        if !is_admin && !is_service_available {
            let verge = Self::app_config().await;
            verge.edit_draft(|d| {
                d.enable_tun_mode = Some(false);
            });
            verge.apply();
            let _ = tray::Tray::global().update_menu().await;

            // 分离数据获取和异步调用避免Send问题
            let verge_data = Self::app_config().await.latest_arc();
            logging_error!(Type::Core, verge_data.save_file().await);
        }

        let validation_result = Self::generate_and_validate().await?;

        if let Some((msg_type, msg_content)) = validation_result {
            sleep(timing::STARTUP_ERROR_DELAY).await;
            handle::Handle::notice_message(msg_type, msg_content);
        }

        {
            let profiles = Self::profiles().await.data_arc();
            // Logging error internally
            let _ = profiles.cleanup_orphaned_files().await;
        }

        Ok(())
    }

    // Ensure "Merge" and "Script" profile items exist, adding them if missing.
    async fn ensure_default_profile_items() -> Result<()> {
        let profiles = Self::profiles().await;
        if profiles.latest_arc().get_item("Merge").is_err() {
            let merge_item = &mut PrfItem::from_merge(Some("Merge".into()))?;
            profiles_append_item_safe(merge_item).await?;
        }
        if profiles.latest_arc().get_item("Script").is_err() {
            let script_item = &mut PrfItem::from_script(Some("Script".into()))?;
            profiles_append_item_safe(script_item).await?;
        }
        Ok(())
    }

    async fn generate_and_validate() -> Result<Option<(&'static str, String)>> {
        // 生成运行时配置
        if let Err(err) = Self::generate().await {
            let error_msg: String = err.to_string().into();
            logging!(error, Type::Config, "生成运行时配置失败: {}", error_msg);
            CoreManager::global()
                .use_default_config("config_validate::boot_error", &error_msg)
                .await?;
            return Ok(Some(("config_validate::boot_error", error_msg)));
        }
        logging!(info, Type::Config, "生成运行时配置成功");

        // 生成运行时配置文件并验证
        let config_result = Self::generate_file(ConfigType::Run).await;

        if config_result.is_ok() {
            // 验证配置文件
            logging!(info, Type::Config, "开始验证配置");

            match CoreConfigValidator::global().validate_config_outcome().await {
                Ok(outcome) if outcome.is_valid() => {
                    logging!(info, Type::Config, "配置验证成功");
                    // 前端没有必要知道验证成功的消息，也没有事件驱动
                    // Some(("config_validate::success", String::new()))
                    Ok(None)
                }
                Ok(outcome) => {
                    let error_msg: String = outcome.to_string().into();
                    logging!(
                        warn,
                        Type::Config,
                        "[首次启动] 配置验证未通过，使用默认最小配置启动: {}",
                        error_msg
                    );
                    CoreManager::global()
                        .use_default_config("config_validate::boot_error", &error_msg)
                        .await?;
                    Ok(Some(("config_validate::boot_error", error_msg)))
                }
                Err(err) => {
                    logging!(warn, Type::Config, "验证过程执行失败: {}", err);
                    CoreManager::global()
                        .use_default_config("config_validate::process_terminated", "")
                        .await?;
                    Ok(Some(("config_validate::process_terminated", String::new())))
                }
            }
        } else {
            logging!(warn, Type::Config, "生成配置文件失败，使用默认配置");
            CoreManager::global()
                .use_default_config("config_validate::error", "")
                .await?;
            Ok(Some(("config_validate::error", String::new())))
        }
    }

    pub async fn generate_file(typ: ConfigType) -> Result<PathBuf> {
        let path = match typ {
            ConfigType::Run => dirs::app_home_dir()?.join(files::RUNTIME_CONFIG),
            ConfigType::Check => dirs::app_home_dir()?.join(files::CHECK_CONFIG),
        };

        let runtime = Self::runtime().await;
        let runtime_lastest = runtime.latest_arc();
        // Fall back to committed config if runtime config is missing
        let runtime_data = runtime.data_arc();
        let config = runtime_lastest
            .config
            .as_ref()
            .or_else(|| runtime_data.config.as_ref())
            .ok_or_else(|| anyhow!("failed to generate runtime config, might need to restart application"))?;

        help::save_yaml(&path, config, Some("# Generated by Clash Ultra")).await?;
        Ok(path)
    }

    pub async fn generate() -> Result<()> {
        let built = Self::build_runtime().await?;
        Self::runtime().await.edit_draft(|d| *d = built);
        Ok(())
    }

    /// Build a separate candidate without replacing a desktop runtime draft.
    pub(crate) async fn build_runtime() -> Result<IRuntime> {
        let enhance::EnhancedConfig {
            mut config,
            exists_keys,
            logs,
            profile_uid,
        } = enhance::enhance().await?;

        // 把当前订阅保存的节点选择静态写回顶层 select 组的 now，
        // 此字段用于配置展示，不代表内核已应用选择。
        restore_current_profile_selected_now(&mut config).await;

        let verge = Self::app_config().await.latest_arc();
        let mut group_owners = GroupOwners::new();
        if let Some(uid) = profile_uid {
            for group in collect_sequence_names(&config, "proxy-groups") {
                group_owners.insert(group, (uid.clone(), None));
            }
        }
        let mut inherited = InheritedSelections::new();
        let mut port_listeners = HashMap::new();
        apply_port_proxies(
            &mut config,
            verge.port_proxies.as_deref(),
            verge.enabled_profile_uids.as_deref(),
            &mut group_owners,
            &mut inherited,
            &mut port_listeners,
        )
        .await?;
        // 隔离内核无法加载的节点，避免单个坏节点让整份配置校验失败。
        // 必须在端口代理注入之后执行，以覆盖端口视图引用的订阅节点。
        quarantine_incompatible_proxies(&mut config);
        sanitize_tunnels_proxy(&mut config);

        Ok(IRuntime {
            config: Some(config),
            group_owners,
            inherited,
            port_listeners,
            generation: nanoid::nanoid!().into(),
            exists_keys,
            chain_logs: logs,
        })
    }

    pub async fn verify_config_initialization() {
        let backoff = ExponentialBuilder::default()
            .with_min_delay(std::time::Duration::from_millis(100))
            .with_max_delay(std::time::Duration::from_secs(2))
            .with_factor(2.0)
            .with_max_times(10);

        if let Err(e) = (|| async {
            if Self::runtime().await.latest_arc().config.is_some() {
                return Ok::<(), anyhow::Error>(());
            }
            Self::generate().await
        })
        .retry(backoff)
        .await
        {
            logging!(error, Type::Setup, "Config init verification failed: {}", e);
        }
    }

    // 升级草稿为正式数据，并写入文件。避免用户行为丢失。
    // 仅在应用退出、重启、关机监听事件启用
    pub async fn apply_all_and_save_file() {
        logging!(info, Type::Config, "save all draft data");
        let save_clash_task = AsyncHandler::spawn(|| async {
            let clash = Self::clash().await;
            clash.apply();
            logging_error!(Type::Config, clash.data_arc().save_config().await);
        });

        let save_verge_task = AsyncHandler::spawn(|| async {
            let verge = Self::app_config().await;
            verge.apply();
            logging_error!(Type::Config, verge.data_arc().save_file().await);
        });

        let save_profiles_task = AsyncHandler::spawn(|| async {
            let profiles = Self::profiles().await;
            profiles.apply();
            logging_error!(Type::Config, profiles.data_arc().save_file().await);
        });

        let _ = tokio::join!(save_clash_task, save_verge_task, save_profiles_task);
        logging!(info, Type::Config, "save all draft data finished");
    }
}

const PORT_PROXY_RULE_PREFIX: &str = "port-proxy-";

fn selected_entries_to_map(selected: Option<&[PrfSelected]>) -> HashMap<String, String> {
    selected
        .map(|items| {
            items
                .iter()
                .filter_map(|item| Some((item.name.as_ref()?.clone(), item.now.as_ref()?.clone())))
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default()
}

async fn apply_port_proxies(
    config: &mut Mapping,
    port_proxies: Option<&[IVergePortProxy]>,
    enabled_profile_uids: Option<&[String]>,
    owners: &mut GroupOwners,
    inherited: &mut InheritedSelections,
    port_listeners: &mut HashMap<String, (String, Mapping)>,
) -> Result<()> {
    let Some(port_proxies) = port_proxies else {
        return Ok(());
    };

    let enabled_uid_set: HashSet<&str> = enabled_profile_uids
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();
    let active_port_proxies = port_proxies
        .iter()
        .filter(|item| {
            item.enabled.unwrap_or(true)
                && item
                    .subscription_uid
                    .as_deref()
                    .is_some_and(|uid| enabled_uid_set.contains(uid))
        })
        .cloned()
        .collect::<Vec<_>>();

    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let current_profile_uid = profiles_arc.get_current().cloned();
    let runtime_rule_config = config.clone();
    let profile_config_map = read_port_proxy_subscription_configs(&active_port_proxies).await?;
    let proxy_name_map = merge_port_proxy_subscription_items(config, &profile_config_map).await?;

    let mut valid: HashSet<String> = HashSet::with_capacity(64);
    collect_names(config, "proxies", &mut valid);
    collect_names(config, "proxy-groups", &mut valid);
    valid.insert("DIRECT".into());
    valid.insert("REJECT".into());

    let port_proxy_listen = if config
        .get("allow-lan")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    {
        "0.0.0.0"
    } else {
        "127.0.0.1"
    };

    let managed_ports: HashSet<u16> = port_proxies.iter().filter_map(|item| item.port).collect();
    let managed_names: HashSet<String> = port_proxies.iter().filter_map(|item| item.name.clone()).collect();

    remove_managed_port_proxy_sub_rules(config);

    // 端口代理子规则会把代理组名改写为带端口前缀的形式。收集「带前缀名 -> 原始名」
    // 的反向映射写入运行时配置，供规则页精确还原组名（避免前端用正则猜测剥离前缀）。
    let mut proxy_display_names: HashMap<String, String> = HashMap::new();

    let mut next_listeners = Vec::new();
    for item in active_port_proxies.iter() {
        let Some(port) = item.port else { continue };
        let chain_target = create_port_proxy_chain_target(config, item, &proxy_name_map, &mut valid);
        let proxy_type = item.r#type.as_deref().unwrap_or("mixed");
        if !matches!(proxy_type, "mixed" | "http" | "socks") {
            continue;
        }

        let id = item
            .id
            .as_deref()
            .unwrap_or_else(|| item.name.as_deref().unwrap_or("default"));
        let rule_name = format!("{PORT_PROXY_RULE_PREFIX}{id}");
        let name = item.name.as_deref().unwrap_or(&rule_name);

        let mut listener = Mapping::new();
        listener.insert("name".into(), name.into());
        listener.insert("type".into(), proxy_type.into());
        // 端口代理的局域网访问统一跟随 Clash 的 allow-lan：
        // - allow-lan=false: 只监听本机，避免无意暴露端口
        // - allow-lan=true : 监听全部地址，让局域网设备可访问这些端口代理
        listener.insert("listen".into(), port_proxy_listen.into());
        listener.insert("port".into(), port.into());
        if proxy_type != "http" {
            listener.insert("udp".into(), item.udp.unwrap_or(true).into());
        }

        if let Some(chain_target) = chain_target.filter(|target| valid.contains(target)) {
            // 端口级全局链式代理：该 listener 只借用端口作为入站，所有进入该端口的流量直接走独立链式出口，
            // 不再先经过订阅 rules / 动态节点组。关闭链式代理后恢复 rule 入站。
            listener.insert("proxy".into(), chain_target.as_str().into());
        } else {
            let route_mode = normalize_port_proxy_route_mode(item);
            let profile_key = get_port_proxy_profile_key(item);
            let source_config = profile_config_map.get(profile_key.as_str()).or_else(|| {
                (Some(profile_key.as_str()) == current_profile_uid.as_deref()).then_some(&runtime_rule_config)
            });
            let source_ref_map = proxy_name_map.get(profile_key.as_str());

            // 端口代理普通模式下仍然使用订阅 rules 决定走哪个代理组，但每个端口代理
            // 需要拥有自己独立的代理组运行副本，否则多个端口代理选择同一个订阅时，
            // select 代理组的“当前选中节点”会被共享。
            //
            // 这里仅端口化 proxy-groups 与 rules 引用；底层 proxies / providers 仍复用
            // 订阅级前缀后的名称，避免复制大量真实节点。
            let port_ref_map = source_config.map(|source| {
                let subscription_item = profiles_arc.get_item(profile_key.as_str()).ok();
                let subscription_name = subscription_item
                    .and_then(|profile| profile.name.clone())
                    .or_else(|| item.subscription_name.clone())
                    .unwrap_or_else(|| profile_key.clone());
                // 端口代理自己保存的选择（端口级组名），优先级最高
                let item_selected_map = item
                    .selected
                    .as_ref()
                    .map(|selected| selected_entries_to_map(Some(selected.as_slice())))
                    .filter(|selected| !selected.is_empty())
                    .unwrap_or_default();
                // 绑定订阅预设的 select 组选择（原始组名/节点名）。
                // 未绑定端口代理时在节点页预设的节点存于 profile.selected，
                // 这里作为端口代理没有独立选择时的兜底，兼容旧的 current 订阅选择。
                let subscription_selected_map =
                    selected_entries_to_map(subscription_item.and_then(|profile| profile.selected.as_deref()));
                merge_port_scoped_proxy_groups(
                    config,
                    source,
                    item,
                    source_ref_map,
                    subscription_name.as_str(),
                    &item_selected_map,
                    &subscription_selected_map,
                    &mut valid,
                    owners,
                    inherited,
                )
            });
            let effective_ref_map = port_ref_map.as_ref().or(source_ref_map);
            let mut fallback_target = resolve_port_proxy_target_with_ref(item, effective_ref_map)
                .or_else(|| first_port_proxy_group_target(source_config, effective_ref_map))
                .filter(|target| valid.contains(target));

            // 端口代理绑定「当前订阅」时，read_port_proxy_subscription_configs 会跳过它，
            // source_config 退化为整份运行时配置，首组名经端口级 ref_map 映射后可能对不上，
            // 导致全局模式兜底成 DIRECT（表现为「开了全局网页打不开」）。
            // 这里补一层兜底：按该端口代理的 scope 前缀直接找订阅首选组。
            if fallback_target.is_none() {
                let subscription_name =
                    subscription_item_name(&profiles_arc, &profile_key, item.subscription_name.as_deref());
                fallback_target =
                    resolve_global_fallback_target(item, &subscription_name, source_config, config, &valid);
            }
            let fallback_target = fallback_target.unwrap_or_else(|| "DIRECT".into());
            match route_mode {
                "direct" => {
                    // 端口级直连：只影响当前 listener，不切换 Mihomo 顶层 direct mode。
                    listener.insert("proxy".into(), "DIRECT".into());
                }
                "global" => {
                    // 端口级全局：当前 listener 的所有流量直接进入该订阅的首选代理组/节点，
                    // 不再经过 rules；用户仍可在端口卡片内切换该端口自己的代理组选择。
                    listener.insert("proxy".into(), fallback_target.as_str().into());
                }
                _ => {
                    ensure_port_proxy_sub_rule(
                        config,
                        &rule_name,
                        source_config,
                        effective_ref_map,
                        fallback_target.as_str(),
                        &valid,
                        &item.rule_overrides,
                    )?;
                    listener.insert("rule".into(), rule_name.as_str().into());

                    // 记录该端口代理把哪些原始组名改成了带前缀名，反向映射供前端显示还原。
                    // outbound 是「原始名 -> 带前缀名」，这里反转成「带前缀名 -> 原始名」。
                    if let Some(ref_map) = effective_ref_map {
                        for (original, prefixed) in &ref_map.outbound {
                            proxy_display_names.insert(prefixed.clone(), original.clone());
                        }
                        for (original, prefixed) in &ref_map.rule_providers {
                            proxy_display_names.insert(prefixed.clone(), original.clone());
                        }
                        for (original, prefixed) in &ref_map.sub_rules {
                            proxy_display_names.insert(prefixed.clone(), original.clone());
                        }
                    }
                }
            }
        }

        // 独立白名单包裹此 listener 的路由，不污染其他端口或顶层 rules。
        if !item.bypass.is_empty() {
            let mut bypass_rules = port_proxy_bypass_rules(&item.bypass)?;
            if let Some(target) = listener.remove("proxy").and_then(|v| v.as_str().map(str::to_owned)) {
                bypass_rules.push(format!("MATCH,{target}").into());
            } else if let Some(inner) = listener.get("rule").and_then(Value::as_str) {
                let original_rules = config
                    .get("sub-rules")
                    .and_then(Value::as_mapping)
                    .and_then(|rules| rules.get(inner))
                    .and_then(Value::as_sequence)
                    .ok_or_else(|| anyhow!("端口子规则不存在: {inner}"))?;
                bypass_rules.extend(original_rules.iter().cloned());
            }
            let bypass_name = format!("{rule_name}_bypass");
            config
                .entry("sub-rules".into())
                .or_insert_with(|| Value::Mapping(Mapping::new()))
                .as_mapping_mut()
                .ok_or_else(|| anyhow!("sub-rules must be a mapping"))?
                .insert(bypass_name.clone().into(), Value::Sequence(bypass_rules));
            listener.insert("rule".into(), bypass_name.into());
        }

        if let (Some(id), Some(uid)) = (&item.id, &item.subscription_uid) {
            port_listeners.insert(id.clone(), (uid.clone(), listener.clone()));
        }
        next_listeners.push(Value::Mapping(listener));
    }

    let listeners = config
        .entry("listeners".into())
        .or_insert_with(|| Value::Sequence(Vec::new()));
    if let Some(items) = listeners.as_sequence_mut() {
        items.retain(|item| {
            let Some(mapping) = item.as_mapping() else {
                return true;
            };

            let managed_rule = mapping
                .get("rule")
                .and_then(|value| value.as_str())
                .is_some_and(|rule| rule.starts_with(PORT_PROXY_RULE_PREFIX));
            let managed_port = mapping
                .get("port")
                .and_then(|value| value.as_u64())
                .and_then(|port| u16::try_from(port).ok())
                .is_some_and(|port| managed_ports.contains(&port));
            let managed_name = mapping
                .get("name")
                .and_then(|value| value.as_str())
                .is_some_and(|name| managed_names.contains(name));

            !(managed_rule || managed_port || managed_name)
        });
        items.extend(next_listeners);
    }

    if !proxy_display_names.is_empty() {
        let mut display_mapping = Mapping::new();
        for (prefixed, original) in proxy_display_names {
            display_mapping.insert(Value::String(prefixed.to_string()), Value::String(original.to_string()));
        }
        config.insert("x-ultra-proxy-display-names".into(), Value::Mapping(display_mapping));
    }

    Ok(())
}

#[derive(Clone, Debug, Default)]
struct PortProxyRefMap {
    /// Outbound names used by rules and chains: proxies, proxy-groups and proxy-providers.
    outbound: HashMap<String, String>,
    /// Rule provider names used by RULE-SET rules.
    rule_providers: HashMap<String, String>,
    /// Sub-rule names used by SUB-RULE rules.
    sub_rules: HashMap<String, String>,
}

type PortProxyNameMap = HashMap<String, PortProxyRefMap>;
type PortProxyProfileConfigMap = HashMap<String, Mapping>;

fn normalize_port_proxy_route_mode(item: &IVergePortProxy) -> &str {
    match item.route_mode.as_deref() {
        Some("global") => "global",
        Some("direct") => "direct",
        _ => "rule",
    }
}

fn get_port_proxy_profile_key(item: &IVergePortProxy) -> String {
    item.subscription_uid.as_deref().unwrap_or("__current__").into()
}

fn get_port_proxy_subscription_uids(item: &IVergePortProxy) -> Vec<&str> {
    item.subscription_uid
        .as_deref()
        .map(|uid| vec![uid])
        .unwrap_or_default()
}

fn resolve_port_proxy_name(item: &IVergePortProxy, proxy_name_map: &PortProxyNameMap, proxy: &str) -> String {
    let profile_key = get_port_proxy_profile_key(item);
    proxy_name_map
        .get(&profile_key)
        .and_then(|refs| refs.outbound.get(proxy))
        .cloned()
        .unwrap_or_else(|| proxy.into())
}

fn resolve_port_proxy_target_with_ref(item: &IVergePortProxy, ref_map: Option<&PortProxyRefMap>) -> Option<String> {
    item.proxy.as_deref().map(|proxy| {
        ref_map
            .and_then(|refs| refs.outbound.get(proxy))
            .cloned()
            .unwrap_or_else(|| proxy.into())
    })
}

fn create_port_proxy_chain_target(
    config: &mut Mapping,
    item: &IVergePortProxy,
    proxy_name_map: &PortProxyNameMap,
    valid: &mut HashSet<String>,
) -> Option<String> {
    let chain = item.chain.as_ref()?;
    if !chain.enabled.unwrap_or(false) {
        return None;
    }

    let chain_nodes = chain
        .nodes
        .as_ref()?
        .iter()
        .filter(|name| !name.is_empty())
        .map(|name| resolve_port_proxy_name(item, proxy_name_map, name))
        .collect::<Vec<_>>();
    if chain_nodes.len() < 2 {
        return None;
    }

    let proxies_value = config
        .entry("proxies".into())
        .or_insert_with(|| Value::Sequence(Vec::new()));
    let proxies = proxies_value.as_sequence_mut()?;

    let mut existing_names = proxies
        .iter()
        .filter_map(|proxy| {
            proxy
                .as_mapping()
                .and_then(|mapping| mapping.get("name"))
                .and_then(|name| name.as_str())
                .map(String::from)
        })
        .collect::<HashSet<_>>();

    let chain_id = item.id.as_deref().or(item.name.as_deref()).unwrap_or("default");
    let mut previous_name: Option<String> = None;

    for (index, node_name) in chain_nodes.iter().enumerate() {
        let mut proxy_mapping = proxies.iter().find_map(|proxy| {
            let mapping = proxy.as_mapping()?;
            let name = mapping.get("name").and_then(|value| value.as_str())?;
            (name == node_name.as_str()).then(|| mapping.clone())
        })?;

        let clone_name = make_unique_port_proxy_chain_name(
            format!("__ultra_port_chain__{chain_id}__{index}__{node_name}").into(),
            &mut existing_names,
        );
        proxy_mapping.insert("name".into(), clone_name.as_str().into());
        proxy_mapping.remove("dialer-proxy");
        proxy_mapping.insert("x-ultra-port-proxy-chain".into(), chain_id.into());
        if let Some(previous_name) = previous_name.as_ref() {
            proxy_mapping.insert("dialer-proxy".into(), previous_name.as_str().into());
        }

        proxies.push(Value::Mapping(proxy_mapping));
        valid.insert(clone_name.clone());
        previous_name = Some(clone_name);
    }

    previous_name
}

fn make_unique_port_proxy_chain_name(base: String, existing_names: &mut HashSet<String>) -> String {
    if existing_names.insert(base.clone()) {
        return base;
    }

    let mut index = 2;
    loop {
        let candidate: String = format!("{base}__{index}").into();
        if existing_names.insert(candidate.clone()) {
            return candidate;
        }
        index += 1;
    }
}

#[cfg(test)]
mod port_bypass_tests {
    use super::*;

    #[test]
    fn bypass_accepts_addresses_and_deduplicates() {
        let entries = [
            "localhost",
            ".example.com",
            "127.0.0.1",
            "192.168.0.0/16",
            "::1",
            "fc00::/7",
            "localhost",
        ];
        let rules = port_proxy_bypass_rules(&entries.map(String::from)).unwrap();
        assert_eq!(rules.len(), 6);
        assert_eq!(rules[0].as_str(), Some("DOMAIN,localhost,DIRECT"));
        assert_eq!(rules[1].as_str(), Some("DOMAIN-SUFFIX,example.com,DIRECT"));
        assert_eq!(rules[2].as_str(), Some("IP-CIDR,127.0.0.1/32,DIRECT,no-resolve"));
        assert_eq!(rules[4].as_str(), Some("IP-CIDR6,::1/128,DIRECT,no-resolve"));
    }

    #[test]
    #[test]
    fn bypass_accepts_system_proxy_bypass_syntax() {
        // 与系统代理设置里一致的绕过串，用户可直接照抄到端口输入框
        let entries = [
            "127.0.0.1",
            "192.168.0.0/16",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "localhost",
            "*.local",
            "*.crashlytics.com",
            "<local>",
            "127.*",
            "192.168.*",
        ]
        .map(String::from);
        let rules = port_proxy_bypass_rules(&entries).unwrap();
        let text = rules.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
        assert!(text.contains("DOMAIN,localhost,DIRECT"));
        assert!(text.contains("DOMAIN-SUFFIX,local,DIRECT"));
        assert!(text.contains("IP-CIDR,127.0.0.0/8,DIRECT,no-resolve"));
        assert!(text.contains("IP-CIDR,192.168.0.0/16,DIRECT,no-resolve"));
        assert_eq!(rules.len(), 10);
    }

    fn bypass_rejects_invalid_addresses_and_rule_injection() {
        for entry in [
            "https://example.com",
            "example.com:443",
            "10.0.0.0/33",
            "::1/129",
            "example.com,REJECT",
            "*.bad..com",
        ] {
            assert!(port_proxy_bypass_rules(&[entry.into()]).is_err(), "{entry}");
        }
    }
}

/// 白名单只接受地址，不接受任意内核规则，避免规则注入。
fn port_proxy_bypass_rules(entries: &[String]) -> Result<Vec<Value>> {
    use std::net::IpAddr;
    let mut rules = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        let address = entry.trim();
        if address.is_empty() || !seen.insert(address.to_owned()) {
            continue;
        }
        let rule = if address.eq_ignore_ascii_case("<local>") {
            // 系统代理里的 <local>：匹配本地主机名（.local 后缀）
            "DOMAIN-SUFFIX,local,DIRECT".to_owned()
        } else if address.ends_with(".*")
            && address[..address.len() - 2]
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit() && b <= b'9'))
        {
            // 系统代理风格的 IP 通配：127.* / 192.168.* / 10.*
            let fixed = &address[..address.len() - 2];
            let parts: Vec<&str> = fixed.split('.').collect();
            anyhow::ensure!(parts.len() >= 1 && parts.len() <= 3, "无效绕过通配: {address}");
            let ip = format!("{}{}", fixed, ".0".repeat(4 - parts.len()));
            format!("IP-CIDR,{ip}/{},DIRECT,no-resolve", parts.len() * 8)
        } else if let Ok(ip) = address.parse::<IpAddr>() {
            match ip {
                IpAddr::V4(_) => format!("IP-CIDR,{ip}/32,DIRECT,no-resolve"),
                IpAddr::V6(_) => format!("IP-CIDR6,{ip}/128,DIRECT,no-resolve"),
            }
        } else if let Some((ip, bits)) = address.split_once('/') {
            let ip: IpAddr = ip.parse().map_err(|_| anyhow!("无效绕过地址: {address}"))?;
            let bits: u8 = bits.parse().map_err(|_| anyhow!("无效绕过网段: {address}"))?;
            let (kind, max) = if ip.is_ipv4() {
                ("IP-CIDR", 32)
            } else {
                ("IP-CIDR6", 128)
            };
            anyhow::ensure!(bits <= max, "无效绕过网段: {address}");
            format!("{kind},{ip}/{bits},DIRECT,no-resolve")
        } else {
            let suffix = address.starts_with('.') || address.starts_with("*.");
            let domain = address
                .strip_prefix("*.")
                .or_else(|| address.strip_prefix('.'))
                .unwrap_or(address);
            anyhow::ensure!(
                domain.len() <= 253
                    && domain.split('.').all(|label| {
                        !label.is_empty()
                            && label.len() <= 63
                            && !label.starts_with('-')
                            && !label.ends_with('-')
                            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    }),
                "无效绕过域名（请使用 ASCII 域名/IP/CIDR）: {address}"
            );
            format!("{},{domain},DIRECT", if suffix { "DOMAIN-SUFFIX" } else { "DOMAIN" })
        };
        rules.push(rule.into());
    }
    Ok(rules)
}

fn ensure_port_proxy_sub_rule(
    config: &mut Mapping,
    rule_name: &str,
    source_config: Option<&Mapping>,
    source_ref_map: Option<&PortProxyRefMap>,
    fallback_target: &str,
    valid: &HashSet<String>,
    overrides: &[super::port_rules::PortRule],
) -> Result<()> {
    if let (Some(source), Some(ref_map)) = (source_config, source_ref_map) {
        merge_port_proxy_sub_rules(config, source, ref_map);
    }

    let mut rules = source_config
        .and_then(|source| source.get("rules"))
        .and_then(Value::as_sequence)
        .cloned()
        .filter(|rules| !rules.is_empty())
        .unwrap_or_else(|| {
            let mut rules = Vec::new();
            rules.push(Value::String(format!("MATCH,{fallback_target}")));
            rules
        });
    if let Some(ref_map) = source_ref_map {
        rewrite_rule_targets(&mut rules, ref_map);
    }
    // 规则引用的目标组可能被增强层删除（例如 groups 增强层
    // `delete: ['全球拦截']`），而规则本身仍保留。改写映射里没有该目标时
    // rewrite_rule_targets 会跳过，留下内核无法解析的悬空引用，导致整份
    // 配置验证失败。这里对改写后的规则做兜底：目标既不在有效 outbound
    // 集合里，就改写到端口自己的首选组，保证配置可验证、可加载。
    sanitize_rule_targets(&mut rules, valid, fallback_target);

    if !rules.iter().any(is_match_rule) {
        rules.push(Value::String(format!("MATCH,{fallback_target}")));
    }

    super::port_rules::prepend(overrides, fallback_target, &mut rules)?;
    let sub_rules = config
        .entry("sub-rules".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()));
    if let Some(sub_rules) = sub_rules.as_mapping_mut() {
        sub_rules.insert(rule_name.into(), Value::Sequence(rules));
    }
    Ok(())
}

fn merge_port_proxy_sub_rules(config: &mut Mapping, source: &Mapping, ref_map: &PortProxyRefMap) {
    let Some(source_sub_rules) = source.get("sub-rules").and_then(Value::as_mapping) else {
        return;
    };
    if source_sub_rules.is_empty() {
        return;
    }

    let target_sub_rules = config
        .entry("sub-rules".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()));
    let Some(target_sub_rules) = target_sub_rules.as_mapping_mut() else {
        return;
    };

    for (name, rules) in source_sub_rules {
        let Some(raw_name) = name.as_str() else {
            continue;
        };
        let Some(mapped_name) = ref_map.sub_rules.get(raw_name) else {
            continue;
        };
        let mapped_key = Value::String(mapped_name.to_string());
        if target_sub_rules.contains_key(&mapped_key) {
            continue;
        }

        let mut rules = rules.clone();
        if let Some(items) = rules.as_sequence_mut() {
            rewrite_rule_targets(items, ref_map);
        }
        target_sub_rules.insert(mapped_key, rules);
    }
}

fn is_match_rule(rule: &Value) -> bool {
    match rule {
        Value::String(rule) => {
            let rule = rule.trim_start();
            rule.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("MATCH"))
        }
        Value::Sequence(items) => items
            .first()
            .and_then(Value::as_str)
            .is_some_and(|rule_type| rule_type.eq_ignore_ascii_case("MATCH")),
        Value::Mapping(mapping) => mapping
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|rule_type| rule_type.eq_ignore_ascii_case("MATCH")),
        _ => false,
    }
}

fn rewrite_rule_targets(rules: &mut [Value], ref_map: &PortProxyRefMap) {
    for rule in rules {
        match rule {
            Value::String(rule) => {
                if let Some(next_rule) = rewrite_rule_string_target(rule, ref_map) {
                    *rule = next_rule.into();
                }
            }
            Value::Sequence(items) => rewrite_rule_sequence_target(items, ref_map),
            Value::Mapping(mapping) => rewrite_rule_mapping_target(mapping, ref_map),
            _ => {}
        }
    }
}

fn rewrite_rule_string_target(rule: &str, ref_map: &PortProxyRefMap) -> Option<String> {
    let mut parts = split_rule_fields(rule);
    let rule_type = parts.first().copied()?;

    let mut changed = if rule_type.eq_ignore_ascii_case("RULE-SET")
        && let Some(provider) = parts.get_mut(1)
        && let Some(mapped) = ref_map.rule_providers.get(*provider)
    {
        *provider = mapped.as_str();
        true
    } else {
        false
    };

    if rule_type.eq_ignore_ascii_case("SUB-RULE") {
        let sub_rule = parts.get_mut(2)?;
        let mapped = ref_map.sub_rules.get(*sub_rule)?;
        *sub_rule = mapped.as_str();
        return Some(parts.join(",").into());
    }

    if let Some(target_index) = rule_target_index(rule_type)
        && target_index < parts.len()
        && let Some(mapped) = ref_map.outbound.get(parts[target_index])
    {
        parts[target_index] = mapped.as_str();
        changed = true;
    }

    changed.then(|| parts.join(",").into())
}

/// 兜底修正规则目标：若规则引用的 outbound 在有效集合里不存在，改写到
/// `fallback_target`，避免悬空引用使整份配置验证失败。
/// 只处理带明确 outbound 目标位置的规则；RULE-SET/SUB-RULE 的目标是
/// provider / 子规则名，由 rewrite_rule_targets 单独处理，不在此列。
fn sanitize_rule_targets(rules: &mut [Value], valid: &HashSet<String>, fallback_target: &str) {
    for rule in rules {
        match rule {
            Value::String(text) => {
                if let Some(next) = sanitize_rule_string_target(text, valid, fallback_target) {
                    *text = next.into();
                }
            }
            Value::Sequence(items) => {
                sanitize_rule_sequence_target(items, valid, fallback_target);
            }
            Value::Mapping(mapping) => {
                sanitize_rule_mapping_target(mapping, valid, fallback_target);
            }
            _ => {}
        }
    }
}

fn sanitize_rule_string_target(rule: &str, valid: &HashSet<String>, fallback_target: &str) -> Option<String> {
    let mut parts = split_rule_fields(rule);
    let rule_type = parts.first().copied()?;
    if rule_type.eq_ignore_ascii_case("RULE-SET") || rule_type.eq_ignore_ascii_case("SUB-RULE") {
        return None;
    }
    let target_index = rule_target_index(rule_type)?;
    let target = parts.get(target_index).copied()?;
    if target.is_empty() || valid.contains(target) {
        return None;
    }
    parts[target_index] = fallback_target;
    Some(parts.join(",").into())
}

fn sanitize_rule_sequence_target(items: &mut [Value], valid: &HashSet<String>, fallback_target: &str) {
    let Some(rule_type) = items.first().and_then(Value::as_str).map(str::to_owned) else {
        return;
    };
    if rule_type.eq_ignore_ascii_case("RULE-SET") || rule_type.eq_ignore_ascii_case("SUB-RULE") {
        return;
    }
    let Some(target_index) = rule_target_index(rule_type.as_str()) else {
        return;
    };
    let Some(target) = items.get(target_index).and_then(Value::as_str) else {
        return;
    };
    if target.is_empty() || valid.contains(target) {
        return;
    }
    if let Some(slot) = items.get_mut(target_index) {
        *slot = Value::String(fallback_target.to_owned());
    }
}

fn sanitize_rule_mapping_target(mapping: &mut Mapping, valid: &HashSet<String>, fallback_target: &str) {
    let rule_type = mapping.get("type").and_then(Value::as_str).map(str::to_owned);
    let Some(rule_type) = rule_type else {
        return;
    };
    if rule_type.eq_ignore_ascii_case("RULE-SET") || rule_type.eq_ignore_ascii_case("SUB-RULE") {
        return;
    }
    // mapping 形态的 outbound 目标字段名与 rewrite_rule_mapping_target 对齐。
    for key in ["proxy", "policy", "target"] {
        let invalid = mapping
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|target| !target.is_empty() && !valid.contains(target));
        if invalid {
            mapping.insert(key.into(), Value::String(fallback_target.to_owned()));
        }
    }
}

fn split_rule_fields(rule: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;

    for (index, ch) in rule.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(rule[start..index].trim());
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }

    parts.push(rule[start..].trim());
    parts
}

fn rewrite_rule_sequence_target(items: &mut [Value], ref_map: &PortProxyRefMap) {
    let Some(rule_type) = items.first().and_then(Value::as_str).map(str::to_owned) else {
        return;
    };
    if rule_type.eq_ignore_ascii_case("RULE-SET")
        && let Some(provider) = items.get_mut(1)
        && let Some(mapped) = provider
            .as_str()
            .and_then(|provider| ref_map.rule_providers.get(provider))
    {
        *provider = mapped.as_str().into();
    } else if rule_type.eq_ignore_ascii_case("SUB-RULE") {
        if let Some(sub_rule) = items.get_mut(2)
            && let Some(mapped) = sub_rule.as_str().and_then(|name| ref_map.sub_rules.get(name))
        {
            *sub_rule = mapped.as_str().into();
        }
        return;
    }

    let Some(target_index) = rule_target_index(rule_type.as_str()) else {
        return;
    };
    let Some(target) = items.get_mut(target_index) else {
        return;
    };
    let Some(mapped) = target.as_str().and_then(|target| ref_map.outbound.get(target)) else {
        return;
    };
    *target = mapped.as_str().into();
}

fn rewrite_rule_mapping_target(mapping: &mut Mapping, ref_map: &PortProxyRefMap) {
    let rule_type = mapping.get("type").and_then(Value::as_str).map(str::to_owned);

    if rule_type
        .as_deref()
        .is_some_and(|rule_type| rule_type.eq_ignore_ascii_case("RULE-SET"))
    {
        for key in ["rule-set", "rule_set", "provider", "payload"] {
            let Some(value) = mapping.get_mut(key) else {
                continue;
            };
            let Some(mapped) = value.as_str().and_then(|provider| ref_map.rule_providers.get(provider)) else {
                continue;
            };
            *value = mapped.as_str().into();
        }
    }

    if rule_type
        .as_deref()
        .is_some_and(|rule_type| rule_type.eq_ignore_ascii_case("SUB-RULE"))
    {
        for key in [
            "sub-rule",
            "sub_rule",
            "sub-rule-name",
            "sub_rule_name",
            "rule",
            "name",
            "target",
        ] {
            let Some(value) = mapping.get_mut(key) else {
                continue;
            };
            let Some(mapped) = value.as_str().and_then(|name| ref_map.sub_rules.get(name)) else {
                continue;
            };
            *value = mapped.as_str().into();
        }
        return;
    }

    for key in ["proxy", "policy", "target"] {
        let Some(value) = mapping.get_mut(key) else {
            continue;
        };
        let Some(mapped) = value.as_str().and_then(|target| ref_map.outbound.get(target)) else {
            continue;
        };
        *value = mapped.as_str().into();
    }
}

fn rule_target_index(rule_type: &str) -> Option<usize> {
    let rule_type = rule_type.trim().to_ascii_uppercase();
    match rule_type.as_str() {
        "MATCH" => Some(1),
        "IP-CIDR" | "IP-CIDR6" | "IP-ASN" | "GEOIP" | "GEOSITE" | "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD"
        | "DOMAIN-REGEX" | "PROCESS-NAME" | "PROCESS-PATH" | "PROCESS-PATH-REGEX" | "SRC-IP-CIDR" | "DST-PORT"
        | "SRC-PORT" | "IN-PORT" | "IN-TYPE" | "IN-NAME" | "NETWORK" | "UID" | "GID" | "RULE-SET" | "SCRIPT" => Some(2),
        "AND" | "OR" | "NOT" => Some(2),
        _ => None,
    }
}

async fn read_port_proxy_subscription_configs(port_proxies: &[IVergePortProxy]) -> Result<PortProxyProfileConfigMap> {
    let app = Config::app_config().await.latest_arc();
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let current_profile_uid = profiles_arc.get_current().map(String::as_str);
    let profile_uids: HashSet<&str> = port_proxies
        .iter()
        .filter(|item| item.enabled.unwrap_or(true))
        .flat_map(get_port_proxy_subscription_uids)
        .filter(|uid| Some(*uid) != current_profile_uid)
        .collect();

    if profile_uids.is_empty() {
        return Ok(HashMap::new());
    }

    let mut profile_config_map = HashMap::new();

    for uid in profile_uids {
        let Ok(item) = profiles_arc.get_item(uid) else {
            continue;
        };

        let mapping = load_subscription_mapping(&app, &profiles_arc, item)
            .await
            .with_context(|| format!("failed to read port proxy subscription profile {uid}"))?;
        profile_config_map.insert(uid.into(), mapping);
    }

    Ok(profile_config_map)
}

/// Effective local profile before adding runtime/port namespaces. No network or core I/O.
pub(crate) async fn load_subscription_mapping(app: &IVerge, profiles: &IProfiles, item: &PrfItem) -> Result<Mapping> {
    let mut mapping = read_profile_mapping(item).await?;
    // Decide from the subscription, never from rules added by its enhancement layer.
    let uses_template = mapping
        .get("rules")
        .and_then(Value::as_sequence)
        .is_none_or(Vec::is_empty)
        || crate::utils::subscription::is_placeholder_single_group_profile(&mapping);
    mapping = apply_profile_seq_item(profiles, item.current_proxies(), mapping, "proxies").await;
    ensure_default_rule_template_with_template(
        &mut mapping,
        app.default_rule_template.as_deref(),
        app.default_rule_template_extra_rules.as_deref(),
    );
    if let Some(seq) = read_profile_seq(profiles, item.current_rules()).await {
        mapping = if uses_template {
            enhance::seq::use_rule_seq(seq, mapping)
        } else {
            enhance::seq::use_seq(seq, mapping, "rules")
        };
    }
    mapping = apply_profile_seq_item(profiles, item.current_groups(), mapping, "proxy-groups").await;
    Ok(mapping)
}

async fn merge_port_proxy_subscription_items(
    config: &mut Mapping,
    profile_config_map: &PortProxyProfileConfigMap,
) -> Result<PortProxyNameMap> {
    if profile_config_map.is_empty() {
        return Ok(HashMap::new());
    }

    let current_profile_uid = Config::profiles().await.latest_arc().get_current().cloned();
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let mut proxy_name_map = HashMap::new();

    for (uid, mapping) in profile_config_map {
        if Some(uid.as_str()) == current_profile_uid.as_deref() {
            continue;
        }

        let prefix = profiles_arc
            .get_item(uid)
            .ok()
            .and_then(|item| item.name.as_deref())
            .unwrap_or(uid.as_str());
        let names = merge_prefixed_subscription(config, mapping, uid, prefix);
        proxy_name_map.insert(uid.clone(), names);
    }

    Ok(proxy_name_map)
}

/// 取订阅展示名：优先 profile 名称，其次端口代理里保存的快照名，最后用 uid。
fn subscription_item_name(
    profiles_arc: &std::sync::Arc<Box<crate::config::profiles::IProfiles>>,
    profile_key: &str,
    snapshot_name: Option<&str>,
) -> String {
    profiles_arc
        .get_item(profile_key)
        .ok()
        .and_then(|item| item.name.clone())
        .or_else(|| snapshot_name.map(|name| name.into()))
        .unwrap_or_else(|| profile_key.into())
}

fn make_subscription_scoped_name(prefix: &str, name: &str) -> String {
    format!("{prefix} - {name}").into()
}

/// 全局模式的最终兜底目标：按端口代理 scope 前缀在配置里找该订阅的端口级代理组。
/// 绑定当前订阅时 source_config 会退化为整份运行时配置，常规 ref_map 映射可能对不上，
/// 这里直接按名字前缀定位，避免错误地兜底成 DIRECT。
fn resolve_global_fallback_target(
    item: &IVergePortProxy,
    subscription_name: &str,
    source_config: Option<&Mapping>,
    config: &Mapping,
    valid: &HashSet<String>,
) -> Option<String> {
    let scope_prefix = make_port_proxy_scope_prefix(item, subscription_name);
    // 1) 订阅配置里的首个原始组 -> 端口级组名
    let candidate = source_config
        .and_then(|source| {
            source
                .get("proxy-groups")
                .and_then(Value::as_sequence)
                .and_then(|groups| groups.first())
                .and_then(Value::as_mapping)
                .and_then(|g| g.get("name"))
                .and_then(Value::as_str)
        })
        .map(|first| make_subscription_scoped_name(&scope_prefix, first))
        .filter(|name| valid.contains(name));
    // 2) 退而求其次：config 里第一个以该 scope 前缀开头的代理组
    candidate.or_else(|| {
        config
            .get("proxy-groups")
            .and_then(Value::as_sequence)
            .and_then(|groups| {
                groups.iter().find_map(|group| {
                    group
                        .as_mapping()
                        .and_then(|g| g.get("name"))
                        .and_then(Value::as_str)
                        .filter(|name| name.starts_with(&format!("{scope_prefix} - ")))
                        .map(|name| name.into())
                })
            })
            .filter(|name| valid.contains(name))
    })
}

fn merge_prefixed_subscription(target: &mut Mapping, source: &Mapping, uid: &str, prefix: &str) -> PortProxyRefMap {
    let proxy_names = collect_sequence_names(source, "proxies");
    let group_names = collect_sequence_names(source, "proxy-groups");
    let proxy_provider_names = collect_mapping_keys(source, "proxy-providers");
    let rule_provider_names = collect_mapping_keys(source, "rule-providers");
    let sub_rule_names = collect_mapping_keys(source, "sub-rules");

    let mut ref_map = PortProxyRefMap::default();
    for name in proxy_names
        .iter()
        .chain(group_names.iter())
        .chain(proxy_provider_names.iter())
    {
        ref_map
            .outbound
            .insert(name.clone(), make_subscription_scoped_name(prefix, name));
    }
    for name in rule_provider_names.iter() {
        ref_map
            .rule_providers
            .insert(name.clone(), make_subscription_scoped_name(prefix, name));
    }
    for name in sub_rule_names.iter() {
        ref_map
            .sub_rules
            .insert(name.clone(), make_subscription_scoped_name(prefix, name));
    }

    merge_prefixed_named_sequence(target, source, "proxies", &ref_map.outbound, uid);
    merge_prefixed_named_sequence(target, source, "proxy-groups", &ref_map.outbound, uid);
    merge_prefixed_mapping(target, source, "proxy-providers", &ref_map.outbound, uid);
    merge_prefixed_mapping(target, source, "rule-providers", &ref_map.rule_providers, uid);

    ref_map
}

fn make_port_proxy_scope_prefix(item: &IVergePortProxy, subscription_name: &str) -> String {
    let port_proxy_name = item
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| item.port.map(|port| port.to_string()))
        .or_else(|| item.id.clone().map(|id| id.to_string()))
        .unwrap_or_else(|| "端口代理".into());

    format!("{subscription_name}({port_proxy_name})").into()
}

fn make_port_proxy_group_name(item: &IVergePortProxy, subscription_name: &str, group_name: &str) -> String {
    make_subscription_scoped_name(
        make_port_proxy_scope_prefix(item, subscription_name).as_str(),
        group_name,
    )
}

fn make_port_proxy_sub_rule_name(item: &IVergePortProxy, sub_rule_name: &str) -> String {
    let id = item
        .id
        .as_deref()
        .or(item.name.as_deref())
        .map(str::to_owned)
        .or_else(|| item.port.map(|port| port.to_string()))
        .unwrap_or_else(|| "default".into());

    format!("{PORT_PROXY_RULE_PREFIX}{id}-{sub_rule_name}").into()
}

#[allow(clippy::too_many_arguments)]
fn merge_port_scoped_proxy_groups(
    target: &mut Mapping,
    source: &Mapping,
    item: &IVergePortProxy,
    subscription_ref_map: Option<&PortProxyRefMap>,
    subscription_name: &str,
    selected_map: &HashMap<String, String>,
    subscription_selected_map: &HashMap<String, String>,
    valid: &mut HashSet<String>,
    owners: &mut GroupOwners,
    inherited: &mut InheritedSelections,
) -> PortProxyRefMap {
    let proxy_names = collect_sequence_names(source, "proxies");
    let group_names = collect_sequence_names(source, "proxy-groups");
    let proxy_provider_names = collect_mapping_keys(source, "proxy-providers");
    let rule_provider_names = collect_mapping_keys(source, "rule-providers");
    let sub_rule_names = collect_mapping_keys(source, "sub-rules");

    let mut ref_map = PortProxyRefMap::default();

    // 节点与 proxy-provider 仍复用订阅级名称；只有代理组改为端口级名称。
    for name in proxy_names.iter().chain(proxy_provider_names.iter()) {
        let mapped = subscription_ref_map
            .and_then(|refs| refs.outbound.get(name))
            .cloned()
            .unwrap_or_else(|| name.clone());
        ref_map.outbound.insert(name.clone(), mapped);
    }

    for name in group_names.iter() {
        ref_map
            .outbound
            .insert(name.clone(), make_port_proxy_group_name(item, subscription_name, name));
    }

    for name in rule_provider_names.iter() {
        let mapped = subscription_ref_map
            .and_then(|refs| refs.rule_providers.get(name))
            .cloned()
            .unwrap_or_else(|| name.clone());
        ref_map.rule_providers.insert(name.clone(), mapped);
    }

    for name in sub_rule_names.iter() {
        ref_map
            .sub_rules
            .insert(name.clone(), make_port_proxy_sub_rule_name(item, name));
    }

    merge_port_scoped_proxy_group_sequence(
        target,
        source,
        item,
        &ref_map.outbound,
        subscription_name,
        selected_map,
        subscription_selected_map,
        valid,
        owners,
        inherited,
    );

    ref_map
}

#[allow(clippy::too_many_arguments)]
fn merge_port_scoped_proxy_group_sequence(
    target: &mut Mapping,
    source: &Mapping,
    item: &IVergePortProxy,
    name_map: &HashMap<String, String>,
    subscription_name: &str,
    selected_map: &HashMap<String, String>,
    subscription_selected_map: &HashMap<String, String>,
    valid: &mut HashSet<String>,
    owners: &mut GroupOwners,
    inherited: &mut InheritedSelections,
) {
    let Some(source_items) = source.get("proxy-groups").and_then(|v| v.as_sequence()) else {
        return;
    };

    let target_value = target
        .entry("proxy-groups".into())
        .or_insert_with(|| Value::Sequence(Vec::new()));
    let Some(target_items) = target_value.as_sequence_mut() else {
        return;
    };

    let mut existing = HashSet::new();
    for item in target_items.iter() {
        if let Some(name) = item
            .as_mapping()
            .and_then(|mapping| mapping.get("name"))
            .and_then(|name| name.as_str())
        {
            existing.insert(name.to_owned());
        }
    }

    let scope_prefix = make_port_proxy_scope_prefix(item, subscription_name);
    let port_proxy_id = item.id.as_deref().unwrap_or_default();
    let subscription_uid = item.subscription_uid.as_deref().unwrap_or_default();

    for source_item in source_items {
        let mut cloned = source_item.clone();
        let Some(mapping) = cloned.as_mapping_mut() else {
            continue;
        };
        let Some(raw_name) = mapping.get("name").and_then(|name| name.as_str()).map(str::to_owned) else {
            continue;
        };
        let Some(port_group_name) = name_map.get(raw_name.as_str()).cloned() else {
            continue;
        };

        if !existing.insert(port_group_name.to_string()) {
            // A name collision is ambiguous. Never expose it for scoped operations.
            owners.remove(&port_group_name);
            valid.insert(port_group_name);
            continue;
        }

        mapping.insert("name".into(), port_group_name.as_str().into());
        rewrite_group_refs(mapping, "proxies", name_map);
        rewrite_group_refs(mapping, "all", name_map);
        rewrite_group_refs(mapping, "use", name_map);
        rewrite_single_group_ref(mapping, "now", name_map);
        // 端口代理自己的选择优先，否则继承绑定订阅在节点页预设的选择。
        // 预设保存时用的是原始组名/节点名，这里把节点名映射到订阅级名称后再校验写入。
        if !restore_port_scoped_group_now(mapping, port_group_name.as_str(), selected_map)
            && let Some(saved_now) = subscription_selected_map.get(raw_name.as_str())
        {
            let mapped_now = name_map
                .get(saved_now.as_str())
                .cloned()
                .unwrap_or_else(|| saved_now.clone());
            if group_accepts_saved_now(mapping, mapped_now.as_str()) {
                inherited.insert(
                    port_group_name.clone(),
                    (raw_name.as_str().into(), saved_now.clone(), mapped_now.clone()),
                );
                mapping.insert("now".into(), mapped_now.as_str().into());
            }
        }
        mapping.insert("x-ultra-port-proxy-id".into(), port_proxy_id.into());
        mapping.insert("x-ultra-port-proxy-subscription".into(), subscription_uid.into());
        mapping.insert("x-ultra-port-proxy-scope".into(), scope_prefix.as_str().into());

        if !port_proxy_id.is_empty() && !subscription_uid.is_empty() {
            owners.insert(
                port_group_name.clone(),
                (subscription_uid.into(), Some(port_proxy_id.into())),
            );
        }
        valid.insert(port_group_name);
        target_items.push(cloned);
    }
}

fn first_port_proxy_group_target(source: Option<&Mapping>, ref_map: Option<&PortProxyRefMap>) -> Option<String> {
    let first_group = source
        .and_then(|source| source.get("proxy-groups"))
        .and_then(Value::as_sequence)
        .and_then(|groups| groups.first())
        .and_then(Value::as_mapping)
        .and_then(|mapping| mapping.get("name"))
        .and_then(Value::as_str)?;

    Some(
        ref_map
            .and_then(|refs| refs.outbound.get(first_group))
            .cloned()
            .unwrap_or_else(|| first_group.into()),
    )
}

fn collect_sequence_names(source: &Mapping, key: &str) -> Vec<String> {
    let Some(items) = source.get(key).and_then(|v| v.as_sequence()) else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| {
            item.as_mapping()
                .and_then(|mapping| mapping.get("name"))
                .and_then(|name| name.as_str())
                .map(String::from)
        })
        .filter(|name| !name.is_empty())
        .collect()
}

fn collect_mapping_keys(source: &Mapping, key: &str) -> Vec<String> {
    source
        .get(key)
        .and_then(Value::as_mapping)
        .map(|mapping| {
            mapping
                .keys()
                .filter_map(Value::as_str)
                .map(String::from)
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn merge_prefixed_named_sequence(
    target: &mut Mapping,
    source: &Mapping,
    key: &str,
    name_map: &HashMap<String, String>,
    uid: &str,
) {
    let Some(source_items) = source.get(key).and_then(|v| v.as_sequence()) else {
        return;
    };

    let target_value = target.entry(key.into()).or_insert_with(|| Value::Sequence(Vec::new()));
    let Some(target_items) = target_value.as_sequence_mut() else {
        return;
    };

    let mut existing = HashSet::new();
    for item in target_items.iter() {
        if let Some(name) = item
            .as_mapping()
            .and_then(|mapping| mapping.get("name"))
            .and_then(|name| name.as_str())
        {
            existing.insert(name.to_owned());
        }
    }

    for item in source_items {
        let mut item = item.clone();
        let Some(mapping) = item.as_mapping_mut() else {
            continue;
        };
        let Some(raw_name) = mapping.get("name").and_then(|name| name.as_str()) else {
            continue;
        };
        let Some(prefixed_name) = name_map.get(raw_name).cloned() else {
            continue;
        };

        if !existing.insert(prefixed_name.to_string()) {
            continue;
        }

        mapping.insert("name".into(), prefixed_name.as_str().into());
        rewrite_group_refs(mapping, "proxies", name_map);
        rewrite_group_refs(mapping, "all", name_map);
        rewrite_group_refs(mapping, "use", name_map);
        rewrite_single_group_ref(mapping, "now", name_map);
        rewrite_single_group_ref(mapping, "dialer-proxy", name_map);
        mapping.insert("x-ultra-port-proxy-subscription".into(), uid.into());
        target_items.push(item);
    }
}

fn rewrite_single_group_ref(mapping: &mut Mapping, key: &str, name_map: &HashMap<String, String>) {
    let Some(value) = mapping.get_mut(key) else {
        return;
    };
    let Some(name) = value.as_str() else {
        return;
    };
    let Some(mapped_name) = name_map.get(name) else {
        return;
    };
    *value = mapped_name.as_str().into();
}

/// 判断一个代理组是否可以静态恢复保存的 now。
///
/// 只恢复仍然存在于该代理组里的节点，避免订阅更新后留下无效 now。
/// provider 型代理组的节点由内核运行时展开，YAML 中通常只有 use 字段，
/// 这里无法静态验证节点列表，因此只要存在 provider 引用就允许恢复保存的 now。
fn group_accepts_saved_now(mapping: &Mapping, saved_now: &str) -> bool {
    let exists_in_proxies = mapping
        .get("proxies")
        .and_then(Value::as_sequence)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(saved_now)));
    let exists_in_all = mapping
        .get("all")
        .and_then(Value::as_sequence)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(saved_now)));
    let has_provider_use = mapping
        .get("use")
        .and_then(Value::as_sequence)
        .is_some_and(|items| !items.is_empty());

    exists_in_proxies || exists_in_all || has_provider_use
}

fn restore_port_scoped_group_now(
    mapping: &mut Mapping,
    group_name: &str,
    selected_map: &HashMap<String, String>,
) -> bool {
    let Some(saved_now) = selected_map.get(group_name) else {
        return false;
    };

    if group_accepts_saved_now(mapping, saved_now.as_str()) {
        mapping.insert("now".into(), saved_now.as_str().into());
        true
    } else {
        false
    }
}

/// 把当前订阅保存的节点选择（profile.selected）静态写回运行时代理组的 now 字段。
///
/// 背景：切换 select 组节点只会更新内核运行时状态与 profile.selected，YAML 本身不带 now。
/// 应用重启 / 强制重载配置（reload_config(true)）时，内核会用 YAML 重新初始化代理组，
/// mihomo 的 store-selected（cache.db）在 force reload 场景不保证恢复，导致 select 组
/// 退回第一个节点。端口代理副本组已有 restore_port_scoped_group_now 兜底；这里对
/// 当前订阅（系统代理 / 虚拟网卡代理使用的顶层组）做同样的静态注入；实际恢复必须通过控制器校验。
async fn restore_current_profile_selected_now(config: &mut Mapping) {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let Some(current_uid) = profiles_arc.get_current().cloned() else {
        return;
    };
    let Ok(current_item) = profiles_arc.get_item(&current_uid) else {
        return;
    };
    let selected_map = selected_entries_to_map(current_item.selected.as_deref());
    apply_saved_now_to_select_groups(config, &selected_map);
}

/// 将 selected_map（组名 -> 节点名）写入 config 中所有 select 型代理组的 now。
/// url-test / fallback 等自动选路组不处理；已失效的节点（不在组内）跳过。
fn apply_saved_now_to_select_groups(config: &mut Mapping, selected_map: &HashMap<String, String>) {
    if selected_map.is_empty() {
        return;
    }
    let Some(groups) = config.get_mut("proxy-groups").and_then(Value::as_sequence_mut) else {
        return;
    };

    for group in groups.iter_mut() {
        let Some(mapping) = group.as_mapping_mut() else {
            continue;
        };
        // 只处理 select 类代理组；url-test / fallback 等由内核自动选路，不应固定 now。
        let is_select = mapping
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case("select"));
        if !is_select {
            continue;
        }
        let Some(name) = mapping.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(saved_now) = selected_map.get(name) else {
            continue;
        };
        if group_accepts_saved_now(mapping, saved_now.as_str()) {
            mapping.insert("now".into(), saved_now.as_str().into());
        }
    }
}

fn rewrite_group_refs(mapping: &mut Mapping, key: &str, name_map: &HashMap<String, String>) {
    let Some(items) = mapping.get_mut(key).and_then(|v| v.as_sequence_mut()) else {
        return;
    };

    for item in items {
        if let Some(name) = item.as_str()
            && let Some(mapped_name) = name_map.get(name)
        {
            *item = mapped_name.as_str().into();
        }
    }
}

fn merge_prefixed_mapping(
    target: &mut Mapping,
    source: &Mapping,
    key: &str,
    name_map: &HashMap<String, String>,
    uid: &str,
) {
    let Some(source_mapping) = source.get(key).and_then(|v| v.as_mapping()) else {
        return;
    };

    let target_value = target
        .entry(key.into())
        .or_insert_with(|| Value::Mapping(Mapping::new()));
    let Some(target_mapping) = target_value.as_mapping_mut() else {
        return;
    };

    for (name, value) in source_mapping {
        let Some(raw_name) = name.as_str() else {
            continue;
        };
        let Some(prefixed_name) = name_map.get(raw_name) else {
            continue;
        };
        let prefixed_key = Value::String(prefixed_name.to_string());
        if target_mapping.contains_key(&prefixed_key) {
            continue;
        }

        let mut value = value.clone();
        if let Some(mapping) = value.as_mapping_mut() {
            mapping.insert("x-ultra-port-proxy-subscription".into(), uid.into());
        }
        target_mapping.insert(prefixed_key, value);
    }
}

async fn read_profile_mapping(item: &PrfItem) -> Result<Mapping> {
    let file = item
        .active_file()
        .ok_or_else(|| anyhow!("failed to get the file field"))?;
    let path = dirs::app_profiles_dir()?.join(file.as_str());
    help::read_mapping(&path).await
}

async fn apply_profile_seq_item(
    profiles: &IProfiles,
    seq_uid: Option<&String>,
    config: Mapping,
    field: &str,
) -> Mapping {
    match read_profile_seq(profiles, seq_uid).await {
        Some(seq) => enhance::seq::use_seq(seq, config, field),
        None => config,
    }
}

async fn read_profile_seq(profiles: &IProfiles, seq_uid: Option<&String>) -> Option<enhance::seq::SeqMap> {
    let file = profiles.get_item(seq_uid?).ok()?.file.as_ref()?;
    let path = dirs::app_profiles_dir().ok()?.join(file.as_str());
    help::read_seq_map(&path).await.ok()
}

fn remove_managed_port_proxy_sub_rules(config: &mut Mapping) {
    let Some(sub_rules_map) = config.get_mut("sub-rules").and_then(|value| value.as_mapping_mut()) else {
        return;
    };

    sub_rules_map.retain(|name, _| {
        name.as_str()
            .is_none_or(|name| !name.starts_with(PORT_PROXY_RULE_PREFIX))
    });
}

/// Mihomo 内核支持的出站协议白名单。
///
/// 内核对未知协议（如 openvpn / shadowtls / v2ray / relay）或字段残缺的节点
/// 会直接让 **整份配置** 校验失败，内核因此拒绝加载配置（表现为退回默认最小
/// 配置、开启代理后无法联网）。此处只保留内核确认可加载的协议，任一个别节点
/// 出问题都不会拖垮整份配置。列表依据随项目捆绑的 ultra-mihomo 实测 +
/// 应用自身 uri-parser 可产生的类型。
const SUPPORTED_PROXY_TYPES: &[&str] = &[
    "http",
    "socks5",
    "ss",
    "ssr",
    "vmess",
    "vless",
    "trojan",
    "hysteria",
    "hysteria2",
    "tuic",
    "wireguard",
    "ssh",
    "anytls",
    "mieru",
    "snell",
    // 内建策略偶尔也会被写进 proxies
    "direct",
    "reject",
];

/// 判断单个节点定义是否能被内核加载。
/// 返回 None 表示可保留；返回 Some(reason) 表示需要隔离。
pub(crate) fn incompatible_proxy_reason(proxy: &Mapping) -> Option<std::string::String> {
    let name = proxy.get("name").and_then(Value::as_str).unwrap_or("");
    let kind = proxy.get("type").and_then(Value::as_str).unwrap_or("");

    if kind.is_empty() {
        return Some(format!("节点[{name}]缺少 type 字段"));
    }
    if !SUPPORTED_PROXY_TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind)) {
        return Some(format!("节点[{name}]协议不受内核支持: {kind}"));
    }
    // WireGuard 必须有本地地址，否则内核报 "missing local address"
    if kind.eq_ignore_ascii_case("wireguard") {
        let has_local_addr = ["ip", "ipv6"].iter().any(|key| {
            proxy
                .get(*key)
                .and_then(Value::as_str)
                .is_some_and(|v| !v.trim().is_empty())
        });
        if !has_local_addr {
            return Some(format!("节点[{name}]的 WireGuard 缺少 ip/ipv6 本地地址"));
        }
    }
    None
}

/// 隔离配置中无法被内核加载的节点，避免单个坏节点导致整份配置校验失败。
///
/// 处理顺序：
/// 1. 找出所有不兼容节点，从 `proxies` 移除；
/// 2. 收集被移除的名字，清理代理组 / 规则 / 子规则 / 监听器对它们的引用，
///    回退到 DIRECT，避免悬空引用（`proxy group: 'X' not found`）再次触发校验失败。
pub(crate) fn quarantine_incompatible_proxies(config: &mut Mapping) {
    let Some(proxies) = config.get("proxies").and_then(Value::as_sequence) else {
        return;
    };

    let incompatible: Vec<(std::string::String, std::string::String)> = proxies
        .iter()
        .filter_map(Value::as_mapping)
        .filter_map(|proxy| {
            incompatible_proxy_reason(proxy).map(|reason| {
                let name = proxy.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                (name, reason)
            })
        })
        .collect();

    if incompatible.is_empty() {
        return;
    }

    for (name, reason) in &incompatible {
        logging!(
            warn,
            Type::Config,
            "已隔离不兼容节点[{name}]，避免影响整份配置: {reason}"
        );
    }
    let removed_names: HashSet<String> = incompatible.into_iter().map(|(name, _)| name.into()).collect();

    // 1. 从 proxies 移除
    if let Some(proxies) = config.get_mut("proxies").and_then(Value::as_sequence_mut) {
        proxies.retain(|proxy| {
            proxy
                .as_mapping()
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .is_none_or(|name| !removed_names.contains(name))
        });
    }

    // 2. 收集剩余有效出站名（proxies + proxy-groups + 内建）
    let mut valid: HashSet<String> = HashSet::with_capacity(64);
    collect_names(config, "proxies", &mut valid);
    collect_names(config, "proxy-groups", &mut valid);
    valid.insert("DIRECT".into());
    valid.insert("REJECT".into());
    valid.insert("REJECT-DROP".into());

    // 3. 清理代理组引用
    if let Some(groups) = config.get_mut("proxy-groups").and_then(Value::as_sequence_mut) {
        for group in groups.iter_mut().filter_map(Value::as_mapping_mut) {
            for key in ["proxies", "all"] {
                if let Some(items) = group.get_mut(key).and_then(Value::as_sequence_mut) {
                    items.retain(|item| {
                        item.as_str()
                            .or_else(|| item.as_mapping().and_then(|m| m.get("name")).and_then(Value::as_str))
                            .is_none_or(|name| valid.contains(name))
                    });
                }
            }
            // now 指向被移除节点时，回退到组内第一个有效节点
            if let Some(now) = group.get("now").and_then(Value::as_str)
                && !valid.contains(now)
            {
                let first = group
                    .get("proxies")
                    .or_else(|| group.get("all"))
                    .and_then(Value::as_sequence)
                    .and_then(|items| items.first())
                    .and_then(|item| {
                        item.as_str()
                            .or_else(|| item.as_mapping().and_then(|m| m.get("name")).and_then(Value::as_str))
                    })
                    .unwrap_or("DIRECT");
                group.insert("now".into(), Value::String(first.to_owned()));
            }
        }
    }

    // 4. 清理规则 / 子规则目标
    if let Some(rules) = config.get_mut("rules").and_then(Value::as_sequence_mut) {
        sanitize_rule_targets(rules, &valid, "DIRECT");
    }
    if let Some(sub_rules) = config.get_mut("sub-rules").and_then(Value::as_mapping_mut) {
        for (_, rules) in sub_rules.iter_mut() {
            if let Some(rules) = rules.as_sequence_mut() {
                sanitize_rule_targets(rules, &valid, "DIRECT");
            }
        }
    }

    // 5. 清理 tunnels / listeners 的 proxy 引用
    sanitize_proxy_sequence(config, "tunnels", &valid);
    sanitize_proxy_sequence(config, "listeners", &valid);
}

fn sanitize_tunnels_proxy(config: &mut Mapping) {
    // tunnels 和 listeners 都可以指定 proxy；运行时生成配置前移除无效引用，避免核心校验失败。
    let should_validate_tunnels = config
        .get("tunnels")
        .and_then(|v| v.as_sequence())
        .is_some_and(|items| proxy_refs_need_validation(items));
    let should_validate_listeners = config
        .get("listeners")
        .and_then(|v| v.as_sequence())
        .is_some_and(|items| proxy_refs_need_validation(items));

    if !should_validate_tunnels && !should_validate_listeners {
        return;
    }

    // 在需要时，收集可用目标（proxies + proxy-groups + 内建）
    let mut valid: HashSet<String> = HashSet::with_capacity(64);
    collect_names(config, "proxies", &mut valid);
    collect_names(config, "proxy-groups", &mut valid);
    collect_legacy_proxy_group_names(config, &mut valid);

    valid.insert("DIRECT".into());
    valid.insert("REJECT".into());

    if should_validate_tunnels {
        sanitize_proxy_sequence(config, "tunnels", &valid);
    }
    if should_validate_listeners {
        sanitize_proxy_sequence(config, "listeners", &valid);
    }
}

fn sanitize_proxy_sequence(config: &mut Mapping, key: &str, valid: &HashSet<String>) {
    let Some(items) = config.get_mut(key).and_then(|v| v.as_sequence_mut()) else {
        return;
    };

    for item in items {
        let Some(mapping) = item.as_mapping_mut() else { continue };

        let Some(proxy_name) = mapping.get("proxy").and_then(|v| v.as_str()) else {
            continue;
        };

        if proxy_name == "DIRECT" || proxy_name == "REJECT" {
            continue;
        }

        if !valid.contains(proxy_name) {
            mapping.remove("proxy");
        }
    }
}

// tunnels/listeners 存在且至少有一条 proxy 需要校验时才返回 true
fn proxy_refs_need_validation(items: &[Value]) -> bool {
    items.iter().any(|item| {
        item.as_mapping()
            .and_then(|t| t.get("proxy"))
            .and_then(|p| p.as_str())
            .is_some_and(|name| name != "DIRECT" && name != "REJECT")
    })
}

fn collect_legacy_proxy_group_names(config: &Mapping, out: &mut HashSet<String>) {
    let Some(groups) = config.get("proxy-groups").and_then(|v| v.as_sequence()) else {
        return;
    };

    for group in groups {
        let Some(mapping) = group.as_mapping() else { continue };
        let Some(sequence) = mapping
            .get("proxies")
            .or_else(|| mapping.get("use"))
            .and_then(|v| v.as_sequence())
        else {
            continue;
        };

        for item in sequence {
            if let Some(name) = item.as_str() {
                out.insert(name.into());
            }
        }
    }
}

fn collect_names(config: &Mapping, list_key: &str, out: &mut HashSet<String>) {
    let Some(Value::Sequence(seq)) = config.get(list_key) else {
        return;
    };

    for item in seq {
        let Value::Mapping(map) = item else {
            continue;
        };
        if let Some(Value::String(n)) = map.get("name")
            && !n.is_empty()
        {
            out.insert(n.into());
        }
    }
}

#[derive(Debug)]
pub enum ConfigType {
    Run,
    Check,
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::mem;

    fn port_rules_fixture(origin_port: u16) -> Mapping {
        let source: Mapping = serde_yaml_ng::from_str("rules: ['MATCH,DIRECT']").unwrap();
        let overrides = serde_json::from_value::<Vec<super::super::port_rules::PortRule>>(serde_json::json!([
            {"kind":"DOMAIN","domain":"over.test","target":"REJECT"},
            {"kind":"DOMAIN-SUFFIX","domain":"other.test","target":"PORT-DEFAULT"}
        ]))
        .unwrap();
        let mut cfg = Mapping::new();
        let valid = HashSet::from(["DIRECT".into(), "REJECT".into()]);
        let conditions: Vec<super::super::port_rules::PortRule> = serde_json::from_value(serde_json::json!([
            {"kind":"DOMAIN-KEYWORD","domain":"MEDIA","target":"REJECT"},
            {"kind":"DST-PORT","port":origin_port,"target":"DIRECT"},
            {"kind":"NETWORK","network":"tcp","target":"REJECT"}
        ]))
        .unwrap();
        let nets: Vec<super::super::port_rules::PortRule> = serde_json::from_value(serde_json::json!([
            {"kind":"IP-CIDR","cidr":"127.0.0.0/8","target":"REJECT"},
            {"kind":"IP-CIDR6","cidr":"::1/128","target":"REJECT"}
        ]))
        .unwrap();
        for (name, rules) in [
            ("port-proxy-d", nets.as_slice()),
            ("port-proxy-a", overrides.as_slice()),
            ("port-proxy-b", &[][..]),
            ("port-proxy-c", conditions.as_slice()),
        ] {
            ensure_port_proxy_sub_rule(&mut cfg, name, Some(&source), None, "DIRECT", &valid, rules).unwrap();
        }
        cfg
    }

    #[test]
    fn mcp_rule_overrides_precede_subscription_only_in_target_port() {
        let cfg = port_rules_fixture(8080);
        let rules = &cfg["sub-rules"];
        let expected = serde_yaml_ng::from_str::<Value>(
            "['DOMAIN,over.test,REJECT','DOMAIN-SUFFIX,other.test,DIRECT','MATCH,DIRECT']",
        )
        .unwrap();
        assert_eq!(rules["port-proxy-a"], expected);
        assert_eq!(
            rules["port-proxy-d"],
            serde_yaml_ng::from_str::<Value>(
                "['IP-CIDR,127.0.0.0/8,REJECT,no-resolve','IP-CIDR6,::1/128,REJECT,no-resolve','MATCH,DIRECT']"
            )
            .unwrap()
        );
        assert_eq!(
            rules["port-proxy-b"],
            serde_yaml_ng::from_str::<Value>("['MATCH,DIRECT']").unwrap()
        );
    }

    #[test]
    #[ignore = "requires python3 and ULTRA_TEST_MIHOMO"]
    fn mcp_rule_overrides_live_listeners() {
        use std::{
            io::{BufRead, BufReader, Write},
            process::{Command, Stdio},
        };
        let mut python = Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../scripts/check-mcp-port-rules.py"
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = std::string::String::new();
        BufReader::new(python.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let origin_port = line.trim().parse::<u16>().unwrap();
        python
            .stdin
            .take()
            .unwrap()
            .write_all(
                serde_json::to_string(&port_rules_fixture(origin_port))
                    .unwrap()
                    .as_bytes(),
            )
            .unwrap();
        assert!(python.wait().unwrap().success());
    }

    #[test]
    fn mcp_shared_subscription_ports_restore_separate_selections() {
        let source: Mapping = serde_yaml_ng::from_str(
            "proxy-groups: [{name: Pick, type: select, proxies: [Fast, Slow]}]\nproxies: [{name: Fast}, {name: Slow}]",
        )
        .unwrap();
        let mut target = Mapping::new();
        let mut owners = GroupOwners::new();
        let mut valid = HashSet::new();
        for (index, (id, node)) in [("A", "Fast"), ("B", "Slow")].into_iter().enumerate() {
            let mut item = IVergePortProxy {
                id: Some(id.into()),
                subscription_uid: Some("R1".into()),
                ..Default::default()
            };
            let group = make_port_proxy_group_name(&item, "sub", "Pick");
            item.selected = Some(vec![PrfSelected {
                name: Some(group.clone()),
                now: Some(node.into()),
            }]);
            let reloaded: IVergePortProxy = serde_yaml_ng::from_str(&serde_yaml_ng::to_string(&item).unwrap()).unwrap();
            merge_port_scoped_proxy_groups(
                &mut target,
                &source,
                &reloaded,
                None,
                "sub",
                &selected_entries_to_map(reloaded.selected.as_deref()),
                &HashMap::new(),
                &mut valid,
                &mut owners,
                &mut InheritedSelections::new(),
            );
            assert_eq!(owners.get(&group), Some(&("R1".into(), Some(id.into()))));
            assert_eq!(target["proxy-groups"][index]["now"].as_str(), Some(node));
        }
        assert_eq!(owners.len(), 2);
        assert_eq!(target["proxy-groups"][0]["now"].as_str(), Some("Fast"));
    }

    #[test]
    #[allow(unused_variables)]
    #[allow(clippy::expect_used)]
    fn test_prfitem_from_merge_size() {
        let merge_item = PrfItem::from_merge(Some("Merge".into())).expect("Failed to create merge item in test");
        let prfitem_size = mem::size_of_val(&merge_item);
        // Boxed version
        let boxed_merge_item = Box::new(merge_item);
        let box_prfitem_size = mem::size_of_val(&boxed_merge_item);
        // The size of Box<T> is always pointer-sized (usually 8 bytes on 64-bit)
        // assert_eq!(box_prfitem_size, mem::size_of::<Box<PrfItem>>());
        assert!(box_prfitem_size < prfitem_size);
    }

    #[test]
    #[allow(unused_variables)]
    fn test_draft_size_non_boxed() {
        let draft = Draft::new(IRuntime::new());
        let iruntime_size = std::mem::size_of_val(&draft);
        assert_eq!(iruntime_size, std::mem::size_of::<Draft<IRuntime>>());
    }

    #[test]
    #[allow(unused_variables)]
    fn test_draft_size_boxed() {
        let draft = Draft::new(Box::new(IRuntime::new()));
        let box_iruntime_size = std::mem::size_of_val(&draft);
        assert_eq!(box_iruntime_size, std::mem::size_of::<Draft<Box<IRuntime>>>());
    }

    fn parse_config(yaml: &str) -> Mapping {
        serde_yaml_ng::from_str(yaml).expect("valid yaml")
    }

    fn group_now<'a>(config: &'a Mapping, name: &str) -> Option<&'a str> {
        config
            .get("proxy-groups")
            .and_then(Value::as_sequence)?
            .iter()
            .find_map(|g| {
                let m = g.as_mapping()?;
                (m.get("name").and_then(Value::as_str) == Some(name))
                    .then(|| m.get("now").and_then(Value::as_str))
                    .flatten()
            })
    }

    #[test]
    fn restore_selected_now_into_select_groups() {
        let mut config = parse_config(
            r"
proxy-groups:
  - name: 节点选择
    type: select
    proxies: [自动选择, 节点A, 节点B]
  - name: 自动选择
    type: url-test
    proxies: [节点A, 节点B]
  - name: 节点B
    type: ss
    server: 1.2.3.4
    port: 443
",
        );
        let mut selected = HashMap::new();
        selected.insert("节点选择".into(), "节点B".into());
        // 非 select 组的保存项不应被写入
        selected.insert("自动选择".into(), "节点A".into());

        apply_saved_now_to_select_groups(&mut config, &selected);

        assert_eq!(group_now(&config, "节点选择"), Some("节点B"));
        assert_eq!(group_now(&config, "自动选择"), None);
    }

    #[test]
    fn restore_selected_now_skips_stale_node() {
        let mut config = parse_config(
            r"
proxy-groups:
  - name: 节点选择
    type: select
    proxies: [节点A, 节点B]
",
        );
        let mut selected = HashMap::new();
        // 保存的节点已被订阅更新删除，不应写入无效 now
        selected.insert("节点选择".into(), "已删除节点".into());

        apply_saved_now_to_select_groups(&mut config, &selected);

        assert_eq!(group_now(&config, "节点选择"), None);
    }

    #[test]
    fn restore_selected_now_handles_provider_group() {
        let mut config = parse_config(
            r"
proxy-groups:
  - name: 节点选择
    type: select
    use: [my-provider]
",
        );
        let mut selected = HashMap::new();
        // provider 型组节点运行时展开，YAML 无 proxies/all，仍允许恢复
        selected.insert("节点选择".into(), "provider节点".into());

        apply_saved_now_to_select_groups(&mut config, &selected);

        assert_eq!(group_now(&config, "节点选择"), Some("provider节点"));
    }

    #[test]
    fn quarantine_removes_incompatible_proxies_and_cleans_refs() {
        let mut config = parse_config(
            r#"
proxies:
  - {name: GoodSS, type: ss, server: 1.2.3.4, port: 443, cipher: aes-128-gcm, password: x}
  - {name: OpenVPNBad, type: openvpn, server: 1.2.3.4, port: 443}
  - {name: ShadowTLSBad, type: shadowtls, server: 1.2.3.4, port: 443}
  - {name: WGBad, type: wireguard, server: 1.2.3.4, port: 443, private-key: k, public-key: p}
  - {name: WGGood, type: wireguard, server: 1.2.3.4, port: 443, private-key: k, public-key: p, ip: 10.0.0.2/32}
proxy-groups:
  - {name: 节点选择, type: select, proxies: [GoodSS, OpenVPNBad, WGBad, WGGood, DIRECT], now: OpenVPNBad}
rules:
  - 'DOMAIN,openvpn.example,OpenVPNBad'
  - 'MATCH,节点选择'
tunnels:
  - {name: t1, network: [tcp], proxy: WGBad}
"#,
        );

        quarantine_incompatible_proxies(&mut config);

        // 仅保留兼容节点：GoodSS 与带地址的 WGGood
        let names = config["proxies"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|p| p.as_mapping().unwrap()["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, ["GoodSS", "WGGood"]);

        // 代理组移除坏节点引用，now 从坏节点回退到组内第一个有效节点
        let group = &config["proxy-groups"][0];
        let members = group["proxies"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(members, ["GoodSS", "WGGood", "DIRECT"]);
        assert_eq!(group["now"].as_str(), Some("GoodSS"));

        // 规则目标从坏节点回退 DIRECT
        assert_eq!(config["rules"][0].as_str(), Some("DOMAIN,openvpn.example,DIRECT"));

        // 隧道 proxy 引用被清理
        assert!(config["tunnels"][0].as_mapping().unwrap().get("proxy").is_none());
    }

    #[test]
    fn quarantine_keeps_config_when_all_proxies_valid() {
        let mut config = parse_config(
            r#"
proxies:
  - {name: GoodSS, type: ss, server: 1.2.3.4, port: 443, cipher: aes-128-gcm, password: x}
  - {name: GoodWG, type: wireguard, server: 1.2.3.4, port: 443, private-key: k, public-key: p, ipv6: fd00::2/128}
proxy-groups:
  - {name: 节点选择, type: select, proxies: [GoodSS, GoodWG]}
"#,
        );
        let before = serde_yaml_ng::to_string(&config).unwrap();
        quarantine_incompatible_proxies(&mut config);
        let after = serde_yaml_ng::to_string(&config).unwrap();
        assert_eq!(before, after);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn global_fallback_finds_current_subscription_port_group() {
        // 复现 bug：7882 绑定当前订阅 sdfox，全局模式错误兜底成 DIRECT。
        // 修复后应从 config 里按 scope 前缀找到 sdfox(Pentest) - sdfox。
        let item = IVergePortProxy {
            id: Some("port-proxy-pentest".into()),
            name: Some("Pentest".into()),
            enabled: Some(true),
            port: Some(7882),
            subscription_uid: Some("RmPBk9IFTGw8".into()),
            subscription_name: Some("sdfox".into()),
            ..Default::default()
        };
        // source_config 退化为整份运行时配置：首组是未加前缀的 sdfox
        let source: Mapping = serde_yaml_ng::from_str(
            r"
proxy-groups:
- name: sdfox
  type: select
  proxies: [自动选择]
",
        )
        .unwrap();
        // config 里是端口级名称
        let config: Mapping = serde_yaml_ng::from_str(
            r"
proxy-groups:
- name: sdfox(Pentest) - sdfox
  type: select
  proxies: [自动选择]
- name: sdfox(Pentest) - 自动选择
  type: url-test
",
        )
        .unwrap();
        let valid: HashSet<String> = ["sdfox(Pentest) - sdfox", "sdfox(Pentest) - 自动选择"]
            .into_iter()
            .map(String::from)
            .collect();

        let target = resolve_global_fallback_target(&item, "sdfox", Some(&source), &config, &valid);
        assert_eq!(
            target.as_deref(),
            Some("sdfox(Pentest) - sdfox"),
            "全局模式应解析到端口级代理组而非 DIRECT"
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn first_port_proxy_group_target_maps_renamed_group() {
        // 复现端口代理全局模式：当前订阅的首组名经 ref_map 映射为端口级名称。
        let source: Mapping = serde_yaml_ng::from_str(
            r"
proxy-groups:
- name: sdfox
  type: select
  proxies: [自动选择]
- name: 自动选择
  type: url-test
",
        )
        .unwrap();
        let mut refs = PortProxyRefMap::default();
        refs.outbound.insert("sdfox".into(), "sdfox(Pentest) - sdfox".into());
        refs.outbound
            .insert("自动选择".into(), "sdfox(Pentest) - 自动选择".into());

        let target = first_port_proxy_group_target(Some(&source), Some(&refs));
        assert_eq!(
            target.as_deref(),
            Some("sdfox(Pentest) - sdfox"),
            "首组应被映射为端口级名称"
        );
    }
}
