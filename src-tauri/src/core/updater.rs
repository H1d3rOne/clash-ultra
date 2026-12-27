use crate::{config::Config, core::tray::Tray, process::AsyncHandler, singleton, utils::dirs};
use anyhow::Result;
use chrono::Utc;
use clash_ultra_logging::{Type, logging};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::Arc,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};
use tauri_plugin_updater::{Update, UpdaterExt as _};

/// 更新清单检查超时；下载安装包单独使用更长的超时。
pub const UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(30);
pub const UPDATE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

pub struct SilentUpdater {
    update_ready: AtomicBool,
    pending_bytes: RwLock<Option<Vec<u8>>>,
    pending_update: RwLock<Option<Update>>,
    pending_version: RwLock<Option<String>>,
}

singleton!(SilentUpdater, SILENT_UPDATER);

/// Current silent-download progress as a percentage (0-100).
/// `None` means no download is in progress. Read by the tray tooltip so the
/// user can see download progress without a foreground window.
static DOWNLOAD_PROGRESS: std::sync::LazyLock<RwLock<Option<(String, u32)>>> =
    std::sync::LazyLock::new(|| RwLock::new(None));

/// Update the shared download-progress state used by the tray tooltip.
/// Pass `None` to clear it once the download finishes or fails.
pub fn set_download_progress(progress: Option<(String, u32)>) {
    *DOWNLOAD_PROGRESS.write() = progress;
}

/// Read a snapshot of the current download progress for the tray tooltip.
pub fn current_download_progress() -> Option<(String, u32)> {
    DOWNLOAD_PROGRESS.read().clone()
}

impl SilentUpdater {
    const fn new() -> Self {
        Self {
            update_ready: AtomicBool::new(false),
            pending_bytes: RwLock::new(None),
            pending_update: RwLock::new(None),
            pending_version: RwLock::new(None),
        }
    }

    pub fn is_update_ready(&self) -> bool {
        self.update_ready.load(Ordering::Acquire)
    }
}

// ─── Disk Cache ───────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct UpdateCacheMeta {
    version: String,
    downloaded_at: String,
}

impl SilentUpdater {
    fn cache_dir() -> Result<PathBuf> {
        Ok(dirs::app_home_dir()?.join("update_cache"))
    }

    fn write_cache(bytes: &[u8], version: &str) -> Result<()> {
        let cache_dir = Self::cache_dir()?;
        std::fs::create_dir_all(&cache_dir)?;

        let bin_path = cache_dir.join("pending_update.bin");
        std::fs::write(&bin_path, bytes)?;

        let meta = UpdateCacheMeta {
            version: version.to_string(),
            downloaded_at: Utc::now().to_rfc3339(),
        };
        let meta_path = cache_dir.join("pending_update.json");
        std::fs::write(&meta_path, serde_json::to_string_pretty(&meta)?)?;

        logging!(
            info,
            Type::System,
            "Update cache written: version={}, size={} bytes",
            version,
            bytes.len()
        );
        Ok(())
    }

    fn read_cache_bytes() -> Result<Vec<u8>> {
        let bin_path = Self::cache_dir()?.join("pending_update.bin");
        Ok(std::fs::read(bin_path)?)
    }

    fn read_cache_meta() -> Result<UpdateCacheMeta> {
        let meta_path = Self::cache_dir()?.join("pending_update.json");
        let content = std::fs::read_to_string(meta_path)?;
        Ok(serde_json::from_str(&content)?)
    }

    fn delete_cache() {
        if let Ok(cache_dir) = Self::cache_dir()
            && cache_dir.exists()
        {
            if let Err(e) = std::fs::remove_dir_all(&cache_dir) {
                logging!(warn, Type::System, "Failed to delete update cache: {e}");
            } else {
                logging!(info, Type::System, "Update cache deleted");
            }
        }
    }
}

// ─── Proxy Resolution ─────────────────────────────────────────────────────────

