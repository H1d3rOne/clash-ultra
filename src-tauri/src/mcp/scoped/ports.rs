//! Offline port operations. Never fetch a profile, resolve a domain, or change a live listener.
use super::{label, opaque, safe_id};
use crate::config::{Config, IProfiles, IVerge, IVergePortProxy, runtime::IRuntime};
use serde_json::{Value, json};
use serde_yaml_ng::Value as Yaml;

pub(super) use crate::config::port_rules::valid_domain;
use crate::config::port_rules::{self, PortRule};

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

fn rule_revision(p: &IVergePortProxy) -> Result<String, &'static str> {
    Ok(opaque((
        "port-rules-v1",
        serde_json::to_vec(p).map_err(|_| "Port unavailable")?,
    )))
}

pub(super) fn rule_view(p: &IVergePortProxy) -> Result<Value, &'static str> {
    if !port_rules::validate(&p.rule_overrides) {
        return Err("Invalid configured port rules");
    }
    Ok(json!({"source":"savedConfig", "rules":p.rule_overrides,"revision":rule_revision(p)?}))
}

pub(super) fn rules_schema() -> Value {
    let branch = |kinds: &[&str], field: &str, condition: Value| {
        json!({"type":"object","properties":{
        "kind":{"enum":kinds},(field):condition,"target":{"enum":["DIRECT","REJECT","PORT-DEFAULT"]}},
        "required":["kind",field,"target"],"additionalProperties":false})
    };
    json!({"type":"array","maxItems":64,"items":{"oneOf":[
        branch(&["DOMAIN","DOMAIN-SUFFIX"],"domain",json!({"type":"string","minLength":1,"maxLength":253})),
        branch(&["DOMAIN-KEYWORD"],"domain",json!({"type":"string","minLength":1,"maxLength":253,"pattern":"^[a-zA-Z0-9.-]+$"})),
        branch(&["IP-CIDR","IP-CIDR6"],"cidr",json!({"type":"string","minLength":3,"maxLength":49,"description":"Network address and prefix length, without host bits; IP-CIDR requires IPv4 and IP-CIDR6 IPv6."})),
        branch(&["DST-PORT"],"port",json!({"type":"integer","minimum":1,"maximum":65535})),
        branch(&["NETWORK"],"network",json!({"enum":["tcp","udp"]}))
    ]}})
}

pub(super) fn parsed_rules(input: &Value) -> Option<Vec<PortRule>> {
    if input.as_array()?.len() > 64 {
        return None;
    }
    let rules: Vec<PortRule> = serde_json::from_value(input.clone()).ok()?;
    port_rules::validate(&rules).then_some(rules)
}

fn replace_rules(app: &mut IVerge, uid: &str, id: &str, args: &Value) -> Result<Value, &'static str> {
    let p = bound_port(app, uid, id)?;
    if args["revision"].as_str() != Some(&rule_revision(p)?) {
        return Err("Stale port rules; read overrides again");
    }
    let rules = parsed_rules(&args["rules"]).ok_or("Invalid rules")?;
    let p = app
        .port_proxies
        .iter_mut()
        .flatten()
        .find(|p| p.id.as_deref() == Some(id))
        .ok_or("Unknown port")?;
    p.rule_overrides = rules;
    Ok(json!({"portId":id,"revision":rule_revision(p)?,"saved":true,"appliedToCore":false}))
}

pub(super) async fn save_rules(uid: &str, id: &str, args: &Value) -> Result<Value, &'static str> {
    let config = Config::app_config().await;
    let result = config
        .with_clean_data_modify(|mut app| async move {
            let reply = replace_rules(&mut app, uid, id, args).map_err(anyhow::Error::msg)?;
            Ok((app, reply))
        })
        .await
        .map_err(|e| {
            e.downcast_ref::<&'static str>()
                .copied()
                .unwrap_or("Settings busy; read overrides again")
        })?;
    config
        .data_arc()
        .save_file()
        .await
        .map_err(|_| "Rules changed in memory but not saved")?;
    crate::core::handle::Handle::refresh_verge();
    Ok(result)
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
    if matching.next().is_some() || !matches!(profile.itype.as_deref(), Some("remote" | "local" | "combo")) {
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
        "review":{"ruleOverrides":if changes {p.rule_overrides.len()} else {0},"savedGroupSelections":if changes {p.selected.as_ref().map_or(0,Vec::len)} else {0},
        "preferredGroup":changes && p.node_group.as_deref().is_some_and(|s|!s.is_empty()),
        "preferredProxy":changes && p.proxy.as_deref().is_some_and(|s|!s.is_empty()),
        "chainNodes":if changes {p.chain.as_ref().and_then(|c|c.nodes.as_ref()).map_or(0,Vec::len)} else {0}},
        "applied":false}),
    )
}

