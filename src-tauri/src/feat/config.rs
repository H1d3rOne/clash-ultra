use crate::{
    config::{Config, IVerge},
    core::{CoreManager, autostart, handle, hotkey, logger::Logger, sysopt, tray},
    module::{auto_backup::AutoBackupManager, lightweight},
};
use anyhow::Result;
use bitflags::bitflags;
use clash_ultra_draft::SharedDraft;
use clash_ultra_logging::{Type, logging, logging_error};
use serde_yaml_ng::Mapping;

/// Patch Clash configuration
pub async fn patch_clash(patch: &Mapping) -> Result<()> {
    let has_enabled_port_proxy = Config::app_config()
        .await
        .latest_arc()
        .port_proxies
        .as_ref()
        .is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false)));
    let should_force_rule_mode = has_enabled_port_proxy
        && patch
            .get("mode")
            .and_then(|value| value.as_str())
            .is_some_and(|mode| mode != "rule");
    let effective_patch = if should_force_rule_mode {
        let mut next = patch.clone();
        next.insert("mode".into(), "rule".into());
        Some(next)
    } else {
        None
    };
    let patch = effective_patch.as_ref().unwrap_or(patch);

    Config::clash().await.edit_draft(|d| d.patch_config(patch));

    let res = {
        let should_rebuild_port_proxy_listeners = patch.get("allow-lan").is_some()
            && Config::app_config()
                .await
                .latest_arc()
                .port_proxies
                .as_ref()
                .is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false)));

        // 激活订阅
        if patch.get("secret").is_some() || patch.get("external-controller").is_some() {
            Config::generate().await?;
            CoreManager::global().restart_core().await?;
        } else if should_rebuild_port_proxy_listeners {
            // 端口代理由 listeners 实现。allow-lan 改变时需要重新生成这些 listener
            // 的 listen 地址，并重启核心确保旧监听地址被释放、新地址重新绑定。
            Config::generate().await?;
            CoreManager::global().restart_core().await?;
        } else {
            if patch.get("mode").is_some() {
                tray::Tray::global().update_menu_and_icon().await;
            }
            Config::runtime().await.edit_draft(|d| d.patch_config(patch));
            CoreManager::global().update_config_checked().await?;
        }
        handle::Handle::refresh_clash();
        <Result<()>>::Ok(())
    };
    match res {
        Ok(()) => {
            Config::clash().await.apply();
            // 分离数据获取和异步调用
            let clash_data = Config::clash().await.data_arc();
            clash_data.save_config().await?;
            Ok(())
        }
        Err(err) => {
            Config::clash().await.discard();
            Err(err)
        }
    }
}

// Define update flags as bitflags for better performance
bitflags! {
     #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
     struct UpdateFlags: u16 {
        const RESTART_CORE = 1 << 0;
        const CLASH_CONFIG = 1 << 1;
        const APP_CONFIG = 1 << 2;
        const LAUNCH = 1 << 3;
        const SYS_PROXY = 1 << 4;
        const SYSTRAY_ICON = 1 << 5;
        const HOTKEY = 1 << 6;
        const SYSTRAY_MENU = 1 << 7;
        const SYSTRAY_TOOLTIP = 1 << 8;
        const SYSTRAY_CLICK_BEHAVIOR = 1 << 9;
        const LIGHT_WEIGHT = 1 << 10;
        const LANGUAGE = 1 << 11;
        const LOG_LEVEL = 1 << 12;
        const LOG_FILE = 1 << 13;

        const GROUP_SYS_TRAY = Self::SYSTRAY_MENU.bits()
                             | Self::SYSTRAY_TOOLTIP.bits()
                             | Self::SYSTRAY_ICON.bits();
     }
}