/// 将监听地址归一为客户端可连接地址
fn update_proxy_host(listen: Option<&str>, fallback: &str) -> String {
    let host = listen.map(str::trim).filter(|h| !h.is_empty()).unwrap_or(fallback);
    match host {
        "0.0.0.0" | "::" | "*" | "[::]" => "127.0.0.1".to_string(),
        other => other.to_string(),
    }
}

/// 解析更新入口对应的代理地址。entry 是一个具体选择：
///   - "direct"      直连
///   - "port:<id>"   指定的某个已启用端口代理（按 id 精确匹配）
///   - "kernel"      内核 mixed port（系统代理 / TUN 共用）
///   - 空 / 旧值 "current"  按当前模式兜底
async fn resolve_update_proxy() -> Option<reqwest::Url> {
    let config = Config::app_config().await;
    let verge = config.latest_arc();

    let entry = verge.update_proxy_entry.as_deref().unwrap_or("").trim();
    if entry.eq_ignore_ascii_case("direct") || entry.eq_ignore_ascii_case("accel") {
        logging!(info, Type::System, "Update entry is {entry}, no local proxy");
        return None;
    }

    let default_host = verge
        .proxy_host
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .unwrap_or("127.0.0.1");

    let mixed_port = || async {
        match verge.verge_mixed_port.filter(|p| *p > 0) {
            Some(p) => p,
            None => Config::clash().await.latest_arc().get_mixed_port(),
        }
    };

    let raw = if let Some(id) = entry.strip_prefix("port:") {
        // 指定某个具体端口代理：按 id 精确匹配，且必须仍启用
        let chosen = verge.port_proxies.as_ref().and_then(|list| {
            list.iter().find(|p| {
                p.id.as_deref() == Some(id) && p.enabled.unwrap_or(false) && p.port.filter(|port| *port > 0).is_some()
            })
        });
        match chosen {
            Some(item) => {
                let port = item.port.unwrap_or(0);
                let host = update_proxy_host(item.listen.as_deref(), default_host);
                let scheme = match item.r#type.as_deref().unwrap_or("mixed") {
                    "socks" => "socks5",
                    _ => "http",
                };
                format!("{scheme}://{host}:{port}")
            }
            None => {
                logging!(
                    warn,
                    Type::System,
                    "Selected update port proxy {id} is not available, using direct"
                );
                return None;
            }
        }
    } else if matches!(entry, "kernel" | "system" | "tun" | "current") {
        // 明确指定内核 mixed port
        let port = mixed_port().await;
        if port == 0 {
            logging!(warn, Type::System, "Update entry has invalid mixed port");
            return None;
        }
        format!("http://{}:{port}", update_proxy_host(Some(default_host), "127.0.0.1"))
    } else {
        // 未配置（空）：按当前模式兜底
        if !verge.enable_tun_mode.unwrap_or(false) && !verge.enable_system_proxy.unwrap_or(false) {
            let chosen = verge.port_proxies.as_ref().and_then(|list| {
                list.iter()
                    .find(|p| p.enabled.unwrap_or(false) && p.port.filter(|port| *port > 0).is_some())
            });
            match chosen {
                Some(item) => {
                    let port = item.port.unwrap_or(0);
                    let host = update_proxy_host(item.listen.as_deref(), default_host);
                    let scheme = match item.r#type.as_deref().unwrap_or("mixed") {
                        "socks" => "socks5",
                        _ => "http",
                    };
                    format!("{scheme}://{host}:{port}")
                }
                None => {
                    logging!(warn, Type::System, "No enabled port proxy for update, using direct");
                    return None;
                }
            }
        } else {
            let port = mixed_port().await;
            if port == 0 {
                logging!(warn, Type::System, "Update entry has invalid mixed port");
                return None;
            }
            format!("http://{}:{port}", update_proxy_host(Some(default_host), "127.0.0.1"))
        }
    };

    match reqwest::Url::parse(&raw) {
        Ok(url) => {
            logging!(info, Type::System, "Update requests will use proxy {url}");
            Some(url)
        }
        Err(e) => {
            logging!(
                warn,
                Type::System,
                "Failed to build update proxy URL {raw}: {e}, using direct"
            );
            None
        }
    }
}

