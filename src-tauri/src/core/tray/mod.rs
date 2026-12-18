use crate::config::{IProfilePreview, IVerge, IVergePortProxy, PrfItem, PrfSelected, profiles_patch_item_safe};
use crate::core::service;
use crate::core::tray::menu_def::TrayAction;
use crate::module::lightweight;
use crate::process::AsyncHandler;
use crate::singleton;
use crate::utils::window_manager::WindowManager;
use crate::{
    Type, cmd,
    config::Config,
    feat, logging,
    module::lightweight::is_in_lightweight_mode,
    utils::{dirs::find_target_icons, help},
};
use clash_ultra_limiter::{Limiter, SystemClock, SystemLimiter};
use clash_ultra_logging::logging_error;
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri_plugin_clash_ultra_sysinfo::is_current_app_handle_admin;
use tauri_plugin_mihomo::models::{Proxies, ProxyType};
use tokio::fs;

use super::handle;
use anyhow::Result;
use smartstring::alias::String;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tauri::{
    AppHandle, Wry,
    menu::{CheckMenuItem, IsMenuItem, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};

mod menu_def;
#[cfg(target_os = "macos")]
mod speed_task;
use menu_def::{MenuIds, MenuTexts};

// TODO: 是否需要将可变菜单抽离存储起来，后续直接更新对应菜单实例，无需重新创建菜单(待考虑)

const TRAY_CLICK_DEBOUNCE_MS: u64 = 300;
pub const TRAY_ID: &str = "clash-ultra-tray";

#[derive(Clone)]
struct TrayState {}

enum IconKind {
    Common,
    SysProxy,
    Tun,
}

pub struct Tray {
    limiter: SystemLimiter,
    #[cfg(target_os = "macos")]
    speed_controller: speed_task::TraySpeedController,
}

impl TrayState {
    async fn get_tray_icon(verge: &IVerge) -> (bool, Cow<'_, [u8]>) {
        let tun_mode = verge.enable_tun_mode.unwrap_or(false);
        let system_mode = verge.enable_system_proxy.unwrap_or(false);
        let kind = if tun_mode {
            IconKind::Tun
        } else if system_mode {
            IconKind::SysProxy
        } else {
            IconKind::Common
        };
        Self::load_icon(verge, kind).await
    }

    async fn load_icon(verge: &IVerge, kind: IconKind) -> (bool, Cow<'_, [u8]>) {
        let (custom_enabled, icon_name) = match kind {
            IconKind::Common => (verge.common_tray_icon.unwrap_or(false), "common"),
            IconKind::SysProxy => (verge.sysproxy_tray_icon.unwrap_or(false), "sysproxy"),
            IconKind::Tun => (verge.tun_tray_icon.unwrap_or(false), "tun"),
        };

        if custom_enabled
            && let Ok(Some(path)) = find_target_icons(icon_name)
            && let Ok(data) = fs::read(path).await
        {
            return (true, Cow::Owned(data));
        }

        Self::default_icon(verge, kind)
    }

    #[allow(clippy::missing_const_for_fn)]
    fn default_icon(verge: &IVerge, _kind: IconKind) -> (bool, Cow<'_, [u8]>) {
        // 托盘图标统一使用与软件 logo 一致的黑猫剪影（从 icon.png 提取），
        // 不再区分 Common / SysProxy / Tun 三套旧图标，也不再区分单色/彩色：
        // macOS 下通过 set_icon_as_template 让系统按明暗模式自动着色。
        let _ = verge;

        (false, Cow::Borrowed(include_bytes!("../../../icons/tray-icon-cat.png")))
    }
}

impl Default for Tray {
    #[allow(clippy::unwrap_used)]
    fn default() -> Self {
        Self {
            limiter: Limiter::new(Duration::from_millis(TRAY_CLICK_DEBOUNCE_MS), SystemClock),
            #[cfg(target_os = "macos")]
            speed_controller: speed_task::TraySpeedController::new(),
        }
    }
}

singleton!(Tray, TRAY);

impl Tray {
    fn new() -> Self {
        Self::default()
    }

    pub async fn init(&self) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘初始化");
            return Ok(());
        }

        let app_handle = handle::Handle::app_handle();

        match self.create_tray_from_handle(app_handle).await {
            Ok(_) => {
                logging!(info, Type::Tray, "System tray created successfully");
            }
            Err(e) => {
                // Don't return error, let application continue running without tray
                logging!(
                    warn,
                    Type::Tray,
                    "System tray creation failed: {e}, Application will continue running without tray icon",
                );
            }
        }
        Ok(())
    }

    /// 更新托盘点击行为
    pub async fn update_click_behavior(&self) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘点击行为更新");
            return Ok(());
        }

        let app_handle = handle::Handle::app_handle();
        let tray_event = { Config::app_config().await.latest_arc().tray_event.clone() };
        let tray_event = TrayAction::from(tray_event.as_deref().unwrap_or("main_window"));
        let tray = app_handle
            .tray_by_id(TRAY_ID)
            .ok_or_else(|| anyhow::anyhow!("Failed to get main tray"))?;
        match tray_event {
            TrayAction::TrayMenu => tray.set_show_menu_on_left_click(true)?,
            _ => tray.set_show_menu_on_left_click(false)?,
        }
        Ok(())
    }

    /// 更新托盘菜单
    pub async fn update_menu(&self) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘菜单更新");
            return Ok(());
        }
        let app_handle = handle::Handle::app_handle();
        self.update_menu_internal(app_handle).await
    }

    async fn update_menu_internal(&self, app_handle: &AppHandle) -> Result<()> {
        let Some(tray) = app_handle.tray_by_id(TRAY_ID) else {
            logging!(warn, Type::Tray, "Failed to update tray menu: tray not found");
            return Ok(());
        };

        let verge = Config::app_config().await.latest_arc();
        let system_proxy = verge.enable_system_proxy.as_ref().unwrap_or(&false);
        let tun_mode = verge.enable_tun_mode.as_ref().unwrap_or(&false);
        let tun_mode_available =
            is_current_app_handle_admin(app_handle) || service::is_service_available().await.is_ok();
        let mode = {
            Config::clash()
                .await
                .latest_arc()
                .0
                .get("mode")
                .map(|val| val.as_str().unwrap_or("rule"))
                .unwrap_or("rule")
                .to_owned()
        };
        let profiles_config = Config::profiles().await;
        let profiles_arc = profiles_config.latest_arc();
        let profiles_preview = profiles_arc.profiles_preview().unwrap_or_default();
        let is_lightweight_mode = is_in_lightweight_mode();

        logging_error!(
            Type::Tray,
            tray.set_menu(Some(
                create_tray_menu(
                    app_handle,
                    Some(mode.as_str()),
                    *system_proxy,
                    *tun_mode,
                    tun_mode_available,
                    profiles_preview,
                    is_lightweight_mode,
                )
                .await?,
            ))
        );

        logging!(debug, Type::Tray, "托盘菜单更新成功");
        Ok(())
    }

    /// 更新托盘图标
    pub async fn update_icon(&self, verge: &IVerge) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘图标更新");
            return Ok(());
        }

        let app_handle = handle::Handle::app_handle();

        let Some(tray) = app_handle.tray_by_id(TRAY_ID) else {
            logging!(warn, Type::Tray, "Failed to update tray icon: tray not found");
            return Ok(());
        };

        let (_is_custom_icon, icon_bytes) = TrayState::get_tray_icon(verge).await;

        logging_error!(
            Type::Tray,
            tray.set_icon(Some(tauri::image::Image::from_bytes(&icon_bytes)?))
        );

        #[cfg(target_os = "macos")]
        {
            let is_colorful = verge.tray_icon.as_deref().unwrap_or("monochrome") == "colorful";
            logging_error!(Type::Tray, tray.set_icon_as_template(!is_colorful));
        }

        Ok(())
    }

    /// 更新托盘提示
    pub async fn update_tooltip(&self) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘提示更新");
            return Ok(());
        }

        let app_handle = handle::Handle::app_handle();

        let verge = Config::app_config().await.latest_arc();
        let system_proxy = verge.enable_system_proxy.unwrap_or(false);
        let tun_mode = verge.enable_tun_mode.unwrap_or(false);

        let switch_str = |flag: bool| {
            if flag { "on" } else { "off" }
        };

        let mut current_profile_name = "None".into();
        {
            let profiles = Config::profiles().await;
            let profiles = profiles.latest_arc();
            if let Some(current_profile_uid) = profiles.get_current()
                && let Ok(profile) = profiles.get_item(current_profile_uid)
            {
                current_profile_name = match &profile.name {
                    Some(profile_name) => profile_name.to_string(),
                    None => current_profile_name,
                };
            }
        }

        // Get localized strings before using them
        let sys_proxy_text = clash_ultra_i18n::t!("tray.tooltip.systemProxy");
        let tun_text = clash_ultra_i18n::t!("tray.tooltip.tun");
        let profile_text = clash_ultra_i18n::t!("tray.tooltip.profile");

        let v = env!("CARGO_PKG_VERSION");
        let reassembled_version = v.split_once('+').map_or_else(
            || v.into(),
            |(main, rest)| format!("{main}+{}", rest.split('.').next().unwrap_or("")),
        );

        let mut tooltip = format!(
            "Clash Ultra {}\n{}: {}\n{}: {}\n{}: {}",
            reassembled_version,
            sys_proxy_text,
            switch_str(system_proxy),
            tun_text,
            switch_str(tun_mode),
            profile_text,
            current_profile_name
        );

        // 静默下载更新期间，在 tooltip 顶部显示下载进度
        if let Some((version, percent)) = crate::core::updater::current_download_progress() {
            let progress_text = clash_ultra_i18n::t!(
                "tray.tooltip.updateDownload",
                version = version.as_str(),
                percent = percent.to_string()
            );
            tooltip = format!("{progress_text}\n{tooltip}");
        }

        let Some(tray) = app_handle.tray_by_id(TRAY_ID) else {
            logging!(warn, Type::Tray, "Failed to update tray tooltip: tray not found");
            return Ok(());
        };

        logging_error!(Type::Tray, tray.set_tooltip(Some(&tooltip)));

        Ok(())
    }

    pub async fn update_part(&self) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘局部更新");
            return Ok(());
        }
        let verge = Config::app_config().await.data_arc();
        self.update_menu().await?;
        self.update_icon(&verge).await?;
        #[cfg(target_os = "macos")]
        self.update_speed_task(verge.enable_tray_speed.unwrap_or(false));
        self.update_tooltip().await?;
        Ok(())
    }

    pub async fn update_menu_and_icon(&self) {
        logging_error!(Type::Tray, self.update_menu().await);
        let verge = Config::app_config().await.data_arc();
        logging_error!(Type::Tray, self.update_icon(&verge).await);
    }

    async fn create_tray_from_handle(&self, app_handle: &AppHandle) -> Result<()> {
        if handle::Handle::global().is_exiting() {
            logging!(debug, Type::Tray, "应用正在退出，跳过托盘创建");
            return Ok(());
        }

        logging!(info, Type::Tray, "正在从AppHandle创建系统托盘");

        let verge = Config::app_config().await.data_arc();

        let icon_bytes = TrayState::get_tray_icon(&verge).await.1;
        let icon = tauri::image::Image::from_bytes(&icon_bytes)?;

        #[cfg(target_os = "linux")]
        let builder = TrayIconBuilder::with_id(TRAY_ID).icon(icon).icon_as_template(false);

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let show_menu_on_left_click = verge.tray_event.as_ref().is_some_and(|v| v == "tray_menu");

        #[cfg(not(target_os = "linux"))]
        let mut builder = TrayIconBuilder::with_id(TRAY_ID).icon(icon).icon_as_template(false);
        #[cfg(target_os = "macos")]
        {
            let is_monochrome = verge.tray_icon.as_ref().is_none_or(|v| v == "monochrome");
            builder = builder.icon_as_template(is_monochrome);
        }

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            if !show_menu_on_left_click {
                builder = builder.show_menu_on_left_click(false);
            }
        }

        let tray = builder.build(app_handle)?;
        tray.on_tray_icon_event(on_tray_icon_event);
        tray.on_menu_event(on_menu_event);
        Ok(())
    }

    fn should_handle_tray_click(&self) -> bool {
        let allow = self.limiter.check();
        if !allow {
            logging!(debug, Type::Tray, "tray click rate limited");
        }
        allow
    }

    /// 根据配置统一更新托盘速率采集任务状态（macOS）
    #[cfg(target_os = "macos")]
    pub fn update_speed_task(&self, enable_tray_speed: bool) {
        self.speed_controller.update_task(enable_tray_speed);
    }
}

