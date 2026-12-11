use crate::{
    cmd,
    config::{Config, IProfiles, PrfItem, PrfOption, profiles::profiles_draft_update_item_safe},
    core::{CoreManager, handle, tray, validate::ValidationOutcome},
    enhance,
    utils::{
        dirs::{self, PathBufExec as _},
        help::{self, mask_err, mask_url},
    },
};
use anyhow::{Result, bail};
use clash_ultra_logging::{Type, logging, logging_error};
use serde_yaml_ng::{Mapping, Value as YamlValue};
use smartstring::alias::String;

/// Toggle proxy profile
pub async fn toggle_proxy_profile(profile_index: String) {
    logging_error!(
        Type::Config,
        cmd::patch_profiles_config_by_profile_index(profile_index).await
    );
}

pub async fn switch_proxy_node(group_name: &str, proxy_name: &str) {
    match handle::Handle::mihomo()
        .await
        .select_node_for_group(group_name, proxy_name)
        .await
    {
        Ok(_) => {
            logging!(info, Type::Tray, "切换代理成功: {} -> {}", group_name, proxy_name);
            handle::Handle::refresh_proxy();
            let _ = tray::Tray::global().update_menu().await;
            return;
        }
        Err(err) => {
            logging!(
                error,
                Type::Tray,
                "切换代理失败: {} -> {}, 错误: {:?}",
                group_name,
                proxy_name,
                err
            );
        }
    }

    match handle::Handle::mihomo()
        .await
        .select_node_for_group(group_name, proxy_name)
        .await
    {
        Ok(_) => {
            logging!(info, Type::Tray, "代理切换回退成功: {} -> {}", group_name, proxy_name);
            let _ = tray::Tray::global().update_menu().await;
        }
        Err(err) => {
            logging!(
                error,
                Type::Tray,
                "代理切换最终失败: {} -> {}, 错误: {:?}",
                group_name,
                proxy_name,
                err
            );
        }
    }
}

async fn should_update_profile(uid: &String, ignore_auto_update: bool) -> Result<Option<(String, Option<PrfOption>)>> {
    let profiles = Config::profiles().await;
    let profiles = profiles.latest_arc();
    let item = profiles.get_item(uid)?;
    let is_remote = item.itype.as_ref().is_some_and(|s| s == "remote");

    if !is_remote {
        logging!(info, Type::Config, "[订阅更新] {uid} 不是远程订阅，跳过更新");
        Ok(None)
    } else if item.url.is_none() {
        logging!(warn, Type::Config, "Warning: [订阅更新] {uid} 缺少URL，无法更新");
        bail!("failed to get the profile item url");
    } else if !ignore_auto_update && !item.option.as_ref().and_then(|o| o.allow_auto_update).unwrap_or(true) {
        logging!(info, Type::Config, "[订阅更新] {} 禁止自动更新，跳过更新", uid);
        Ok(None)
    } else {
        logging!(
            info,
            Type::Config,
            "[订阅更新] {} 是远程订阅，URL: {}",
            uid,
            mask_url(
                item.url
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Profile URL is None"))?
            )
        );
        Ok(Some((
            item.url.clone().ok_or_else(|| anyhow::anyhow!("Profile URL is None"))?,
            item.option.clone(),
        )))
    }
}