fn determine_update_flags(patch: &IVerge, had_enabled_port_proxy: bool) -> UpdateFlags {
    let tun_mode = patch.enable_tun_mode;
    let auto_launch = patch.enable_auto_launch;
    let system_proxy = patch.enable_system_proxy;
    let pac = patch.proxy_auto_config;
    let pac_content = &patch.pac_file_content;
    let proxy_bypass = &patch.system_proxy_bypass;
    let language = &patch.language;
    let mixed_port = patch.verge_mixed_port;
    #[cfg(target_os = "macos")]
    let tray_icon = &patch.tray_icon;
    #[cfg(not(target_os = "macos"))]
    let tray_icon: Option<String> = None;
    let common_tray_icon = patch.common_tray_icon;
    let sysproxy_tray_icon = patch.sysproxy_tray_icon;
    let tun_tray_icon = patch.tun_tray_icon;
    #[cfg(not(target_os = "windows"))]
    let redir_enabled = patch.verge_redir_enabled;
    #[cfg(not(target_os = "windows"))]
    let redir_port = patch.verge_redir_port;
    #[cfg(target_os = "linux")]
    let tproxy_enabled = patch.verge_tproxy_enabled;
    #[cfg(target_os = "linux")]
    let tproxy_port = patch.verge_tproxy_port;
    let socks_enabled = patch.verge_socks_enabled;
    let socks_port = patch.verge_socks_port;
    let http_enabled = patch.verge_http_enabled;
    let http_port = patch.verge_port;
    #[cfg(target_os = "macos")]
    let enable_tray_speed = patch.enable_tray_speed;
    #[cfg(not(target_os = "macos"))]
    let enable_tray_speed: Option<bool> = None;
    // let enable_tray_icon = patch.enable_tray_icon;
    let enable_global_hotkey = patch.enable_global_hotkey;
    let tray_event = &patch.tray_event;
    let home_cards = patch.home_cards.as_ref();
    let enable_auto_light_weight = patch.enable_auto_light_weight_mode;
    let enable_external_controller = patch.enable_external_controller;
    let tray_proxy_groups_display_mode = &patch.tray_proxy_groups_display_mode;
    let tray_inline_outbound_modes = patch.tray_inline_outbound_modes;
    let enable_proxy_guard = patch.enable_proxy_guard;
    let proxy_guard_duration = patch.proxy_guard_duration;
    let port_proxies = patch.port_proxies.as_ref();
    let enabled_profile_uids = patch.enabled_profile_uids.as_ref();
    let system_proxy_profile_uid = patch.system_proxy_profile_uid.as_ref();
    let tun_proxy_profile_uid = patch.tun_proxy_profile_uid.as_ref();
    let log_level = &patch.app_log_level;
    let log_max_size = patch.app_log_max_size;
    let log_max_count = patch.app_log_max_count;

    #[cfg(target_os = "windows")]
    let restart_core_needed = socks_enabled.is_some()
        || http_enabled.is_some()
        || socks_port.is_some()
        || http_port.is_some()
        || mixed_port.is_some()
        || enable_external_controller.is_some();
    #[cfg(not(target_os = "windows"))]
    let mut restart_core_needed = socks_enabled.is_some()
        || http_enabled.is_some()
        || socks_port.is_some()
        || http_port.is_some()
        || mixed_port.is_some()
        || enable_external_controller.is_some();
    #[cfg(not(target_os = "windows"))]
    {
        restart_core_needed |= redir_enabled.is_some() || redir_port.is_some();
    }
    #[cfg(target_os = "linux")]
    {
        restart_core_needed |= tproxy_enabled.is_some() || tproxy_port.is_some();
        restart_core_needed |= tun_mode == Some(true);
    }

    let mut update_flags = UpdateFlags::empty();
    if restart_core_needed {
        update_flags.insert(UpdateFlags::RESTART_CORE);
    }
    if tun_mode.is_some() {
        update_flags.insert(UpdateFlags::CLASH_CONFIG | UpdateFlags::GROUP_SYS_TRAY);
    }
    if port_proxies.is_some()
        || enabled_profile_uids.is_some()
        || system_proxy_profile_uid.is_some()
        || tun_proxy_profile_uid.is_some()
    {
        update_flags.insert(UpdateFlags::CLASH_CONFIG);
    }
    if port_proxies.is_some() || (had_enabled_port_proxy && (system_proxy == Some(true) || tun_mode == Some(true))) {
        // Mihomo hot-reload does not always release removed listener sockets.
        // Port proxy switches must behave like the built-in port settings:
        // closing a proxy should immediately close its TCP listener, and
        // reopening it should bind the port again from a clean runtime state.
        // Switching to system proxy / TUN also disables port proxies in the
        // backend, so it must close the old listener sockets the same way.
        update_flags.insert(UpdateFlags::RESTART_CORE);
    }
    if system_proxy == Some(true) || tun_mode == Some(true) {
        // 开启系统代理/TUN 时会在后端兜底关闭端口代理，需要重新生成运行配置移除 listeners。
        update_flags.insert(UpdateFlags::CLASH_CONFIG);
    }
    if port_proxies.is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false))) {
        // 开启端口代理时会在后端兜底关闭系统代理/TUN，需要同步 OS 代理和托盘状态。
        update_flags.insert(UpdateFlags::SYS_PROXY | UpdateFlags::GROUP_SYS_TRAY);
    }
    if enable_global_hotkey.is_some() || home_cards.is_some() {
        update_flags.insert(UpdateFlags::APP_CONFIG);
    }
    if auto_launch.is_some() {
        update_flags.insert(UpdateFlags::LAUNCH);
    }
    if system_proxy.is_some() {
        update_flags.insert(UpdateFlags::SYS_PROXY | UpdateFlags::GROUP_SYS_TRAY);
    }
    if proxy_bypass.is_some()
        || pac_content.is_some()
        || pac.is_some()
        || enable_proxy_guard.is_some()
        || proxy_guard_duration.is_some()
    {
        update_flags.insert(UpdateFlags::SYS_PROXY);
    }
    if language.is_some() {
        update_flags.insert(UpdateFlags::LANGUAGE | UpdateFlags::SYSTRAY_MENU | UpdateFlags::SYSTRAY_TOOLTIP);
    }
    if common_tray_icon.is_some()
        || sysproxy_tray_icon.is_some()
        || tun_tray_icon.is_some()
        || tray_icon.is_some()
        || enable_tray_speed.is_some()
    {
        update_flags.insert(UpdateFlags::SYSTRAY_ICON);
    }
    if patch.hotkeys.is_some() {
        update_flags.insert(UpdateFlags::HOTKEY | UpdateFlags::SYSTRAY_MENU);
    }
    if tray_event.is_some() {
        update_flags.insert(UpdateFlags::SYSTRAY_CLICK_BEHAVIOR);
    }
    if enable_auto_light_weight.is_some() {
        update_flags.insert(UpdateFlags::LIGHT_WEIGHT);
    }
    if tray_proxy_groups_display_mode.is_some() {
        update_flags.insert(UpdateFlags::SYSTRAY_MENU);
    }
    if log_level.is_some() {
        update_flags.insert(UpdateFlags::LOG_LEVEL);
    }
    if log_max_size.is_some() || log_max_count.is_some() {
        update_flags.insert(UpdateFlags::LOG_FILE);
    }
    if tray_inline_outbound_modes.is_some() {
        update_flags.insert(UpdateFlags::SYSTRAY_MENU);
    }

    update_flags
}