fn create_hotkeys(hotkeys: &Option<Vec<String>>) -> HashMap<&str, &str> {
    hotkeys
        .as_ref()
        .map(|h| {
            h.iter()
                .filter_map(|item| {
                    let mut parts = item.split(',');
                    match (parts.next(), parts.next()) {
                        (Some(func), Some(key)) => {
                            // 托盘菜单中的 `accelerator` 属性，在 Linux/Windows 中都不支持小键盘按键的解析
                            if key.to_uppercase().contains("NUMPAD") {
                                None
                            } else {
                                Some((func, key))
                            }
                        }
                        _ => None,
                    }
                })
                .collect::<HashMap<&str, &str>>()
        })
        .unwrap_or_default()
}

const PROFILE_ID_PREFIX: &str = "profiles_";
/// 节点菜单项 id 前缀。运行时组名/节点名可能含 `_`，用不可见分隔符避免解析歧义。
const NODE_ID_PREFIX: &str = "proxynode_";
const NODE_ID_SEP: char = '\u{1f}';
const PORT_PROXY_ID_PREFIX: &str = "portproxy_";
/// 静态订阅的预设节点 id 前缀：走 profile.selected 预设，不调用内核 API。
const PRESET_NODE_ID_PREFIX: &str = "presetnode_";

