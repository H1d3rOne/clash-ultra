//! Persist a port mode separately from reloading it. No restart fallback.
use super::{opaque, ports::bound_port};
use crate::{
    config::{Config, IVerge, IVergePortProxy, runtime::IRuntime},
    constants::files,
    core::{handle::Handle, manager::restore_selections, validate::CoreConfigValidator},
    utils::dirs,
};
use anyhow::{Result, anyhow, ensure};
use serde_json::{Value, json};
use serde_yaml_ng::{Mapping, Value as Yaml};
use std::sync::Arc;
use tokio::io::AsyncWriteExt as _;

pub(super) fn revision(p: &IVergePortProxy) -> Result<String, &'static str> {
    Ok(opaque((
        "port-mode-v1",
        serde_json::to_vec(p).map_err(|_| "Port unavailable")?,
    )))
}

fn replace(app: &mut IVerge, rt: &IRuntime, uid: &str, id: &str, args: &Value) -> Result<String, &'static str> {
    let p = bound_port(app, uid, id)?;
    if args["revision"].as_str() != Some(&revision(p)?) {
        return Err("Stale port; list ports again");
    }
    if p.chain.as_ref().and_then(|c| c.enabled) == Some(true) {
        return Err("Disable the port chain first");
    }
    if args["applyNow"] == true
        && (!p.enabled.unwrap_or(true)
            || !app.enabled_profile_uids.iter().flatten().any(|u| u == uid)
            || listener(rt, uid, id, p.port).is_err())
    {
        return Err("No active generated listener for this binding");
    }
    let p = app
        .port_proxies
        .iter_mut()
        .flatten()
        .find(|p| p.id.as_deref() == Some(id))
        .ok_or("Unknown port")?;
    p.route_mode = args["mode"].as_str().map(Into::into);
    revision(p)
}

fn listener<'a>(rt: &'a IRuntime, uid: &str, id: &str, port: Option<u16>) -> Result<(&'a Mapping, usize)> {
    let (owner, generated) = rt.port_listeners.get(id).ok_or_else(|| anyhow!("Unknown listener"))?;
    let port = port.filter(|p| *p != 0).ok_or_else(|| anyhow!("Invalid port"))?;
    ensure!(
        owner == uid
            && generated.get("name").and_then(Yaml::as_str).is_some()
            && generated.get("port").and_then(Yaml::as_u64) == Some(port.into()),
        "Binding changed"
    );
    let list = rt
        .config
        .as_ref()
        .and_then(|m| m.get("listeners"))
        .and_then(Yaml::as_sequence)
        .ok_or_else(|| anyhow!("Missing listeners"))?;
    let mut matching = list
        .iter()
        .enumerate()
        .filter(|(_, l)| l["name"] == generated["name"] || l["port"] == generated["port"]);
    let (index, item) = matching.next().ok_or_else(|| anyhow!("Missing listener"))?;
    ensure!(
        matching.next().is_none() && item.as_mapping() == Some(generated),
        "Listener changed"
    );
    Ok((generated, index))
}

// Remove only fields that this tool owns before comparing entire generated configs.
// Reject shared sub-rules rather than changing the behavior of another route.
fn normalized(rt: &IRuntime, uid: &str, id: &str, port: Option<u16>, mode: Option<&str>) -> Result<Mapping> {
    let (l, index) = listener(rt, uid, id, port)?;
    let rule = format!("port-proxy-{id}");
    let mut cfg = rt.config.clone().ok_or_else(|| anyhow!("Missing runtime"))?;
    if let Some(mode) = mode {
        ensure!(
            match mode {
                "rule" =>
                    l.get("rule").and_then(Yaml::as_str) == Some(&rule)
                        && !l.contains_key("proxy")
                        && cfg
                            .get("sub-rules")
                            .and_then(|r| r.get(rule.as_str()))
                            .and_then(Yaml::as_sequence)
                            .is_some_and(|s| !s.is_empty()),
                "direct" => !l.contains_key("rule") && l.get("proxy").and_then(Yaml::as_str) == Some("DIRECT"),
                "global" =>
                    !l.contains_key("rule") && l.get("proxy").and_then(Yaml::as_str).is_some_and(|s| !s.is_empty()),
                _ => false,
            },
            "Requested mode not generated"
        );
    }
    let target = cfg["listeners"][index]
        .as_mapping_mut()
        .ok_or_else(|| anyhow!("Invalid listener"))?;
    target.remove("proxy");
    target.remove("rule");
    if let Some(rules) = cfg.get_mut("sub-rules").and_then(Yaml::as_mapping_mut) {
        rules.remove(rule.as_str());
        if rules.is_empty() {
            cfg.remove("sub-rules");
        }
    }
    cfg.remove("x-ultra-proxy-display-names");
    ensure!(
        !cfg["listeners"]
            .as_sequence()
            .unwrap()
            .iter()
            .any(|l| l["rule"].as_str() == Some(&rule)),
        "Shared listener rule"
    );
    let references = |lines: &Yaml| {
        lines
            .as_sequence()
            .into_iter()
            .flatten()
            .filter_map(Yaml::as_str)
            .any(|line| line.split(',').any(|part| part.trim() == rule))
    };
    ensure!(
        !cfg.get("rules").is_some_and(references)
            && !cfg
                .get("sub-rules")
                .and_then(Yaml::as_mapping)
                .into_iter()
                .flat_map(|m| m.values())
                .any(references),
        "Shared sub-rule"
    );
    Ok(cfg)
}