// ─── Acceleration Prefix ──────────────────────────────────────────────────────

/// 规范化更新加速前缀：仅允许 https 地址，并统一以 `/` 结尾。
/// Tauri updater 在 release 构建中强制要求 endpoints 使用 https，
/// 允许 http 前缀会导致 `InsecureTransportProtocol` 错误。
pub fn normalize_update_accel_prefix(prefix: Option<&str>) -> Option<String> {
    let trimmed = prefix?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return None;
    }
    Some(format!("{}/", trimmed.trim_end_matches('/')))
}

/// 给更新地址加上加速前缀（gh-proxy 风格：`前缀 + 完整原地址`）。
pub fn accelerate_update_url(url: &str, prefix: &str) -> Option<String> {
    let normalized = normalize_update_accel_prefix(Some(prefix))?;
    if url.starts_with(&normalized) {
        return Some(url.to_string());
    }
    Some(format!("{normalized}{url}"))
}

/// 读取当前生效的加速前缀（仅更新入口为 `accel` 时生效）。
pub fn current_update_accel_prefix(verge: &crate::config::IVerge) -> Option<String> {
    if verge.update_proxy_entry.as_deref().map(str::trim) != Some("accel") {
        return None;
    }
    normalize_update_accel_prefix(verge.update_accel_prefix.as_deref())
}

/// 从 tauri.conf.json 读取默认的更新清单端点。
pub fn default_update_endpoint(app_handle: &tauri::AppHandle) -> Option<reqwest::Url> {
    app_handle
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|v| v.get("endpoints"))
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .and_then(|s| reqwest::Url::parse(s).ok())
}

/// 按加速前缀构造检查端点，失败时回退到默认端点。
pub fn accelerated_endpoints(app_handle: &tauri::AppHandle, prefix: &str) -> Vec<reqwest::Url> {
    match default_update_endpoint(app_handle)
        .and_then(|endpoint| accelerate_update_url(endpoint.as_str(), prefix))
        .and_then(|url| reqwest::Url::parse(&url).ok())
    {
        Some(url) => vec![url],
        None => default_update_endpoint(app_handle).into_iter().collect(),
    }
}

/// 若配置了加速前缀，则改写 Update 的安装包下载地址；同时为下载设置超时，
/// 防止节点卡住时下载与更新弹窗无限挂起。
pub fn accelerate_update(update: &mut Update, prefix: Option<&str>) {
    if let Some(prefix) = prefix
        && let Some(url) =
            accelerate_update_url(update.download_url.as_str(), prefix).and_then(|s| reqwest::Url::parse(&s).ok())
    {
        logging!(info, Type::System, "Update download via accel prefix: {url}");
        update.download_url = url;
    }
    // builder 上的短超时用于检查清单；下载大包需要更长的独立超时。
    update.timeout = Some(UPDATE_DOWNLOAD_TIMEOUT);
}

/// 构造更新检查器：加速前缀与本地代理互斥，加速入口优先使用前缀。
pub async fn build_update_checker(
    app_handle: &tauri::AppHandle,
    use_proxy: bool,
    prefix: Option<&str>,
) -> Result<tauri_plugin_updater::Updater> {
    let mut builder = app_handle.updater_builder().timeout(UPDATE_CHECK_TIMEOUT);
    if let Some(prefix) = prefix {
        builder = builder.endpoints(accelerated_endpoints(app_handle, prefix))?;
    } else if use_proxy && let Some(proxy) = resolve_update_proxy().await {
        builder = builder.proxy(proxy);
    }
    Ok(builder.build()?)
}