const SYS_SUB_ID_PREFIX: &str = "syssub_";
const TUN_SUB_ID_PREFIX: &str = "tunsub_";
const PORT_SUB_ID_PREFIX: &str = "portsub_";

/// 可切换的订阅入口：启用的订阅 + 当前订阅 + 额外指定项（避免当前绑定项不在列表里）
fn selectable_entry_profiles<'a>(
    profiles_preview: &'a [IProfilePreview<'a>],
    verge: &IVerge,
    extra: Option<&str>,
) -> Vec<&'a IProfilePreview<'a>> {
    let enabled: HashSet<&str> = verge
        .enabled_profile_uids
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();
    let current_uid = profiles_preview
        .iter()
        .find(|profile| profile.is_current)
        .map(|profile| profile.uid.as_str());
    profiles_preview
        .iter()
        .filter(|profile| {
            let uid = profile.uid.as_str();
            enabled.contains(uid) || Some(uid) == current_uid || Some(uid) == extra
        })
        .collect()
}

/// 生成「选择一个订阅」的勾选菜单项
fn build_profile_check_items(
    app_handle: &AppHandle,
    profiles: &[&IProfilePreview<'_>],
    selected_uid: Option<&str>,
    id_of: impl Fn(&str) -> String,
) -> Vec<CheckMenuItem<Wry>> {
    profiles
        .iter()
        .filter_map(|profile| {
            CheckMenuItem::with_id(
                app_handle,
                id_of(profile.uid),
                profile.name.as_str(),
                true,
                Some(profile.uid.as_str()) == selected_uid,
                None::<&str>,
            )
            .ok()
        })
        .collect()
}

/// 生成「选择一个订阅」的勾选菜单项，允许自定义显示名（端口代理下同名订阅带端口代理名）
fn build_profile_check_items_labeled(
    app_handle: &AppHandle,
    profiles: &[&IProfilePreview<'_>],
    selected_uid: Option<&str>,
    id_of: impl Fn(&str) -> String,
    label_of: impl Fn(&IProfilePreview<'_>) -> std::string::String,
) -> Vec<CheckMenuItem<Wry>> {
    profiles
        .iter()
        .filter_map(|profile| {
            CheckMenuItem::with_id(
                app_handle,
                id_of(profile.uid),
                label_of(profile),
                true,
                Some(profile.uid.as_str()) == selected_uid,
                None::<&str>,
            )
            .ok()
        })
        .collect()
}

/// 入口菜单标题：勾选项（✓）表示当前生效，并附带正在使用的订阅名
fn active_entry_label(base: &str, active: bool, sub_name: &str) -> std::string::String {
    if !active {
        return base.to_string();
    }
    if sub_name.is_empty() {
        format!("✓ {base}")
    } else {
        format!("✓ {base} ({sub_name})")
    }
}

/// 节点菜单里的延迟文本；无延迟数据时显示 `-ms`
fn node_delay_text(proxy_data: Option<&Proxies>, runtime_name: &str) -> std::string::String {
    proxy_data
        .and_then(|data| data.proxies.get(runtime_name))
        .and_then(|proxy| proxy.history.last())
        .map(|history| match history.delay {
            0 => "-ms".into(),
            delay if delay >= 10000 => "-ms".into(),
            delay => format!("{delay}ms"),
        })
        .unwrap_or_else(|| "-ms".into())
}

#[derive(Clone)]
struct ProxyNodeView {
    display: std::string::String,
    runtime: std::string::String,
    selected: bool,
    delay: std::string::String,
    /// 运行时存在的节点可点击切换；静态展示的节点不可点击
    clickable: bool,
    /// 静态订阅预设节点：非空时为订阅 uid，点击写入该订阅的 selected
    preset_uid: Option<std::string::String>,
}

#[derive(Clone)]
struct ProxyGroupView {
    display: std::string::String,
    /// 运行时真实组名（带订阅前缀），用于切换节点
    runtime: std::string::String,
    nodes: Vec<ProxyNodeView>,
    order: usize,
}

#[derive(Clone)]
struct SubscriptionProxyView {
    uid: std::string::String,
    label: std::string::String,
    in_use: bool,
    groups: Vec<ProxyGroupView>,
}

type GroupOrderMap = HashMap<smartstring::SmartString<smartstring::LazyCompact>, usize>;

/// 去掉运行时名称的订阅前缀，得到菜单显示名
fn display_without_prefix(name: &str, prefixes: &[std::string::String]) -> std::string::String {
    for prefix in prefixes {
        if !prefix.is_empty()
            && let Some(rest) = name.strip_prefix(prefix.as_str())
        {
            return rest.into();
        }
    }
    name.into()
}

/// 从运行时 `get_proxies()` 中按订阅前缀收集代理组和节点。
/// 当前订阅前缀为空，其他订阅为 `{订阅名} - `，端口代理为 `{订阅名}({端口代理名}) - `。
fn runtime_group_views(
    proxy_data: Option<&Proxies>,
    prefixes: &[std::string::String],
    all_nonempty_prefixes: &[std::string::String],
    order_map: Option<&GroupOrderMap>,
) -> Vec<ProxyGroupView> {
    let Some(data) = proxy_data else {
        return Vec::new();
    };
    let mut groups: Vec<ProxyGroupView> = Vec::new();
    for (name, proxy) in &data.proxies {
        let Some(all) = proxy.all.as_ref() else {
            continue;
        };
        if all.is_empty() || proxy.hidden.unwrap_or_default() {
            continue;
        }
        // 归属判定：只看非空前缀，且取最长匹配（all_nonempty_prefixes 已按长度降序）。
        // 若命中某个非空前缀，该组属于拥有此前缀的订阅；否则属于主订阅（空前缀）。
        let matched_prefix = all_nonempty_prefixes
            .iter()
            .find(|prefix| name.starts_with(prefix.as_str()));
        let (belongs, effective_prefix) = match matched_prefix {
            Some(prefix) => (prefixes.iter().any(|own| own == prefix), prefix.as_str()),
            None => (prefixes.iter().any(|own| own.is_empty()), ""),
        };
        if !belongs {
            continue;
        }
        let prefix = effective_prefix.to_owned();
        let display = display_without_prefix(name, std::slice::from_ref(&prefix));
        let now = proxy.now.as_deref().unwrap_or_default();
        // 只有 Selector（手动选择）组的节点可点击切换；
        // URLTest / Fallback / LoadBalance 等自动选择组的节点只展示当前选中，不可手动切换。
        let clickable = matches!(proxy.proxy_type, ProxyType::Selector);
        let nodes = all
            .iter()
            .map(|node_name| ProxyNodeView {
                display: display_without_prefix(node_name, std::slice::from_ref(&prefix)),
                selected: node_name == now,
                delay: node_delay_text(Some(data), node_name),
                runtime: node_name.clone(),
                clickable,
                preset_uid: None,
            })
            .collect();
        let order = order_map
            .and_then(|map| map.get(display.as_str()).copied())
            .or_else(|| order_map.and_then(|map| map.get(name.as_str()).copied()))
            .unwrap_or(usize::MAX);
        groups.push(ProxyGroupView {
            display,
            runtime: name.clone(),
            nodes,
            order,
        });
    }
    groups.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.display.cmp(&b.display)));
    groups
}

/// 未使用的订阅没有运行时节点，从其配置文件静态读取代理组和节点（仅用于展示/预设）。
/// 与节点页一致：只有 select 类型的组可选中，其余（url-test/fallback/load-balance）仅展示。
async fn static_group_views(uid: &str) -> Vec<ProxyGroupView> {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let Ok(item) = profiles_arc.get_item(uid) else {
        return Vec::new();
    };
    let Ok(content) = item.read_file().await else {
        return Vec::new();
    };
    let Ok(mapping) = serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(&content) else {
        return Vec::new();
    };
    // 恢复该订阅已保存的预设选择：组名 -> 节点名
    let saved_selected: HashMap<&str, &str> = item
        .selected
        .as_ref()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| Some((entry.name.as_deref()?, entry.now.as_deref()?)))
                .collect()
        })
        .unwrap_or_default();

    let Some(groups) = mapping.get("proxy-groups").and_then(|value| value.as_sequence()) else {
        return Vec::new();
    };
    groups
        .iter()
        .enumerate()
        .filter_map(|(order, group)| {
            let name = group.get("name")?.as_str()?;
            let group_type = group.get("type").and_then(|value| value.as_str()).unwrap_or("");
            // 与节点页一致：仅 select 组可手动选择
            let clickable = group_type.eq_ignore_ascii_case("select");
            let now = saved_selected.get(name).copied().unwrap_or("");
            let nodes = group
                .get("proxies")?
                .as_sequence()?
                .iter()
                .filter_map(|node| node.as_str())
                .filter(|node| !matches!(*node, "DIRECT" | "REJECT" | "REJECT-DROP"))
                .map(|node| ProxyNodeView {
                    display: node.into(),
                    runtime: node.into(),
                    selected: node == now,
                    delay: "-ms".into(),
                    clickable,
                    preset_uid: if clickable { Some(uid.into()) } else { None },
                })
                .collect::<Vec<_>>();
            if nodes.is_empty() {
                return None;
            }
            Some(ProxyGroupView {
                display: name.into(),
                runtime: name.into(),
                nodes,
                order,
            })
        })
        .collect()
}

