use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Sequence, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SeqMap {
    pub prepend: Sequence,
    pub append: Sequence,
    pub delete: Vec<String>,
}

fn collect_proxy_names(seq: &Sequence) -> Vec<String> {
    seq.iter()
        .filter_map(|item| match item {
            Value::Mapping(map) => map.get("name").and_then(Value::as_str).map(str::to_owned),
            Value::String(name) => Some(name.to_owned()),
            _ => None,
        })
        .collect()
}

fn is_selector_group(group_map: &Mapping) -> bool {
    group_map
        .get("type")
        .and_then(Value::as_str)
        .map(|value| {
            let value = value.to_ascii_lowercase();
            value == "select" || value == "selector"
        })
        .unwrap_or(false)
}

pub fn use_seq(seq: SeqMap, mut config: Mapping, field: &str) -> Mapping {
    let SeqMap {
        prepend,
        append,
        delete,
    } = seq;

    let added_proxy_names = if field == "proxies" {
        let mut names = collect_proxy_names(&prepend);
        names.extend(collect_proxy_names(&append));
        let mut seen = HashSet::new();
        names
            .into_iter()
            .filter(|name| seen.insert(name.clone()))
            .collect::<Vec<String>>()
    } else {
        Vec::new()
    };

    let mut updated_items = Sequence::new();
    updated_items.extend(prepend);

    if let Some(Value::Sequence(existing_items)) = config.remove(field) {
        // Filter out deleted items
        let kept_items: Sequence = existing_items
            .into_iter()
            .filter(|item| {
                if let Value::String(s) = item {
                    !delete.contains(s)
                } else if let Value::Mapping(m) = item {
                    if let Some(Value::String(name)) = m.get("name") {
                        !delete.contains(name)
                    } else {
                        true
                    }
                } else {
                    true
                }
            })
            .collect();
        updated_items.extend(kept_items);
    }

    updated_items.extend(append);
    config.insert(Value::String(field.into()), Value::Sequence(updated_items));

    if field != "proxies" {
        return config;
    }

    let Some(proxy_groups_value) = config.remove("proxy-groups") else {
        return config;
    };

    let Value::Sequence(proxy_groups) = proxy_groups_value else {
        config.insert(Value::String("proxy-groups".into()), proxy_groups_value);
        return config;
    };

    let mut updated_groups = Sequence::new();
    let mut appended_to_selector = false;
    for group in proxy_groups {
        if let Value::Mapping(mut group_map) = group {
            let mut group_proxies = match group_map.remove("proxies") {
                Some(Value::Sequence(proxies)) => Some(
                    proxies
                        .into_iter()
                        .filter(|p| {
                            if let Value::String(name) = p {
                                !delete.contains(name)
                            } else {
                                true
                            }
                        })
                        .collect::<Sequence>(),
                ),
                Some(value) => {
                    group_map.insert(Value::String("proxies".into()), value);
                    None
                }
                None => None,
            };

            if !appended_to_selector && !added_proxy_names.is_empty() && is_selector_group(&group_map) {
                let base_group_proxies = group_proxies.unwrap_or_else(Sequence::new);
                let mut merged_proxies = Sequence::new();
                let mut seen_proxy_names = HashSet::new();
                for name in &added_proxy_names {
                    if seen_proxy_names.insert(name.clone()) {
                        merged_proxies.push(Value::String(name.clone()));
                    }
                }
                for value in base_group_proxies {
                    if let Value::String(name) = &value
                        && !seen_proxy_names.insert(name.to_owned())
                    {
                        continue;
                    }

                    merged_proxies.push(value);
                }
                group_proxies = Some(merged_proxies);
                appended_to_selector = true;
            }

            if let Some(group_proxies) = group_proxies {
                group_map.insert(Value::String("proxies".into()), Value::Sequence(group_proxies));
            }
            updated_groups.push(Value::Mapping(group_map));
        } else {
            updated_groups.push(group);
        }
    }
    config.insert(Value::String("proxy-groups".into()), Value::Sequence(updated_groups));

    config
}

