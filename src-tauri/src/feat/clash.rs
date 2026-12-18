use crate::{
    config::{Config, incompatible_proxy_reason, quarantine_incompatible_proxies},
    core::{CoreManager, handle, tray},
    feat::clean_async,
    process::AsyncHandler,
    utils,
    utils::window_manager::WindowManager,
};
use anyhow::{Context as _, bail};
use bytes::BytesMut;
use clash_ultra_logging::{Type, logging};
use futures::{StreamExt as _, stream};
use once_cell::sync::Lazy;
use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};
use smartstring::alias::String;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::Emitter as _;
use tokio::time::Instant;

#[allow(clippy::expect_used)]
static TLS_CONFIG: Lazy<Arc<rustls::ClientConfig>> = Lazy::new(|| {
    let root_store = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("Failed to set TLS versions")
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Arc::new(config)
});

static PROXY_SPEED_TEST_LOCK: Lazy<tokio::sync::Mutex<()>> = Lazy::new(|| tokio::sync::Mutex::new(()));
/// 当前最新的延迟测试批次号。新一轮测试发起时自增，旧批次检测到自己已过期时
/// 会跳过结果写回，让"重复点击一键测速"能立即用新批次覆盖旧批次。
static DELAY_TEST_BATCH: AtomicU64 = AtomicU64::new(0);

/// 通知正在运行的旧批次：已有更新的批次发起。watch 会让 select! 立即返回，
/// 从而中断旧批次中尚未完成的 delay 请求（那些请求仍占用着全局锁）。
static DELAY_BATCH_CANCEL: Lazy<tokio::sync::watch::Sender<u64>> = Lazy::new(|| tokio::sync::watch::channel(0).0);

/// 若当前批次仍是最新批次，则把单个节点结果推送给前端；过期批次静默丢弃。
fn emit_delay_item_if_current(batch_id: Option<u64>, item: &ProxyDelayTestBatchItem) {
    let Some(id) = batch_id else {
        return;
    };
    if DELAY_TEST_BATCH.load(Ordering::SeqCst) != id {
        return;
    }
    emit_delay_batch_item(ProxyDelayBatchItemEvent {
        batch_id: id,
        proxy_name: item.proxy_name.clone(),
        result: item.result.clone(),
        error: item.error.as_ref().map(|v| v.to_string()),
    });
}

const TEST_PROXY_PREFIX: &str = "__ultra_test_proxy_";
const SPEED_TEST_LISTENER_PREFIX: &str = "__ultra_speed_test_";
const DELAY_TEST_LISTENER_PREFIX: &str = "__ultra_delay_test_";

/// 批量延迟测试过程中逐个推送的节点结果事件（前端按 batchId 过滤旧批次）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyDelayBatchItemEvent {
    pub batch_id: u64,
    pub proxy_name: String,
    pub result: Option<ProxyDelayTestResult>,
    pub error: Option<std::string::String>,
}