// ─── Version Comparison ───────────────────────────────────────────────────────

/// Returns true if version `a` <= version `b` using semver-like comparison.
/// Strips leading 'v', splits on '.', handles pre-release suffixes.
fn version_lte(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split('.')
            .filter_map(|part| {
                let numeric = part.split('-').next().unwrap_or("0");
                numeric.parse::<u64>().ok()
            })
            .collect()
    };

    let a_parts = parse(a);
    let b_parts = parse(b);
    let len = a_parts.len().max(b_parts.len());

    for i in 0..len {
        let av = a_parts.get(i).copied().unwrap_or(0);
        let bv = b_parts.get(i).copied().unwrap_or(0);
        if av < bv {
            return true;
        }
        if av > bv {
            return false;
        }
    }
    true // equal
}

// ─── Startup Install & Cache Management ─────────────────────────────────────

impl SilentUpdater {
    /// Called at app startup. If a cached update exists and is newer than the current version,
    /// attempt to install it immediately (before the main app initializes).
    /// Returns true if install was triggered (app should relaunch), false otherwise.
    pub async fn try_install_on_startup(&self, app_handle: &tauri::AppHandle) -> bool {
        let current_version = env!("CARGO_PKG_VERSION");

        let meta = match Self::read_cache_meta() {
            Ok(meta) => meta,
            Err(_) => return false, // No cache, nothing to do
        };

        let cached_version = &meta.version;

        if version_lte(cached_version, current_version) {
            logging!(
                info,
                Type::System,
                "Update cache version ({}) <= current ({}), cleaning up",
                cached_version,
                current_version
            );
            Self::delete_cache();
            return false;
        }

        logging!(
            info,
            Type::System,
            "Update cache version ({}) > current ({}), asking user to install",
            cached_version,
            current_version
        );

        // Ask user for confirmation — they can skip and use the app normally.
        // The cache is preserved so next launch will ask again.
        if !Self::ask_user_to_install(app_handle, cached_version).await {
            logging!(info, Type::System, "User skipped update install, starting normally");
            return false;
        }

        // Read cached bytes
        let bytes = match Self::read_cache_bytes() {
            Ok(b) => b,
            Err(e) => {
                logging!(
                    warn,
                    Type::System,
                    "Failed to read cached update bytes: {e}, cleaning up"
                );
                Self::delete_cache();
                return false;
            }
        };

        // Need a fresh Update object from the server to call install().
        // This is a lightweight HTTP request (< 1s), not a re-download.
        // 先走 clash 代理，内核未就绪时直连兜底。
        let update = match Self::check_update(app_handle, true).await {
            Ok(Some(u)) => u,
            Ok(None) => {
                logging!(
                    info,
                    Type::System,
                    "No update available from server, cache may be stale, cleaning up"
                );
                Self::delete_cache();
                return false;
            }
            Err(e) => {
                logging!(warn, Type::System, "Proxied startup check failed: {e}, retrying direct");
                match Self::check_update(app_handle, false).await {
                    Ok(Some(u)) => u,
                    Ok(None) => {
                        Self::delete_cache();
                        return false;
                    }
                    Err(e2) => {
                        logging!(
                            warn,
                            Type::System,
                            "Direct startup check also failed: {e2}, will retry next launch"
                        );
                        return false; // Keep cache for next attempt
                    }
                }
            }
        };

        // Verify the server's version matches the cached version.
        // If server now has a newer version, our cached bytes are stale.
        if update.version != *cached_version {
            logging!(
                info,
                Type::System,
                "Server version ({}) != cached version ({}), cache is stale, cleaning up",
                update.version,
                cached_version
            );
            Self::delete_cache();
            return false;
        }

        let version = update.version.clone();
        logging!(info, Type::System, "Installing cached update v{version} at startup...");

        // Show splash window so user knows the app is updating, not frozen
        Self::show_update_splash(app_handle, &version);

        // install() is sync and may hang (known bug #2558), so run with a timeout.
        // On Windows, NSIS takes over the process so install() may never return — that's OK.
        let install_result = tokio::task::spawn_blocking({
            let bytes = bytes.clone();
            let update = update.clone();
            move || update.install(&bytes)
        });

        let success = match tokio::time::timeout(std::time::Duration::from_secs(30), install_result).await {
            Ok(Ok(Ok(()))) => {
                logging!(info, Type::System, "Update v{version} install triggered at startup");
                Self::delete_cache();
                true
            }
            Ok(Ok(Err(e))) => {
                logging!(
                    warn,
                    Type::System,
                    "Startup install failed: {e}, will retry next launch"
                );
                false
            }
            Ok(Err(e)) => {
                logging!(
                    warn,
                    Type::System,
                    "Startup install task panicked: {e}, will retry next launch"
                );
                false
            }
            Err(_) => {
                logging!(
                    warn,
                    Type::System,
                    "Startup install timed out (30s), will retry next launch"
                );
                false
            }
        };

        // Close splash window if install failed and app continues normally
        if !success {
            Self::close_update_splash(app_handle);
        }

        success
    }
}