/// 端口代理显示名，与节点页 getPortProxyDisplayName 一致
fn port_proxy_display_name(item: &IVergePortProxy) -> std::string::String {
    item.name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| item.port.map(|port| port.to_string()))
        .or_else(|| item.id.as_deref().map(str::to_owned))
        .unwrap_or_else(|| "端口代理".into())
}

/// 构造订阅菜单的全部视图，与节点页 `proxyViews` 一一对应。
/// - 只列「远程 / 本地 / 组合」且已启用的订阅
/// - 订阅被端口代理使用时拆成端口代理视图（同一订阅多个端口代理时标签带端口代理名）
/// - 仅「正在使用」的订阅打勾：端口代理模式看被启用的端口代理，否则看系统/TUN 实际绑定
async fn build_subscription_views(
    profiles_preview: &[IProfilePreview<'_>],
    verge: &IVerge,
    proxy_data: Option<&Proxies>,
    order_map: Option<&GroupOrderMap>,
) -> Vec<SubscriptionProxyView> {
    let current_uid = profiles_preview
        .iter()
        .find(|profile| profile.is_current)
        .map(|profile| profile.uid.as_str());
    let enabled: HashSet<&str> = verge
        .enabled_profile_uids
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();

    // 与节点页 enabledProfiles 一致
    let enabled_profiles: Vec<_> = profiles_preview
        .iter()
        .filter(|profile| {
            matches!(profile.profile_type, "remote" | "local" | "combo") && enabled.contains(profile.uid.as_str())
        })
        .collect();
    let enabled_uid_set: HashSet<&str> = enabled_profiles.iter().map(|profile| profile.uid.as_str()).collect();

    let system_enabled = verge.enable_system_proxy.unwrap_or(false);
    let tun_enabled = verge.enable_tun_mode.unwrap_or(false);
    let port_mode_active = !system_enabled && !tun_enabled;

    // 与节点页 enabledPortProxies 一致：仅端口代理模式激活时才有端口代理视图
    let enabled_port_proxies: Vec<_> = if port_mode_active {
        verge
            .port_proxies
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter(|item| {
                item.enabled.unwrap_or(false)
                    && item.port.is_some()
                    && item
                        .subscription_uid
                        .as_deref()
                        .is_some_and(|uid| enabled_uid_set.contains(uid))
            })
            .collect()
    } else {
        Vec::new()
    };

    // 与节点页 usedProfileUidSet 一致：只有正在使用的订阅打勾
    let used_uids: HashSet<&str> = if port_mode_active {
        enabled_port_proxies
            .iter()
            .filter_map(|item| item.subscription_uid.as_deref())
            .collect()
    } else {
        let running = if system_enabled {
            verge.system_proxy_profile_uid.as_deref()
        } else {
            verge.tun_proxy_profile_uid.as_deref()
        };
        let chosen = running
            .filter(|uid| enabled_uid_set.contains(uid))
            .or_else(|| current_uid.filter(|uid| enabled_uid_set.contains(uid)))
            .or_else(|| enabled_profiles.first().map(|profile| profile.uid.as_str()));
        chosen.into_iter().collect()
    };

    // 收集全部非空前缀并按长度降序，供最长前缀归属判定
    let mut all_nonempty_prefixes: Vec<std::string::String> = Vec::new();
    for profile in &enabled_profiles {
        if Some(profile.uid.as_str()) != current_uid {
            all_nonempty_prefixes.push(format!("{} - ", profile.name).into());
        }
    }
    for item in &enabled_port_proxies {
        if let Some(sub_uid) = item.subscription_uid.as_deref() {
            let sub_name = enabled_profiles
                .iter()
                .find(|profile| profile.uid.as_str() == sub_uid)
                .map(|profile| profile.name.as_str())
                .unwrap_or(sub_uid);
            all_nonempty_prefixes.push(format!("{}({}) - ", sub_name, port_proxy_display_name(item)).into());
        }
    }
    all_nonempty_prefixes.sort_by(|a, b| b.len().cmp(&a.len()));
    all_nonempty_prefixes.dedup();

    let mut views: Vec<SubscriptionProxyView> = Vec::new();
    for profile in &enabled_profiles {
        let uid = profile.uid.as_str();
        let port_views: Vec<_> = enabled_port_proxies
            .iter()
            .filter(|item| item.subscription_uid.as_deref() == Some(uid))
            .collect();

        if !port_views.is_empty() {
            // 订阅被端口代理使用：拆成端口代理视图，与节点页 portProxyViews 对应。
            // 同一订阅被多个端口代理使用时，标签带端口代理名以便区分。
            let multi = port_views.len() > 1;
            for item in port_views {
                let port_name = port_proxy_display_name(item);
                let runtime_label = format!("{}({})", profile.name, port_name);
                let label = if multi {
                    runtime_label.clone()
                } else {
                    profile.name.to_string()
                };
                let prefix = format!("{} - ", runtime_label);
                let mut groups = runtime_group_views(
                    proxy_data,
                    std::slice::from_ref(&prefix),
                    &all_nonempty_prefixes,
                    order_map,
                );
                if groups.is_empty() {
                    groups = static_group_views(uid).await;
                }
                let key = item
                    .id
                    .as_deref()
                    .map(str::to_owned)
                    .or_else(|| item.port.map(|port| format!("port_{port}")))
                    .unwrap_or_else(|| port_name.clone());
                views.push(SubscriptionProxyView {
                    uid: format!("{uid}#port#{key}"),
                    label,
                    in_use: used_uids.contains(uid),
                    groups,
                });
            }
        } else {
            // 普通订阅视图
            let prefix: std::string::String = if Some(uid) == current_uid {
                std::string::String::new()
            } else {
                format!("{} - ", profile.name).into()
            };
            let mut groups = runtime_group_views(
                proxy_data,
                std::slice::from_ref(&prefix),
                &all_nonempty_prefixes,
                order_map,
            );
            if groups.is_empty() {
                groups = static_group_views(uid).await;
            }
            views.push(SubscriptionProxyView {
                uid: uid.into(),
                label: profile.name.to_string(),
                in_use: used_uids.contains(uid),
                groups,
            });
        }
    }
    views
}

/// 构造「订阅 ▸ 代理组 ▸ 节点」菜单
fn create_subscription_proxy_menu(
    app_handle: &AppHandle,
    views: Vec<SubscriptionProxyView>,
    text: &str,
) -> Result<Option<Submenu<Wry>>> {
    let mut subscription_submenus: Vec<Submenu<Wry>> = Vec::new();

    for view in views {
        let mut group_submenus: Vec<Submenu<Wry>> = Vec::new();
        for group in view.groups {
            let node_items: Vec<CheckMenuItem<Wry>> = group
                .nodes
                .iter()
                .map(|node| {
                    // 静态订阅的 select 组节点走预设选择（写 profile.selected），
                    // 运行时节点走内核 API；用不同 id 前缀分流，避免组名冲突。
                    let id = if let Some(uid) = node.preset_uid.as_deref() {
                        format!(
                            "{PRESET_NODE_ID_PREFIX}{uid}{NODE_ID_SEP}{}{NODE_ID_SEP}{}",
                            group.runtime, node.runtime
                        )
                    } else {
                        format!("{NODE_ID_PREFIX}{}{NODE_ID_SEP}{}", group.runtime, node.runtime)
                    };
                    CheckMenuItem::with_id(
                        app_handle,
                        id,
                        format!("{}   | {}", node.display, node.delay),
                        node.clickable,
                        node.selected,
                        None::<&str>,
                    )
                })
                .collect::<tauri::Result<Vec<_>>>()?;
            let node_refs: Vec<&dyn IsMenuItem<Wry>> =
                node_items.iter().map(|item| item as &dyn IsMenuItem<Wry>).collect();
            group_submenus.push(Submenu::with_id_and_items(
                app_handle,
                format!("{NODE_ID_PREFIX}group{NODE_ID_SEP}{}", group.runtime),
                group.display.clone(),
                true,
                &node_refs,
            )?);
        }
        let group_refs: Vec<&dyn IsMenuItem<Wry>> = group_submenus
            .iter()
            .map(|submenu| submenu as &dyn IsMenuItem<Wry>)
            .collect();
        let label = if view.in_use {
            format!("✓ {}", view.label)
        } else {
            view.label.to_string()
        };
        subscription_submenus.push(Submenu::with_id_and_items(
            app_handle,
            format!("{PROFILE_ID_PREFIX}{}", view.uid),
            label,
            true,
            &group_refs,
        )?);
    }

    if subscription_submenus.is_empty() {
        return Ok(None);
    }
    let refs: Vec<&dyn IsMenuItem<Wry>> = subscription_submenus
        .iter()
        .map(|submenu| submenu as &dyn IsMenuItem<Wry>)
        .collect();
    Ok(Some(Submenu::with_id_and_items(
        app_handle,
        MenuIds::PROFILES,
        text,
        true,
        &refs,
    )?))
}

async fn create_tray_menu(
    app_handle: &AppHandle,
    _mode: Option<&str>,
    system_proxy_enabled: bool,
    tun_mode_enabled: bool,
    tun_mode_available: bool,
    profiles_preview: Vec<IProfilePreview<'_>>,
    is_lightweight_mode: bool,
) -> Result<tauri::menu::Menu<Wry>> {
    let proxy_nodes_data = tokio::time::timeout(
        Duration::from_millis(1000),
        handle::Handle::mihomo().await.get_proxies(),
    )
    .await
    .map_or(None, |res| res.ok());

    let runtime_proxy_groups_order = cmd::get_runtime_config()
        .await
        .map_err(|e| {
            logging!(
                error,
                Type::Cmd,
                "Failed to fetch runtime proxy groups for tray menu: {e}"
            );
        })
        .ok()
        .flatten()
        .map(|config| {
            config
                .get("proxy-groups")
                .and_then(|groups| groups.as_sequence())
                .map(|groups| {
                    groups
                        .iter()
                        .filter_map(|group| group.get("name"))
                        .filter_map(|name| name.as_str())
                        .map(|name| name.into())
                        .collect::<Vec<String>>()
                })
                .unwrap_or_default()
        });

    let proxy_group_order_map: Option<HashMap<smartstring::SmartString<smartstring::LazyCompact>, usize>> =
        runtime_proxy_groups_order.as_ref().map(|group_names| {
            group_names
                .iter()
                .enumerate()
                .map(|(index, name)| (name.clone(), index))
                .collect::<HashMap<String, usize>>()
        });

    let verge_settings = Config::app_config().await.latest_arc();
    // 提前构建订阅视图：static_group_views 内部有 await，必须放在任何菜单项引用之前，
    // 避免非 Send 的菜单项引用跨越 await 导致 future 无法跨线程。
    let subscription_views = build_subscription_views(
        &profiles_preview,
        &verge_settings,
        proxy_nodes_data.as_ref(),
        proxy_group_order_map.as_ref(),
    )
    .await;
    let version = env!("CARGO_PKG_VERSION");
    let hotkeys = create_hotkeys(&verge_settings.hotkeys);
    let texts = MenuTexts::new();

    let open_window = MenuItem::with_id(
        app_handle,
        MenuIds::DASHBOARD,
        &texts.dashboard,
        true,
        hotkeys.get("open_or_close_dashboard").copied(),
    )?;

    // ── 代理菜单：系统代理 / 端口代理 / 虚拟网卡代理（互斥） ──
    let profile_name = |uid: Option<&str>| -> Option<std::string::String> {
        let uid = uid?;
        profiles_preview
            .iter()
            .find(|profile| profile.uid.as_str() == uid)
            .map(|profile| profile.name.to_string())
    };
    let current_uid = profiles_preview
        .iter()
        .find(|profile| profile.is_current)
        .map(|profile| profile.uid.as_str());

    // 三入口互斥：异常配置出现多个启用时，按 系统代理 > 端口代理 > 虚拟网卡 只标记一个
    let sys_enabled = system_proxy_enabled;
    let port_enabled = verge_settings
        .port_proxies
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|item| item.enabled.unwrap_or(false));
    let tun_enabled = tun_mode_enabled && tun_mode_available;
    let sys_active = sys_enabled;
    let port_active = port_enabled && !sys_enabled;
    let tun_active = tun_enabled && !sys_enabled && !port_enabled;

    // ── 系统代理：勾选后才显示下一级「启用的订阅」，第一项直接是订阅 ──
    let sys_uid = verge_settings.system_proxy_profile_uid.as_deref().or(current_uid);
    let sys_sub = profile_name(sys_uid).unwrap_or_default();
    let sys_label = active_entry_label(&texts.system_proxy, sys_active, &sys_sub);
    let sys_profiles = selectable_entry_profiles(&profiles_preview, &verge_settings, sys_uid);
    let sys_items = build_profile_check_items(app_handle, &sys_profiles, sys_uid, |uid| {
        format!("{SYS_SUB_ID_PREFIX}{uid}").into()
    });
    let sys_refs: Vec<&dyn IsMenuItem<Wry>> = sys_items.iter().map(|item| item as &dyn IsMenuItem<Wry>).collect();
    let system_proxy_menu =
        Submenu::with_id_and_items(app_handle, "tray_system_proxy_menu", sys_label, true, &sys_refs)?;

    // ── 端口代理：勾选后显示「启用的端口代理」，每个端口代理下第一项直接是订阅 ──
    let mut port_proxy_submenus: Vec<Submenu<Wry>> = Vec::new();
    let enabled_port_proxies: Vec<_> = verge_settings
        .port_proxies
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|item| item.enabled.unwrap_or(false))
        .collect();
    // 与订阅菜单一致：同一订阅被多个端口代理使用时，订阅项名带端口代理名以便区分
    let mut port_count_by_uid: HashMap<&str, usize> = HashMap::new();
    for item in &enabled_port_proxies {
        if let Some(uid) = item.subscription_uid.as_deref() {
            *port_count_by_uid.entry(uid).or_insert(0) += 1;
        }
    }
    let port_label = active_entry_label(&texts.port_proxies, port_active, &std::string::String::new());
    for item in &enabled_port_proxies {
        // 端口代理选项只显示端口代理自身名称，不附加正在使用的订阅名
        let proxy_name = item
            .name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| item.port.map(|port| port.to_string()))
            .or_else(|| item.id.as_deref().map(str::to_owned))
            .unwrap_or_else(|| "端口代理".into());
        let label = proxy_name.clone();
        let id = item
            .id
            .as_deref()
            .map(str::to_owned)
            .or_else(|| item.port.map(|port| format!("port_{port}")))
            .unwrap_or_else(|| label.clone());
        let pp_profiles =
            selectable_entry_profiles(&profiles_preview, &verge_settings, item.subscription_uid.as_deref());
        let cur_proxy_name = proxy_name.clone();
        let pp_items = build_profile_check_items_labeled(
            app_handle,
            &pp_profiles,
            item.subscription_uid.as_deref(),
            |uid| format!("{PORT_SUB_ID_PREFIX}{id}{NODE_ID_SEP}{uid}").into(),
            |profile| {
                let multi = port_count_by_uid.get(profile.uid.as_str()).copied().unwrap_or(0) > 1;
                if multi {
                    format!("{}({})", profile.name, cur_proxy_name)
                } else {
                    profile.name.to_string()
                }
            },
        );
        let pp_refs: Vec<&dyn IsMenuItem<Wry>> = pp_items.iter().map(|item| item as &dyn IsMenuItem<Wry>).collect();
        if let Ok(submenu) = Submenu::with_id_and_items(
            app_handle,
            format!("tray_port_proxy_menu{NODE_ID_SEP}{id}"),
            &label,
            true,
            &pp_refs,
        ) {
            port_proxy_submenus.push(submenu);
        }
    }
    let port_refs: Vec<&dyn IsMenuItem<Wry>> = port_proxy_submenus
        .iter()
        .map(|submenu| submenu as &dyn IsMenuItem<Wry>)
        .collect();
    let port_proxies_submenu =
        Submenu::with_id_and_items(app_handle, MenuIds::PORT_PROXIES, port_label, true, &port_refs)?;

    // ── 虚拟网卡代理：勾选后才显示下一级「启用的订阅」，第一项直接是订阅 ──
    let tun_uid = verge_settings.tun_proxy_profile_uid.as_deref().or(current_uid);
    let tun_sub = profile_name(tun_uid).unwrap_or_default();
    let tun_label = active_entry_label(&texts.tun_mode, tun_active, &tun_sub);
    let tun_profiles = selectable_entry_profiles(&profiles_preview, &verge_settings, tun_uid);
    let tun_items = build_profile_check_items(app_handle, &tun_profiles, tun_uid, |uid| {
        format!("{TUN_SUB_ID_PREFIX}{uid}").into()
    });
    let tun_refs: Vec<&dyn IsMenuItem<Wry>> = tun_items.iter().map(|item| item as &dyn IsMenuItem<Wry>).collect();
    let tun_menu = Submenu::with_id_and_items(app_handle, "tray_tun_menu", tun_label, tun_mode_available, &tun_refs)?;

    let proxy_menu_items: Vec<&dyn IsMenuItem<Wry>> = vec![&system_proxy_menu, &port_proxies_submenu, &tun_menu];
    let proxies_menu =
        Submenu::with_id_and_items(app_handle, MenuIds::PROXIES, &texts.proxies, true, &proxy_menu_items)?;

    // ── 订阅菜单：所有订阅 → 代理组 → 节点 ──
    let subscription_menu = create_subscription_proxy_menu(app_handle, subscription_views, &texts.profiles)?;

    let close_all_connections = MenuItem::with_id(
        app_handle,
        MenuIds::CLOSE_ALL_CONNECTIONS,
        &texts.close_all_connections,
        true,
        None::<&str>,
    )?;
    let lightweight_mode = CheckMenuItem::with_id(
        app_handle,
        MenuIds::LIGHTWEIGHT_MODE,
        &texts.lightweight_mode,
        true,
        is_lightweight_mode,
        hotkeys.get("entry_lightweight_mode").copied(),
    )?;
    let copy_env = MenuItem::with_id(app_handle, MenuIds::COPY_ENV, &texts.copy_env, true, None::<&str>)?;
    let open_app_dir = MenuItem::with_id(app_handle, MenuIds::CONF_DIR, &texts.conf_dir, true, None::<&str>)?;
    let open_core_dir = MenuItem::with_id(app_handle, MenuIds::CORE_DIR, &texts.core_dir, true, None::<&str>)?;
    let open_logs_dir = MenuItem::with_id(app_handle, MenuIds::LOGS_DIR, &texts.logs_dir, true, None::<&str>)?;
    let open_app_log = MenuItem::with_id(app_handle, MenuIds::APP_LOG, &texts.app_log, true, None::<&str>)?;
    let open_core_log = MenuItem::with_id(app_handle, MenuIds::CORE_LOG, &texts.core_log, true, None::<&str>)?;
    let open_dir = Submenu::with_id_and_items(
        app_handle,
        MenuIds::OPEN_DIR,
        &texts.open_dir,
        true,
        &[
            &open_app_dir,
            &open_core_dir,
            &open_logs_dir,
            &open_app_log,
            &open_core_log,
        ],
    )?;
    let restart_clash = MenuItem::with_id(
        app_handle,
        MenuIds::RESTART_CLASH,
        &texts.restart_clash,
        true,
        None::<&str>,
    )?;
    let restart_app = MenuItem::with_id(app_handle, MenuIds::RESTART_APP, &texts.restart_app, true, None::<&str>)?;
    let app_version = MenuItem::with_id(
        app_handle,
        MenuIds::APP_VERSION,
        format!("{} {version}", texts.app_version),
        true,
        None::<&str>,
    )?;
    let more = Submenu::with_id_and_items(
        app_handle,
        MenuIds::MORE,
        &texts.more,
        true,
        &[
            &copy_env as &dyn IsMenuItem<Wry>,
            &close_all_connections,
            &restart_clash,
            &restart_app,
            &app_version,
        ],
    )?;
    let quit_accelerator = hotkeys.get("quit").copied();
    #[cfg(target_os = "macos")]
    let quit_accelerator = quit_accelerator.or(Some("Cmd+Q"));
    let quit = MenuItem::with_id(app_handle, MenuIds::EXIT, &texts.exit, true, quit_accelerator)?;
    let separator = PredefinedMenuItem::separator(app_handle)?;

    let mut menu_items: Vec<&dyn IsMenuItem<Wry>> = vec![&open_window, &separator, &proxies_menu];
    if let Some(ref subscription_menu) = subscription_menu {
        menu_items.push(subscription_menu);
    }
    menu_items.extend_from_slice(&[&separator, &lightweight_mode, &open_dir, &more, &separator, &quit]);

    let menu = tauri::menu::MenuBuilder::new(app_handle).items(&menu_items).build()?;
    Ok(menu)
}

