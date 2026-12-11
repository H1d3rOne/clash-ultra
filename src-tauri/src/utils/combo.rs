//! 组合订阅（combo）：把多个现有订阅的节点合并成一份独立配置。
//!
//! 组合订阅自身拥有配置文件，内容在创建/更新时由成员订阅合成。合并时统一给
//! 节点名和节点提供者名加「订阅名 - 」前缀，避免不同订阅之间的重名覆盖。
//! 规则与代理组不合并，交给 enhance 阶段的默认规则模板统一补齐，这样所有
//! 成员的节点都会进入默认的「节点选择」组，组合订阅可当作普通订阅使用。

use crate::{
    config::{Config, PrfItem},
    utils::{dirs, help},
};
use anyhow::{Result, bail};
use clash_ultra_logging::{Type, logging};
use serde_yaml_ng::{Mapping, Value};
use smartstring::alias::String;
use std::collections::HashSet;

/// 读取单个成员订阅的原始配置文件
async fn read_member_mapping(item: &PrfItem) -> Result<Mapping> {
    let file = item
        .active_file()
        .ok_or_else(|| anyhow::anyhow!("combo member has no active file"))?;
    let path = dirs::app_profiles_dir()?.join(file.as_str());
    help::read_mapping(&path).await
}

/// 把多个订阅的节点与节点提供者合并为一份基础配置。
///
/// - 节点名统一改为「订阅名 - 原节点名」，避免重名互相覆盖
/// - proxy-providers 的键同样加前缀
/// - 不复制 rules / proxy-groups，交由默认规则模板补齐
pub async fn build_combo_mapping(uids: &[String]) -> Result<Mapping> {
    if uids.is_empty() {
        bail!("组合订阅至少需要选择一个成员订阅");
    }

    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();

    let mut result = Mapping::new();
    let mut proxies: Vec<Value> = Vec::new();
    let mut providers = Mapping::new();
    let mut seen_proxy = HashSet::new();
    let mut seen_provider = HashSet::new();

    for uid in uids {
        // 成员订阅可能已被删除，跳过缺失成员而不是让整个组合失效
        let Ok(item) = profiles_arc.get_item(uid) else {
            continue;
        };
        let mapping = match read_member_mapping(item).await {
            Ok(mapping) => mapping,
            Err(err) => {
                logging!(warn, Type::Config, "[组合订阅] 读取成员 {uid} 失败: {err}");
                continue;
            }
        };
        let owner = item.name.clone().unwrap_or_else(|| uid.as_str().into());
        let prefix = format!("{owner} - ");

        if let Some(seq) = mapping.get("proxies").and_then(Value::as_sequence) {
            for proxy in seq {
                let Some(proxy_map) = proxy.as_mapping() else {
                    continue;
                };
                let Some(name) = proxy_map.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let display = format!("{prefix}{name}");
                if !seen_proxy.insert(display.clone()) {
                    continue;
                }
                let mut proxy = proxy.clone();
                if let Some(proxy_map) = proxy.as_mapping_mut() {
                    proxy_map.insert("name".into(), Value::String(display.into()));
                }
                proxies.push(proxy);
            }
        }

        if let Some(provider_map) = mapping.get("proxy-providers").and_then(Value::as_mapping) {
            for (key, provider) in provider_map {
                let Some(key) = key.as_str() else {
                    continue;
                };
                let display = format!("{prefix}{key}");
                if !seen_provider.insert(display.clone()) {
                    continue;
                }
                providers.insert(display.as_str().into(), provider.clone());
            }
        }
    }

    if proxies.is_empty() && providers.is_empty() {
        bail!("组合订阅没有合成出任何节点");
    }

    result.insert("proxies".into(), Value::Sequence(proxies));
    if !providers.is_empty() {
        result.insert("proxy-providers".into(), Value::Mapping(providers));
    }

    Ok(result)
}

/// 把合成结果序列化为可写入配置文件的 YAML 字符串
pub fn serialize_combo_mapping(mapping: &Mapping) -> Result<String> {
    Ok(serde_yaml_ng::to_string(mapping)?.into())
}

/// 重新合成指定组合订阅的内容并写回其配置文件。
/// 返回是否实际写入。成员订阅缺失时跳过该成员，全部缺失则报错。
pub async fn refresh_combo_profile(uid: &str) -> Result<bool> {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let item = profiles_arc.get_item(uid)?;

    if item.itype.as_deref() != Some("combo") {
        return Ok(false);
    }

    let combo_uids = item.combo_uids.clone().unwrap_or_default();
    if combo_uids.is_empty() {
        return Ok(false);
    }

    let mapping = build_combo_mapping(&combo_uids).await?;
    let content = serialize_combo_mapping(&mapping)?;
    item.save_file(content).await?;
    Ok(true)
}

/// 找出所有引用了指定成员订阅的组合订阅 UID
pub fn find_combos_referencing(uid: &str, profiles: &crate::config::IProfiles) -> Vec<String> {
    let Some(items) = profiles.items.as_ref() else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|item| {
            item.itype.as_deref() == Some("combo")
                && item
                    .combo_uids
                    .as_ref()
                    .is_some_and(|uids| uids.iter().any(|u| u == uid))
        })
        .filter_map(|item| item.uid.clone().map(|u| u.into()))
        .collect()
}