// ─── User Confirmation Dialog ────────────────────────────────────────────────

impl SilentUpdater {
    /// Build an updater (optionally via the clash proxy or accel prefix) and check the server.
    /// When the acceleration prefix is unreachable, fall back to the default endpoint directly.
    async fn check_update(app_handle: &tauri::AppHandle, use_proxy: bool) -> Result<Option<Update>> {
        let prefix = current_update_accel_prefix(&Config::app_config().await.latest_arc());
        let updater = build_update_checker(app_handle, use_proxy, prefix.as_deref()).await?;
        let result = match updater.check().await {
            Ok(update) => update,
            Err(e) if prefix.is_some() => {
                logging!(
                    warn,
                    Type::System,
                    "Accelerated update check failed: {e}, falling back to default endpoint"
                );
                let fallback = build_update_checker(app_handle, false, None).await?;
                fallback.check().await?
            }
            Err(e) => return Err(e.into()),
        };
        let mut update = result;
        if let Some(ref mut update) = update {
            accelerate_update(update, prefix.as_deref());
        }
        Ok(update)
    }
}

impl SilentUpdater {
    /// Show a native dialog asking the user to install or skip the update.
    /// Returns true if user chose to install, false if they chose to skip.
    async fn ask_user_to_install(app_handle: &tauri::AppHandle, version: &str) -> bool {
        use tauri_plugin_dialog::{DialogExt as _, MessageDialogButtons, MessageDialogKind};

        let title = clash_ultra_i18n::t!("notifications.updateReady.title");
        let body = clash_ultra_i18n::t!("notifications.updateReady.body").replace("{version}", version);
        let install_now = clash_ultra_i18n::t!("notifications.updateReady.installNow").into_owned();
        let later = clash_ultra_i18n::t!("notifications.updateReady.later").into_owned();

        let (tx, rx) = tokio::sync::oneshot::channel();

        app_handle
            .dialog()
            .message(body)
            .title(title)
            .buttons(MessageDialogButtons::OkCancelCustom(install_now, later))
            .kind(MessageDialogKind::Info)
            .show(move |confirmed| {
                let _ = tx.send(confirmed);
            });

        rx.await.unwrap_or(false)
    }
}

// ─── Update Splash Window ────────────────────────────────────────────────────