fn on_tray_icon_event(_tray_icon: &TrayIcon, tray_event: TrayIconEvent) {
    if matches!(
        tray_event,
        TrayIconEvent::Move { .. } | TrayIconEvent::Leave { .. } | TrayIconEvent::Enter { .. }
    ) {
        return;
    }

    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Down,
        ..
    } = tray_event
    {
        // 添加防抖检查，防止快速连击
        #[allow(clippy::use_self)]
        if !Tray::global().should_handle_tray_click() {
            return;
        }

        AsyncHandler::spawn(|| async move {
            let verge = Config::app_config().await.data_arc();
            let verge_tray_event = verge.tray_event.clone().unwrap_or_else(|| "main_window".into());
            let verge_tray_action = TrayAction::from(verge_tray_event.as_str());
            logging!(debug, Type::Tray, "tray event: {verge_tray_action:?}");
            match verge_tray_action {
                TrayAction::SystemProxy => {
                    let _ = feat::toggle_system_proxy().await;
                }
                TrayAction::TunMode => {
                    let _ = feat::toggle_tun_mode(None).await;
                }
                TrayAction::MainWindow => {
                    if !lightweight::exit_lightweight_mode().await {
                        WindowManager::show_main_window().await;
                    };
                }
                _ => {
                    logging!(warn, Type::Tray, "invalid tray event: {}", verge_tray_event);
                }
            };
        });
    }
}