#[allow(clippy::cognitive_complexity)]
async fn process_terminated_flags(update_flags: UpdateFlags, patch: &IVerge) -> Result<()> {
    // 端口代理入口按 listener.rule/sub-rules 工作，开启时必须固定核心为 rule，
    // 避免托盘/快捷键/其它入口把核心切到 global/direct 后绕过端口规则。
    if patch
        .port_proxies
        .as_ref()
        .is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false)))
    {
        Config::clash().await.edit_draft(|d| {
            d.0.insert("mode".into(), "rule".into());
        });
    }

    // Process updates based on flags
    if update_flags.contains(UpdateFlags::RESTART_CORE) {
        Config::generate().await?;
        CoreManager::global().restart_core().await?;
        handle::Handle::refresh_clash();
    }
    if update_flags.contains(UpdateFlags::CLASH_CONFIG) && !update_flags.contains(UpdateFlags::RESTART_CORE) {
        CoreManager::global().update_config_checked().await?;
        handle::Handle::refresh_clash();
    }
    if update_flags.contains(UpdateFlags::APP_CONFIG) {
        Config::app_config()
            .await
            .edit_draft(|d| d.enable_global_hotkey = patch.enable_global_hotkey);
        handle::Handle::refresh_verge();
    }
    if update_flags.contains(UpdateFlags::LAUNCH) {
        autostart::update_launch().await?;
    }
    if update_flags.contains(UpdateFlags::LANGUAGE)
        && let Some(language) = &patch.language
    {
        clash_ultra_i18n::set_locale(language.as_str());
    }
    if update_flags.contains(UpdateFlags::SYS_PROXY) {
        sysopt::Sysopt::global().update_sysproxy().await?;
        sysopt::Sysopt::global().refresh_guard().await;
    }
    if update_flags.contains(UpdateFlags::HOTKEY)
        && let Some(hotkeys) = &patch.hotkeys
    {
        hotkey::Hotkey::global().update(hotkeys.to_owned()).await?;
    }
    if update_flags.contains(UpdateFlags::SYSTRAY_MENU) {
        tray::Tray::global().update_menu().await?;
    }
    if update_flags.contains(UpdateFlags::SYSTRAY_ICON) {
        tray::Tray::global()
            .update_icon(&Config::app_config().await.latest_arc())
            .await?;
        #[cfg(target_os = "macos")]
        if patch.enable_tray_speed.is_some() {
            tray::Tray::global().update_speed_task(patch.enable_tray_speed.unwrap_or(false));
        }
    }
    if update_flags.contains(UpdateFlags::SYSTRAY_TOOLTIP) {
        tray::Tray::global().update_tooltip().await?;
    }
    if update_flags.contains(UpdateFlags::SYSTRAY_CLICK_BEHAVIOR) {
        tray::Tray::global().update_click_behavior().await?;
    }
    if update_flags.contains(UpdateFlags::LIGHT_WEIGHT) {
        if patch.enable_auto_light_weight_mode.unwrap_or(false) {
            lightweight::enable_auto_light_weight_mode().await;
        } else {
            lightweight::disable_auto_light_weight_mode();
        }
    }
    if update_flags.contains(UpdateFlags::LOG_LEVEL) {
        Logger::global().update_log_level(patch.get_log_level())?;
    }
    if update_flags.contains(UpdateFlags::LOG_FILE) {
        let log_max_size = patch.app_log_max_size.unwrap_or(128);
        let log_max_count = patch.app_log_max_count.unwrap_or(8);
        Logger::global().update_log_config(log_max_size, log_max_count).await?;
    }
    Ok(())
}

