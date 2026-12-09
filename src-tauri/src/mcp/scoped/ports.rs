//! Offline port operations. Never fetch a profile, resolve a domain, or change a live listener.
use super::{label, opaque, safe_id};
use crate::config::{Config, IProfiles, IVerge, IVergePortProxy, runtime::IRuntime};
use serde_json::{Value, json};
use serde_yaml_ng::Value as Yaml;

pub(super) fn valid_domain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.parse::<std::net::IpAddr>().is_err()
        && s.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub(super) fn bound_port<'a>(app: &'a IVerge, uid: &str, id: &str) -> Result<&'a IVergePortProxy, &'static str> {
    let mut ports = app
        .port_proxies
        .iter()
        .flatten()
        .filter(|p| p.id.as_deref() == Some(id));
    let entry = ports.next().ok_or("Unknown port")?;
    if ports.next().is_some() || !safe_id(id) || !safe_id(uid) || entry.subscription_uid.as_deref() != Some(uid) {
        return Err("Port binding changed or ambiguous");
    }
    Ok(entry)
}

pub(super) fn preview(
    app: &IVerge,
    profiles: &IProfiles,
    p: &IVergePortProxy,
    target: &str,
) -> Result<Value, &'static str> {
    let mut matching = profiles
        .items
        .iter()
        .flatten()
        .filter(|p| p.uid.as_deref() == Some(target));
    let profile = matching.next().ok_or("Unknown target subscription")?;
    if matching.next().is_some() || !matches!(profile.itype.as_deref(), Some("remote" | "local")) {
        return Err("Invalid or ambiguous target subscription");
    }
    let changes = p.subscription_uid.as_deref() != Some(target);
    let enabled = app.enabled_profile_uids.iter().flatten().any(|u| u == target);
    let revision = opaque((
        "rebind-v1",
        serde_json::to_vec(p).map_err(|_| "Port unavailable")?,
        target,
        &profile.name,
        &profile.itype,
        enabled,
    ));
    Ok(
        json!({"revision":revision,"requiresOverrideReset":changes && has_overrides(p),"portId":p.id,"fromProfileUid":p.subscription_uid,"targetProfileUid":target,"bindingChanges":changes,
        "targetSubscriptionEnabled":enabled,"portEnabled":p.enabled.unwrap_or(true),
        "review":{"savedGroupSelections":if changes {p.selected.as_ref().map_or(0,Vec::len)} else {0},
        "preferredGroup":changes && p.node_group.as_deref().is_some_and(|s|!s.is_empty()),
        "preferredProxy":changes && p.proxy.as_deref().is_some_and(|s|!s.is_empty()),
        "chainNodes":if changes {p.chain.as_ref().and_then(|c|c.nodes.as_ref()).map_or(0,Vec::len)} else {0}},
        "applied":false}),
    )
}

fn has_overrides(p: &IVergePortProxy) -> bool {
    p.selected.as_ref().is_some_and(|s| !s.is_empty())
        || p.node_group.as_deref().is_some_and(|s| !s.is_empty())
        || p.proxy.as_deref().is_some_and(|s| !s.is_empty())
        || p.chain.is_some()
        || p.subscription_uids.as_ref().is_some_and(|s| !s.is_empty())
}