pub(super) async fn set(uid: &str, id: &str, args: &Value) -> Result<Value, &'static str> {
    let app = Config::app_config().await;
    let rt = Config::runtime().await;
    let baseline = rt.data_arc();
    let rev = app
        .with_clean_data_modify(|mut settings| {
            let baseline = baseline.clone();
            async move {
                let rev = replace(&mut settings, &baseline, uid, id, args).map_err(anyhow::Error::msg)?;
                Ok((settings, rev))
            }
        })
        .await
        .map_err(|e| {
            e.downcast_ref::<&'static str>()
                .copied()
                .unwrap_or("Settings busy; list ports again")
        })?;
    let saved = app.data_arc();
    let p = bound_port(&saved, uid, id)?;
    if revision(p)? != rev {
        return Err("Port changed concurrently; read settings again");
    }
    saved
        .save_file()
        .await
        .map_err(|_| "Port changed in memory but not saved")?;
    Handle::refresh_verge();
    let apply = args["applyNow"] == true;
    if apply {
        let profiles = Config::profiles().await;
        let clash = Config::clash().await;
        let profiles_base = profiles.data_arc();
        let clash_base = clash.data_arc();
        let clean = || {
            Arc::ptr_eq(&rt.latest_arc(), &baseline)
                && Arc::ptr_eq(&app.latest_arc(), &saved)
                && Arc::ptr_eq(&profiles.latest_arc(), &profiles_base)
                && Arc::ptr_eq(&clash.latest_arc(), &clash_base)
        };
        let refused =
            "Port mode saved; reload refused because other settings or listener ownership could not be verified";
        if !clean() {
            return Err(refused);
        }
        let candidate = Config::build_runtime()
            .await
            .map_err(|_| "Port mode saved; candidate generation failed")?;
        let old = normalized(&baseline, uid, id, p.port, None).map_err(|_| refused)?;
        if old != normalized(&candidate, uid, id, p.port, args["mode"].as_str()).map_err(|_| refused)? {
            return Err(refused);
        }
        let expected = old.get("mode").and_then(Yaml::as_str).unwrap_or("rule");
        let home = dirs::app_home_dir().map_err(|_| refused)?;
        let tmp = home.join(format!(".mcp-route-{}.yaml", nanoid::nanoid!()));
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&tmp).await.map_err(|_| refused)?;
        scopeguard::defer! { let _ = std::fs::remove_file(&tmp); }
        let yaml = serde_yaml_ng::to_string(candidate.config.as_ref().ok_or(refused)?).map_err(|_| refused)?;
        file.write_all(yaml.as_bytes()).await.map_err(|_| refused)?;
        file.flush().await.map_err(|_| refused)?;
        drop(file);
        let path = tmp.to_str().ok_or(refused)?;
        if !CoreConfigValidator::validate_config_file_outcome(path, None)
            .await
            .is_ok_and(|o| o.is_valid())
        {
            return Err("Port mode saved; core validation did not pass");
        }
        let core = Handle::mihomo().await;
        let live = core
            .get_base_config()
            .await
            .map_err(|_| "Port mode saved; core unavailable")?;
        let expected_port = |k| old.get(k).and_then(Yaml::as_u64).unwrap_or(0);
        let ports_match = [
            ("port", live.port),
            ("socks-port", live.socks_port),
            ("mixed-port", live.mixed_port),
            ("redir-port", live.redir_port),
            ("tproxy-port", live.tproxy_port),
        ]
        .iter()
        .all(|(k, p)| expected_port(*k) == u64::from(*p));
        if live.mode.to_string() != expected
            || !ports_match
            || live.allow_lan != old.get("allow-lan").and_then(Yaml::as_bool).unwrap_or(false)
            || live.tun.enable
                != old
                    .get("tun")
                    .and_then(|t| t.get("enable"))
                    .and_then(Yaml::as_bool)
                    .unwrap_or(false)
            || !clean()
        {
            return Err(refused);
        }
        core.reload_config(true, path)
            .await
            .map_err(|_| "Port mode saved; core reload not confirmed")?;
        drop(core);
        rt.with_clean_data_modify(|_| async {
            ensure!(clean(), "Configuration changed");
            Ok((candidate, ()))
        })
        .await
        .map_err(|_| "Core acknowledged reload but runtime changed concurrently; reload from desktop")?;
        tokio::fs::rename(&tmp, home.join(files::RUNTIME_CONFIG))
            .await
            .map_err(|_| "Core acknowledged reload but runtime file update failed")?;
        restore_selections().await;
        Handle::refresh_clash();
    }
    Ok(
        json!({"portId":id,"portRevision":rev,"routeMode":args["mode"],"saved":true,"appliedToCore":apply,"coreReloadAcknowledged":apply,"trafficVerified":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(route: &str) -> IRuntime {
        let config:Mapping=serde_yaml_ng::from_str(&format!("listeners: [{{name: A, type: http, port: 8081, {route}}}, {{name: B, type: http, port: 8082, proxy: DIRECT}}]\nmode: rule")).unwrap();
        let listener = config["listeners"][0].as_mapping().unwrap().clone();
        IRuntime {
            config: Some(config),
            port_listeners: [("a".into(), ("R".into(), listener))].into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_target_route_is_exempt_from_full_config_comparison() {
        let mut rule = fixture("rule: port-proxy-a");
        let rules: Yaml = serde_yaml_ng::from_str("{port-proxy-a: ['MATCH,REJECT']}").unwrap();
        rule.config.as_mut().unwrap().insert("sub-rules".into(), rules);
        let check = |rt: &IRuntime, mode| normalized(rt, "R", "a", Some(8081), Some(mode));
        let base = check(&rule, "rule").unwrap();
        let direct = fixture("proxy: DIRECT");
        assert_eq!(base, check(&direct, "direct").unwrap());
        assert_eq!(base, check(&fixture("proxy: Pick"), "global").unwrap());
        assert!(check(&direct, "rule").is_err());
        assert!(normalized(&direct, "wrong", "a", Some(8081), None).is_err());
        for mutation in ["tun: {enable: true}", "mode: direct", "rules: ['MATCH,REJECT']"] {
            let mut changed = direct.clone();
            changed
                .config
                .as_mut()
                .unwrap()
                .extend(serde_yaml_ng::from_str::<Mapping>(mutation).unwrap());
            assert_ne!(base, check(&changed, "direct").unwrap());
        }
        let mut changed = direct;
        changed.config.as_mut().unwrap()["listeners"][1]["proxy"] = "REJECT".into();
        assert_ne!(base, check(&changed, "direct").unwrap());
        changed.config.as_mut().unwrap()["listeners"][1]["port"] = 8081.into();
        assert!(check(&changed, "direct").is_err());
        rule.config.as_mut().unwrap()["listeners"][1]["rule"] = "port-proxy-a".into();
        assert!(check(&rule, "rule").is_err());
    }

    #[test]
    fn scoped_save_rejects_stale_disabled_live_and_chain() {
        let make = |id: &str| IVergePortProxy {
            id: Some(id.into()),
            subscription_uid: Some("R".into()),
            route_mode: Some("rule".into()),
            enabled: Some(false),
            ..Default::default()
        };
        let mut app = IVerge {
            port_proxies: Some(vec![make("a"), make("b")]),
            ..Default::default()
        };
        let rt = IRuntime::default();
        let rev = revision(bound_port(&app, "R", "a").unwrap()).unwrap();
        let mut args = json!({"revision":rev,"mode":"global","applyNow":true});
        assert!(replace(&mut app, &rt, "R", "a", &args).is_err());
        args["applyNow"] = false.into();
        assert!(replace(&mut app, &rt, "R", "b", &args).is_err());
        assert!(replace(&mut app, &rt, "R", "a", &args).is_ok());
        assert!(replace(&mut app, &rt, "R", "a", &args).is_err());
        assert_eq!(bound_port(&app, "R", "b").unwrap().route_mode.as_deref(), Some("rule"));
        let target = &mut app.port_proxies.as_mut().unwrap()[0];
        target.chain = Some(serde_json::from_value(json!({"enabled":true})).unwrap());
        args["revision"] = revision(target).unwrap().into();
        assert!(replace(&mut app, &rt, "R", "a", &args).is_err());
    }
}