impl SilentUpdater {
    /// Show a small centered splash window indicating update is being installed.
    /// Injects HTML via eval() after window creation so it doesn't depend on any
    /// external file in the bundle.
    fn show_update_splash(app_handle: &tauri::AppHandle, version: &str) {
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let window = match WebviewWindowBuilder::new(app_handle, "update-splash", WebviewUrl::App("index.html".into()))
            .title("Clash Ultra - Updating")
            .inner_size(300.0, 180.0)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .closable(false)
            .decorations(false)
            .center()
            .always_on_top(true)
            .visible(true)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                logging!(warn, Type::System, "Failed to create update splash: {e}");
                return;
            }
        };

        let js = format!(
            r#"
            document.documentElement.innerHTML = `
            <head><meta charset="utf-8"/><style>
              *{{margin:0;padding:0;box-sizing:border-box}}
              html,body{{height:100%;overflow:hidden;user-select:none;-webkit-user-select:none;
                font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif}}
              body{{display:flex;flex-direction:column;align-items:center;justify-content:center;
                background:#1e1e2e;color:#cdd6f4}}
              @media(prefers-color-scheme:light){{
                body{{background:#eff1f5;color:#4c4f69}}
                .bar{{background:#dce0e8}}.fill{{background:#1e66f5}}.sub{{color:#6c6f85}}
              }}
              .icon{{width:48px;height:48px;margin-bottom:16px;animation:pulse 2s ease-in-out infinite}}
              .title{{font-size:16px;font-weight:600;margin-bottom:6px}}
              .sub{{font-size:13px;color:#a6adc8;margin-bottom:20px}}
              .bar{{width:200px;height:4px;background:#313244;border-radius:2px;overflow:hidden}}
              .fill{{height:100%;width:30%;background:#89b4fa;border-radius:2px;animation:ind 1.5s ease-in-out infinite}}
              @keyframes ind{{0%{{width:0;margin-left:0}}50%{{width:40%;margin-left:30%}}100%{{width:0;margin-left:100%}}}}
              @keyframes pulse{{0%,100%{{opacity:1}}50%{{opacity:.6}}}}
            </style></head>
            <body>
              <svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/>
                <polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/>
              </svg>
              <div class="title">Installing Update...</div>
              <div class="sub">v{version}</div>
              <div class="bar"><div class="fill"></div></div>
            </body>`;
            "#
        );

        // Retry eval a few times — the webview may not be ready immediately
        std::thread::spawn(move || {
            for i in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(100 * (i + 1)));
                if window.eval(&js).is_ok() {
                    return;
                }
            }
        });

        logging!(info, Type::System, "Update splash window shown");
    }

    /// Close the update splash window (e.g. after install failure).
    fn close_update_splash(app_handle: &tauri::AppHandle) {
        use tauri::Manager as _;
        if let Some(window) = app_handle.get_webview_window("update-splash") {
            let _ = window.close();
            logging!(info, Type::System, "Update splash window closed");
        }
    }
}

// ─── Background Check and Download ───────────────────────────────────────────