fn emit_delay_batch_item(item: ProxyDelayBatchItemEvent) {
    let Ok(payload) = serde_json::to_value(&item) else {
        return;
    };
    // 与通知系统一致：emit 会持有 webview 注册表锁，必须切到主线程再发，
    // 避免在 worker 线程上和 Wry 的 UI 线程互等造成死锁。
    if let Err(e) = handle::Handle::app_handle().run_on_main_thread(move || {
        if let Some(window) = WindowManager::get_main_window()
            && let Err(e) = window.emit("ultra://proxy-delay-batch-item", payload)
        {
            logging!(warn, Type::Frontend, "Delay batch item emit failed: {e}");
        }
    }) {
        logging!(warn, Type::Frontend, "Delay batch item dispatch failed: {e}");
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySpeedTestResult {
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub speed_bps: f64,
    pub source_url: String,
    pub fallback_index: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySpeedTestBatchItem {
    pub proxy_name: String,
    pub result: Option<ProxySpeedTestResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct SpeedTestListener {
    proxy_name: String,
    listener_name: String,
    port: u16,
    target_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyDelayTestResult {
    pub delay: u32,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyDelayTestBatchItem {
    pub proxy_name: String,
    pub result: Option<ProxyDelayTestResult>,
    pub error: Option<String>,
}

/// Restart the Clash core
pub async fn restart_clash_core() {
    match CoreManager::global().restart_core().await {
        Ok(_) => {
            handle::Handle::refresh_clash();
            handle::Handle::notice_message("set_config::ok", "ok");
        }
        Err(err) => {
            handle::Handle::notice_message("set_config::error", format!("{err}"));
            logging!(error, Type::Core, "{err}");
        }
    }
}

/// Restart the application
pub async fn restart_app() {
    logging!(debug, Type::System, "启动重启应用流程");
    // 设置退出标志
    handle::Handle::global().set_is_exiting();

    utils::server::shutdown_embedded_server();
    Config::apply_all_and_save_file().await;

    logging!(info, Type::System, "开始异步清理资源");
    let cleanup_result = clean_async().await;

    logging!(
        info,
        Type::System,
        "资源清理完成，退出代码: {}",
        if cleanup_result { 0 } else { 1 }
    );

    let app_handle = handle::Handle::app_handle();
    app_handle.restart();
}

fn after_change_clash_mode() {
    AsyncHandler::spawn(move || async {
        let mihomo = handle::Handle::mihomo().await;
        match mihomo.get_connections().await {
            Ok(connections) => {
                if let Some(connections_array) = connections.connections {
                    for connection in connections_array {
                        let _ = mihomo.close_connection(&connection.id).await;
                    }
                    drop(mihomo);
                }
            }
            Err(err) => {
                logging!(error, Type::Core, "Failed to get connections: {err}");
            }
        }
    });
}

async fn should_force_rule_mode_for_port_proxy() -> bool {
    let verge = Config::app_config().await.latest_arc();
    !verge.enable_system_proxy.unwrap_or(false)
        && !verge.enable_tun_mode.unwrap_or(false)
        && verge
            .port_proxies
            .as_ref()
            .is_some_and(|items| items.iter().any(|item| item.enabled.unwrap_or(false)))
}

/// Change Clash mode (rule/global/direct/script)
pub async fn change_clash_mode(mut mode: String) {
    if mode != "rule" && should_force_rule_mode_for_port_proxy().await {
        logging!(
            info,
            Type::Core,
            "port proxy mode is active; force clash mode from {mode} to rule"
        );
        mode = "rule".into();
    }

    let mut mapping = Mapping::new();
    mapping.insert(Value::from("mode"), Value::from(mode.as_str()));
    // Convert YAML mapping to JSON Value
    let json_value = serde_json::json!({
        "mode": mode
    });
    logging!(debug, Type::Core, "change clash mode to {mode}");
    match handle::Handle::mihomo().await.patch_base_config(&json_value).await {
        Ok(_) => {
            // 更新订阅
            let clash = Config::clash().await;
            clash.edit_draft(|d| d.patch_config(&mapping));
            clash.apply();

            // 分离数据获取和异步调用
            let clash_data = clash.data_arc();
            if clash_data.save_config().await.is_ok() {
                handle::Handle::refresh_clash();
                tray::Tray::global().update_menu_and_icon().await;
            }

            let is_auto_close_connection = Config::app_config()
                .await
                .data_arc()
                .auto_close_connection
                .unwrap_or(false);
            if is_auto_close_connection {
                after_change_clash_mode();
            }
        }
        Err(err) => logging!(error, Type::Core, "{err}"),
    }
}

/// Test delay to a URL through proxy.
/// HTTPS: measures TLS handshake time. HTTP: measures HEAD round-trip time.
/// 对 SOCKS5 代理完成握手（无认证），返回已可用于转发目标流量的连接。
/// 采用 socks5h 语义：域名由代理端解析，与端口代理正常使用一致。
async fn socks5_connect(proxy_port: u16, host: &str, port: u16) -> anyhow::Result<tokio::net::TcpStream> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpStream;

    let mut stream = TcpStream::connect(format!("127.0.0.1:{proxy_port}")).await?;
    // greeting: VER=5 NMETHODS=1 METHODS=[NO AUTH]
    stream.write_all(&[0x05, 0x01, 0x00]).await?;
    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply).await?;
    if reply[0] != 0x05 || reply[1] == 0xff {
        anyhow::bail!("SOCKS5 代理不接受无认证连接");
    }
    // connect: VER=5 CMD=1 RSV=0 ATYP=3(域名) LEN DOMAIN PORT
    let domain = host.as_bytes();
    if domain.len() > 255 {
        anyhow::bail!("域名过长，无法通过 SOCKS5 代理连接");
    }
    let mut request = Vec::with_capacity(4 + 1 + domain.len() + 2);
    request.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, domain.len() as u8]);
    request.extend_from_slice(domain);
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await?;

    // reply: VER REP RSV ATYP ...
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 || head[1] != 0x00 {
        anyhow::bail!("SOCKS5 代理连接目标失败 (reply={})", head[1]);
    }
    // 吃掉地址部分：IPv4=4 / 域名=1+len / IPv6=16，再吃 2 字节端口
    let addr_len = match head[3] {
        0x01 => 4,
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            len[0] as usize
        }
        0x04 => 16,
        _ => anyhow::bail!("SOCKS5 代理返回未知地址类型"),
    };
    let mut tail = vec![0u8; addr_len + 2];
    stream.read_exact(&mut tail).await?;
    Ok(stream)
}

pub async fn test_delay(url: String, proxy_port: Option<u16>, proxy_type: Option<String>) -> anyhow::Result<u32> {
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpStream;
    use tokio::time::Instant;

    let parsed = tauri::Url::parse(&url)?;
    let is_https = parsed.scheme() == "https";
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("Invalid URL: no host"))?
        .to_string();
    let port = parsed.port().unwrap_or(if is_https { 443 } else { 80 });

    let verge = Config::app_config().await.latest_arc();
    // 端口代理模式：前端显式给出当前端口代理的监听端口，测试流量走该 listener，
    // 与普通应用使用该端口代理完全一致（由该端口绑定的订阅规则/节点处理）。
    // 否则回退到系统代理 / TUN 的 mixed 端口；都未开启则直连。
    let (proxy_port, is_socks) = if let Some(pp) = proxy_port.filter(|p| *p > 0) {
        let socks = proxy_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("socks") || t.eq_ignore_ascii_case("socks5"));
        (Some(pp), socks)
    } else if verge.enable_system_proxy.unwrap_or(false) || verge.enable_tun_mode.unwrap_or(false) {
        let pp = match verge.verge_mixed_port {
            Some(p) => p,
            None => Config::clash().await.data_arc().get_mixed_port(),
        };
        (Some(pp), false)
    } else {
        (None, false)
    };

    tokio::time::timeout(Duration::from_secs(10), async {
        let start = Instant::now();
        let mut buf = BytesMut::with_capacity(1024);

        if is_https {
            let stream = match proxy_port {
                Some(pp) if is_socks => socks5_connect(pp, &host, port).await?,
                Some(pp) => {
                    let mut s = TcpStream::connect(format!("127.0.0.1:{pp}")).await?;
                    s.write_all(format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n").as_bytes())
                        .await?;
                    s.read_buf(&mut buf).await?;
                    if !buf.windows(3).any(|w| w == b"200") {
                        return Err(anyhow::anyhow!("Proxy CONNECT failed"));
                    }
                    s
                }
                None => TcpStream::connect(format!("{host}:{port}")).await?,
            };
            let connector = tokio_rustls::TlsConnector::from(Arc::clone(&TLS_CONFIG));
            let server_name = rustls::pki_types::ServerName::try_from(host.as_str())
                .map_err(|_| anyhow::anyhow!("Invalid DNS name: {host}"))?
                .to_owned();
            connector.connect(server_name, stream).await?;
        } else {
            let stream = match proxy_port {
                Some(pp) if is_socks => {
                    let mut s = socks5_connect(pp, &host, port).await?;
                    s.write_all(format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes())
                        .await?;
                    s
                }
                Some(pp) => {
                    let mut s = TcpStream::connect(format!("127.0.0.1:{pp}")).await?;
                    s.write_all(format!("HEAD {url} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes())
                        .await?;
                    s
                }
                None => {
                    let mut s = TcpStream::connect(format!("{host}:{port}")).await?;
                    s.write_all(format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes())
                        .await?;
                    s
                }
            };
            let mut stream = stream;
            let _ = stream.read(&mut buf).await?;
        }

        // frontend treats 0 as timeout
        Ok((start.elapsed().as_millis() as u32).max(1))
    })
    .await
    .unwrap_or(Ok(10000u32))
}

/// Test proxy download speed by creating a temporary local mixed listener
/// that points directly to the specified proxy node.
pub async fn test_proxy_speed(
    proxy_name: String,
    url: Option<String>,
    timeout: Option<u64>,
    max_bytes: Option<u64>,
    profile_uid: Option<String>,
) -> anyhow::Result<ProxySpeedTestResult> {
    let mut items =
        test_proxy_speed_batch(vec![proxy_name.clone()], url, timeout, max_bytes, Some(1), profile_uid).await?;
    let item = items
        .pop()
        .ok_or_else(|| anyhow::anyhow!("speed test returned no result for {proxy_name}"))?;

    match item.result {
        Some(result) => Ok(result),
        None => bail!(
            item.error
                .unwrap_or_else(|| format!("speed test failed for {proxy_name}").into())
        ),
    }
}

/// Test multiple proxies in one runtime-config session. This avoids repeatedly
/// reloading mihomo while concurrent speed tests are still downloading.
pub async fn test_proxy_speed_batch(
    proxy_names: Vec<String>,
    url: Option<String>,
    timeout: Option<u64>,
    max_bytes: Option<u64>,
    concurrency: Option<usize>,
    profile_uid: Option<String>,
) -> anyhow::Result<Vec<ProxySpeedTestBatchItem>> {
    let _guard = PROXY_SPEED_TEST_LOCK.lock().await;
    let timeout = Duration::from_millis(timeout.unwrap_or(15_000).clamp(3_000, 120_000));
    let max_bytes = max_bytes
        .unwrap_or(5 * 1024 * 1024)
        .clamp(256 * 1024, 200 * 1024 * 1024);
    let actual_concurrency = concurrency.unwrap_or(10).clamp(1, 20);
    let speed_test_urls = resolve_speed_test_urls(url).await;
    let proxy_names = dedup_proxy_names(proxy_names);

    if proxy_names.is_empty() {
        return Ok(Vec::new());
    }

    let mut listeners = Vec::with_capacity(proxy_names.len());
    for proxy_name in proxy_names {
        listeners.push(SpeedTestListener {
            proxy_name,
            listener_name: format!("{SPEED_TEST_LISTENER_PREFIX}{}", nanoid::nanoid!(8)).into(),
            port: get_free_local_port().await?,
            target_name: String::new(),
        });
    }

    let (active_listeners, mut results) = add_test_listeners(&listeners, profile_uid.as_deref()).await?;

    let mut download_results = stream::iter(active_listeners.clone())
        .map(|listener| {
            let urls = speed_test_urls.clone();
            async move {
                let proxy_name = listener.proxy_name.clone();
                match run_proxy_speed_download_with_fallback(listener.port, &urls, timeout, max_bytes).await {
                    Ok(result) => {
                        logging!(
                            info,
                            Type::Core,
                            "Proxy speed test success: proxy={}, port={}, bytes={}, elapsed={}ms, speed={:.2} B/s, url={}",
                            proxy_name,
                            listener.port,
                            result.bytes,
                            result.elapsed_ms,
                            result.speed_bps,
                            result.source_url
                        );
                        ProxySpeedTestBatchItem {
                            proxy_name: listener.proxy_name,
                            result: Some(result),
                            error: None,
                        }
                    }
                    Err(err) => {
                        let error = err.to_string();
                        logging!(
                            warn,
                            Type::Core,
                            "Proxy speed test failed: proxy={}, port={}, error={}",
                            proxy_name,
                            listener.port,
                            error
                        );
                        ProxySpeedTestBatchItem {
                            proxy_name: listener.proxy_name,
                            result: None,
                            error: Some(error.into()),
                        }
                    }
                }
            }
        })
        .buffer_unordered(actual_concurrency)
        .collect::<Vec<_>>()
        .await;
    results.append(&mut download_results);

    if let Err(err) = remove_test_listeners(
        &active_listeners
            .iter()
            .map(|listener| listener.listener_name.clone())
            .collect::<Vec<_>>(),
    )
    .await
    {
        logging!(warn, Type::Core, "Failed to cleanup speed test listeners: {err}");
    }

    Ok(results)
}

pub async fn test_proxy_delay(
    proxy_name: String,
    url: Option<String>,
    timeout: Option<u64>,
    profile_uid: Option<String>,
) -> anyhow::Result<ProxyDelayTestResult> {
    // 单个节点测试不参与批量测试的批次管理，避免打断正在进行的一键测试
    let mut items = test_proxy_delay_batch(vec![proxy_name.clone()], url, timeout, Some(1), profile_uid, None).await?;
    let item = items
        .pop()
        .ok_or_else(|| anyhow::anyhow!("delay test returned no result for {proxy_name}"))?;

    match item.result {
        Some(result) => Ok(result),
        None => bail!(
            item.error
                .unwrap_or_else(|| format!("delay test failed for {proxy_name}").into())
        ),
    }
}

pub async fn test_proxy_delay_batch(
    proxy_names: Vec<String>,
    url: Option<String>,
    timeout: Option<u64>,
    concurrency: Option<usize>,
    profile_uid: Option<String>,
    batch_id: Option<u64>,
) -> anyhow::Result<Vec<ProxyDelayTestBatchItem>> {
    // 新批次先登记为最新并通知旧批次取消；单个节点测试（batch_id=None）不参与批次管理
    if let Some(id) = batch_id {
        DELAY_TEST_BATCH.store(id, Ordering::SeqCst);
        let _ = DELAY_BATCH_CANCEL.send(id);
    }

    let _guard = PROXY_SPEED_TEST_LOCK.lock().await;
    // 等待锁期间可能已经被更新的批次抢占，直接退出，避免旧批次继续占用内核
    if let Some(id) = batch_id
        && DELAY_TEST_BATCH.load(Ordering::SeqCst) != id
    {
        return Ok(Vec::new());
    }

    let timeout = Duration::from_millis(timeout.unwrap_or(10_000).clamp(1_000, 120_000));
    let actual_concurrency = concurrency.unwrap_or(10).clamp(1, 20);
    let test_url = url
        .filter(|item| !item.trim().is_empty())
        .unwrap_or_else(|| "https://www.google.com/generate_204".into());
    let proxy_names = dedup_proxy_names(proxy_names);

    if proxy_names.is_empty() {
        return Ok(Vec::new());
    }

    let mut listeners = Vec::with_capacity(proxy_names.len());
    for proxy_name in proxy_names {
        listeners.push(SpeedTestListener {
            proxy_name,
            listener_name: format!("{DELAY_TEST_LISTENER_PREFIX}{}", nanoid::nanoid!(8)).into(),
            port: get_free_local_port().await?,
            target_name: String::new(),
        });
    }

    let (active_listeners, setup_results) = add_test_listeners(&listeners, profile_uid.as_deref()).await?;

    // 注入阶段就能确定失败的节点（如未找到节点），同样逐个推送给前端
    let mut results = Vec::new();
    for item in setup_results {
        let batch_item = ProxyDelayTestBatchItem {
            proxy_name: item.proxy_name,
            result: None,
            error: item.error,
        };
        emit_delay_item_if_current(batch_id, &batch_item);
        results.push(batch_item);
    }

    let cancel_rx = DELAY_BATCH_CANCEL.subscribe();
    let mut delay_results = stream::iter(active_listeners.clone())
        .map(|listener| {
            let test_url = test_url.clone();
            let mut cancel_rx = cancel_rx.clone();
            async move {
                let proxy_name = listener.proxy_name.clone();
                // clone 之后才发起新批次时，changed() 可能已错过，额外校验一次全局批次
                if batch_id.is_some_and(|id| DELAY_TEST_BATCH.load(Ordering::SeqCst) != id) {
                    return None;
                }

                let request = run_core_delay_request(&listener.target_name, &test_url, timeout);
                let result = if batch_id.is_some() {
                    // 新批次发起时中断尚未完成的请求，让旧批次尽快释放全局锁
                    tokio::select! {
                        res = request => res,
                        _ = cancel_rx.changed() => return None,
                    }
                } else {
                    request.await
                };

                let batch_item = match result {
                    Ok(result) => {
                        logging!(
                            info,
                            Type::Core,
                            "Proxy delay test success: proxy={}, target={}, port={}, delay={}ms, url={}",
                            proxy_name,
                            listener.target_name,
                            listener.port,
                            result.delay,
                            test_url
                        );
                        ProxyDelayTestBatchItem {
                            proxy_name,
                            result: Some(result),
                            error: None,
                        }
                    }
                    Err(err) => {
                        let error = err.to_string();
                        logging!(
                            warn,
                            Type::Core,
                            "Proxy delay test failed: proxy={}, target={}, port={}, error={}",
                            proxy_name,
                            listener.target_name,
                            listener.port,
                            error
                        );
                        ProxyDelayTestBatchItem {
                            proxy_name,
                            result: None,
                            error: Some(error.into()),
                        }
                    }
                };

                // 每测完一个节点立即推送，前端逐个刷新显示
                emit_delay_item_if_current(batch_id, &batch_item);
                Some(batch_item)
            }
        })
        .buffer_unordered(actual_concurrency)
        .filter_map(|item| async move { item })
        .collect::<Vec<_>>()
        .await;
    results.append(&mut delay_results);

    if let Err(err) = remove_test_listeners(
        &active_listeners
            .iter()
            .map(|listener| listener.listener_name.clone())
            .collect::<Vec<_>>(),
    )
    .await
    {
        logging!(warn, Type::Core, "Failed to cleanup delay test listeners: {err}");
    }

    Ok(results)
}

async fn resolve_speed_test_urls(url: Option<String>) -> Vec<String> {
    if let Some(url) = url
        && !url.trim().is_empty()
    {
        return normalize_speed_test_urls(&url);
    }

    let configured = Config::app_config()
        .await
        .latest_arc()
        .default_speed_test
        .clone()
        .unwrap_or_default();
    let mut urls = normalize_speed_test_urls(&configured);
    urls.extend(DEFAULT_SPEED_TEST_URLS.iter().map(|item| (*item).into()));
    dedup_speed_test_urls(urls)
}

const DEFAULT_SPEED_TEST_URLS: &[&str] = &["https://cachefly.cachefly.net/10mb.test"];

fn normalize_speed_test_urls(input: &str) -> Vec<String> {
    input
        .split(['\n', '\r', ',', ';'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(Into::into)
        .collect()
}

fn dedup_speed_test_urls(urls: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    urls.into_iter().filter(|url| seen.insert(url.clone())).collect()
}

fn dedup_proxy_names(names: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    names
        .into_iter()
        .map(|name| name.trim().into())
        .filter(|name: &String| !name.is_empty() && seen.insert(name.clone()))
        .collect()
}

async fn get_free_local_port() -> anyhow::Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

async fn add_test_listeners(
    listeners_to_add: &[SpeedTestListener],
    profile_uid: Option<&str>,
) -> anyhow::Result<(Vec<SpeedTestListener>, Vec<ProxySpeedTestBatchItem>)> {
    let mut active_listeners = Vec::new();
    let mut results = Vec::new();
    let runtime_proxy_names = get_runtime_proxy_names().await;
    let profile_mapping = match profile_uid {
        Some(uid) => match read_profile_mapping_by_uid(uid).await {
            Ok(mapping) => Some(mapping),
            Err(err) => {
                logging!(
                    warn,
                    Type::Core,
                    "Failed to read profile mapping for proxy test, uid={uid}: {err}"
                );
                None
            }
        },
        None => None,
    };

    // 被测节点名可能带运行时视图前缀，无论是否传了 profileUid 都需要去前缀，
    // 否则用带前缀名去订阅文件查裸名节点会找不到。
    let proxy_names: Vec<String> = listeners_to_add.iter().map(|item| item.proxy_name.clone()).collect();
    let owner_bare_names: HashMap<String, String> = build_proxy_bare_names(&proxy_names).await;
    // 无 profileUid 时按节点名反查所属订阅（含增强层），让任意订阅的节点都能临时注入测速。
    let owner_mappings: HashMap<String, Mapping> = if profile_mapping.is_none() {
        let resolved = resolve_owner_mappings_for_proxies(&proxy_names).await;
        resolved
            .into_iter()
            .map(|(name, (_uid, mapping, _bare))| (name, mapping))
            .collect()
    } else {
        HashMap::new()
    };

    {
        let runtime = Config::runtime().await;
        runtime.edit_draft(|draft| -> anyhow::Result<()> {
            let config = draft.config.as_mut().context("runtime config is not ready")?;
            let profile_items = profile_mapping.as_ref().map(ProfileTestItems::from_mapping);
            let mut temp_name_map = HashMap::new();

            {
                let listeners = config
                    .entry("listeners".into())
                    .or_insert_with(|| Value::Sequence(Vec::new()))
                    .as_sequence_mut()
                    .context("runtime listeners is not a sequence")?;
                retain_test_listeners(listeners);
            }
            retain_temp_test_items(config);

            for item in listeners_to_add {
                // 优先用该节点反查到的订阅 mapping，否则用整体 profile_mapping。
                let node_items = owner_mappings.get(&item.proxy_name).map(ProfileTestItems::from_mapping);
                let items_for_node = node_items.as_ref().or(profile_items.as_ref());
                // 反查到的裸名（去掉"{订阅名} - "前缀），订阅文件里节点用裸名存储。
                let lookup_name = owner_bare_names
                    .get(&item.proxy_name)
                    .map(String::as_str)
                    .unwrap_or(item.proxy_name.as_str());
                let found_in_profile = items_for_node.is_some_and(|items| {
                    items.proxies.contains_key(lookup_name) || items.groups.contains_key(lookup_name)
                });
                if !found_in_profile && !runtime_proxy_names.contains(item.proxy_name.as_str()) {
                    logging!(
                        warn,
                        Type::Core,
                        "Delay test 节点解析失败: 原名={}, 去前缀后={}, 订阅里未找到",
                        item.proxy_name,
                        lookup_name
                    );
                }
                // 被测节点自身不兼容时单独报错，不影响同批其他节点
                let self_reason = items_for_node
                    .and_then(|items| items.proxies.get(lookup_name))
                    .and_then(incompatible_proxy_reason)
                    .or_else(|| {
                        config_proxy_mapping(config, lookup_name).and_then(|proxy| incompatible_proxy_reason(&proxy))
                    });
                if let Some(reason) = self_reason {
                    results.push(ProxySpeedTestBatchItem {
                        proxy_name: item.proxy_name.clone(),
                        result: None,
                        error: Some(format!("{reason}，无法测速").into()),
                    });
                    continue;
                }

                // 节点已在内核运行时配置中时，直接用原名测速（走内核原生 delay API，
                // 已被验证可靠）。只有运行时不存在的静态/非激活订阅节点才需要临时注入，
                // 避免无谓的配置重载打断正在进行的健康检查与其他连接。
                let already_in_runtime = runtime_proxy_names.contains(item.proxy_name.as_str());
                let target_name = if already_in_runtime {
                    item.proxy_name.clone()
                } else {
                    items_for_node
                        .and_then(|items| {
                            add_profile_test_target(config, items, lookup_name, &mut temp_name_map, &mut HashSet::new())
                        })
                        .unwrap_or_else(|| item.proxy_name.clone())
                };

                let exists_in_config = runtime_proxy_exists(config, &target_name);
                let exists_in_runtime = runtime_proxy_names.contains(target_name.as_str());
                if !exists_in_config && !exists_in_runtime {
                    results.push(ProxySpeedTestBatchItem {
                        proxy_name: item.proxy_name.clone(),
                        result: None,
                        error: Some(format!("未找到可测速节点: {}", item.proxy_name).into()),
                    });
                    continue;
                }

                let listeners = config
                    .entry("listeners".into())
                    .or_insert_with(|| Value::Sequence(Vec::new()))
                    .as_sequence_mut()
                    .context("runtime listeners is not a sequence")?;
                let mut listener = Mapping::new();
                listener.insert("name".into(), item.listener_name.as_str().into());
                listener.insert("type".into(), "mixed".into());
                listener.insert("listen".into(), "127.0.0.1".into());
                listener.insert("port".into(), item.port.into());
                listener.insert("udp".into(), false.into());
                listener.insert("proxy".into(), target_name.as_str().into());
                listeners.push(Value::Mapping(listener));
                let mut active = item.clone();
                active.target_name = target_name;
                active_listeners.push(active);
            }

            // 所有被测节点注入完成后，统一隔离配置里仍存在的不兼容节点
            // （含被测节点依赖引入的坏节点），避免整批测速在配置校验阶段失败。
            quarantine_incompatible_proxies(config);
            Ok(())
        })?;
    }

    apply_runtime_draft().await?;
    Ok((active_listeners, results))
}

async fn get_runtime_proxy_names() -> HashSet<String> {
    match handle::Handle::mihomo().await.get_proxies().await {
        Ok(proxies) => proxies.proxies.into_keys().map(Into::into).collect::<HashSet<String>>(),
        Err(err) => {
            logging!(
                warn,
                Type::Core,
                "Failed to read runtime proxy names before test listener setup: {err}"
            );
            HashSet::new()
        }
    }
}

async fn read_profile_mapping_by_uid(uid: &str) -> anyhow::Result<Mapping> {
    // 必须合并增强层：很多订阅的节点并不在主文件里，而是通过「导入节点」写入
    // option.proxies / option.groups 的增强层文件（如本例 linuxdo）。只读主文件会
    // 导致临时注入时找不到节点，测速报「未找到可测速节点」。
    let app = Config::app_config().await.latest_arc();
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let uid_str: String = uid.into();
    let item = profiles_arc.get_item(&uid_str)?;
    crate::config::load_subscription_mapping(&app, &profiles_arc, item).await
}

/// 计算「被测节点名 -> 裸名」映射：去掉运行时视图加的订阅/端口前缀
/// （"{订阅名} - " / "{订阅名}({端口名}) - "）。订阅文件里存的是裸名，
/// 带前缀时直接用原名查会找不到节点。
async fn build_proxy_bare_names(proxy_names: &[String]) -> HashMap<String, String> {
    let mut result = HashMap::new();
    let app = Config::app_config().await.latest_arc();
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();

    let mut prefixes: Vec<String> = Vec::new();
    if let Some(items) = profiles_arc.get_items() {
        for item in items {
            if let Some(name) = item.name.as_ref() {
                prefixes.push(format!("{name} - ").into());
            }
        }
    }
    for pp in app.port_proxies.as_ref().map(|v| v.as_slice()).unwrap_or_default() {
        if pp.enabled == Some(false) {
            continue;
        }
        if let (Some(sub), Some(port_name)) = (pp.subscription_name.as_ref(), pp.name.as_ref()) {
            prefixes.push(format!("{sub}({port_name}) - ").into());
        }
        if let Some(sub) = pp.subscription_name.as_ref() {
            prefixes.push(format!("{sub} - ").into());
        }
    }

    for name in proxy_names {
        let mut bare = name.clone();
        for prefix in &prefixes {
            if let Some(stripped) = bare.strip_prefix(prefix.as_str()) {
                if !stripped.is_empty() {
                    bare = stripped.to_owned().into();
                    break;
                }
            }
        }
        result.insert(name.clone(), bare);
    }
    result
}

/// 无 profileUid 时，按被测节点名反查其所属订阅，并加载该订阅（含增强层）的 mapping。
/// 返回「节点名 -> (订阅uid, mapping)」，供临时注入使用。
async fn resolve_owner_mappings_for_proxies(proxy_names: &[String]) -> HashMap<String, (String, Mapping, String)> {
    let mut result = HashMap::new();
    if proxy_names.is_empty() {
        return result;
    }

    let app = Config::app_config().await.latest_arc();
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let Some(items) = profiles_arc.get_items() else {
        return result;
    };
    // 被测节点名可能带运行时视图前缀（"{订阅名} - {原名}" 或
    // "{订阅名}({端口名}) - {原名}"），而订阅文件里存的是不带前缀的原名。
    // 因此对每个被测名同时保留原名与去前缀后的裸名，避免带前缀时反查不到。
    let mut prefixes: Vec<String> = Vec::new();
    for item in items {
        if let Some(name) = item.name.as_ref() {
            prefixes.push(format!("{name} - ").into());
        }
    }
    for pp in app.port_proxies.as_ref().map(|v| v.as_slice()).unwrap_or_default() {
        if pp.enabled == Some(false) {
            continue;
        }
        if let (Some(sub), Some(port_name)) = (pp.subscription_name.as_ref(), pp.name.as_ref()) {
            prefixes.push(format!("{sub}({port_name}) - ").into());
        }
        if let Some(sub) = pp.subscription_name.as_ref() {
            prefixes.push(format!("{sub} - ").into());
        }
    }
    // wanted: 带前缀原名 -> 一组候选裸名（含自身）
    let wanted: HashMap<&str, Vec<String>> = proxy_names
        .iter()
        .map(|name| {
            let mut candidates: Vec<String> = vec![name.clone().into()];
            for prefix in &prefixes {
                if let Some(bare) = name.strip_prefix(prefix.as_str()) {
                    if !bare.is_empty() && !candidates.contains(&bare.to_owned().into()) {
                        candidates.push(bare.to_owned().into());
                    }
                }
            }
            (name.as_str(), candidates)
        })
        .collect();

    // 逐个订阅加载（含增强层），收集目标节点。节点可能在主文件，也可能在增强层。
    for item in items {
        let Some(uid) = item.uid.clone() else {
            continue;
        };
        let mapping = match crate::config::load_subscription_mapping(&app, &profiles_arc, item).await {
            Ok(mapping) => mapping,
            Err(_) => continue,
        };
        let names = collect_named_mappings(&mapping, "proxies");
        let mut matched_any = false;
        for (wanted_name, candidates) in &wanted {
            let hit = candidates
                .iter()
                .find(|candidate| names.contains_key(candidate.as_str()));
            if let Some(bare) = hit {
                result.insert((*wanted_name).into(), (uid.clone(), mapping.clone(), bare.clone()));
                matched_any = true;
            }
        }
        // 组名也一并纳入：被测对象可能是策略组（如「linuxdo」），需要其所属订阅来解析组成员。
        if !matched_any {
            let groups = collect_named_mappings(&mapping, "proxy-groups");
            for (wanted_name, candidates) in &wanted {
                if let Some(bare) = candidates.iter().find(|c| groups.contains_key(c.as_str())) {
                    result.insert((*wanted_name).into(), (uid.clone(), mapping.clone(), bare.clone()));
                }
            }
        }
    }

    result
}

#[derive(Debug, Clone)]
struct ProfileTestItems {
    proxies: HashMap<String, Mapping>,
    groups: HashMap<String, Mapping>,
}

impl ProfileTestItems {
    fn from_mapping(mapping: &Mapping) -> Self {
        Self {
            proxies: collect_named_mappings(mapping, "proxies"),
            groups: collect_named_mappings(mapping, "proxy-groups"),
        }
    }
}

fn collect_named_mappings(source: &Mapping, key: &str) -> HashMap<String, Mapping> {
    let Some(items) = source.get(key).and_then(|value| value.as_sequence()) else {
        return HashMap::new();
    };

    items
        .iter()
        .filter_map(|item| {
            let mapping = item.as_mapping()?.clone();
            let name = mapping.get("name")?.as_str()?.to_owned();
            Some((String::from(name), mapping))
        })
        .collect()
}

/// 在临时测试配置中按名字查找节点定义，用于判断被测节点自身是否兼容。
fn config_proxy_mapping(config: &Mapping, name: &str) -> Option<Mapping> {
    config
        .get("proxies")
        .and_then(Value::as_sequence)?
        .iter()
        .filter_map(Value::as_mapping)
        .find(|proxy| proxy.get("name").and_then(Value::as_str) == Some(name))
        .cloned()
}

fn add_profile_test_target(
    config: &mut Mapping,
    profile_items: &ProfileTestItems,
    raw_name: &str,
    name_map: &mut HashMap<String, String>,
    visiting: &mut HashSet<String>,
) -> Option<String> {
    if matches!(raw_name, "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE") {
        return Some(raw_name.into());
    }
    if let Some(mapped) = name_map.get(raw_name) {
        return Some(mapped.clone());
    }
    if !visiting.insert(raw_name.into()) {
        return None;
    }

    let result = if let Some(source) = profile_items.proxies.get(raw_name) {
        let temp_name: String = format!("{TEST_PROXY_PREFIX}{}", nanoid::nanoid!(10)).into();
        name_map.insert(raw_name.into(), temp_name.clone());
        let mut mapping = source.clone();
        mapping.insert("name".into(), temp_name.as_str().into());
        rewrite_single_proxy_ref(config, profile_items, &mut mapping, "dialer-proxy", name_map, visiting);
        push_named_mapping(config, "proxies", mapping);
        Some(temp_name)
    } else if let Some(source) = profile_items.groups.get(raw_name) {
        let temp_name: String = format!("{TEST_PROXY_PREFIX}{}", nanoid::nanoid!(10)).into();
        name_map.insert(raw_name.into(), temp_name.clone());
        let mut mapping = source.clone();
        mapping.insert("name".into(), temp_name.as_str().into());
        rewrite_proxy_ref_sequence(config, profile_items, &mut mapping, "proxies", name_map, visiting);
        rewrite_proxy_ref_sequence(config, profile_items, &mut mapping, "all", name_map, visiting);
        rewrite_proxy_ref_sequence(config, profile_items, &mut mapping, "use", name_map, visiting);
        rewrite_single_proxy_ref(config, profile_items, &mut mapping, "now", name_map, visiting);
        push_named_mapping(config, "proxy-groups", mapping);
        Some(temp_name)
    } else {
        None
    };

    visiting.remove(raw_name);
    result
}

fn rewrite_single_proxy_ref(
    config: &mut Mapping,
    profile_items: &ProfileTestItems,
    mapping: &mut Mapping,
    key: &str,
    name_map: &mut HashMap<String, String>,
    visiting: &mut HashSet<String>,
) {
    let Some(name) = mapping.get(key).and_then(|value| value.as_str()).map(String::from) else {
        return;
    };
    if let Some(mapped_name) = add_profile_test_target(config, profile_items, &name, name_map, visiting) {
        mapping.insert(key.into(), mapped_name.as_str().into());
    }
}

fn rewrite_proxy_ref_sequence(
    config: &mut Mapping,
    profile_items: &ProfileTestItems,
    mapping: &mut Mapping,
    key: &str,
    name_map: &mut HashMap<String, String>,
    visiting: &mut HashSet<String>,
) {
    let Some(items) = mapping.get_mut(key).and_then(|value| value.as_sequence_mut()) else {
        return;
    };

    for item in items {
        if let Some(name) = item.as_str().map(String::from) {
            if let Some(mapped_name) = add_profile_test_target(config, profile_items, &name, name_map, visiting) {
                *item = mapped_name.as_str().into();
            }
            continue;
        }

        if let Some(mapping) = item.as_mapping_mut()
            && let Some(name) = mapping.get("name").and_then(|value| value.as_str()).map(String::from)
            && let Some(mapped_name) = add_profile_test_target(config, profile_items, &name, name_map, visiting)
        {
            mapping.insert("name".into(), mapped_name.as_str().into());
        }
    }
}

fn push_named_mapping(config: &mut Mapping, key: &str, mapping: Mapping) {
    let value = config.entry(key.into()).or_insert_with(|| Value::Sequence(Vec::new()));
    if let Some(items) = value.as_sequence_mut() {
        items.push(Value::Mapping(mapping));
    }
}

async fn remove_test_listeners(listener_names: &[String]) -> anyhow::Result<()> {
    {
        let runtime = Config::runtime().await;
        runtime.edit_draft(|draft| {
            let Some(config) = draft.config.as_mut() else {
                return;
            };
            if let Some(listeners) = config.get_mut("listeners").and_then(|value| value.as_sequence_mut()) {
                retain_listener_by_names(listeners, listener_names);
            }
            retain_temp_test_items(config);
        });
    }

    apply_runtime_draft().await
}

async fn apply_runtime_draft() -> anyhow::Result<()> {
    match CoreManager::global().update_runtime_config(|_| {}).await {
        Ok(outcome) if outcome.is_valid() => Ok(()),
        Ok(outcome) => bail!("{outcome}"),
        Err(err) => Err(err),
    }
}

fn retain_listener_by_names(listeners: &mut Vec<Value>, listener_names: &[String]) {
    let names = listener_names
        .iter()
        .map(String::as_str)
        .collect::<std::collections::HashSet<_>>();
    listeners.retain(|item| {
        item.as_mapping()
            .and_then(|mapping| mapping.get("name"))
            .and_then(|name| name.as_str())
            .is_none_or(|name| !names.contains(name))
    });
}

fn retain_test_listeners(listeners: &mut Vec<Value>) {
    listeners.retain(|item| {
        item.as_mapping()
            .and_then(|mapping| mapping.get("name"))
            .and_then(|name| name.as_str())
            .is_none_or(|name| {
                !name.starts_with(SPEED_TEST_LISTENER_PREFIX) && !name.starts_with(DELAY_TEST_LISTENER_PREFIX)
            })
    });
}

fn retain_temp_test_items(config: &mut Mapping) {
    retain_named_items_by_prefix(config, "proxies", TEST_PROXY_PREFIX);
    retain_named_items_by_prefix(config, "proxy-groups", TEST_PROXY_PREFIX);
}

fn retain_named_items_by_prefix(config: &mut Mapping, key: &str, prefix: &str) {
    let Some(items) = config.get_mut(key).and_then(|value| value.as_sequence_mut()) else {
        return;
    };

    items.retain(|item| {
        item.as_mapping()
            .and_then(|mapping| mapping.get("name"))
            .and_then(|name| name.as_str())
            .is_none_or(|name| !name.starts_with(prefix))
    });
}

fn runtime_proxy_exists(config: &Mapping, proxy_name: &str) -> bool {
    matches!(proxy_name, "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE")
        || sequence_has_name(config, "proxies", proxy_name)
        || sequence_has_name(config, "proxy-groups", proxy_name)
}

fn sequence_has_name(config: &Mapping, key: &str, proxy_name: &str) -> bool {
    config
        .get(key)
        .and_then(|value| value.as_sequence())
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.as_mapping()
                    .and_then(|mapping| mapping.get("name"))
                    .and_then(|name| name.as_str())
                    == Some(proxy_name)
            })
        })
}