async fn perform_profile_update(
    uid: &String,
    url: &String,
    opt: Option<&PrfOption>,
    option: Option<&PrfOption>,
    is_mannual_trigger: bool,
) -> Result<bool> {
    logging!(info, Type::Config, "[订阅更新] 开始下载新的订阅内容");
    let mut merged_opt = PrfOption::merge(opt, option);
    let is_current = {
        let profiles = Config::profiles().await;
        profiles.latest_arc().is_current_profile_index(uid)
    };
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let profile_name = profiles_arc
        .get_name_by_uid(uid)
        .cloned()
        .unwrap_or_else(|| String::from("UnKnown Profile"));

    let mut last_err;

    match PrfItem::from_url(url, None, None, merged_opt.as_ref()).await {
        Ok(mut item) => {
            logging!(info, Type::Config, "[订阅更新] 更新订阅配置成功");
            profiles_draft_update_item_safe(uid, &mut item).await?;
            return Ok(is_current);
        }
        Err(err) => {
            logging!(
                warn,
                Type::Config,
                "Warning: [订阅更新] 正常更新失败: {}，尝试使用Clash代理更新",
                mask_err(&err.to_string())
            );
            last_err = err;
        }
    }

    merged_opt.get_or_insert_with(PrfOption::default).self_proxy = Some(true);
    merged_opt.get_or_insert_with(PrfOption::default).with_proxy = Some(false);

    match PrfItem::from_url(url, None, None, merged_opt.as_ref()).await {
        Ok(mut item) => {
            logging!(info, Type::Config, "[订阅更新] 使用 Clash代理 更新订阅配置成功");
            profiles_draft_update_item_safe(uid, &mut item).await?;
            handle::Handle::notice_message("update_with_clash_proxy", profile_name);
            drop(last_err);
            return Ok(is_current);
        }
        Err(err) => {
            logging!(
                warn,
                Type::Config,
                "Warning: [订阅更新] Clash代理更新失败: {}，尝试使用系统代理更新",
                mask_err(&err.to_string())
            );
            last_err = err;
        }
    }

    merged_opt.get_or_insert_with(PrfOption::default).self_proxy = Some(false);
    merged_opt.get_or_insert_with(PrfOption::default).with_proxy = Some(true);

    match PrfItem::from_url(url, None, None, merged_opt.as_ref()).await {
        Ok(mut item) => {
            logging!(info, Type::Config, "[订阅更新] 使用 系统代理 更新订阅配置成功");
            profiles_draft_update_item_safe(uid, &mut item).await?;
            handle::Handle::notice_message("update_with_clash_proxy", profile_name);
            drop(last_err);
            return Ok(is_current);
        }
        Err(err) => {
            logging!(
                warn,
                Type::Config,
                "Warning: [订阅更新] 系统代理更新失败: {}，所有重试均已失败",
                mask_err(&err.to_string())
            );
            last_err = err;
        }
    }

    if is_mannual_trigger {
        handle::Handle::notice_message("update_failed_even_with_clash", format!("{profile_name} - {last_err}"));
    }
    Ok(is_current)
}