fn normalize_exclusive_proxy_modes(draft: &mut IVerge, patch: &IVerge) {
    // 三种入口模式严格互斥：系统代理 / 端口代理 / 虚拟网卡代理（TUN）。
    // 这里做后端兜底，覆盖设置页、托盘、快捷键等所有入口，避免前端局部处理遗漏。
    // 只处理「由 patch 显式开启」的入口，关闭某入口的 patch 不应误伤其它入口。
    let enabling_system = patch.enable_system_proxy == Some(true);
    let enabling_tun = patch.enable_tun_mode == Some(true);
    let enabling_port = patch
        .port_proxies
        .as_ref()
        .is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false)));

    if enabling_system || enabling_tun {
        if let Some(port_proxies) = draft.port_proxies.as_mut() {
            for item in port_proxies {
                item.enabled = Some(false);
            }
        }
    }
    // 系统代理与 TUN 也互相排斥：谁被显式开启，就关闭另一个。
    if enabling_system {
        draft.enable_tun_mode = Some(false);
    }
    if enabling_tun {
        draft.enable_system_proxy = Some(false);
    }
    if enabling_port {
        draft.enable_system_proxy = Some(false);
        draft.enable_tun_mode = Some(false);
    }
}

pub async fn patch_app_config(patch: &IVerge, not_save_file: bool) -> Result<()> {
    let had_enabled_port_proxy = Config::app_config()
        .await
        .latest_arc()
        .port_proxies
        .as_ref()
        .is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false)));

    Config::app_config().await.edit_draft(|d| {
        d.patch_config(patch);
        normalize_exclusive_proxy_modes(d, patch);
    });

    let process_flag_result: std::result::Result<(), anyhow::Error> = {
        let update_flags = determine_update_flags(patch, had_enabled_port_proxy);
        logging!(debug, Type::Setup, "Determined update flags: {:?}", update_flags);
        process_terminated_flags(update_flags, patch).await?;
        Ok(())
    };

    if let Err(err) = process_flag_result {
        Config::app_config().await.discard();
        return Err(err);
    }
    Config::app_config().await.apply();
    logging_error!(Type::Backup, AutoBackupManager::global().refresh_settings().await);
    if !not_save_file {
        // 分离数据获取和异步调用
        let verge_data = Config::app_config().await.data_arc();
        logging!(debug, Type::Setup, "Saving app configuration to file...");
        verge_data.save_file().await?;
    }
    Ok(())
}