/// 从托盘为「静态订阅」预设节点选择，与节点页 presetMode 一致：
/// 只写该订阅自身的 selected，不调用内核 API。
async fn preset_proxy_selected(uid: &str, group_name: &str, proxy_name: &str) {
    if uid.is_empty() || group_name.is_empty() || proxy_name.is_empty() {
        return;
    }
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let Some(item) = profiles_arc.get_item(uid).ok() else {
        return;
    };
    let mut selected: Vec<PrfSelected> = item.selected.clone().unwrap_or_default();
    let next = PrfSelected {
        name: Some(group_name.into()),
        now: Some(proxy_name.into()),
    };
    if let Some(entry) = selected
        .iter_mut()
        .find(|entry| entry.name.as_deref() == Some(group_name))
    {
        *entry = next;
    } else {
        selected.push(next);
    }
    // patch! 宏仅在 Some 时覆盖，传增量对象即可保留其它字段
    let patch = PrfItem {
        selected: Some(selected),
        ..Default::default()
    };
    let uid_key: String = uid.into();
    if let Err(err) = profiles_patch_item_safe(&uid_key, &patch).await {
        logging!(
            error,
            Type::Tray,
            "托盘预设节点失败: {uid} {group_name} -> {proxy_name}: {err}"
        );
        return;
    }
    logging!(info, Type::Tray, "托盘预设节点: {uid} {group_name} -> {proxy_name}");
    logging_error!(Type::Tray, Tray::global().update_menu().await);
}

