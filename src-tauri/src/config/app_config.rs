use crate::config::{Config, prfitem::PrfSelected};
use crate::{
    config::{DEFAULT_PAC, deserialize_encrypted, serialize_encrypted},
    utils::{dirs, help},
};
use anyhow::Result;
use clash_ultra_logging::{Type, logging};
use log::LevelFilter;
use serde::{Deserialize, Serialize};
use smartstring::alias::String;

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IRuleTemplateItem {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub template: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IRuleTemplateExtraRule {
    pub id: Option<String>,
    pub rule: Option<String>,
    pub enabled: Option<bool>,
    pub source: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

/// ### `ultra.yaml` schema
#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IVerge {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_sort_preferences: Vec<super::node_sort::NodeSort>,
    pub mcp_enabled: Option<bool>,
    pub mcp_allow_tests: Option<bool>,
    pub mcp_permission: Option<String>,
    pub mcp_allow_dangerous: Option<bool>,

    /// app log level
    /// silent | error | warn | info | debug | trace
    pub app_log_level: Option<String>,

    /// app log max size in KB
    pub app_log_max_size: Option<u64>,

    /// app log max count
    pub app_log_max_count: Option<usize>,

    // i18n
    pub language: Option<String>,

    /// `light` or `dark` or `system`
    pub theme_mode: Option<String>,

    /// tray click event
    pub tray_event: Option<String>,

    /// copy env type
    pub env_type: Option<String>,

    /// start page
    pub start_page: Option<String>,
    /// startup script path
    pub startup_script: Option<String>,

    /// enable traffic graph default is true
    pub traffic_graph: Option<bool>,

    /// show memory info (only for Clash Meta)
    pub enable_memory_usage: Option<bool>,

    /// enable group icon
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_group_icon: Option<bool>,

    /// pause render traffic stats on blur
    pub pause_render_traffic_stats_on_blur: Option<bool>,

    /// common tray icon
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_tray_icon: Option<bool>,

    /// tray icon
    #[cfg(target_os = "macos")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray_icon: Option<String>,

    /// menu icon
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_icon: Option<String>,

    /// menu order
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_order: Option<Vec<String>>,

    /// toast / notice position on screen
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice_position: Option<String>,

    /// collapse navigation bar
    pub collapse_navbar: Option<bool>,

    /// sysproxy tray icon
    pub sysproxy_tray_icon: Option<bool>,

    /// tun tray icon
    pub tun_tray_icon: Option<bool>,

    /// clash tun mode
    pub enable_tun_mode: Option<bool>,

    /// can the app auto startup
    pub enable_auto_launch: Option<bool>,

    /// not show the window on launch
    pub enable_silent_start: Option<bool>,

    /// set system proxy
    pub enable_system_proxy: Option<bool>,

    /// enable proxy guard
    pub enable_proxy_guard: Option<bool>,

    /// enable bypass format check
    pub enable_bypass_check: Option<bool>,

    /// enable dns settings - this controls whether dns_config.yaml is applied
    pub enable_dns_settings: Option<bool>,

    /// always use default bypass
    pub use_default_bypass: Option<bool>,

    /// set system proxy bypass
    pub system_proxy_bypass: Option<String>,

    /// proxy guard duration
    pub proxy_guard_duration: Option<u64>,

    /// use pac mode
    pub proxy_auto_config: Option<bool>,

    /// pac script content
    pub pac_file_content: Option<String>,

    /// proxy host address
    pub proxy_host: Option<String>,

    /// theme setting
    pub theme_setting: Option<IVergeTheme>,

    /// selected built-in theme preset
    pub theme_preset: Option<String>,

    /// web ui list
    pub web_ui_list: Option<Vec<String>>,

    /// clash core path
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clash_core: Option<String>,

    /// hotkey map
    /// format: {func},{key}
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotkeys: Option<Vec<String>>,

    /// enable global hotkey
    pub enable_global_hotkey: Option<bool>,

    /// 首页卡片设置
    /// 控制首页各个卡片的显示和隐藏
    pub home_cards: Option<serde_json::Value>,

    /// 切换代理时自动关闭连接
    pub auto_close_connection: Option<bool>,

    /// 是否自动检查更新
    pub auto_check_update: Option<bool>,

    /// 更新入口：current = 使用当前代理模式（默认），direct = 直连，accel = 加速前缀
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_proxy_entry: Option<String>,

    /// 更新加速前缀，如 https://edgeone.gh-proxy.com/，仅在更新入口选择 accel 时生效
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_accel_prefix: Option<String>,

    /// 是否自动检测 Mihomo 内核更新；只提示，不自动下载
    pub auto_check_mihomo_update: Option<bool>,

    /// 默认的延迟测试连接
    pub default_latency_test: Option<String>,

    /// 默认的延迟测试超时时间
    pub default_latency_timeout: Option<i16>,

    /// 默认的测速链接，支持换行/逗号分隔多个，失败时会自动回退到内置测速源
    pub default_speed_test: Option<String>,

    /// 默认的批量测速并发数
    pub default_speed_test_concurrency: Option<u8>,

    /// 默认的测速超时时间（毫秒）
    pub default_speed_test_timeout: Option<u64>,

    /// 是否自动检测当前节点延迟
    pub enable_auto_delay_detection: Option<bool>,

    /// 自动检测当前节点延迟的间隔（分钟）
    pub auto_delay_detection_interval_minutes: Option<u64>,

    /// 是否使用内部的脚本支持，默认为真
    pub enable_builtin_enhanced: Option<bool>,

    /// proxy 页面布局 列数
    pub proxy_layout_column: Option<u8>,

    /// 测试站列表
    pub test_list: Option<Vec<IVergeTestItem>>,

    /// 端口代理配置列表
    pub port_proxies: Option<Vec<IVergePortProxy>>,

    /// 可供端口代理使用的订阅 UID 列表
    pub enabled_profile_uids: Option<Vec<String>>,

    /// 系统代理入口选择的订阅 UID。启用系统代理时会同步到 profiles.current 兼容原运行配置生成流程
    pub system_proxy_profile_uid: Option<String>,

    /// 虚拟网卡代理入口选择的订阅 UID。启用 TUN 时会同步到 profiles.current 兼容原运行配置生成流程
    pub tun_proxy_profile_uid: Option<String>,

    /// 无规则 remote/local 订阅的默认规则模板。支持占位符：__ALL_PROXIES__、__ALL_PROXY_PROVIDERS__
    pub default_rule_template: Option<String>,

    /// 当前选中的默认规则模板 key。用于区分内容相同的内置/自定义模板
    pub default_rule_template_key: Option<String>,

    /// 默认规则模板的用户补充规则层。运行时插入到基础模板 MATCH 之前
    pub default_rule_template_extra_rules: Option<Vec<IRuleTemplateExtraRule>>,

    /// 用户自定义规则模板列表
    pub rule_template_items: Option<Vec<IRuleTemplateItem>>,

    /// 日志清理
    /// 0: 不清理; 1: 1天；2: 7天; 3: 30天; 4: 90天
    pub auto_log_clean: Option<i32>,

    /// Enable scheduled automatic backups
    pub enable_auto_backup_schedule: Option<bool>,

    /// Automatic backup interval in hours
    pub auto_backup_interval_hours: Option<u64>,

    /// Create backups automatically when critical configs change
    pub auto_backup_on_change: Option<bool>,

    /// app-level ports used to override clash ports
    #[cfg(not(target_os = "windows"))]
    pub verge_redir_port: Option<u16>,

    #[cfg(not(target_os = "windows"))]
    pub verge_redir_enabled: Option<bool>,

    #[cfg(target_os = "linux")]
    pub verge_tproxy_port: Option<u16>,

    #[cfg(target_os = "linux")]
    pub verge_tproxy_enabled: Option<bool>,

    pub verge_mixed_port: Option<u16>,

    pub verge_socks_port: Option<u16>,

    pub verge_socks_enabled: Option<bool>,

    pub verge_port: Option<u16>,

    pub verge_http_enabled: Option<bool>,

    /// WebDAV 配置 (加密存储)
    #[serde(
        serialize_with = "serialize_encrypted",
        deserialize_with = "deserialize_encrypted",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub webdav_url: Option<String>,

    /// WebDAV 用户名 (加密存储)
    #[serde(
        serialize_with = "serialize_encrypted",
        deserialize_with = "deserialize_encrypted",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub webdav_username: Option<String>,

    /// WebDAV 密码 (加密存储)
    #[serde(
        serialize_with = "serialize_encrypted",
        deserialize_with = "deserialize_encrypted",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub webdav_password: Option<String>,

    #[cfg(target_os = "macos")]
    pub enable_tray_speed: Option<bool>,

    // pub enable_tray_icon: Option<bool>,
    /// show proxy groups directly on tray root menu
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray_proxy_groups_display_mode: Option<String>,
    /// show outbound modes directly on tray root menu
    pub tray_inline_outbound_modes: Option<bool>,

    /// 自动进入轻量模式
    pub enable_auto_light_weight_mode: Option<bool>,

    /// 自动进入轻量模式的延迟（分钟）
    pub auto_light_weight_minutes: Option<u64>,

    /// 启用 UI 轻量优化
    pub enable_ui_lightweight_optimizations: Option<bool>,

    /// 启用代理页面自动滚动
    pub enable_hover_jump_navigator: Option<bool>,

    /// 代理页面自动滚动延迟（毫秒）
    pub hover_jump_navigator_delay: Option<u64>,

    /// 启用外部控制器
    pub enable_external_controller: Option<bool>,

    /// 订阅请求的全局 User-Agent；为空时使用默认的 clash-ultra/vX
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription_user_agent: Option<String>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IVergeTestItem {
    pub uid: Option<String>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub url: Option<String>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IVergePortProxyChain {
    pub enabled: Option<bool>,
    pub nodes: Option<Vec<String>>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IVergePortProxy {
    /// 端口独立直连白名单；空列表保持旧路由行为。
    #[serde(default, rename = "bypass", skip_serializing_if = "Vec::is_empty")]
    pub bypass: Vec<String>,
    #[serde(default, rename = "ruleOverrides", skip_serializing_if = "Vec::is_empty")]
    pub rule_overrides: Vec<super::port_rules::PortRule>,
    pub id: Option<String>,
    pub enabled: Option<bool>,
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub listen: Option<String>,
    pub port: Option<u16>,
    /// 端口代理自己的路由策略。只影响当前 listener，不修改 Mihomo 顶层 mode。
    #[serde(rename = "routeMode")]
    pub route_mode: Option<String>,
    #[serde(rename = "subscriptionUids")]
    pub subscription_uids: Option<Vec<String>>,
    #[serde(rename = "subscriptionUid")]
    pub subscription_uid: Option<String>,
    #[serde(rename = "subscriptionName")]
    pub subscription_name: Option<String>,
    #[serde(rename = "nodeGroup")]
    pub node_group: Option<String>,
    pub proxy: Option<String>,
    pub udp: Option<bool>,
    pub chain: Option<IVergePortProxyChain>,
    /// 端口代理自己的代理组选择状态。group/name 使用运行时端口级名称，
    /// 例如：订阅名(端口代理名称) - 节点选择
    pub selected: Option<Vec<PrfSelected>>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
pub struct IVergeTheme {
    pub primary_color: Option<String>,
    pub secondary_color: Option<String>,
    pub primary_text: Option<String>,
    pub secondary_text: Option<String>,

    pub info_color: Option<String>,
    pub error_color: Option<String>,
    pub warning_color: Option<String>,
    pub success_color: Option<String>,

    pub font_family: Option<String>,
    pub css_injection: Option<String>,
}

impl IVerge {
    /// 有效的clash核心名称
    pub const VALID_CLASH_CORES: &'static [&'static str] = &["ultra-mihomo", "ultra-mihomo-alpha"];

    /// 标准化并验证 Clash Ultra 当前支持的核心名称。
    pub fn normalize_clash_core(core: &str) -> Option<&'static str> {
        match core.trim() {
            "ultra-mihomo" => Some("ultra-mihomo"),
            "ultra-mihomo-alpha" => Some("ultra-mihomo-alpha"),
            _ => None,
        }
    }

    /// 迁移旧版已保存的默认规则模板快照：若模板存在且不含 dns 段，
    /// 从内置推荐模板解析出 dns 补入并重新序列化。
    /// 返回 true 表示发生了修改（调用方负责落盘）。
    /// 自定义模板若本身特意不带 dns，也会被补入——这与运行时 ensure_builtin_dns 的兜底策略一致，
    /// 且 DNS 覆写开关仍可在后期强制覆盖。
    fn migrate_default_rule_template_dns(config: &mut Self) -> bool {
        let Some(template) = config.default_rule_template.as_deref() else {
            return false;
        };
        if let Ok(mapping) = serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(template) {
            if mapping.contains_key("dns") {
                return false;
            }
            let Ok(builtin) = serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(
                crate::utils::subscription::UNIVERSAL_RECOMMENDED_RULE_TEMPLATE,
            ) else {
                return false;
            };
            let Some(dns) = builtin.get("dns") else {
                return false;
            };
            // 放到最前面，保持与内置模板一致的字段顺序
            let mut merged = serde_yaml_ng::Mapping::new();
            merged.insert(serde_yaml_ng::Value::String("dns".into()), dns.clone());
            for (key, value) in &mapping {
                if key.as_str() != Some("dns") {
                    merged.insert(key.clone(), value.clone());
                }
            }
            if let Ok(serialized) = serde_yaml_ng::to_string(&merged) {
                config.default_rule_template = Some(serialized.into());
                return true;
            }
        }
        false
    }

    /// 验证并修正配置文件中的clash_core值
    pub async fn validate_and_fix_config() -> Result<()> {
        let config_path = dirs::app_config_path()?;
        let mut config = match help::read_yaml::<Self>(&config_path).await {
            Ok(config) => config,
            Err(_) => Self::template(),
        };

        let mut needs_fix = false;

        if let Some(ref core) = config.clash_core {
            if let Some(normalized_core) = Self::normalize_clash_core(core) {
                if core != normalized_core {
                    logging!(
                        info,
                        Type::Config,
                        "启动时发现clash_core配置需要标准化: '{}', 将修正为 '{}'",
                        core,
                        normalized_core
                    );
                    config.clash_core = Some(normalized_core.into());
                    needs_fix = true;
                }
            } else {
                logging!(
                    warn,
                    Type::Config,
                    "启动时发现无效的clash_core配置: '{}', 将自动修正为 'ultra-mihomo'",
                    core
                );
                config.clash_core = Some("ultra-mihomo".into());
                needs_fix = true;
            }
        } else {
            logging!(
                info,
                Type::Config,
                "启动时发现未配置clash_core, 将设置为默认值 'ultra-mihomo'"
            );
            config.clash_core = Some("ultra-mihomo".into());
            needs_fix = true;
        }

        // 迁移旧版默认规则模板快照：老版本保存的模板不含 dns，
        // 设置页「当前已保存模板」会直接展示这份快照，补 dns 后显示与运行时一致。
        if Self::migrate_default_rule_template_dns(&mut config) {
            logging!(
                info,
                Type::Config,
                "启动时发现已保存的默认规则模板不含 dns，已补入内置 DNS 配置"
            );
            needs_fix = true;
        }

        // 修正后保存配置
        if needs_fix {
            logging!(info, Type::Config, "正在保存修正后的配置文件...");
            help::save_yaml(&config_path, &config, Some("# Clash Ultra Config")).await?;
            logging!(info, Type::Config, "配置文件修正完成，需要重新加载配置");

            Self::reload_config_after_fix(config).await?;
        } else {
            logging!(info, Type::Config, "clash_core配置验证通过: {:?}", config.clash_core);
        }

        Ok(())
    }

    /// 配置修正后重新加载配置
    async fn reload_config_after_fix(updated_config: Self) -> Result<()> {
        logging!(
            info,
            Type::Config,
            "内存配置已强制更新，新的clash_core: {:?}",
            &updated_config.clash_core
        );

        let config_draft = Config::app_config().await;
        config_draft.edit_draft(|d| {
            *d = updated_config;
        });
        config_draft.apply();

        Ok(())
    }

    pub fn get_valid_clash_core(&self) -> String {
        self.clash_core
            .as_deref()
            .and_then(Self::normalize_clash_core)
            .unwrap_or("ultra-mihomo")
            .into()
    }

    pub async fn new() -> Self {
        match dirs::app_config_path() {
            Ok(path) => match help::read_yaml::<Self>(&path).await {
                Ok(mut config) => {
                    // compatibility
                    if let Some(start_page) = config.start_page.clone()
                        && start_page == "/home"
                    {
                        config.start_page = Some(String::from("/"));
                    }
                    config
                }
                Err(err) => {
                    logging!(error, Type::Config, "{err}");
                    Self::template()
                }
            },
            Err(err) => {
                logging!(error, Type::Config, "{err}");
                Self::template()
            }
        }
    }

    pub fn template() -> Self {
        Self {
            mcp_enabled: Some(false),
            mcp_allow_tests: Some(false),
            mcp_permission: Some("read-only".into()),
            mcp_allow_dangerous: Some(false),
            app_log_max_size: Some(128),
            app_log_max_count: Some(8),
            clash_core: Some("ultra-mihomo".into()),
            language: Some(clash_ultra_i18n::system_language().into()),
            theme_mode: Some("dark".into()),
            #[cfg(not(target_os = "windows"))]
            env_type: Some("bash".into()),
            #[cfg(target_os = "windows")]
            env_type: Some("powershell".into()),
            start_page: Some("/".into()),
            traffic_graph: Some(true),
            enable_memory_usage: Some(true),
            enable_group_icon: Some(true),
            pause_render_traffic_stats_on_blur: Some(true),
            #[cfg(target_os = "macos")]
            tray_icon: Some("monochrome".into()),
            menu_icon: Some("monochrome".into()),
            notice_position: Some("top-right".into()),
            collapse_navbar: Some(false),
            common_tray_icon: Some(false),
            sysproxy_tray_icon: Some(false),
            tun_tray_icon: Some(false),
            enable_auto_launch: Some(false),
            enable_silent_start: Some(false),
            enable_hover_jump_navigator: Some(true),
            hover_jump_navigator_delay: Some(280),
            enable_system_proxy: Some(false),
            proxy_auto_config: Some(false),
            pac_file_content: Some(DEFAULT_PAC.into()),
            proxy_host: Some("127.0.0.1".into()),
            #[cfg(not(target_os = "windows"))]
            verge_redir_port: Some(7895),
            #[cfg(not(target_os = "windows"))]
            verge_redir_enabled: Some(false),
            #[cfg(target_os = "linux")]
            verge_tproxy_port: Some(7896),
            #[cfg(target_os = "linux")]
            verge_tproxy_enabled: Some(false),
            verge_mixed_port: Some(7897),
            verge_socks_port: Some(7898),
            verge_socks_enabled: Some(false),
            verge_port: Some(7899),
            verge_http_enabled: Some(false),
            enable_proxy_guard: Some(false),
            enable_bypass_check: Some(true),
            use_default_bypass: Some(true),
            proxy_guard_duration: Some(30),
            auto_close_connection: Some(true),
            auto_check_update: Some(true),
            update_proxy_entry: Some("current".into()),
            update_accel_prefix: None,
            auto_check_mihomo_update: Some(true),
            enable_builtin_enhanced: Some(true),
            auto_log_clean: Some(2), // 1: 1天, 2: 7天, 3: 30天, 4: 90天
            enable_auto_backup_schedule: Some(false),
            auto_backup_interval_hours: Some(24),
            auto_backup_on_change: Some(true),
            webdav_url: None,
            webdav_username: None,
            webdav_password: None,
            #[cfg(target_os = "macos")]
            enable_tray_speed: Some(false),
            // enable_tray_icon: Some(true),
            tray_proxy_groups_display_mode: Some("default".into()),
            tray_inline_outbound_modes: Some(false),
            enable_global_hotkey: Some(true),
            enable_auto_light_weight_mode: Some(false),
            auto_light_weight_minutes: Some(10),
            enable_ui_lightweight_optimizations: Some(true),
            enable_dns_settings: Some(false),
            home_cards: None,
            enable_external_controller: Some(false),
            default_rule_template: Some(crate::utils::subscription::UNIVERSAL_RECOMMENDED_RULE_TEMPLATE.into()),
            default_rule_template_key: Some("builtin:universal-recommended".into()),
            default_rule_template_extra_rules: Some(Vec::new()),
            ..Self::default()
        }
    }

    /// Save IVerge App Config
    pub async fn save_file(&self) -> Result<()> {
        help::save_yaml(&dirs::app_config_path()?, &self, Some("# Clash Ultra Config")).await
    }

    /// patch app config
    /// only save to file
    #[allow(clippy::cognitive_complexity)]
    pub fn patch_config(&mut self, patch: &Self) {
        macro_rules! patch {
            ($key: tt) => {
                if patch.$key.is_some() {
                    self.$key = patch.$key.clone();
                }
            };
        }

        // MCP grants are changed only by the dedicated authorization commands.
        // A stale full-settings patch must not restore a revoked permission.
        patch!(app_log_level);
        patch!(app_log_max_size);
        patch!(app_log_max_count);

        patch!(language);
        patch!(theme_mode);
        patch!(tray_event);
        patch!(env_type);
        patch!(start_page);
        patch!(startup_script);
        patch!(traffic_graph);
        patch!(enable_memory_usage);
        patch!(enable_group_icon);
        patch!(pause_render_traffic_stats_on_blur);
        #[cfg(target_os = "macos")]
        patch!(tray_icon);
        patch!(menu_icon);
        patch!(menu_order);
        patch!(notice_position);
        patch!(collapse_navbar);
        patch!(common_tray_icon);
        patch!(sysproxy_tray_icon);
        patch!(tun_tray_icon);

        patch!(enable_tun_mode);
        patch!(enable_auto_launch);
        patch!(enable_silent_start);
        patch!(enable_hover_jump_navigator);
        patch!(hover_jump_navigator_delay);
        #[cfg(not(target_os = "windows"))]
        patch!(verge_redir_port);
        #[cfg(not(target_os = "windows"))]
        patch!(verge_redir_enabled);
        #[cfg(target_os = "linux")]
        patch!(verge_tproxy_port);
        #[cfg(target_os = "linux")]
        patch!(verge_tproxy_enabled);
        patch!(verge_mixed_port);
        patch!(verge_socks_port);
        patch!(verge_socks_enabled);
        patch!(verge_port);
        patch!(verge_http_enabled);
        patch!(enable_system_proxy);
        patch!(enable_proxy_guard);
        patch!(enable_bypass_check);
        patch!(use_default_bypass);
        patch!(system_proxy_bypass);
        patch!(proxy_guard_duration);
        patch!(proxy_auto_config);
        patch!(pac_file_content);
        patch!(proxy_host);
        patch!(theme_preset);
        if patch.theme_preset.as_deref() == Some("default") {
            self.theme_setting = None;
        } else {
            patch!(theme_setting);
        }
        patch!(web_ui_list);
        patch!(clash_core);
        patch!(hotkeys);
        patch!(enable_global_hotkey);

        patch!(auto_close_connection);
        patch!(auto_check_update);
        patch!(update_proxy_entry);
        patch!(update_accel_prefix);
        patch!(auto_check_mihomo_update);
        patch!(default_latency_test);
        patch!(default_latency_timeout);
        patch!(default_speed_test);
        patch!(default_speed_test_concurrency);
        patch!(default_speed_test_timeout);
        patch!(enable_auto_delay_detection);
        patch!(auto_delay_detection_interval_minutes);
        patch!(enable_builtin_enhanced);
        patch!(proxy_layout_column);
        patch!(test_list);
        if let Some(next) = &patch.port_proxies {
            // Generic UI patches echo the entire port list. Only the revision-checked
            // rule editor owns this field: a stale tab must not undo newer rules.
            let prior: std::collections::HashMap<_, _> = self
                .port_proxies
                .iter()
                .flatten()
                .filter_map(|p| Some(((p.id.as_deref()?, p.subscription_uid.as_deref()?), &p.rule_overrides)))
                .collect();
            let ports = next
                .iter()
                .cloned()
                .map(|mut p| {
                    p.rule_overrides =
                        p.id.as_deref()
                            .zip(p.subscription_uid.as_deref())
                            .and_then(|key| prior.get(&key))
                            .map(|rules| (**rules).clone())
                            .unwrap_or_default();
                    p
                })
                .collect();
            self.port_proxies = Some(ports);
        }
        patch!(enabled_profile_uids);
        patch!(system_proxy_profile_uid);
        patch!(tun_proxy_profile_uid);
        patch!(default_rule_template);
        patch!(default_rule_template_key);
        patch!(default_rule_template_extra_rules);
        patch!(rule_template_items);
        patch!(auto_log_clean);
        patch!(enable_auto_backup_schedule);
        patch!(auto_backup_interval_hours);
        patch!(auto_backup_on_change);

        patch!(webdav_url);
        patch!(webdav_username);
        patch!(webdav_password);
        #[cfg(target_os = "macos")]
        patch!(enable_tray_speed);
        // patch!(enable_tray_icon);
        patch!(tray_proxy_groups_display_mode);
        patch!(tray_inline_outbound_modes);
        patch!(enable_auto_light_weight_mode);
        patch!(auto_light_weight_minutes);
        patch!(enable_ui_lightweight_optimizations);
        patch!(enable_dns_settings);
        patch!(home_cards);
        patch!(enable_external_controller);
        patch!(subscription_user_agent);
    }

    pub const fn get_singleton_port() -> u16 {
        crate::constants::network::ports::SINGLETON_SERVER
    }

    /// 获取日志等级
    pub fn get_log_level(&self) -> LevelFilter {
        if let Some(level) = self.app_log_level.as_ref() {
            match level.to_lowercase().as_str() {
                "silent" => LevelFilter::Off,
                "error" => LevelFilter::Error,
                "warn" => LevelFilter::Warn,
                "info" => LevelFilter::Info,
                "debug" => LevelFilter::Debug,
                "trace" => LevelFilter::Trace,
                _ => LevelFilter::Info,
            }
        } else {
            LevelFilter::Info
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    fn config_with_template(template: &str) -> IVerge {
        let mut config = IVerge::default();
        config.default_rule_template = Some(template.into());
        config
    }

    #[test]
    fn migrate_old_template_without_dns() {
        let old_template = "proxy-groups:\n  - name: 节点选择\n    type: select\n    proxies:\n      - DIRECT\nrules:\n  - MATCH,节点选择\n";
        let mut config = config_with_template(old_template);
        assert!(IVerge::migrate_default_rule_template_dns(&mut config));

        let migrated = config.default_rule_template.unwrap();
        let parsed: serde_yaml_ng::Mapping = serde_yaml_ng::from_str(&migrated).unwrap();
        assert!(parsed.contains_key("dns"));
        let dns = parsed.get("dns").unwrap().as_mapping().unwrap();
        assert_eq!(dns.get("enhanced-mode").unwrap().as_str(), Some("fake-ip"));
        // 原有内容保留
        assert!(parsed.contains_key("proxy-groups"));
        assert!(parsed.contains_key("rules"));
        // dns 在首位
        let first_key = parsed.keys().next().unwrap().as_str();
        assert_eq!(first_key, Some("dns"));
    }

    #[test]
    fn migrate_template_already_has_dns() {
        let template = crate::utils::subscription::UNIVERSAL_RECOMMENDED_RULE_TEMPLATE;
        let mut config = config_with_template(template);
        assert!(!IVerge::migrate_default_rule_template_dns(&mut config));
        assert_eq!(config.default_rule_template.unwrap(), template);
    }

    #[test]
    fn migrate_custom_template_without_dns() {
        let custom = "proxy-groups:\n  - name: 自定义\n    type: select\n    proxies:\n      - DIRECT\n";
        let mut config = config_with_template(custom);
        assert!(IVerge::migrate_default_rule_template_dns(&mut config));
        let parsed: serde_yaml_ng::Mapping =
            serde_yaml_ng::from_str(config.default_rule_template.as_ref().unwrap()).unwrap();
        assert!(parsed.contains_key("dns"));
    }

    #[test]
    fn migrate_none_template() {
        let mut config = IVerge::default();
        assert!(!IVerge::migrate_default_rule_template_dns(&mut config));
        assert!(config.default_rule_template.is_none());
    }
}