impl SilentUpdater {
    async fn check_and_download(&self, app_handle: &tauri::AppHandle, use_proxy: bool) -> Result<()> {
        let is_portable = *dirs::PORTABLE_FLAG.get().unwrap_or(&false);
        if is_portable {
            logging!(debug, Type::System, "Silent update skipped: portable build");
            return Ok(());
        }

        let auto_check = Config::app_config()
            .await
            .latest_arc()
            .auto_check_update
            .unwrap_or(true);
        if !auto_check {
            logging!(debug, Type::System, "Silent update skipped: auto_check_update is false");
            return Ok(());
        }

        if self.is_update_ready() {
            logging!(debug, Type::System, "Silent update skipped: update already pending");
            return Ok(());
        }

        logging!(info, Type::System, "Silent updater: checking for updates...");

        let mut update = match Self::check_update(app_handle, use_proxy).await {
            Ok(Some(update)) => update,
            Ok(None) => {
                logging!(info, Type::System, "Silent updater: no update available");
                return Ok(());
            }
            Err(e) => {
                logging!(warn, Type::System, "Silent updater: check failed: {e}");
                return Err(e);
            }
        };

        let version = update.version.clone();
        logging!(info, Type::System, "Silent updater: update available: v{version}");

        if let Some(body) = &update.body
            && body.to_lowercase().contains("break change")
        {
            logging!(
                info,
                Type::System,
                "Silent updater: breaking change detected in v{version}, notifying frontend"
            );
            super::handle::Handle::notice_message(
                "info",
                format!("New version v{version} contains breaking changes. Please update manually."),
            );
            return Ok(());
        }

        logging!(info, Type::System, "Silent updater: downloading v{version}...");

        // 累加已下载字节，仅在整数百分比变化时刷新托盘，避免高频重绘
        let downloaded_bytes = Arc::new(AtomicU64::new(0));
        let last_percent = Arc::new(AtomicU64::new(u64::MAX));
        let progress_version = version.clone();
        let dl_counter = downloaded_bytes.clone();
        let last_pct = last_percent.clone();
        let pv = progress_version.clone();

        // 初始进度 0%，让用户立即看到下载已开始
        set_download_progress(Some((progress_version.clone(), 0)));
        AsyncHandler::spawn(|| async {
            let _ = Tray::global().update_tooltip().await;
        });

        let bytes = update
            .download(
                move |chunk_len, content_len| {
                    let total = dl_counter.fetch_add(chunk_len as u64, Ordering::Relaxed);
                    let total = total + chunk_len as u64;
                    let percent = match content_len {
                        Some(len) if len > 0 => ((total as f64 / len as f64) * 100.0).clamp(0.0, 100.0) as u32,
                        _ => 0,
                    };
                    let prev = last_pct.swap(percent as u64, Ordering::Relaxed);
                    if prev != percent as u64 {
                        set_download_progress(Some((pv.clone(), percent)));
                        AsyncHandler::spawn(|| async {
                            let _ = Tray::global().update_tooltip().await;
                        });
                    }
                },
                || {
                    logging!(info, Type::System, "Silent updater: download complete");
                },
            )
            .await?;

        // 下载结束（成功或后续出错）后清理进度显示
        set_download_progress(None);
        AsyncHandler::spawn(|| async {
            let _ = Tray::global().update_tooltip().await;
        });

        if let Err(e) = Self::write_cache(&bytes, &version) {
            logging!(warn, Type::System, "Silent updater: failed to write cache: {e}");
        }

        *self.pending_bytes.write() = Some(bytes);
        *self.pending_update.write() = Some(update);
        *self.pending_version.write() = Some(version.clone());
        self.update_ready.store(true, Ordering::Release);

        logging!(
            info,
            Type::System,
            "Silent updater: v{version} ready for startup install on next launch"
        );
        Ok(())
    }