/// 从托盘切换系统代理 / TUN 使用的订阅
async fn switch_entry_profile_uid(uid: &str, is_tun: bool) {
    if uid.is_empty() {
        return;
    }
    // 点击订阅即切换到对应入口模式；三入口互斥由后端 normalize_exclusive_proxy_modes 兜底。
    let patch = if is_tun {
        IVerge {
            tun_proxy_profile_uid: Some(uid.into()),
            enable_tun_mode: Some(true),
            ..Default::default()
        }
    } else {
        IVerge {
            system_proxy_profile_uid: Some(uid.into()),
            enable_system_proxy: Some(true),
            ..Default::default()
        }
    };
    if let Err(err) = crate::feat::patch_app_config(&patch, false).await {
        logging!(error, Type::Tray, "托盘切换入口订阅失败: {err}");
        return;
    }
    logging_error!(Type::Tray, Tray::global().update_menu().await);
}

/// 从托盘切换某个端口代理使用的订阅
async fn switch_port_proxy_subscription(item_id: &str, uid: &str) {
    if item_id.is_empty() || uid.is_empty() {
        return;
    }
    let current = Config::app_config().await.latest_arc();
    let Some(port_proxies) = current.port_proxies.as_ref() else {
        return;
    };
    let Some(target) = port_proxies.iter().find(|item| item.id.as_deref() == Some(item_id)) else {
        logging!(warn, Type::Tray, "托盘未找到端口代理: {item_id}");
        return;
    };
    if target.subscription_uid.as_deref() == Some(uid) {
        return;
    }

    let profiles = Config::profiles().await;
    let sub_name = profiles
        .latest_arc()
        .get_name_by_uid(&String::from(uid))
        .map(|name| name.as_str().into());

    let mut next_proxies = port_proxies.clone();
    if let Some(item) = next_proxies.iter_mut().find(|item| item.id.as_deref() == Some(item_id)) {
        item.subscription_uid = Some(uid.into());
        item.subscription_name = sub_name;
        // 订阅变化后端口级规则覆写不再适用，清空避免残留
        item.rule_overrides.clear();
    }
    let patch = IVerge {
        port_proxies: Some(next_proxies),
        ..Default::default()
    };
    if let Err(err) = crate::feat::patch_app_config(&patch, false).await {
        logging!(error, Type::Tray, "托盘切换端口代理订阅失败: {err}");
        return;
    }
    logging_error!(Type::Tray, Tray::global().update_menu().await);
}