fn has_overrides(p: &IVergePortProxy) -> bool {
    !p.rule_overrides.is_empty()
        || p.selected.as_ref().is_some_and(|s| !s.is_empty())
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
    entry.rule_overrides.clear();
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

pub(super) fn explain(
    rt: &IRuntime,
    p: &IVergePortProxy,
    domain: Option<&str>,
    ip: Option<std::net::IpAddr>,
    port: Option<u16>,
    network: Option<&str>,
) -> Result<Value, &'static str> {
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
        match_rules(rules, domain, ip, port, network)
    };
    result["source"] = json!("generatedConfig");
    Ok(result)
}

fn match_rules(
    rules: &[Yaml],
    domain: Option<&str>,
    ip: Option<std::net::IpAddr>,
    port: Option<u16>,
    network: Option<&str>,
) -> Value {
    let host = domain.map(str::to_ascii_lowercase);
    for (i, rule) in rules.iter().enumerate() {
        let mut parts = rule.as_str().unwrap_or("").split(',').map(str::trim);
        let kind = parts.next().unwrap_or("");
        let unknown = || json!({"status":"indeterminate","ruleIndex":i});
        let (matches, target) = match kind {
            "MATCH" => (true, parts.next()),
            "DST-PORT" => {
                let Some(expected) = parts.next().and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0) else {
                    return unknown();
                };
                let Some(actual) = port else { return unknown() };
                (actual == expected, parts.next())
            }
            "IP-CIDR" | "IP-CIDR6" => {
                let Some(net) = parts.next().and_then(|s| s.parse::<ipnet::IpNet>().ok()) else {
                    return unknown();
                };
                let Some(ip) = ip else { return unknown() };
                if kind == "IP-CIDR6" && !net.addr().is_ipv6() {
                    return unknown();
                }
                let target = parts.next();
                if parts.next().is_some_and(|flag| flag != "no-resolve") {
                    return unknown();
                }
                (net.contains(&ip), target)
            }
            "NETWORK" => {
                let Some(expected) = parts
                    .next()
                    .map(str::to_ascii_lowercase)
                    .filter(|s| matches!(s.as_str(), "tcp" | "udp"))
                else {
                    return unknown();
                };
                let Some(actual) = network else { return unknown() };
                (actual == expected, parts.next())
            }
            "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD" => {
                let Some(pattern) = parts.next().filter(|s| !s.is_empty()) else {
                    return unknown();
                };
                let Some(host) = host.as_deref() else { return unknown() };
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
            let v = match_rules(&rules, Some(domain), None, None, None);
            assert_eq!(v["ruleIndex"], index);
            assert_eq!(v["status"], "matched");
        }
        let unknown = match_rules(&rules, Some("notexample.org"), None, None, None);
        assert_eq!(unknown, json!({"status":"indeterminate","ruleIndex":3}));
        assert_eq!(
            match_rules(&rules[4..], Some("test.local"), None, None, None)["target"],
            "Wrong"
        );
        for s in ["a..b", "127.0.0.1", "https://example.org", "x:123", "-bad.local"] {
            assert!(!valid_domain(s));
        }
    }

    #[test]
    fn connection_conditions_preserve_order_and_unknowns() {
        let rules = ["DST-PORT,443,Port", "NETWORK,udp,Udp", "MATCH,Default"].map(Yaml::from);
        let eval = |port, net| match_rules(&rules, Some("example.test"), None, port, net);
        assert_eq!(eval(None, Some("udp"))["status"], "indeterminate");
        assert_eq!(eval(Some(443), None)["target"], "Port");
        assert_eq!(eval(Some(80), None), json!({"status":"indeterminate","ruleIndex":1}));
        assert_eq!(eval(Some(80), Some("udp"))["target"], "Udp");
        assert_eq!(eval(Some(80), Some("tcp"))["target"], "Default");
        assert_eq!(
            match_rules(&["DST-PORT,80-443,Port".into()], Some("x"), None, Some(80), Some("tcp"))["status"],
            "indeterminate"
        );
    }
    #[test]
    fn mcp_cidr_validation_and_explanation() {
        let v6 = json!({"kind":"IP-CIDR6","cidr":"2001:db8::/32","target":"REJECT"});
        for bad in [
            "192.0.2.0/24",
            "2001:db8::1/32",
            "2001:db8::/129",
            "::1",
            "::/0,no-resolve",
        ] {
            let mut item = v6.clone();
            item["cidr"] = json!(bad);
            assert!(parsed_rules(&json!([item])).is_none(), "{bad}");
        }
        let mut alias = v6.clone();
        alias["cidr"] = json!("2001:0DB8:0:0::/32");
        assert!(parsed_rules(&json!([alias])).is_some());
        assert!(parsed_rules(&json!([v6, alias])).is_none());
        let rules = [
            "IP-CIDR,192.0.2.0/24,V4,no-resolve",
            "IP-CIDR6,2001:db8::/32,V6,no-resolve",
            "MATCH,Default",
        ]
        .map(Yaml::from);
        for (ip, target) in [
            ("192.0.2.255", "V4"),
            ("2001:db8:ffff::1", "V6"),
            ("192.0.3.0", "Default"),
            ("2001:db9::1", "Default"),
        ] {
            assert_eq!(
                match_rules(&rules, None, Some(ip.parse().unwrap()), None, None)["target"],
                target
            );
        }
        assert_eq!(
            match_rules(&rules, Some("example.test"), None, None, None)["status"],
            "indeterminate"
        );
        let ip = Some("192.0.2.1".parse().unwrap());
        for malformed in [
            "IP-CIDR,192.0.2.0/24,YES,src",
            "IP-CIDR,192.0.2.0/24,YES,no-resolve,extra",
            "IP-CIDR,bad,YES",
        ] {
            assert_eq!(
                match_rules(&[Yaml::from(malformed)], None, ip, None, None)["status"],
                "indeterminate"
            );
        }
        let op = super::super::Op::Explain;
        let mut args = json!({"scope":{"profileUid":"R","portId":"A"}});
        assert!(!op.valid(args.as_object().unwrap()));
        args["destinationIp"] = json!("::1");
        assert!(op.valid(args.as_object().unwrap()));
        args["destinationIp"] = json!("::1/128");
        assert!(!op.valid(args.as_object().unwrap()));
    }
    #[test]
    fn typed_conditions_validate_before_saving() {
        let list = json!([{"kind":"DOMAIN-KEYWORD","domain":"MeDiA","target":"REJECT"},
            {"kind":"DST-PORT","port":65535,"target":"DIRECT"},
            {"kind":"NETWORK","network":"udp","target":"PORT-DEFAULT"}]);
        let rules = parsed_rules(&list).unwrap();
        assert_eq!(serde_json::to_value(rules).unwrap(), list);
        for bad in [
            json!({"kind":"DST-PORT","port":0,"target":"REJECT"}),
            json!({"kind":"DST-PORT","port":65536,"target":"REJECT"}),
            json!({"kind":"DST-PORT","port":"443","target":"REJECT"}),
            json!({"kind":"NETWORK","network":"icmp","target":"REJECT"}),
            json!({"kind":"NETWORK","network":"tcp","domain":"x","target":"REJECT"}),
            json!({"kind":"DOMAIN-KEYWORD","domain":"x,y","target":"REJECT"}),
            json!({"kind":"DOMAIN-KEYWORD","domain":"media","target":"DIRECT"}),
            json!({"kind":"DST-PORT","port":65535,"target":"REJECT"}),
        ] {
            let mut copy = list.clone();
            copy.as_array_mut().unwrap().push(bad);
            assert!(parsed_rules(&copy).is_none());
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
        let result = explain(&rt, &p, Some("a.local"), None, None, None).unwrap();
        assert_eq!(result["target"], "[redacted]");
        assert_eq!(result["status"], "matched");
        p.id = Some("b".into());
        p.port = Some(4002);
        let result = explain(&rt, &p, Some("a.local"), None, None, None).unwrap();
        assert_eq!(
            result,
            json!({"status":"fixed","target":"DIRECT","source":"generatedConfig"})
        );
        rt.config.as_mut().unwrap()["listeners"][1]["proxy"] = Yaml::from("Alt");
        assert!(explain(&rt, &p, Some("a.local"), None, None, None).is_err());
    }

    #[test]
    fn mcp_rules_save_roundtrip_and_reject_stale_cross_port_and_invalid_lists() {
        let mut app: IVerge = serde_json::from_value(
            json!({"port_proxies":[{"id":"a","subscriptionUid":"R"},{"id":"b","subscriptionUid":"R"}]}),
        )
        .unwrap();
        let read = |app: &IVerge, id: &str| rule_view(bound_port(app, "R", id).unwrap()).unwrap();
        let original = read(&app, "a");
        let rule = json!({"kind":"DOMAIN","domain":"one.example","target":"REJECT"});
        let mut args = json!({"rules":[rule],"revision":original["revision"]});
        assert!(replace_rules(&mut app, "R", "b", &args).is_err());
        assert!(replace_rules(&mut app, "changed", "a", &args).is_err());
        assert_eq!(
            replace_rules(&mut app, "R", "a", &args).unwrap()["appliedToCore"],
            false
        );
        assert!(replace_rules(&mut app, "R", "a", &args).is_err());
        let mut app: IVerge = serde_yaml_ng::from_str(&serde_yaml_ng::to_string(&app).unwrap()).unwrap();
        let stale_ui: IVerge = serde_json::from_value(
            json!({"port_proxies":[{"id":"a","subscriptionUid":"R"},{"id":"b","subscriptionUid":"R"}]}),
        )
        .unwrap();
        app.patch_config(&stale_ui);
        let saved = read(&app, "a");
        assert_eq!(saved["rules"], args["rules"]);
        assert_eq!(read(&app, "b")["rules"], json!([]));
        args["revision"] = saved["revision"].clone();
        for bad in [
            json!([rule,{"kind":"DOMAIN","domain":"ONE.EXAMPLE","target":"DIRECT"}]),
            json!([{"kind":"DOMAIN","domain":"a,b","target":"DIRECT"}]),
            json!([{"kind":"DOMAIN","domain":"a.test","target":"other group"}]),
            json!(vec![rule.clone(); 65]),
        ] {
            args["rules"] = bad;
            assert!(replace_rules(&mut app, "R", "a", &args).is_err());
            assert_eq!(read(&app, "a"), saved);
        }
        args["rules"] = json!([]);
        replace_rules(&mut app, "R", "a", &args).unwrap();
        assert_eq!(read(&app, "a"), original);
    }

    #[test]
    fn disabled_rebind_requires_fresh_preview_preserves_sibling_and_refuses_live_ports() {
        let profiles: IProfiles = serde_json::from_value(
            json!({"items":[{"uid":"R1","type":"remote"},{"uid":"L2","name":"local","type":"local"}]}),
        )
        .unwrap();
        let mut app:IVerge=serde_json::from_value(json!({"enable_system_proxy":true,"port_proxies":[
            {"id":"a","port":3140,"enabled":false,"routeMode":"direct","subscriptionUid":"R1","ruleOverrides":[{"kind":"DOMAIN","domain":"one.example","target":"DIRECT"}]},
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
            json!({"ruleOverrides":0,"savedGroupSelections":1,"preferredGroup":true,"preferredProxy":false,"chainNodes":1})
        );
        assert_eq!(v["targetSubscriptionEnabled"], false);
        assert_eq!(v["applied"], false);
        assert!(!v.to_string().contains("secret"));
        assert!(preview(&app, &profiles, p, "M3").is_err());
        assert_eq!(preview(&app, &profiles, p, "R1").unwrap()["bindingChanges"], false);
        assert!(bound_port(&app, "L2", "a").is_err());
    }
}