async fn run_proxy_speed_download(
    port: u16,
    url: &str,
    timeout: Duration,
    max_bytes: u64,
) -> anyhow::Result<ProxySpeedTestResult> {
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{port}"))?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .connect_timeout(Duration::from_secs(10))
        // Speed test only needs raw byte count. Disable transparent decoding so
        // broken/mismatched Content-Encoding headers from speed-test mirrors or
        // intermediate proxies do not turn the whole test into
        // "error decoding response body".
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .build()?;

    let request = client
        .get(url)
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .header(reqwest::header::USER_AGENT, "Clash-Ultra-Speed-Test/1.0")
        .send();
    let mut response = tokio::time::timeout(timeout, request)
        .await
        .with_context(|| format!("speed test request timed out after {}ms: {url}", timeout.as_millis()))?
        .with_context(|| format!("failed to request speed test url: {url}"))?;

    if !response.status().is_success() {
        bail!("speed test url returned status {}", response.status());
    }

    let start = Instant::now();
    let mut downloaded = 0u64;
    while downloaded < max_bytes {
        let Some(remaining) = timeout.checked_sub(start.elapsed()) else {
            break;
        };
        if remaining.is_zero() {
            break;
        }

        match tokio::time::timeout(remaining, response.chunk()).await {
            Ok(Ok(Some(chunk))) => {
                downloaded = downloaded.saturating_add(chunk.len() as u64);
            }
            Ok(Ok(None)) => break,
            Ok(Err(err)) => {
                if downloaded > 0 {
                    logging!(
                        warn,
                        Type::Core,
                        "Proxy speed test stream interrupted after {} bytes from {}: {}",
                        downloaded,
                        url,
                        err
                    );
                    break;
                }
                return Err(err).with_context(|| format!("failed to read speed test response body: {url}"));
            }
            Err(_) => break,
        }
    }

    let elapsed = start.elapsed();
    let elapsed_ms = elapsed.as_millis().max(1) as u64;
    if downloaded == 0 {
        bail!(
            "speed test downloaded 0 bytes before timeout {}ms from {}",
            timeout.as_millis(),
            url
        );
    }

    Ok(ProxySpeedTestResult {
        bytes: downloaded,
        elapsed_ms,
        speed_bps: downloaded as f64 / elapsed.as_secs_f64().max(0.001),
        source_url: url.into(),
        fallback_index: 0,
    })
}