#[allow(clippy::cognitive_complexity)]
pub async fn update_profile(
    uid: &String,
    option: Option<&PrfOption>,
    auto_refresh: bool,
    ignore_auto_update: bool,
    is_mannual_trigger: bool,
) -> Result<()> {
    logging!(info, Type::Config, "[订阅更新] 开始更新订阅 {}", uid);

    // 双模式形态是用户主动选择，订阅刷新/更新不应改变。
    // 更新前记录，更新后强制恢复，避免任何覆盖路径重置用户选择。
    let dual_state = {
        let profiles = Config::profiles().await;
        profiles
            .latest_arc()
            .get_item(uid)
            .ok()
            .map(|item| (item.variant_file.clone(), item.active_variant.clone()))
    };

    // 组合订阅：从成员订阅重新合成内容（不经过网络下载）
    let is_combo = {
        let profiles = Config::profiles().await;
        profiles
            .latest_arc()
            .get_item(uid)
            .ok()
            .is_some_and(|item| item.itype.as_deref() == Some("combo"))
    };

    if is_combo {
        let refreshed = crate::utils::combo::refresh_combo_profile(uid).await?;
        if refreshed {
            logging!(info, Type::Config, "[组合订阅] 已重新合成 {}", uid);
        }
        if refreshed && auto_refresh {
            match CoreManager::global().update_config_with_force(is_mannual_trigger).await {
                Ok(outcome) if outcome.is_valid() => {
                    handle::Handle::refresh_clash();
                }
                Ok(outcome) => {
                    let message = outcome.to_string();
                    logging!(error, Type::Config, "[组合订阅] 刷新失败: {}", message);
                    handle::Handle::notice_message("update_failed", message);
                }
                Err(err) => {
                    logging!(error, Type::Config, "[组合订阅] 刷新失败: {}", err);
                    handle::Handle::notice_message("update_failed", format!("{err}"));
                }
            }
        }
        return Ok(());
    }

    let url_opt = should_update_profile(uid, ignore_auto_update).await?;

    let should_refresh = match url_opt {
        Some((url, opt)) => {
            let refreshed = perform_profile_update(uid, &url, opt.as_ref(), option, is_mannual_trigger).await?;
            // 双模式订阅：remote 内容更新后同步重建节点副本，保证两形态同源
            if let Err(err) = refresh_variant_snapshot(uid).await {
                logging!(warn, Type::Config, "[双模式] 同步节点副本失败: {err}");
            }
            // 成员订阅更新后，级联刷新引用它的组合订阅
            {
                let profiles = Config::profiles().await;
                let profiles_arc = profiles.latest_arc();
                let combos = crate::utils::combo::find_combos_referencing(uid, &profiles_arc);
                drop(profiles_arc);
                drop(profiles);
                for combo_uid in combos {
                    match crate::utils::combo::refresh_combo_profile(combo_uid.as_str()).await {
                        Ok(_) => logging!(
                            info,
                            Type::Config,
                            "[组合订阅] 成员 {} 更新，已级联刷新 {}",
                            uid,
                            combo_uid
                        ),
                        Err(err) => logging!(warn, Type::Config, "[组合订阅] 级联刷新 {} 失败: {err}", combo_uid),
                    }
                }
            }
            // 恢复用户选择的双模式形态（variant_file 与 active_variant）
            if let Some((variant_file, active_variant)) = dual_state.clone() {
                let current = {
                    let profiles = Config::profiles().await;
                    profiles
                        .latest_arc()
                        .get_item(uid)
                        .ok()
                        .map(|item| (item.variant_file.clone(), item.active_variant.clone()))
                };
                if current != dual_state {
                    let restored = Config::profiles()
                        .await
                        .with_data_modify(|mut profiles| async move {
                            let patch = PrfItem {
                                variant_file: variant_file.clone(),
                                ..Default::default()
                            };
                            profiles.patch_item(uid, &patch).await?;
                            // patch! 宏无法写回 None，必须显式赋值
                            profiles.set_active_variant(uid, active_variant.clone()).await?;
                            Ok((profiles, ()))
                        })
                        .await;
                    if let Err(err) = restored {
                        logging!(warn, Type::Config, "[双模式] 更新后恢复形态失败: {err}");
                    } else {
                        logging!(info, Type::Config, "[双模式] 订阅 {uid} 更新后已恢复原选择形态");
                    }
                }
            }
            refreshed && auto_refresh
        }
        None => auto_refresh,
    };

    if should_refresh {
        logging!(info, Type::Config, "[订阅更新] 更新内核配置");
        match CoreManager::global().update_config_with_force(is_mannual_trigger).await {
            Ok(outcome) if outcome.is_valid() => {
                logging!(info, Type::Config, "[订阅更新] 更新成功");
                handle::Handle::refresh_clash();
            }
            Ok(outcome @ (ValidationOutcome::Skipped { .. } | ValidationOutcome::Busy)) if !is_mannual_trigger => {
                logging!(info, Type::Config, "[订阅更新] 本次配置刷新已跳过: {}", outcome);
            }
            Ok(outcome) => {
                let message = outcome.to_string();
                logging!(error, Type::Config, "[订阅更新] 更新失败: {}", message);
                handle::Handle::notice_message("update_failed", message);
            }
            Err(err) => {
                logging!(error, Type::Config, "[订阅更新] 更新失败: {}", err);
                handle::Handle::notice_message("update_failed", format!("{err}"));
                logging!(error, Type::Config, "{err}");
            }
        }
    }

    Ok(())
}