/// 从托盘切换某个端口代理的启用状态
async fn toggle_port_proxy(item_id: &str) {
    if item_id.is_empty() {
        return;
    }
    let current = Config::app_config().await.latest_arc();
    let Some(port_proxies) = current.port_proxies.as_ref() else {
        return;
    };
    let mut next_proxies = port_proxies.clone();
    let mut found = false;
    for item in next_proxies.iter_mut() {
        let matches = item.id.as_deref().is_some_and(|id| id == item_id)
            || item.port.map(|port| format!("port_{port}")).as_deref() == Some(item_id);
        if matches {
            item.enabled = Some(!item.enabled.unwrap_or(true));
            found = true;
            break;
        }
    }
    if !found {
        logging!(warn, Type::Tray, "托盘未找到端口代理: {item_id}");
        return;
    }
    let patch = IVerge {
        port_proxies: Some(next_proxies),
        ..Default::default()
    };
    if let Err(err) = crate::feat::patch_app_config(&patch, false).await {
        logging!(error, Type::Tray, "托盘切换端口代理失败: {err}");
        return;
    }
    logging_error!(Type::Tray, Tray::global().update_menu().await);
}

fn on_menu_event(_: &AppHandle, event: MenuEvent) {
    if !Tray::global().should_handle_tray_click() {
        return;
    }
    if event.id.as_ref().is_empty() {
        return;
    }
    AsyncHandler::spawn(|| async move {
        match event.id.as_ref() {
            mode @ (MenuIds::RULE_MODE | MenuIds::GLOBAL_MODE | MenuIds::DIRECT_MODE) => {
                // Removing the the "tray_" prefix and "_mode" suffix
                if let Some(stripped) = mode.strip_prefix("tray_")
                    && let Some(final_mode) = stripped.strip_suffix("_mode")
                {
                    logging!(info, Type::ProxyMode, "Switch Proxy Mode To: {}", final_mode);
                    feat::change_clash_mode(final_mode.into()).await;
                }
            }
            MenuIds::DASHBOARD => {
                logging!(info, Type::Tray, "托盘菜单点击: 打开窗口");
                if !lightweight::exit_lightweight_mode().await {
                    WindowManager::show_main_window().await;
                };
            }
            MenuIds::SYSTEM_PROXY => {
                feat::toggle_system_proxy().await;
            }
            MenuIds::TUN_MODE => {
                feat::toggle_tun_mode(None).await;
            }
            MenuIds::CLOSE_ALL_CONNECTIONS => {
                if let Err(err) = handle::Handle::mihomo().await.close_all_connections().await {
                    logging!(error, Type::Tray, "Failed to close all connections from tray: {err}");
                }
            }
            MenuIds::COPY_ENV => feat::copy_clash_env().await,
            MenuIds::CONF_DIR => {
                let _ = cmd::open_app_dir().await;
            }
            MenuIds::CORE_DIR => {
                let _ = cmd::open_core_dir().await;
            }
            MenuIds::LOGS_DIR => {
                let _ = cmd::open_logs_dir().await;
            }
            MenuIds::APP_LOG => {
                let _ = help::open_app_latest_log();
            }
            MenuIds::CORE_LOG => {
                let _ = help::open_core_latest_log();
            }
            MenuIds::RESTART_CLASH => feat::restart_clash_core().await,
            MenuIds::RESTART_APP => feat::restart_app().await,
            MenuIds::LIGHTWEIGHT_MODE => {
                if !is_in_lightweight_mode() {
                    lightweight::entry_lightweight_mode().await;
                } else {
                    lightweight::exit_lightweight_mode().await;
                }
            }
            MenuIds::EXIT => {
                feat::quit().await;
            }
            id if id.starts_with(PRESET_NODE_ID_PREFIX) => {
                // presetnode_{uid}\u{1f}{group_name}\u{1f}{proxy_name}
                let rest = id.strip_prefix(PRESET_NODE_ID_PREFIX).unwrap_or_default();
                let parts: Vec<&str> = rest.split(NODE_ID_SEP).collect();
                if parts.len() == 3 {
                    preset_proxy_selected(parts[0], parts[1], parts[2]).await;
                }
            }
            id if id.starts_with(NODE_ID_PREFIX) => {
                // proxynode_{group_name}\u{1f}{proxy_name}
                // 注意：订阅视图的子菜单 id 也以 proxynode_ 开头，但它不含分隔符，需跳过
                let rest = id.strip_prefix(NODE_ID_PREFIX).unwrap_or_default();
                let Some((group_name, proxy_name)) = rest.split_once(NODE_ID_SEP) else {
                    return;
                };
                if group_name == "group" {
                    return;
                }
                feat::switch_proxy_node(group_name, proxy_name).await;
            }
            id if id.starts_with(SYS_SUB_ID_PREFIX) => {
                let uid = id.strip_prefix(SYS_SUB_ID_PREFIX).unwrap_or_default();
                switch_entry_profile_uid(uid, false).await;
            }
            id if id.starts_with(TUN_SUB_ID_PREFIX) => {
                let uid = id.strip_prefix(TUN_SUB_ID_PREFIX).unwrap_or_default();
                switch_entry_profile_uid(uid, true).await;
            }
            id if id.starts_with(PORT_SUB_ID_PREFIX) => {
                // portsub_{proxy_id}\u{1f}{uid}
                let rest = id.strip_prefix(PORT_SUB_ID_PREFIX).unwrap_or_default();
                if let Some((proxy_id, uid)) = rest.split_once(NODE_ID_SEP) {
                    switch_port_proxy_subscription(proxy_id, uid).await;
                }
            }
            id if id.starts_with(PORT_PROXY_ID_PREFIX) => {
                let item_id = id.strip_prefix(PORT_PROXY_ID_PREFIX).unwrap_or_default();
                toggle_port_proxy(item_id).await;
            }
            _ => {
                logging!(debug, Type::Tray, "Unhandled tray menu event: {:?}", event.id);
            }
        }

        // We dont expected to refresh tray state here
        // as the inner handle function (SHOULD) already takes care of it
    });
}