fn apply_binding(
    app: &mut IVerge,
    profiles: &IProfiles,
    rt: &IRuntime,
    uid: &str,
    id: &str,
    args: &Value,
) -> Result<(), &'static str> {
    let target = args["targetProfileUid"].as_str().ok_or("Missing target")?;
    let p = bound_port(app, uid, id)?;
    let config = rt.config.as_ref().ok_or("No generated configuration")?;
    if p.enabled != Some(false)
        || rt.port_listeners.contains_key(id)
        || config
            .get("listeners")
            .and_then(Yaml::as_sequence)
            .iter()
            .flat_map(|x| x.iter())
            .any(|l| {
                p.port
                    .is_some_and(|port| l.get("port").and_then(Yaml::as_u64) == Some(port.into()))
            })
    {
        return Err("Only a disabled port without a generated listener can be rebound");
    }
    let view = preview(app, profiles, p, target)?;
    if args["revision"] != view["revision"] {
        return Err("Stale port preview");
    }
    if uid == target {
        return Err("Port already bound to target");
    }
    if has_overrides(p) && args["resetPortOverrides"] != true {
        return Err("Confirm reset of port overrides or leave the binding unchanged");
    }
    let profile = profiles.get_item(target).map_err(|_| "Unknown target subscription")?;
    let entry = app
        .port_proxies
        .iter_mut()
        .flatten()
        .find(|p| p.id.as_deref() == Some(id))
        .ok_or("Unknown port")?;
    entry.subscription_uid = Some(target.into());
    entry.subscription_name = profile.name.clone();
    entry.subscription_uids = None;
    entry.node_group = None;
    entry.proxy = None;
    entry.selected = None;
    entry.chain = None;
    Ok(())
}

pub(super) async fn rebind_disabled(uid: &str, id: &str, args: &Value) -> Result<Value, &'static str> {
    let config = Config::app_config().await;
    config
        .with_clean_data_modify(|mut app| async move {
            let profiles = Config::profiles().await.data_arc();
            let rt = Config::runtime().await.data_arc();
            let outcome = apply_binding(&mut app, &profiles, &rt, uid, id, args);
            // Keep failed transactions out of committed state.
            outcome.map_err(anyhow::Error::msg)?;
            Ok((app, ()))
        })
        .await
        .map_err(|e| match e.downcast_ref::<&'static str>() {
            Some(message) => *message,
            None => "Settings changed or busy; preview again",
        })?;
    config
        .data_arc()
        .save_file()
        .await
        .map_err(|_| "Binding changed in memory but not saved")?;
    crate::core::handle::Handle::refresh_verge();
    Ok(json!({"portId":id,"profileUid":args["targetProfileUid"],"saved":true,"appliedToCore":false}))
}

pub(super) fn explain(rt: &IRuntime, p: &IVergePortProxy, domain: &str) -> Result<Value, &'static str> {
    let id = p.id.as_deref().ok_or("Missing portId")?;
    let (uid, expected) = rt.port_listeners.get(id).ok_or("No generated listener for port")?;
    let cfg = rt.config.as_ref().ok_or("No generated configuration")?;
    if !p.enabled.unwrap_or(true)
        || Some(uid.as_str()) != p.subscription_uid.as_deref()
        || expected.get("port").and_then(Yaml::as_u64) != p.port.map(u64::from)
    {
        return Err("Generated port binding differs; refresh state");
    }
    let mut listeners = cfg
        .get("listeners")
        .and_then(Yaml::as_sequence)
        .ok_or("No generated listeners")?
        .iter()
        .filter_map(Yaml::as_mapping)
        .filter(|l| l.get("port") == expected.get("port") || l.get("name") == expected.get("name"));
    if listeners.next() != Some(expected) || listeners.next().is_some() {
        return Err("Generated listener changed or ambiguous");
    }
    let mut result = if let Some(target) = expected.get("proxy").and_then(Yaml::as_str) {
        json!({"status":"fixed","target":label(target)})
    } else {
        let rule = expected
            .get("rule")
            .and_then(Yaml::as_str)
            .ok_or("No generated route")?;
        let rules = cfg
            .get("sub-rules")
            .and_then(Yaml::as_mapping)
            .and_then(|s| s.get(rule))
            .and_then(Yaml::as_sequence)
            .ok_or("No generated rule list")?;
        match_rules(rules, domain)
    };
    result["source"] = json!("generatedConfig");
    Ok(result)
}