/// 无规则订阅在套用默认规则模板后才应用 rules 增强层。最终顺序（优先级从高到低）：
/// 1. 用户添加规则（prepend + append，prepend 在前）；
/// 2. 用户补充规则；
/// 3. 默认规则模板（含 MATCH 兜底，始终在最后）。
///
/// 调用本函数时 config.rules 已按「用户补充规则 → 默认模板」排好序，这里把
/// prepend/append 整体提到最前面，形成「用户规则 > 补充规则 > 模板」的顺序。
/// - delete 删除基础规则（补充规则/模板）中完全相同的规则项。
pub fn use_rule_seq(seq: SeqMap, mut config: Mapping) -> Mapping {
    let SeqMap {
        prepend,
        append,
        delete,
    } = seq;

    let base_rules = config
        .remove(Value::String("rules".into()))
        .and_then(|value| match value {
            Value::Sequence(items) => Some(items),
            _ => None,
        })
        .unwrap_or_default();

    let kept: Sequence = base_rules
        .into_iter()
        .filter(|item| match item {
            Value::String(rule) => !delete.iter().any(|deleted| deleted == rule),
            _ => true,
        })
        .collect();

    let mut merged = Sequence::new();
    merged.extend(prepend);
    merged.extend(append);
    merged.extend(kept);

    config.insert(Value::String("rules".into()), Value::Sequence(merged));
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use serde_yaml_ng::Value;

    #[test]
    #[allow(clippy::unwrap_used)]
    #[allow(clippy::expect_used)]
    fn test_delete_proxy_and_references() {
        let config_str = r#"
proxies:
- name: "proxy1"
  type: "ss"
- name: "proxy2"
  type: "vmess"
proxy-groups:
- name: "group1"
  type: "select"
  proxies:
    - "proxy1"
    - "proxy2"
- name: "group2"
  type: "select"
  proxies:
    - "proxy1"
"#;
        let mut config: Mapping = serde_yaml_ng::from_str(config_str).expect("Failed to parse test config YAML");

        let seq = SeqMap {
            prepend: Sequence::new(),
            append: Sequence::new(),
            delete: vec!["proxy1".to_string()],
        };

        config = use_seq(seq, config, "proxies");

        // Check if proxy1 is removed from proxies
        let proxies = config
            .get("proxies")
            .expect("proxies field should exist")
            .as_sequence()
            .expect("proxies should be a sequence");
        assert_eq!(proxies.len(), 1);
        assert_eq!(
            proxies[0]
                .as_mapping()
                .expect("proxy should be a mapping")
                .get("name")
                .expect("proxy should have name")
                .as_str()
                .expect("name should be string"),
            "proxy2"
        );

        // Check if proxy1 is removed from all groups
        let groups = config
            .get("proxy-groups")
            .expect("proxy-groups field should exist")
            .as_sequence()
            .expect("proxy-groups should be a sequence");
        let group1_proxies = groups[0]
            .as_mapping()
            .expect("group should be a mapping")
            .get("proxies")
            .expect("group should have proxies")
            .as_sequence()
            .expect("group proxies should be a sequence");
        let group2_proxies = groups[1]
            .as_mapping()
            .expect("group should be a mapping")
            .get("proxies")
            .expect("group should have proxies")
            .as_sequence()
            .expect("group proxies should be a sequence");

        assert_eq!(group1_proxies.len(), 1);
        assert_eq!(
            group1_proxies[0].as_str().expect("proxy name should be string"),
            "proxy2"
        );
        assert_eq!(group2_proxies.len(), 0);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    #[allow(clippy::expect_used)]
    fn test_add_new_proxies_to_first_selector_group() {
        let config_str = r#"
proxies:
- name: "proxy1"
  type: "ss"
proxy-groups:
- name: "group1"
  type: "select"
  proxies:
    - "proxy1"
- name: "group2"
  type: "select"
  proxies:
    - "proxy1"
"#;
        let mut config: Mapping = serde_yaml_ng::from_str(config_str).expect("Failed to parse test config YAML");

        let prepend: Sequence = serde_yaml_ng::from_str(
            r#"
- name: "proxy3"
  type: "ss"
"#,
        )
        .expect("Failed to parse prepend proxies");

        let append: Sequence = serde_yaml_ng::from_str(
            r#"
- name: "proxy4"
  type: "vmess"
"#,
        )
        .expect("Failed to parse append proxies");

        let seq = SeqMap {
            prepend,
            append,
            delete: vec![],
        };

        config = use_seq(seq, config, "proxies");

        let groups = config
            .get("proxy-groups")
            .expect("proxy-groups field should exist")
            .as_sequence()
            .expect("proxy-groups should be a sequence");
        let group1_proxies = groups[0]
            .as_mapping()
            .expect("group should be a mapping")
            .get("proxies")
            .expect("group should have proxies")
            .as_sequence()
            .expect("group proxies should be a sequence");
        let names: Vec<&str> = group1_proxies.iter().filter_map(Value::as_str).collect();
        assert_eq!(names, vec!["proxy3", "proxy4", "proxy1"]);

        let group2_proxies = groups[1]
            .as_mapping()
            .expect("group should be a mapping")
            .get("proxies")
            .expect("group should have proxies")
            .as_sequence()
            .expect("group proxies should be a sequence");
        let names: Vec<&str> = group2_proxies.iter().filter_map(Value::as_str).collect();
        assert_eq!(names, vec!["proxy1"]);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    #[allow(clippy::expect_used)]
    fn test_preserve_non_sequence_proxy_groups() {
        let config_str = r#"
proxies:
- name: "proxy1"
  type: "ss"
proxy-groups: "invalid"
"#;
        let mut config: Mapping = serde_yaml_ng::from_str(config_str).expect("Failed to parse test config YAML");

        let seq = SeqMap {
            prepend: Sequence::new(),
            append: Sequence::new(),
            delete: vec!["proxy1".to_string()],
        };

        config = use_seq(seq, config, "proxies");

        assert_eq!(config.get("proxy-groups").and_then(Value::as_str), Some("invalid"));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    #[allow(clippy::expect_used)]
    fn test_use_rule_seq_merges_with_default_rules() {
        let config_str = r#"
rules:
  - "DOMAIN,base.com,节点选择"
  - "MATCH,节点选择"
"#;
        let config: Mapping = serde_yaml_ng::from_str(config_str).expect("parse rules config");
        let seq = SeqMap {
            prepend: vec![Value::String("DOMAIN,pre.com,节点选择".into())],
            append: vec![Value::String("DOMAIN,app.com,节点选择".into())],
            delete: vec!["DOMAIN,base.com,节点选择".into()],
        };

        let config = use_rule_seq(seq, config);
        let rules = config
            .get("rules")
            .and_then(Value::as_sequence)
            .expect("rules should be a sequence");
        let values: Vec<&str> = rules.iter().filter_map(Value::as_str).collect();

        assert_eq!(
            values,
            vec!["DOMAIN,pre.com,节点选择", "DOMAIN,app.com,节点选择", "MATCH,节点选择",]
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    #[allow(clippy::expect_used)]
    fn test_use_rule_seq_appends_when_no_match_rule() {
        let config_str = r#"
rules:
  - "DOMAIN,base.com,节点选择"
"#;
        let config: Mapping = serde_yaml_ng::from_str(config_str).expect("parse rules config");
        let seq = SeqMap {
            prepend: vec![Value::String("DOMAIN,pre.com,节点选择".into())],
            append: vec![Value::String("DOMAIN,app.com,节点选择".into())],
            delete: Vec::new(),
        };

        let config = use_rule_seq(seq, config);
        let rules = config
            .get("rules")
            .and_then(Value::as_sequence)
            .expect("rules should be a sequence");
        let values: Vec<&str> = rules.iter().filter_map(Value::as_str).collect();

        assert_eq!(
            values,
            vec![
                "DOMAIN,pre.com,节点选择",
                "DOMAIN,app.com,节点选择",
                "DOMAIN,base.com,节点选择",
            ]
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    #[allow(clippy::expect_used)]
    fn test_edit_existing_group_via_delete_and_append() {
        // 编辑已有代理组的保存机制：把原名加入 delete，把新定义加入 append。
        // 验证最终该组只出现一次，且节点列表为新版本。
        let config_str = r#"
proxies:
- {name: A, type: ss, server: 1.1.1.1, port: 443, cipher: aes-128-gcm, password: x}
- {name: B, type: ss, server: 2.2.2.2, port: 443, cipher: aes-128-gcm, password: x}
proxy-groups:
- name: 自选
  type: select
  proxies: [A]
"#;
        let mut config: Mapping = serde_yaml_ng::from_str(config_str).expect("valid yaml");

        let edited: Value = serde_yaml_ng::from_str("name: 自选\ntype: select\nproxies: [A, B]\n").expect("valid yaml");
        let seq = SeqMap {
            prepend: Sequence::new(),
            append: Sequence::from_iter([edited]),
            delete: vec!["自选".to_string()],
        };
        config = use_seq(seq, config, "proxy-groups");

        let groups = config["proxy-groups"].as_sequence().unwrap();
        let matches = groups
            .iter()
            .filter_map(Value::as_mapping)
            .filter(|g| g.get("name").and_then(Value::as_str) == Some("自选"))
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1, "编辑后同名组只应存在一个");
        let proxies = matches[0]["proxies"].as_sequence().unwrap();
        let names = proxies.iter().filter_map(Value::as_str).collect::<Vec<_>>();
        assert_eq!(names, ["A", "B"]);
    }
}