pub async fn fetch_app_config() -> Result<SharedDraft<IVerge>> {
    let draft = Config::app_config().await;
    // 读取最新快照（含尚未 apply 的草稿），而不是已提交快照。
    // 启用订阅等配置写入会先 edit_draft，随后执行耗时的 CLASH_CONFIG
    // 更新，最后才 apply。如果此时页面切换触发 get_ultra_config，
    // data_arc() 会返回过期的已提交数据，覆盖前端缓存，表现为
    // “订阅启用后切换几次页面又失效”。
    let data = draft.latest_arc();
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::normalize_exclusive_proxy_modes;
    use crate::config::{IVerge, IVergePortProxy};

    fn port_proxy(enabled: bool) -> IVergePortProxy {
        IVergePortProxy {
            enabled: Some(enabled),
            name: Some("1080".into()),
            ..Default::default()
        }
    }

    #[test]
    fn enabling_system_proxy_disables_tun_and_port_proxies() {
        let mut draft = IVerge {
            enable_tun_mode: Some(true),
            port_proxies: Some(vec![port_proxy(true)]),
            ..Default::default()
        };
        let patch = IVerge {
            enable_system_proxy: Some(true),
            ..Default::default()
        };
        normalize_exclusive_proxy_modes(&mut draft, &patch);
        assert_eq!(draft.enable_tun_mode, Some(false));
        assert!(
            draft
                .port_proxies
                .unwrap()
                .iter()
                .all(|item| item.enabled == Some(false))
        );
    }

    #[test]
    fn enabling_tun_disables_system_proxy_and_port_proxies() {
        let mut draft = IVerge {
            enable_system_proxy: Some(true),
            port_proxies: Some(vec![port_proxy(true)]),
            ..Default::default()
        };
        let patch = IVerge {
            enable_tun_mode: Some(true),
            ..Default::default()
        };
        normalize_exclusive_proxy_modes(&mut draft, &patch);
        assert_eq!(draft.enable_system_proxy, Some(false));
        assert!(
            draft
                .port_proxies
                .unwrap()
                .iter()
                .all(|item| item.enabled == Some(false))
        );
    }

    #[test]
    fn enabling_port_proxy_disables_system_proxy_and_tun() {
        let mut draft = IVerge {
            enable_system_proxy: Some(true),
            enable_tun_mode: Some(true),
            ..Default::default()
        };
        let patch = IVerge {
            port_proxies: Some(vec![port_proxy(true)]),
            ..Default::default()
        };
        normalize_exclusive_proxy_modes(&mut draft, &patch);
        assert_eq!(draft.enable_system_proxy, Some(false));
        assert_eq!(draft.enable_tun_mode, Some(false));
    }

    #[test]
    fn disabling_an_entry_does_not_touch_others() {
        let mut draft = IVerge {
            enable_tun_mode: Some(true),
            port_proxies: Some(vec![port_proxy(true)]),
            ..Default::default()
        };
        let patch = IVerge {
            enable_system_proxy: Some(false),
            ..Default::default()
        };
        normalize_exclusive_proxy_modes(&mut draft, &patch);
        assert_eq!(draft.enable_tun_mode, Some(true));
        assert!(
            draft
                .port_proxies
                .unwrap()
                .iter()
                .all(|item| item.enabled == Some(true))
        );
    }
}