/// 增强配置
pub async fn enhance_profiles() -> Result<ValidationOutcome> {
    CoreManager::global().update_config_forced().await
}

// ==================== 双模式（原配置 + 节点副本） ====================

/// 判断订阅原始文件是否自带规则。
///
/// 这里刻意不应用 rules seq 覆盖层：无规则订阅通过规则编辑器添加的规则属于
/// 增强层，运行时仍会合并到默认模板中，不应因此变成“自带规则订阅”。
/// 只有原始文件自带规则才允许开启双模式——无规则的本来就在用默认模板。
pub async fn profile_has_rules(profiles: &IProfiles, item: &PrfItem) -> bool {
    let _ = profiles;
    let Some(file) = item.file.as_ref() else {
        return false;
    };
    let Ok(path) = dirs::app_profiles_dir().map(|dir| dir.join(file.as_str())) else {
        return false;
    };
    let Ok(mapping) = help::read_mapping(&path).await else {
        return false;
    };
    mapping
        .get("rules")
        .and_then(YamlValue::as_sequence)
        .is_some_and(|rules| !rules.is_empty())
}

/// 复用增强层的 seq 应用逻辑
async fn apply_seq_override(profiles: &IProfiles, seq_uid: Option<&String>, config: Mapping, field: &str) -> Mapping {
    let Some(seq_uid) = seq_uid else {
        return config;
    };
    let Ok(item) = profiles.get_item(seq_uid) else {
        return config;
    };
    let Some(file) = item.file.as_ref() else {
        return config;
    };
    let Ok(path) = dirs::app_profiles_dir().map(|dir| dir.join(file.as_str())) else {
        return config;
    };
    let Ok(seq) = help::read_seq_map(&path).await else {
        return config;
    };
    enhance::seq::use_seq(seq, config, field)
}

/// 从原配置构建"仅有节点"的副本：只保留 proxies + proxy-providers，
/// 并合并 proxies seq 覆盖层。不含 rules / proxy-groups，
/// 因此 enhance 合成时会自动套用默认三态规则模板。
async fn build_nodes_snapshot(profiles: &IProfiles, item: &PrfItem) -> Result<Mapping> {
    let file = item
        .file
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("failed to get the file field"))?;
    let path = dirs::app_profiles_dir()?.join(file.as_str());
    let mapping = help::read_mapping(&path).await?;

    // 合并 proxies seq 覆盖层，保证副本节点与当前编辑结果一致
    let mapping = apply_seq_override(profiles, item.current_proxies(), mapping, "proxies").await;

    let mut snapshot = Mapping::new();
    for key in ["proxies", "proxy-providers"] {
        if let Some(value) = mapping.get(key) {
            snapshot.insert(YamlValue::String(key.into()), value.clone());
        }
    }
    Ok(snapshot)
}

/// 开启双模式：为当前带规则订阅（local/remote）建立节点副本。
/// 开启时默认停在原配置形态（active_variant = None），不切换当前生效配置。
pub async fn convert_to_dual_mode(uid: &String) -> Result<()> {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let item = profiles_arc.get_item(uid)?.clone();

    if item.itype.as_deref() != Some("local") && item.itype.as_deref() != Some("remote") {
        bail!("only local or remote profile can enable dual mode");
    }
    if item.is_dual_mode() {
        bail!("dual mode is already enabled");
    }
    if !profile_has_rules(&profiles_arc, &item).await {
        bail!("profile has no rules; already using default rules");
    }

    let snapshot = build_nodes_snapshot(&profiles_arc, &item).await?;
    let variant_file: String = format!("{}.nodes.yaml", uid).into();
    let variant_path = dirs::app_profiles_dir()?.join(variant_file.as_str());
    let yaml = serde_yaml_ng::to_string(&snapshot)?;
    help::write_file_atomic(&variant_path, yaml.as_bytes()).await?;

    let patch = PrfItem {
        variant_file: Some(variant_file),
        active_variant: None, // 保持原配置形态，开启本身不切换
        ..Default::default()
    };
    drop(profiles_arc);
    drop(profiles);
    Config::profiles()
        .await
        .with_data_modify(|mut profiles| async move {
            profiles.patch_item(uid, &patch).await?;
            Ok((profiles, ()))
        })
        .await?;

    logging!(info, Type::Config, "[双模式] 订阅 {uid} 已开启，节点副本已建立");
    Ok(())
}