async fn run_core_delay_request(
    target_name: &str,
    url: &str,
    timeout: Duration,
) -> anyhow::Result<ProxyDelayTestResult> {
    // 直接走 mihomo 内核原生 delay API：
    // - 与 runtime 节点测速、v2rayN 使用同一口径（内核 unified-delay 连测两次取第二次）
    // - 握手开销不计入延迟，不需要本地 listener 中转或 reqwest 预热
    // - 静态/未激活订阅节点已由 add_test_listeners 以临时名注入内核，可直接被测
    let timeout_ms = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
    let result = handle::Handle::mihomo()
        .await
        .delay_proxy_by_name(target_name, url, timeout_ms)
        .await
        .with_context(|| format!("core delay test failed for {target_name}"))?;
    if result.delay == 0 {
        bail!("delay test timed out after {}ms: {url}", timeout.as_millis());
    }
    Ok(ProxyDelayTestResult {
        delay: result.delay,
        elapsed_ms: result.delay as u64,
    })
}

async fn run_proxy_speed_download_with_fallback(
    port: u16,
    urls: &[String],
    timeout: Duration,
    max_bytes: u64,
) -> anyhow::Result<ProxySpeedTestResult> {
    let mut errors = Vec::new();

    for (index, url) in urls.iter().enumerate() {
        match run_proxy_speed_download(port, url, timeout, max_bytes).await {
            Ok(mut result) => {
                result.fallback_index = index;
                return Ok(result);
            }
            Err(err) => {
                errors.push(format!("[{}] {} => {}", index + 1, url, err));
            }
        }
    }

    bail!("all speed test urls failed: {}", errors.join(" | "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn socks5_connect_handshake_and_connect_request() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            // 读取 greeting: 05 01 00
            let mut greeting = [0u8; 3];
            socket.read_exact(&mut greeting).await.unwrap();
            assert_eq!(greeting, [0x05, 0x01, 0x00]);
            // 回复方法选择: 05 00
            socket.write_all(&[0x05, 0x00]).await.unwrap();

            // 读取 connect 请求头: 05 01 00 03 + 域名长度
            let mut head = [0u8; 5];
            socket.read_exact(&mut head).await.unwrap();
            assert_eq!(head[..4], [0x05, 0x01, 0x00, 0x03]);
            let domain_len = head[4] as usize;
            let mut domain = vec![0u8; domain_len];
            socket.read_exact(&mut domain).await.unwrap();
            assert_eq!(&domain, b"example.com");
            let mut target_port = [0u8; 2];
            socket.read_exact(&mut target_port).await.unwrap();
            assert_eq!(u16::from_be_bytes(target_port), 443);

            // 回复成功: VER REP RSV ATYP + IPv4 0.0.0.0 + port
            socket
                .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
        });

        let stream = socks5_connect(port, "example.com", 443).await.unwrap();
        drop(stream);
        server.await.unwrap();
    }

    #[test]
    fn tested_node_incompatibility_is_reported_per_node() {
        let config: Mapping = serde_yaml_ng::from_str(
            r"
proxies:
  - {name: Good, type: ss, server: 1.2.3.4, port: 443, cipher: aes-128-gcm, password: x}
  - {name: OpenVPN, type: openvpn, server: 1.2.3.4, port: 443}
  - {name: BadWG, type: wireguard, server: example.com, port: 443, private-key: k, public-key: p}
  - {name: GoodWG, type: wireguard, server: example.com, port: 443, ip: 10.0.0.2/32, private-key: k, public-key: p}
",
        )
        .unwrap();

        // 按名字取节点定义并判断不兼容原因：不支持协议 / 缺地址被识别，正常节点放行
        let openvpn = config_proxy_mapping(&config, "OpenVPN").unwrap();
        assert!(incompatible_proxy_reason(&openvpn).is_some());
        let bad_wg = config_proxy_mapping(&config, "BadWG").unwrap();
        assert!(incompatible_proxy_reason(&bad_wg).is_some());
        let good = config_proxy_mapping(&config, "Good").unwrap();
        assert!(incompatible_proxy_reason(&good).is_none());
        let good_wg = config_proxy_mapping(&config, "GoodWG").unwrap();
        assert!(incompatible_proxy_reason(&good_wg).is_none());
        assert!(config_proxy_mapping(&config, "NotExist").is_none());
    }
}