    pub async fn start_background_check(&self, app_handle: tauri::AppHandle) {
        logging!(info, Type::System, "Silent updater: background task started");

        tokio::time::sleep(std::time::Duration::from_secs(10)).await;

        loop {
            // 优先走 clash 代理；内核未就绪导致失败时，立即直连重试一次
            if let Err(e) = self.check_and_download(&app_handle, true).await {
                logging!(
                    warn,
                    Type::System,
                    "Silent updater: proxied cycle failed: {e}, retrying direct"
                );
                set_download_progress(None);
                AsyncHandler::spawn(|| async {
                    let _ = Tray::global().update_tooltip().await;
                });
                if let Err(e2) = self.check_and_download(&app_handle, false).await {
                    logging!(warn, Type::System, "Silent updater: direct retry also failed: {e2}");
                }
            }

            tokio::time::sleep(std::time::Duration::from_secs(24 * 60 * 60)).await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    // ─── version_lte tests ──────────────────────────────────────────────────

    #[test]
    fn test_version_equal() {
        assert!(version_lte("2.4.7", "2.4.7"));
    }

    #[test]
    fn test_version_less() {
        assert!(version_lte("2.4.7", "2.4.8"));
        assert!(version_lte("2.4.7", "2.5.0"));
        assert!(version_lte("2.4.7", "3.0.0"));
    }

    #[test]
    fn test_version_greater() {
        assert!(!version_lte("2.4.8", "2.4.7"));
        assert!(!version_lte("2.5.0", "2.4.7"));
        assert!(!version_lte("3.0.0", "2.4.7"));
    }

    #[test]
    fn test_version_with_v_prefix() {
        assert!(version_lte("v2.4.7", "2.4.8"));
        assert!(version_lte("2.4.7", "v2.4.8"));
        assert!(version_lte("v2.4.7", "v2.4.8"));
    }

    #[test]
    fn test_version_with_prerelease() {
        // "2.4.8-alpha" → numeric part is still "2.4.8"
        assert!(version_lte("2.4.7", "2.4.8-alpha"));
        assert!(version_lte("2.4.8-alpha", "2.4.8"));
        // Both have same numeric part, so equal → true
        assert!(version_lte("2.4.8-alpha", "2.4.8-beta"));
    }

    #[test]
    fn test_version_different_lengths() {
        assert!(version_lte("2.4", "2.4.1"));
        assert!(!version_lte("2.4.1", "2.4"));
        assert!(version_lte("2.4.0", "2.4"));
    }

    // ─── Accel prefix tests ─────────────────────────────────────────────────

    #[test]
    fn test_normalize_accel_prefix() {
        assert_eq!(
            normalize_update_accel_prefix(Some(" https://edgeone.gh-proxy.com ")),
            Some("https://edgeone.gh-proxy.com/".into())
        );
        assert_eq!(
            normalize_update_accel_prefix(Some("https://edgeone.gh-proxy.com///")),
            Some("https://edgeone.gh-proxy.com/".into())
        );
        // Tauri updater 在 release 构建中拒绝非 https endpoints
        assert_eq!(normalize_update_accel_prefix(Some("http://edgeone.gh-proxy.com")), None);
        assert_eq!(normalize_update_accel_prefix(Some("ftp://example.com")), None);
        assert_eq!(normalize_update_accel_prefix(Some("")), None);
        assert_eq!(normalize_update_accel_prefix(None), None);
    }

    #[test]
    fn test_accelerate_update_url() {
        let base = "https://github.com/H1d3rOne/clash-ultra/releases/download/updater/update.json";
        assert_eq!(
            accelerate_update_url(base, "https://edgeone.gh-proxy.com/").as_deref(),
            Some(
                "https://edgeone.gh-proxy.com/https://github.com/H1d3rOne/clash-ultra/releases/download/updater/update.json"
            )
        );
        let accelerated = "https://edgeone.gh-proxy.com/https://github.com/H1d3rOne/clash-ultra/releases/download/updater/update.json";
        assert_eq!(
            accelerate_update_url(accelerated, "https://edgeone.gh-proxy.com/").as_deref(),
            Some(accelerated)
        );
        assert_eq!(accelerate_update_url(base, "http://bad.example/"), None);
    }

    // ─── Cache metadata tests ───────────────────────────────────────────────

    #[test]
    fn test_cache_meta_serialize_roundtrip() {
        let meta = UpdateCacheMeta {
            version: "2.5.0".to_string(),
            downloaded_at: "2026-03-31T00:00:00Z".to_string(),
        };
        let json = serde_json::to_string(&meta).unwrap();
        let parsed: UpdateCacheMeta = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.version, "2.5.0");
        assert_eq!(parsed.downloaded_at, "2026-03-31T00:00:00Z");
    }

    #[test]
    fn test_cache_meta_invalid_json() {
        let result = serde_json::from_str::<UpdateCacheMeta>("not valid json");
        assert!(result.is_err());
    }

    #[test]
    fn test_cache_meta_missing_required_field() {
        let result = serde_json::from_str::<UpdateCacheMeta>(r#"{"version":"2.5.0"}"#);
        assert!(result.is_err()); // missing downloaded_at
    }
}