/// 切换双模式形态：original（原配置） <-> copy（节点副本）。
pub async fn switch_dual_mode(uid: &String) -> Result<()> {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let item = profiles_arc.get_item(uid)?.clone();

    if !item.is_dual_mode() {
        bail!("dual mode is not enabled for this profile");
    }

    let next: Option<String> = if item.is_copy_active() {
        None
    } else {
        Some("copy".into())
    };
    let next_label = if next.is_some() { "节点副本" } else { "原配置" };
    drop(profiles_arc);
    drop(profiles);
    Config::profiles()
        .await
        .with_data_modify(|mut profiles| async move {
            // patch! 宏无法写回 None，必须用专用方法显式赋值
            profiles.set_active_variant(uid, next).await?;
            Ok((profiles, ()))
        })
        .await?;

    logging!(info, Type::Config, "[双模式] 订阅 {uid} 切换到 {next_label}");
    Ok(())
}

/// 关闭双模式：删除节点副本文件，清空 variant_file / active_variant 字段。
/// 若当前停在副本形态，关闭后自动回到原配置文件（active_file 回退到 file）。
pub async fn disable_dual_mode(uid: &String) -> Result<()> {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let item = profiles_arc.get_item(uid)?.clone();

    if item.itype.as_deref() != Some("local") && item.itype.as_deref() != Some("remote") {
        bail!("only local or remote profile can disable dual mode");
    }
    if !item.is_dual_mode() {
        bail!("dual mode is not enabled for this profile");
    }

    let variant_file = item.variant_file.clone().unwrap_or_default();
    if !variant_file.is_empty() {
        let variant_path = dirs::app_profiles_dir()?.join(variant_file.as_str());
        let _ = variant_path.remove_if_exists().await;
    }
    drop(profiles_arc);
    drop(profiles);
    Config::profiles()
        .await
        .with_data_modify(|mut profiles| async move {
            profiles.clear_dual_mode(uid).await?;
            Ok((profiles, ()))
        })
        .await?;

    logging!(info, Type::Config, "[双模式] 订阅 {uid} 已关闭，节点副本已删除");
    Ok(())
}

/// remote 订阅更新后，同步重建节点副本，保证两形态同源。
pub async fn refresh_variant_snapshot(uid: &String) -> Result<()> {
    let profiles = Config::profiles().await;
    let profiles_arc = profiles.latest_arc();
    let Ok(item) = profiles_arc.get_item(uid) else {
        return Ok(());
    };
    if !item.is_dual_mode() {
        return Ok(());
    }
    let item = item.clone();
    let Some(variant_file) = item.variant_file.as_ref() else {
        return Ok(());
    };
    let snapshot = build_nodes_snapshot(&profiles_arc, &item).await?;
    let variant_path = dirs::app_profiles_dir()?.join(variant_file.as_str());
    let yaml = serde_yaml_ng::to_string(&snapshot)?;
    help::write_file_atomic(&variant_path, yaml.as_bytes()).await?;
    logging!(info, Type::Config, "[双模式] 订阅 {uid} 节点副本已同步");
    Ok(())
}