fn match_rules(rules: &[Yaml], domain: &str) -> Value {
    let host = domain.to_ascii_lowercase();
    for (i, rule) in rules.iter().enumerate() {
        let mut parts = rule.as_str().unwrap_or("").split(',').map(str::trim);
        let kind = parts.next().unwrap_or("");
        let unknown = || json!({"status":"indeterminate","ruleIndex":i});
        let (matches, target) = match kind {
            "MATCH" => (true, parts.next()),
            "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD" => {
                let Some(pattern) = parts.next().filter(|s| !s.is_empty()) else {
                    return unknown();
                };
                let pattern = pattern.to_ascii_lowercase();
                let hit = match kind {
                    "DOMAIN" => host == pattern,
                    "DOMAIN-SUFFIX" => host == pattern || host.strip_suffix(&pattern).is_some_and(|s| s.ends_with('.')),
                    _ => host.contains(&pattern),
                };
                (hit, parts.next())
            }
            _ => return unknown(),
        };
        let Some(target) = target.filter(|s| !s.is_empty()) else {
            return unknown();
        };
        if parts.next().is_some() {
            return unknown();
        }
        if matches {
            return json!({"status":"matched","ruleType":kind,"ruleIndex":i,"target":label(target)});
        }
    }
    json!({"status":"noMatch"})
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_yaml_ng::Mapping;

    #[test]
    fn explains_first_matching_rule_or_stops_at_uncertainty() {
        let rules = [
            "DOMAIN,one.example,One",
            "DOMAIN-SUFFIX,example.org,Two",
            "DOMAIN-KEYWORD,three,Three",
            "RULE-SET,fixture,Unknown",
            "MATCH,Wrong",
        ]
        .map(Yaml::from);
        for (domain, index) in [
            ("ONE.example", 0),
            ("example.org", 1),
            ("a.example.org", 1),
            ("three.local", 2),
        ] {
            let v = match_rules(&rules, domain);
            assert_eq!(v["ruleIndex"], index);
            assert_eq!(v["status"], "matched");
        }
        let unknown = match_rules(&rules, "notexample.org");
        assert_eq!(unknown, json!({"status":"indeterminate","ruleIndex":3}));
        assert_eq!(match_rules(&rules[4..], "test.local")["target"], "Wrong");
        for s in ["a..b", "127.0.0.1", "https://example.org", "x:123", "-bad.local"] {
            assert!(!valid_domain(s));
        }
    }

    #[test]
    fn listener_provenance_distinguishes_shared_subscription_and_hot_edits() {
        let cfg:Mapping=serde_yaml_ng::from_str("listeners: [{name: A, port: 4001, rule: port-proxy-a}, {name: B, port: 4002, proxy: DIRECT}]\nsub-rules: {port-proxy-a: ['MATCH,token=secret']}").unwrap();
        let mut rt = IRuntime::default();
        for (i, id) in ["a", "b"].into_iter().enumerate() {
            rt.port_listeners.insert(
                id.into(),
                ("R1".into(), cfg["listeners"][i].as_mapping().unwrap().clone()),
            );
        }
        rt.config = Some(cfg);
        let mut p = IVergePortProxy {
            id: Some("a".into()),
            subscription_uid: Some("R1".into()),
            port: Some(4001),
            ..Default::default()
        };
        let result = explain(&rt, &p, "a.local").unwrap();
        assert_eq!(result["target"], "[redacted]");
        assert_eq!(result["status"], "matched");
        p.id = Some("b".into());
        p.port = Some(4002);
        let result = explain(&rt, &p, "a.local").unwrap();
        assert_eq!(
            result,
            json!({"status":"fixed","target":"DIRECT","source":"generatedConfig"})
        );
        rt.config.as_mut().unwrap()["listeners"][1]["proxy"] = Yaml::from("Alt");
        assert!(explain(&rt, &p, "a.local").is_err());
    }

    #[test]
    fn disabled_rebind_requires_fresh_preview_preserves_sibling_and_refuses_live_ports() {
        let profiles: IProfiles = serde_json::from_value(
            json!({"items":[{"uid":"R1","type":"remote"},{"uid":"L2","name":"local","type":"local"}]}),
        )
        .unwrap();
        let mut app:IVerge=serde_json::from_value(json!({"enable_system_proxy":true,"port_proxies":[
            {"id":"a","port":3140,"enabled":false,"routeMode":"direct","subscriptionUid":"R1","chain":{"nodes":["private"]}},
            {"id":"b","enabled":false,"subscriptionUid":"R1","selected":[{"name":"Pick","now":"Node"}]}
        ]})).unwrap();
        let sibling = serde_json::to_value(&app.port_proxies.as_ref().unwrap()[1]).unwrap();
        let mut rt = IRuntime {
            config: Some(Mapping::new()),
            ..Default::default()
        };
        let preview_for = |app: &IVerge| preview(app, &profiles, bound_port(app, "R1", "a").unwrap(), "L2").unwrap();
        let mut args =
            json!({"targetProfileUid":"L2","revision":preview_for(&app)["revision"],"resetPortOverrides":false});
        assert!(apply_binding(&mut app, &profiles, &rt, "R1", "a", &args).is_err());
        app.port_proxies.as_mut().unwrap()[0].name = Some("changed".into());
        args["resetPortOverrides"] = true.into();
        assert!(apply_binding(&mut app, &profiles, &rt, "R1", "a", &args).is_err());
        app.port_proxies.as_mut().unwrap()[0].enabled = Some(true);
        args["revision"] = preview_for(&app)["revision"].clone();
        assert!(apply_binding(&mut app, &profiles, &rt, "R1", "a", &args).is_err());
        app.port_proxies.as_mut().unwrap()[0].enabled = Some(false);
        args["revision"] = preview_for(&app)["revision"].clone();
        rt.config = Some(serde_yaml_ng::from_str("listeners: [{name: other, port: 3140}]").unwrap());
        assert!(apply_binding(&mut app, &profiles, &rt, "R1", "a", &args).is_err());
        rt.config = Some(Mapping::new());
        apply_binding(&mut app, &profiles, &rt, "R1", "a", &args).unwrap();
        let roundtrip: IVerge = serde_yaml_ng::from_str(&serde_yaml_ng::to_string(&app).unwrap()).unwrap();
        let rebound = bound_port(&roundtrip, "L2", "a").unwrap();
        assert_eq!(rebound.enabled, Some(false));
        assert_eq!(rebound.route_mode.as_deref(), Some("direct"));
        assert!(!has_overrides(rebound));
        assert_eq!(roundtrip.enable_system_proxy, Some(true));
        assert_eq!(
            serde_json::to_value(&roundtrip.port_proxies.as_ref().unwrap()[1]).unwrap(),
            sibling
        );
    }

    #[test]
    fn preview_reports_impact_without_mutation_or_disclosure() {
        let profiles: IProfiles = serde_json::from_value(
            json!({"items":[{"uid":"R1","type":"remote"},{"uid":"L2","type":"local"},{"uid":"M3","type":"merge"}]}),
        )
        .unwrap();
        let app:IVerge=serde_json::from_value(json!({"enabled_profile_uids":["R1"],"port_proxies":[{"id":"a","subscriptionUid":"R1","chain":{"nodes":["token=secret"]},"selected":[{"name":"Pick","now":"Node"}],"nodeGroup":"Pick"}]})).unwrap();
        let p = bound_port(&app, "R1", "a").unwrap();
        let v = preview(&app, &profiles, p, "L2").unwrap();
        assert_eq!(
            v["review"],
            json!({"savedGroupSelections":1,"preferredGroup":true,"preferredProxy":false,"chainNodes":1})
        );
        assert_eq!(v["targetSubscriptionEnabled"], false);
        assert_eq!(v["applied"], false);
        assert!(!v.to_string().contains("secret"));
        assert!(preview(&app, &profiles, p, "M3").is_err());
        assert_eq!(preview(&app, &profiles, p, "R1").unwrap()["bindingChanges"], false);
        assert!(bound_port(&app, "L2", "a").is_err());
    }
}
