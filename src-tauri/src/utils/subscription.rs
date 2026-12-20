use crate::config::IRuleTemplateExtraRule;
use anyhow::{Context as _, Result, bail};
use base64::{Engine as _, engine::general_purpose};
use regex::Regex;
use serde_json::{Map, Value, json};
use serde_yaml_ng::{Mapping, Sequence, Value as YamlValue};
use std::collections::{HashMap, HashSet};
use tauri::Url;

type JsonMap = Map<String, Value>;

pub fn normalize_remote_profile_data(data: &str) -> Result<String> {
    normalize_remote_profile_data_with_template(data, None, None)
}

pub fn normalize_remote_profile_data_with_template(
    data: &str,
    template: Option<&str>,
    extra_rules: Option<&[IRuleTemplateExtraRule]>,
) -> Result<String> {
    let data = data.trim_start_matches('\u{feff}').trim();
    if let Ok(mut yaml) = serde_yaml_ng::from_str::<Mapping>(data)
        && is_clash_yaml_mapping(&yaml)
    {
        ensure_default_rule_template_with_template(&mut yaml, template, extra_rules);
        return serde_yaml_ng::to_string(&yaml).context("failed to serialize normalized Clash/Mihomo YAML");
    }

    let proxies = parse_subscription_proxies(data)?;
    if proxies.is_empty() {
        bail!("profile data is neither Clash/Mihomo YAML nor supported node subscription");
    }

    build_clash_yaml_with_template(proxies, template, extra_rules)
}

fn is_clash_yaml_mapping(yaml: &Mapping) -> bool {
    yaml.contains_key("proxies") || yaml.contains_key("proxy-providers")
}

/// 清理 HTML/JS 跳转地址里的转义，如 `https:\/\/example.com` -> `https://example.com`
fn unescape_redirect_target(raw: &str) -> String {
    raw.trim()
        .replace("\\/", "/")
        .replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("&amp;", "&")
}

/// 从 `key` 之后取一个单引号或双引号包裹的字符串
fn quoted_value_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(&key.to_ascii_lowercase()) {
        let mut rest = text[from + pos + key.len()..].trim_start();
        if let Some(stripped) = rest.strip_prefix('(') {
            rest = stripped.trim_start();
        }
        if let Some(stripped) = rest.strip_prefix('=') {
            rest = stripped.trim_start();
        }
        if let Some(value) = quoted_string(rest) {
            return Some(value);
        }
        from += pos + key.len();
    }
    None
}

fn quoted_string(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let quote = *bytes.first()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut escaped = false;
    for (index, byte) in bytes.iter().enumerate().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        if *byte == b'\\' {
            escaped = true;
            continue;
        }
        if *byte == quote {
            return Some(&text[1..index]);
        }
    }
    None
}

/// 从 HTML 页面中识别「软跳转」地址。
///
/// 有些站点（如 Meta 的 link shim）返回 `200 OK` + HTML，靠 JS / meta refresh 跳转，
/// HTTP 客户端若只跟随 3xx 会把这段 HTML 当成订阅内容。识别以下形式：
/// - `document.location.replace("...")` / `window.location.replace('...')`
/// - `document.location.href = "..."` / `window.location = "..."`
/// - `<meta http-equiv="refresh" content="0;URL=...">`
pub fn extract_html_soft_redirect(data: &str) -> Option<String> {
    for key in [
        "document.location.replace",
        "window.location.replace",
        "location.replace",
        "document.location.href",
        "window.location.href",
        "location.href",
        "document.location.assign",
        "window.location.assign",
        "document.location",
        "window.location",
    ] {
        if let Some(value) = quoted_value_after(data, key) {
            let value = unescape_redirect_target(value);
            if !value.is_empty() {
                return Some(value);
            }
        }
    }

    // meta refresh: content="0;URL=https://..."
    let lower = data.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find("http-equiv") {
        let absolute = from + pos;
        let tag_start = data[..absolute].rfind('<').unwrap_or(0);
        let tag_end = data[absolute..]
            .find('>')
            .map(|offset| absolute + offset + 1)
            .unwrap_or(data.len());
        let tag = &data[tag_start..tag_end];
        if tag.to_ascii_lowercase().contains("refresh")
            && let Some(content) = quoted_value_after(tag, "content")
        {
            let content_lower = content.to_ascii_lowercase();
            if let Some(url_pos) = content_lower.find("url=") {
                let target = unescape_redirect_target(&content[url_pos + 4..]);
                if !target.is_empty() {
                    return Some(target);
                }
            }
        }
        from = absolute + 1;
    }

    None
}

/// 解析 `Refresh` 响应头里的目标地址，如 `1;URL=https://example.com`
pub fn extract_refresh_header_redirect(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    let pos = lower.find("url=")?;
    let target = unescape_redirect_target(&value[pos + 4..]);
    if target.is_empty() { None } else { Some(target) }
}

/// 将软跳转目标解析为绝对 http/https URL（相对地址基于当前 URL），拒绝其他 scheme
pub fn resolve_soft_redirect(target: &str, base: &str) -> Result<String> {
    let base_url = Url::parse(base).context("invalid redirect base url")?;
    let joined = base_url.join(target).context("invalid redirect target url")?;
    match joined.scheme() {
        "http" | "https" => Ok(joined.to_string()),
        scheme => bail!("unsupported redirect scheme: {scheme}"),
    }
}

pub const DEFAULT_RULE_GROUP_NAME: &str = "节点选择";
pub const DEFAULT_RULE_TEMPLATE_PLACEHOLDER_PROXIES: &str = "__ALL_PROXIES__";
pub const DEFAULT_RULE_TEMPLATE_PLACEHOLDER_PROXY_PROVIDERS: &str = "__ALL_PROXY_PROVIDERS__";
const BUILTIN_LOYALSOLDIER_RULESET_BASE_PATH: &str = "./ruleset/builtin/loyalsoldier";
const LOYALSOLDIER_RULESET_BASE_URL: &str = "https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release";
const BUILTIN_RULE_SET_RULES: &[&str] = &[
    "RULE-SET,Reject,全球拦截",
    "RULE-SET,Direct,全球直连",
    "RULE-SET,Proxy,节点选择",
];
const PRIVATE_DIRECT_RULES: &[&str] = &[
    "GEOSITE,private,全球直连",
    "DOMAIN-SUFFIX,local,全球直连",
    "DOMAIN-SUFFIX,lan,全球直连",
    "IP-CIDR,0.0.0.0/8,全球直连,no-resolve",
    "IP-CIDR,10.0.0.0/8,全球直连,no-resolve",
    "IP-CIDR,100.64.0.0/10,全球直连,no-resolve",
    "IP-CIDR,127.0.0.0/8,全球直连,no-resolve",
    "IP-CIDR,169.254.0.0/16,全球直连,no-resolve",
    "IP-CIDR,172.16.0.0/12,全球直连,no-resolve",
    "IP-CIDR,192.168.0.0/16,全球直连,no-resolve",
    "IP-CIDR,224.0.0.0/4,全球直连,no-resolve",
    "IP-CIDR6,::1/128,全球直连,no-resolve",
    "IP-CIDR6,fc00::/7,全球直连,no-resolve",
    "IP-CIDR6,fe80::/10,全球直连,no-resolve",
];

pub const DEFAULT_RULE_TEMPLATE: &str = r"dns:
  enable: true
  listen: :53
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  fake-ip-filter-mode: blacklist
  prefer-h3: false
  respect-rules: false
  use-hosts: false
  use-system-hosts: false
  fake-ip-filter:
  - '*.lan'
  - '*.local'
  - '*.arpa'
  - time.*.com
  - ntp.*.com
  - time.*.com
  - +.market.xiaomi.com
  - localhost.ptlogin2.qq.com
  - '*.msftncsi.com'
  - www.msftconnecttest.com
  default-nameserver:
  - system
  - 223.6.6.6
  - 8.8.8.8
  - 2400:3200::1
  - 2001:4860:4860::8888
  nameserver:
  - 8.8.8.8
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  fallback: []
  nameserver-policy: {}
  proxy-server-nameserver:
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  - tls://223.5.5.5
  direct-nameserver: []
  direct-nameserver-follow-policy: false
  fallback-filter:
    geoip: true
    geoip-code: CN
    ipcidr:
    - 240.0.0.0/4
    - 0.0.0.0/32
    domain:
    - +.google.com
    - +.facebook.com
    - +.youtube.com

proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
rules:
  - MATCH,节点选择
";

pub const UNIVERSAL_RECOMMENDED_RULE_TEMPLATE: &str = r"dns:
  enable: true
  listen: :53
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  fake-ip-filter-mode: blacklist
  prefer-h3: false
  respect-rules: false
  use-hosts: false
  use-system-hosts: false
  fake-ip-filter:
  - '*.lan'
  - '*.local'
  - '*.arpa'
  - time.*.com
  - ntp.*.com
  - time.*.com
  - +.market.xiaomi.com
  - localhost.ptlogin2.qq.com
  - '*.msftncsi.com'
  - www.msftconnecttest.com
  default-nameserver:
  - system
  - 223.6.6.6
  - 8.8.8.8
  - 2400:3200::1
  - 2001:4860:4860::8888
  nameserver:
  - 8.8.8.8
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  fallback: []
  nameserver-policy: {}
  proxy-server-nameserver:
  - https://doh.pub/dns-query
  - https://dns.alidns.com/dns-query
  - tls://223.5.5.5
  direct-nameserver: []
  direct-nameserver-follow-policy: false
  fallback-filter:
    geoip: true
    geoip-code: CN
    ipcidr:
    - 240.0.0.0/4
    - 0.0.0.0/32
    domain:
    - +.google.com
    - +.facebook.com
    - +.youtube.com

proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - 自动选择
      - 故障转移
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
  - name: 自动选择
    type: url-test
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    tolerance: 50
    timeout: 5000
    lazy: false
  - name: 故障转移
    type: fallback
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
    url: https://www.gstatic.com/generate_204
    interval: 300
    timeout: 5000
    lazy: false
  - name: 全球直连
    type: select
    proxies:
      - DIRECT
  - name: 全球拦截
    type: select
    proxies:
      - REJECT
rule-providers:
  Reject:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt
    path: ./ruleset/builtin/loyalsoldier/reject.yaml
    interval: 86400
  Direct:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/direct.txt
    path: ./ruleset/builtin/loyalsoldier/direct.yaml
    interval: 86400
  Proxy:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/proxy.txt
    path: ./ruleset/builtin/loyalsoldier/proxy.yaml
    interval: 86400
rules:
  - GEOSITE,private,全球直连
  - DOMAIN-SUFFIX,local,全球直连
  - DOMAIN-SUFFIX,lan,全球直连
  - IP-CIDR,0.0.0.0/8,全球直连,no-resolve
  - IP-CIDR,10.0.0.0/8,全球直连,no-resolve
  - IP-CIDR,100.64.0.0/10,全球直连,no-resolve
  - IP-CIDR,127.0.0.0/8,全球直连,no-resolve
  - IP-CIDR,169.254.0.0/16,全球直连,no-resolve
  - IP-CIDR,172.16.0.0/12,全球直连,no-resolve
  - IP-CIDR,192.168.0.0/16,全球直连,no-resolve
  - IP-CIDR,224.0.0.0/4,全球直连,no-resolve
  - IP-CIDR6,::1/128,全球直连,no-resolve
  - IP-CIDR6,fc00::/7,全球直连,no-resolve
  - IP-CIDR6,fe80::/10,全球直连,no-resolve
  - RULE-SET,Reject,全球拦截
  - GEOSITE,category-ads-all,全球拦截
  - RULE-SET,Direct,全球直连
  - GEOSITE,apple,节点选择
  - GEOSITE,microsoft,节点选择
  - GEOSITE,google,节点选择
  - GEOSITE,telegram,节点选择
  - GEOSITE,geolocation-!cn,节点选择
  - GEOSITE,cn,全球直连
  - GEOIP,CN,全球直连,no-resolve
  - RULE-SET,Proxy,节点选择
  - MATCH,节点选择
";

/// Ensure a profile without rules still has a minimal, deterministic rule
/// template:
///
/// - one manual `select` group named `节点选择` when nodes/providers exist;
/// - one fallback rule `MATCH,节点选择`;
/// - or `MATCH,DIRECT` when the profile has no outbound source at all.
///
/// This is used for remote/local profiles that only provide nodes and no rules,
/// so system proxy, TUN, port listeners and other entries all get a valid rule
/// path instead of direct node binding.
pub fn ensure_default_rule_template(config: &mut Mapping) {
    ensure_default_rule_template_with_template(config, None, None);
}

pub fn ensure_default_rule_template_with_template(
    config: &mut Mapping,
    template: Option<&str>,
    extra_rules: Option<&[IRuleTemplateExtraRule]>,
) {
    let has_rules = config
        .get("rules")
        .and_then(YamlValue::as_sequence)
        .is_some_and(|rules| !rules.is_empty());
    if has_rules {
        // 兼容旧版剪贴板导入：这类配置被写死成「节点选择」单组 + 单条
        // `MATCH,节点选择`，本质上仍是纯节点配置。识别后清掉占位组/规则，
        // 让它跟纯节点配置一样套用完整默认规则模板。
        if is_placeholder_single_group_profile(config) {
            config.remove(YamlValue::String("rules".into()));
            config.remove(YamlValue::String("proxy-groups".into()));
        } else {
            return;
        }
    }

    if !has_outbound_source(config) {
        apply_builtin_default_rule_template(config);
        ensure_builtin_dns(config);
        return;
    }

    let template = template
        .map(str::trim)
        .filter(|template| !template.is_empty())
        .unwrap_or(UNIVERSAL_RECOMMENDED_RULE_TEMPLATE);

    if apply_default_rule_template(config, template, extra_rules).is_err() {
        apply_builtin_default_rule_template(config);
    }

    // DNS 兜底：老用户配置里保存的 default_rule_template 快照可能不含 dns，
    // 自定义模板也可能没有 dns。套用模板后统一补齐，这样无规则订阅始终
    // 有一份完整 DNS 配置。订阅自带 dns / 模板自定义 dns 时 or_insert 不覆盖；
    // DNS 覆写开关打开时仍由 apply_dns_settings 强制覆盖。
    ensure_builtin_dns(config);
}

/// 若配置尚无 dns 段，从内置推荐模板解析出 dns 段补入。
fn ensure_builtin_dns(config: &mut Mapping) {
    if config.contains_key("dns") {
        return;
    }
    if let Ok(template) = serde_yaml_ng::from_str::<Mapping>(UNIVERSAL_RECOMMENDED_RULE_TEMPLATE)
        && let Some(dns) = template.get("dns").cloned()
    {
        config.insert(YamlValue::String("dns".into()), dns);
    }
}

fn apply_builtin_default_rule_template(config: &mut Mapping) {
    let target = ensure_default_select_group(config).unwrap_or_else(|| "DIRECT".into());
    let mut rules = Sequence::new();
    rules.push(YamlValue::String(format!("MATCH,{target}")));
    config.insert(YamlValue::String("rules".into()), YamlValue::Sequence(rules));
}

fn apply_default_rule_template(
    config: &mut Mapping,
    template: &str,
    extra_rules: Option<&[IRuleTemplateExtraRule]>,
) -> Result<()> {
    let mut template = serde_yaml_ng::from_str::<Mapping>(template).context("default rule template is invalid yaml")?;
    normalize_default_rule_template_mapping(&mut template);
    apply_extra_rules_to_default_rule_template(&mut template, extra_rules);
    expand_default_rule_template(config, &mut template);
    merge_default_rule_template(config, template);
    Ok(())
}

fn normalize_default_rule_template_mapping(template: &mut Mapping) {
    if let Some(groups) = template.get_mut("proxy-groups").and_then(YamlValue::as_sequence_mut) {
        for group in groups {
            let Some(group) = group.as_mapping_mut() else {
                continue;
            };
            let is_default_proxy_group = group.get("name").and_then(YamlValue::as_str) == Some(DEFAULT_RULE_GROUP_NAME);
            if !is_default_proxy_group {
                continue;
            }

            if let Some(proxies) = group.get_mut("proxies").and_then(YamlValue::as_sequence_mut) {
                proxies.retain(|proxy| proxy.as_str() != Some("DIRECT"));
            }
        }
    }

    let should_ensure_builtin_rule_sets = should_ensure_builtin_rule_sets(template);
    if should_ensure_builtin_rule_sets {
        ensure_builtin_loyalsoldier_rule_providers(template);
    }

    if let Some(providers) = template.get_mut("rule-providers").and_then(YamlValue::as_mapping_mut) {
        for (name, provider) in providers.iter_mut() {
            let Some(provider) = provider.as_mapping_mut() else {
                continue;
            };
            let provider_name = name.as_str().unwrap_or_default();
            let url = provider
                .get("url")
                .and_then(YamlValue::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let path = provider
                .get("path")
                .and_then(YamlValue::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let format = provider
                .get("format")
                .and_then(YamlValue::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();

            if let Some(builtin_name) = builtin_loyalsoldier_rule_provider_name(provider_name, &url, &path) {
                provider.insert(YamlValue::String("type".into()), YamlValue::String("http".into()));
                provider.insert(YamlValue::String("format".into()), YamlValue::String("yaml".into()));
                provider.insert(
                    YamlValue::String("url".into()),
                    YamlValue::String(format!("{LOYALSOLDIER_RULESET_BASE_URL}/{builtin_name}.txt")),
                );
                provider.insert(
                    YamlValue::String("path".into()),
                    YamlValue::String(format!("{BUILTIN_LOYALSOLDIER_RULESET_BASE_PATH}/{builtin_name}.yaml")),
                );
                provider.insert(YamlValue::String("interval".into()), YamlValue::Number(86400.into()));
                continue;
            }

            if format == "text" && url.contains("loyalsoldier/clash-rules") {
                provider.insert(YamlValue::String("format".into()), YamlValue::String("yaml".into()));
            }
        }
    }

    let template_snapshot = template.clone();
    if let Some(rules) = template.get_mut("rules").and_then(YamlValue::as_sequence_mut) {
        prepend_missing_private_direct_rules(&template_snapshot, rules);
        if should_ensure_builtin_rule_sets {
            insert_missing_builtin_rule_set_rules(rules);
        }

        for rule in rules {
            let Some(rule_text) = rule.as_str() else {
                continue;
            };
            let parts = rule_text
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>();
            if parts
                .first()
                .is_some_and(|rule_type| rule_type.eq_ignore_ascii_case("GEOIP"))
                && parts.len() == 3
            {
                *rule = YamlValue::String(format!("{rule_text},no-resolve"));
            }
        }
    }
}

fn should_ensure_builtin_rule_sets(template: &Mapping) -> bool {
    let proxy_group_names = collect_template_proxy_group_names(template);
    if !["节点选择", "全球直连", "全球拦截"]
        .iter()
        .all(|name| proxy_group_names.contains(*name))
    {
        return false;
    }

    let normalized_rules = template
        .get("rules")
        .and_then(YamlValue::as_sequence)
        .map(|rules| {
            rules
                .iter()
                .filter_map(YamlValue::as_str)
                .map(normalize_rule_for_compare)
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();
    let has_universal_markers = normalized_rules.contains("GEOSITE,category-ads-all,全球拦截")
        && normalized_rules.contains("GEOSITE,geolocation-!cn,节点选择");

    let has_builtin_provider = template
        .get("rule-providers")
        .and_then(YamlValue::as_mapping)
        .is_some_and(|providers| {
            providers.iter().any(|(name, provider)| {
                let Some(provider) = provider.as_mapping() else {
                    return false;
                };
                let provider_name = name.as_str().unwrap_or_default();
                let url = provider
                    .get("url")
                    .and_then(YamlValue::as_str)
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let path = provider
                    .get("path")
                    .and_then(YamlValue::as_str)
                    .unwrap_or_default()
                    .to_ascii_lowercase();

                builtin_loyalsoldier_rule_provider_name(provider_name, &url, &path).is_some()
            })
        });

    has_universal_markers || has_builtin_provider
}

fn ensure_builtin_loyalsoldier_rule_providers(template: &mut Mapping) {
    let providers_key = YamlValue::String("rule-providers".into());
    if template
        .get(&providers_key)
        .is_none_or(|providers| providers.as_mapping().is_none())
    {
        template.insert(providers_key.clone(), YamlValue::Mapping(Mapping::new()));
    }

    let Some(providers) = template.get_mut(&providers_key).and_then(YamlValue::as_mapping_mut) else {
        return;
    };

    for (display_name, provider_name) in [("Reject", "reject"), ("Direct", "direct"), ("Proxy", "proxy")] {
        let provider_key = YamlValue::String(display_name.into());
        if providers
            .get(&provider_key)
            .is_some_and(|provider| provider.as_mapping().is_some())
        {
            continue;
        }

        providers.insert(
            provider_key,
            YamlValue::Mapping(create_builtin_loyalsoldier_rule_provider(provider_name)),
        );
    }
}

fn create_builtin_loyalsoldier_rule_provider(name: &str) -> Mapping {
    let mut provider = Mapping::new();
    provider.insert(YamlValue::String("type".into()), YamlValue::String("http".into()));
    provider.insert(YamlValue::String("behavior".into()), YamlValue::String("domain".into()));
    provider.insert(YamlValue::String("format".into()), YamlValue::String("yaml".into()));
    provider.insert(
        YamlValue::String("url".into()),
        YamlValue::String(format!("{LOYALSOLDIER_RULESET_BASE_URL}/{name}.txt")),
    );
    provider.insert(
        YamlValue::String("path".into()),
        YamlValue::String(format!("{BUILTIN_LOYALSOLDIER_RULESET_BASE_PATH}/{name}.yaml")),
    );
    provider.insert(YamlValue::String("interval".into()), YamlValue::Number(86400.into()));
    provider
}

fn builtin_loyalsoldier_rule_provider_name(provider_name: &str, url: &str, path: &str) -> Option<&'static str> {
    let is_loyalsoldier_provider =
        url.contains("loyalsoldier/clash-rules") || path.contains(BUILTIN_LOYALSOLDIER_RULESET_BASE_PATH);
    if !is_loyalsoldier_provider {
        return None;
    }

    let provider_name = provider_name.to_ascii_lowercase();
    ["reject", "direct", "proxy"].into_iter().find(|name| {
        provider_name == *name
            || url.ends_with(&format!("/{name}.txt"))
            || url.ends_with(&format!("/{name}.yaml"))
            || path.ends_with(&format!("/{name}.yaml"))
    })
}

fn find_rule_index(rules: &Sequence, comparing_rules: &[&str]) -> Option<usize> {
    let comparing_rules = comparing_rules
        .iter()
        .map(|rule| normalize_rule_for_compare(rule))
        .collect::<HashSet<_>>();
    rules.iter().position(|rule| {
        rule.as_str()
            .is_some_and(|rule| comparing_rules.contains(&normalize_rule_for_compare(rule)))
    })
}

fn insert_missing_rule_before_anchor(rules: &mut Sequence, rule: &str, anchor_rules: &[&str]) -> bool {
    let existing_rules = rules
        .iter()
        .filter_map(YamlValue::as_str)
        .map(normalize_rule_for_compare)
        .collect::<HashSet<_>>();
    if existing_rules.contains(&normalize_rule_for_compare(rule)) {
        return false;
    }

    let anchor_index = find_rule_index(rules, anchor_rules);
    let match_index = rules.iter().position(is_match_rule);
    let insert_index = anchor_index.or(match_index).unwrap_or(rules.len());
    rules.insert(insert_index, YamlValue::String(rule.to_owned()));
    true
}

fn insert_missing_builtin_rule_set_rules(rules: &mut Sequence) {
    // 只有模板仍保留广告拦截意图（category-ads-all）时才补 Reject 规则集。
    // 用户把两条广告规则都删掉时视为主动关闭广告拦截，不再强行补回。
    let has_adblock_marker = rules
        .iter()
        .filter_map(YamlValue::as_str)
        .any(|rule| normalize_rule_for_compare(rule) == "GEOSITE,category-ads-all,全球拦截");
    if has_adblock_marker {
        insert_missing_rule_before_anchor(rules, BUILTIN_RULE_SET_RULES[0], &["GEOSITE,category-ads-all,全球拦截"]);
    }
    insert_missing_rule_before_anchor(
        rules,
        BUILTIN_RULE_SET_RULES[1],
        &[
            "GEOSITE,apple,节点选择",
            "GEOSITE,microsoft,节点选择",
            "GEOSITE,google,节点选择",
            "GEOSITE,telegram,节点选择",
            "GEOSITE,geolocation-!cn,节点选择",
        ],
    );
    insert_missing_rule_before_anchor(rules, BUILTIN_RULE_SET_RULES[2], &[]);
}

fn normalize_rule_for_compare(rule: &str) -> String {
    rule.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

fn prepend_missing_private_direct_rules(template: &Mapping, rules: &mut Sequence) {
    if !collect_template_proxy_group_names(template).contains("全球直连") {
        return;
    }

    let existing_rules = rules
        .iter()
        .filter_map(YamlValue::as_str)
        .map(normalize_rule_for_compare)
        .collect::<HashSet<_>>();
    let missing_rules = PRIVATE_DIRECT_RULES
        .iter()
        .filter(|rule| !existing_rules.contains(&normalize_rule_for_compare(rule)))
        .map(|rule| YamlValue::String((*rule).to_owned()))
        .collect::<Vec<_>>();

    if missing_rules.is_empty() {
        return;
    }

    let mut next_rules = Sequence::new();
    next_rules.extend(missing_rules);
    next_rules.extend(std::mem::take(rules));
    *rules = next_rules;
}

fn expand_default_rule_template(config: &Mapping, template: &mut Mapping) {
    let proxy_names = collect_yaml_named_sequence(config, "proxies");
    let provider_names = collect_yaml_mapping_keys(config, "proxy-providers");

    if let Some(groups) = template.get_mut("proxy-groups").and_then(YamlValue::as_sequence_mut) {
        for group in groups {
            let Some(group) = group.as_mapping_mut() else {
                continue;
            };
            expand_template_string_sequence(
                group,
                "proxies",
                DEFAULT_RULE_TEMPLATE_PLACEHOLDER_PROXIES,
                &proxy_names,
            );
            expand_template_string_sequence(
                group,
                "use",
                DEFAULT_RULE_TEMPLATE_PLACEHOLDER_PROXY_PROVIDERS,
                &provider_names,
            );
        }
    }
}

fn collect_template_proxy_group_names(template: &Mapping) -> HashSet<String> {
    template
        .get("proxy-groups")
        .and_then(YamlValue::as_sequence)
        .map(|groups| {
            groups
                .iter()
                .filter_map(|group| {
                    group
                        .as_mapping()
                        .and_then(|group| group.get("name"))
                        .and_then(YamlValue::as_str)
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn is_common_extra_rule_target(target: &str) -> bool {
    matches!(target, "节点选择" | "全球直连" | "全球拦截")
}

fn extra_rule_target_index(rule_type: &str) -> Option<usize> {
    let rule_type = rule_type.trim().to_ascii_uppercase();
    match rule_type.as_str() {
        "MATCH" => Some(1),
        "IP-CIDR" | "IP-CIDR6" | "IP-ASN" | "GEOIP" | "GEOSITE" | "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD"
        | "DOMAIN-REGEX" | "PROCESS-NAME" | "PROCESS-PATH" | "PROCESS-PATH-REGEX" | "SRC-IP-CIDR" | "DST-PORT"
        | "SRC-PORT" | "IN-PORT" | "IN-TYPE" | "IN-NAME" | "NETWORK" | "UID" | "GID" | "RULE-SET" | "SCRIPT"
        | "AND" | "OR" | "NOT" => Some(2),
        _ => None,
    }
}

fn extra_rule_target(rule: &str) -> Option<&str> {
    let parts = rule
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let rule_type = parts.first()?;
    let target_index = extra_rule_target_index(rule_type)?;
    parts.get(target_index).copied().filter(|target| !target.is_empty())
}

fn is_match_rule(rule: &YamlValue) -> bool {
    rule.as_str()
        .and_then(|rule| rule.split(',').next())
        .is_some_and(|rule_type| rule_type.trim().eq_ignore_ascii_case("MATCH"))
}

fn apply_extra_rules_to_default_rule_template(template: &mut Mapping, extra_rules: Option<&[IRuleTemplateExtraRule]>) {
    let Some(extra_rules) = extra_rules.filter(|rules| !rules.is_empty()) else {
        return;
    };

    let proxy_group_names = collect_template_proxy_group_names(template);
    if proxy_group_names.is_empty() {
        return;
    }

    let rules_key = YamlValue::String("rules".into());
    let mut rules = template
        .remove(&rules_key)
        .and_then(|rules| rules.as_sequence().cloned())
        .unwrap_or_default();

    let mut seen_rules = rules
        .iter()
        .filter_map(YamlValue::as_str)
        .map(|rule| rule.trim().to_owned())
        .filter(|rule| !rule.is_empty())
        .collect::<HashSet<_>>();

    let mut inserting_rules = Sequence::new();
    for item in extra_rules {
        if item.enabled == Some(false) {
            continue;
        }

        let Some(rule) = item.rule.as_deref().map(str::trim).filter(|rule| !rule.is_empty()) else {
            continue;
        };

        let Some(target) = extra_rule_target(rule) else {
            continue;
        };

        if !is_common_extra_rule_target(target) || !proxy_group_names.contains(target) {
            continue;
        }

        if seen_rules.insert(rule.to_owned()) {
            inserting_rules.push(YamlValue::String(rule.into()));
        }
    }

    if !inserting_rules.is_empty() {
        // 用户补充规则优先级高于默认模板：插到模板规则最前面（MATCH 仍留在末尾）。
        // 之后 rules 增强层再把用户添加规则整体提到更前面，形成
        // 「用户添加规则 > 用户补充规则 > 默认模板」的顺序。
        for (offset, rule) in inserting_rules.into_iter().enumerate() {
            rules.insert(offset, rule);
        }
    }

    template.insert(rules_key, YamlValue::Sequence(rules));
}

fn expand_template_string_sequence(mapping: &mut Mapping, key: &str, placeholder: &str, values: &[String]) {
    let key = YamlValue::String(key.into());
    let Some(items) = mapping.get_mut(&key).and_then(YamlValue::as_sequence_mut) else {
        return;
    };

    let mut expanded = Sequence::new();
    for item in items.iter() {
        if item.as_str() == Some(placeholder) {
            for value in values {
                expanded.push(YamlValue::String(value.clone()));
            }
        } else {
            expanded.push(item.clone());
        }
    }

    expanded.retain(|item| item.as_str().is_none_or(|item| item != placeholder));
    if expanded.is_empty() {
        mapping.remove(&key);
    } else {
        mapping.insert(key, YamlValue::Sequence(expanded));
    }
}

fn merge_default_rule_template(config: &mut Mapping, template: Mapping) {
    for (key, value) in template {
        match key.as_str() {
            Some("proxy-groups") => merge_default_template_proxy_groups(config, value),
            Some("rules") => {
                config.insert(key, value);
            }
            _ => {
                config.entry(key).or_insert(value);
            }
        }
    }
}

fn merge_default_template_proxy_groups(config: &mut Mapping, value: YamlValue) {
    let Some(source_groups) = value.as_sequence() else {
        return;
    };

    let target_value = config
        .entry(YamlValue::String("proxy-groups".into()))
        .or_insert_with(|| YamlValue::Sequence(Sequence::new()));
    let Some(target_groups) = target_value.as_sequence_mut() else {
        return;
    };

    let mut existing = target_groups
        .iter()
        .filter_map(|group| {
            group
                .as_mapping()
                .and_then(|group| group.get("name"))
                .and_then(YamlValue::as_str)
                .map(str::to_owned)
        })
        .collect::<HashSet<_>>();

    for group in source_groups {
        let name = group
            .as_mapping()
            .and_then(|group| group.get("name"))
            .and_then(YamlValue::as_str);
        if let Some(name) = name
            && !existing.insert(name.to_owned())
        {
            continue;
        }
        target_groups.push(group.clone());
    }
}

fn ensure_default_select_group(config: &mut Mapping) -> Option<String> {
    if has_proxy_group(config, DEFAULT_RULE_GROUP_NAME) {
        return Some(DEFAULT_RULE_GROUP_NAME.into());
    }

    if let Some(name) = first_proxy_group_name(config) {
        return Some(name);
    }

    let proxy_names = collect_yaml_named_sequence(config, "proxies");
    let provider_names = collect_yaml_mapping_keys(config, "proxy-providers");

    if proxy_names.is_empty() && provider_names.is_empty() {
        return None;
    }

    let groups = config
        .entry(YamlValue::String("proxy-groups".into()))
        .or_insert_with(|| YamlValue::Sequence(Sequence::new()));
    let groups = groups.as_sequence_mut()?;

    let mut group = Mapping::new();
    group.insert(
        YamlValue::String("name".into()),
        YamlValue::String(DEFAULT_RULE_GROUP_NAME.into()),
    );
    group.insert(YamlValue::String("type".into()), YamlValue::String("select".into()));

    if !proxy_names.is_empty() {
        let mut proxies = Sequence::new();
        for name in proxy_names {
            proxies.push(YamlValue::String(name));
        }
        group.insert(YamlValue::String("proxies".into()), YamlValue::Sequence(proxies));
    }

    if !provider_names.is_empty() {
        let mut providers = Sequence::new();
        for name in provider_names {
            providers.push(YamlValue::String(name));
        }
        group.insert(YamlValue::String("use".into()), YamlValue::Sequence(providers));
    }

    groups.push(YamlValue::Mapping(group));
    Some(DEFAULT_RULE_GROUP_NAME.into())
}

fn has_outbound_source(config: &Mapping) -> bool {
    !collect_yaml_named_sequence(config, "proxies").is_empty()
        || !collect_yaml_mapping_keys(config, "proxy-providers").is_empty()
        || first_proxy_group_name(config).is_some()
}

/// 识别旧版剪贴板导入生成的极简配置：
/// 仅有 `节点选择` 一个 select 代理组，且 rules 只有一条 `MATCH,节点选择`。
/// 这类配置本质上是纯节点配置，应交给默认规则模板生成完整规则与代理组。
pub(crate) fn is_placeholder_single_group_profile(config: &Mapping) -> bool {
    let rules_ok = config
        .get("rules")
        .and_then(YamlValue::as_sequence)
        .is_some_and(|rules| {
            rules.len() == 1
                && rules
                    .first()
                    .and_then(YamlValue::as_str)
                    .is_some_and(|rule| rule.trim() == "MATCH,节点选择")
        });
    if !rules_ok {
        return false;
    }

    let groups = config
        .get("proxy-groups")
        .and_then(YamlValue::as_sequence)
        .filter(|groups| groups.len() == 1);
    let Some(groups) = groups else {
        return false;
    };

    groups.first().and_then(YamlValue::as_mapping).is_some_and(|group| {
        group.get("name").and_then(YamlValue::as_str) == Some(DEFAULT_RULE_GROUP_NAME)
            && group.get("type").and_then(YamlValue::as_str) == Some("select")
    })
}

fn first_proxy_group_name(config: &Mapping) -> Option<String> {
    config
        .get("proxy-groups")
        .and_then(YamlValue::as_sequence)
        .and_then(|groups| {
            groups.iter().find_map(|group| {
                group
                    .as_mapping()
                    .and_then(|group| group.get("name"))
                    .and_then(YamlValue::as_str)
                    .map(str::to_owned)
                    .filter(|name| !name.is_empty())
            })
        })
}

fn has_proxy_group(config: &Mapping, name: &str) -> bool {
    config
        .get("proxy-groups")
        .and_then(YamlValue::as_sequence)
        .is_some_and(|groups| {
            groups.iter().any(|group| {
                group
                    .as_mapping()
                    .and_then(|group| group.get("name"))
                    .and_then(YamlValue::as_str)
                    == Some(name)
            })
        })
}

fn collect_yaml_named_sequence(config: &Mapping, key: &str) -> Vec<String> {
    config
        .get(key)
        .and_then(YamlValue::as_sequence)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    item.as_mapping()
                        .and_then(|mapping| mapping.get("name"))
                        .and_then(YamlValue::as_str)
                        .map(str::to_owned)
                })
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn collect_yaml_mapping_keys(config: &Mapping, key: &str) -> Vec<String> {
    config
        .get(key)
        .and_then(YamlValue::as_mapping)
        .map(|mapping| {
            mapping
                .keys()
                .filter_map(YamlValue::as_str)
                .map(str::to_owned)
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn build_clash_yaml_with_template(
    proxies: Vec<JsonMap>,
    template: Option<&str>,
    extra_rules: Option<&[IRuleTemplateExtraRule]>,
) -> Result<String> {
    let profile = json!({
        "proxies": proxies,
        "proxy-groups": [],
        "rules": []
    });

    let mut profile = serde_yaml_ng::to_value(profile)
        .context("failed to convert subscription to yaml")?
        .as_mapping()
        .cloned()
        .unwrap_or_default();
    ensure_default_rule_template_with_template(&mut profile, template, extra_rules);

    serde_yaml_ng::to_string(&profile).context("failed to serialize converted subscription")
}

fn parse_subscription_proxies(data: &str) -> Result<Vec<JsonMap>> {
    let mut proxies = Vec::new();
    let mut names = HashSet::new();
    let mut fingerprints = HashSet::new();

    for content in collect_decoded_contents(data) {
        for proxy in parse_sing_box_json(&content)
            .into_iter()
            .chain(parse_xray_json(&content))
            .chain(parse_uri_content(&content)?)
        {
            let fingerprint = proxy_fingerprint(&proxy);
            if !fingerprints.insert(fingerprint) {
                continue;
            }

            let name = proxy
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Proxy")
                .trim()
                .to_owned();
            let unique_name = unique_name(&name, &mut names);

            let mut proxy = proxy;
            proxy.insert("name".into(), Value::String(unique_name));
            proxies.push(proxy);
        }
    }

    Ok(proxies)
}

fn collect_decoded_contents(data: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut queue = vec![data.trim().to_owned()];

    let mut index = 0;
    while index < queue.len() {
        let content = queue[index].trim().to_owned();
        index += 1;
        if content.is_empty() || !seen.insert(content.clone()) {
            continue;
        }

        if let Some(decoded) = decode_base64_text(&content) {
            let decoded = decoded.trim().to_owned();
            if !decoded.is_empty() && decoded != content && !seen.contains(&decoded) {
                queue.push(decoded);
            }
        }

        result.push(content);
    }

    result
}

fn decode_base64_text(input: &str) -> Option<String> {
    let normalized = input
        .split_whitespace()
        .collect::<String>()
        .replace('-', "+")
        .replace('_', "/");
    if normalized.is_empty() {
        return None;
    }

    let pad_len = normalized.len() % 4;
    let padded = if pad_len == 0 {
        normalized
    } else {
        format!("{}{}", normalized, "=".repeat(4 - pad_len))
    };

    let bytes = general_purpose::STANDARD.decode(padded.as_bytes()).ok()?;
    if bytes
        .iter()
        .any(|byte| *byte < 0x20 && !matches!(*byte, b'\n' | b'\r' | b'\t'))
    {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn parse_uri_content(content: &str) -> Result<Vec<JsonMap>> {
    let mut candidates = Vec::new();

    for line in content.lines() {
        let line = line.trim();
        if !line.is_empty() {
            candidates.push(line.to_owned());
        }
    }

    let re = Regex::new(
        r"(?i)\b(?:ss|ssr|vmess|vless|trojan|anytls|hysteria2|hy2|hysteria|hy|tuic|wireguard|wg|http|https|socks5|socks)://\S+",
    )?;
    for matched in re.find_iter(content) {
        candidates.push(matched.as_str().trim().to_owned());
    }

    let mut proxies = Vec::new();
    let mut seen = HashSet::new();
    for candidate in candidates {
        if !seen.insert(candidate.clone()) {
            continue;
        }
        if let Some(proxy) = parse_proxy_uri(&candidate) {
            proxies.push(proxy);
        }
    }

    Ok(proxies)
}

fn parse_proxy_uri(uri: &str) -> Option<JsonMap> {
    let scheme = uri.split_once("://")?.0.to_ascii_lowercase();
    match scheme.as_str() {
        "ss" => parse_ss_uri(uri),
        "vmess" => parse_vmess_uri(uri),
        "vless" => parse_vless_uri(uri),
        "trojan" => parse_trojan_uri(uri),
        "anytls" => parse_anytls_uri(uri),
        "hysteria" | "hy" => parse_hysteria_uri(uri),
        "hysteria2" | "hy2" => parse_hysteria2_uri(uri),
        "tuic" => parse_tuic_uri(uri),
        "wireguard" | "wg" => parse_wireguard_uri(uri),
        "http" | "https" => parse_http_uri(uri),
        "socks" | "socks5" => parse_socks_uri(uri),
        _ => None,
    }
}

fn parse_sing_box_json(content: &str) -> Vec<JsonMap> {
    let Ok(value) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };

    let outbounds = value
        .as_array()
        .cloned()
        .or_else(|| value.get("outbounds").and_then(Value::as_array).cloned())
        .unwrap_or_default();

    outbounds
        .iter()
        .filter_map(|outbound| outbound.as_object())
        .filter_map(sing_box_outbound_to_proxy)
        .collect()
}

fn parse_xray_json(content: &str) -> Vec<JsonMap> {
    let Ok(value) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    value
        .get("outbounds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .filter_map(xray_outbound_to_proxy)
        .collect()
}

fn xray_outbound_to_proxy(outbound: &JsonMap) -> Option<JsonMap> {
    let protocol = get_str(outbound, &["protocol"])?.to_ascii_lowercase();
    let stream = outbound.get("streamSettings").and_then(Value::as_object);
    let settings = outbound.get("settings").and_then(Value::as_object)?;
    let vnext = settings.get("vnext").and_then(Value::as_array)?.first()?.as_object()?;
    let users = vnext.get("users").and_then(Value::as_array)?.first()?.as_object()?;
    let server = get_str(vnext, &["address"])?;
    let port = get_u16(vnext, &["port"])?;
    let name = get_str(outbound, &["tag"]).unwrap_or_else(|| format!("{protocol} {server}:{port}"));

    let mut proxy = match protocol.as_str() {
        "vless" => {
            let mut proxy = base_proxy("vless", name, server, port);
            insert_string(&mut proxy, "uuid", get_str(users, &["id"]));
            insert_string(&mut proxy, "flow", get_str(users, &["flow"]));
            proxy
        }
        "vmess" => {
            let mut proxy = base_proxy("vmess", name, server, port);
            insert_string(&mut proxy, "uuid", get_str(users, &["id"]));
            insert_number(&mut proxy, "alterId", get_u64(users, &["alterId"]).or(Some(0)));
            insert_string(
                &mut proxy,
                "cipher",
                get_str(users, &["security"]).or(Some("auto".into())),
            );
            proxy
        }
        "trojan" => {
            let mut proxy = base_proxy("trojan", name, server, port);
            insert_string(&mut proxy, "password", get_str(users, &["password"]));
            proxy
        }
        _ => return None,
    };

    let security = stream
        .and_then(|settings| get_str(settings, &["security"]))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let network = stream
        .and_then(|settings| get_str(settings, &["network"]))
        .unwrap_or_else(|| "tcp".into())
        .to_ascii_lowercase();
    let reality = stream.and_then(|s| s.get("realitySettings")).and_then(Value::as_object);
    let tls = stream.and_then(|s| s.get("tlsSettings")).and_then(Value::as_object);

    if security == "tls" || security == "reality" {
        insert_bool(&mut proxy, "tls", Some(true));
        let tls_source = if security == "reality" { reality } else { tls };
        if let Some(tls_source) = tls_source {
            insert_string(
                &mut proxy,
                "servername",
                get_str(tls_source, &["serverName", "server-name"]),
            );
            insert_string(&mut proxy, "client-fingerprint", get_str(tls_source, &["fingerprint"]));
            insert_string_array(&mut proxy, "alpn", get_string_array(tls_source, &["alpn"]));
        }
    }

    if security == "reality"
        && let Some(reality) = reality
    {
        let public_key = get_str(reality, &["publicKey", "public-key"]);
        let short_id_present = reality.contains_key("shortId") || reality.contains_key("short-id");
        let short_id = get_str(reality, &["shortId", "short-id"]);
        let mut opts = JsonMap::new();
        insert_string(&mut opts, "public-key", public_key);
        insert_string(&mut opts, "short-id", short_id.clone());
        if short_id_present && short_id.is_none() {
            opts.insert("short-id".into(), Value::String("".to_owned()));
        }
        // Modern Xray Reality clients advertise X25519MLKEM768 by default for
        // supported uTLS fingerprints. Mihomo defaults this off; preserve the
        // effective Xray client behavior with the explicit Mihomo option.
        insert_bool(&mut opts, "support-x25519mlkem768", Some(true));
        proxy.insert("reality-opts".into(), Value::Object(opts));
        // mldsa65Verify is deliberately not mapped: Mihomo has no equivalent
        // ML-DSA certificate-extension verification option.
    }

    let mihomo_network = if network == "raw" { "tcp" } else { network.as_str() };
    if matches!(mihomo_network, "tcp" | "ws" | "grpc" | "http" | "h2") {
        insert_string(&mut proxy, "network", Some(mihomo_network.into()));
        match mihomo_network {
            "ws" => {
                let settings = stream.and_then(|s| s.get("wsSettings")).and_then(Value::as_object);
                if let Some(settings) = settings {
                    let mut opts = JsonMap::new();
                    insert_string(&mut opts, "path", get_str(settings, &["path"]));
                    if let Some(hosts) = settings.get("headers").and_then(Value::as_object)
                        && let Some(host) = get_str(hosts, &["Host", "host"])
                    {
                        opts.insert("headers".into(), json!({"Host": host}));
                    }
                    if !opts.is_empty() {
                        proxy.insert("ws-opts".into(), Value::Object(opts));
                    }
                }
            }
            "grpc" => {
                let settings = stream.and_then(|s| s.get("grpcSettings")).and_then(Value::as_object);
                if let Some(service) = settings.and_then(|m| get_str(m, &["serviceName", "service-name"])) {
                    proxy.insert("grpc-opts".into(), json!({"grpc-service-name": service}));
                }
            }
            "http" | "h2" => {
                let settings = stream.and_then(|s| s.get("httpSettings")).and_then(Value::as_object);
                if let Some(settings) = settings {
                    let path = get_str(settings, &["path"]);
                    let hosts = get_string_array(settings, &["host"]);
                    if mihomo_network == "h2" {
                        let mut opts = JsonMap::new();
                        insert_string(&mut opts, "path", path);
                        insert_string(&mut opts, "host", hosts.and_then(|v| v.into_iter().next()));
                        if !opts.is_empty() {
                            proxy.insert("h2-opts".into(), Value::Object(opts));
                        }
                    } else {
                        let mut opts = JsonMap::new();
                        if let Some(path) = path {
                            opts.insert("path".into(), json!([path]));
                        }
                        if let Some(hosts) = hosts {
                            opts.insert("headers".into(), json!({"Host": hosts}));
                        }
                        if !opts.is_empty() {
                            proxy.insert("http-opts".into(), Value::Object(opts));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Some(proxy)
}

fn sing_box_outbound_to_proxy(outbound: &JsonMap) -> Option<JsonMap> {
    let outbound_type = get_str(outbound, &["type"])?.to_ascii_lowercase();
    let server = get_str(outbound, &["server"]);
    let port = get_u16(outbound, &["server_port", "serverPort", "port"]);
    let name = get_str(outbound, &["tag", "name"]).unwrap_or_else(|| {
        format!(
            "{} {}:{}",
            outbound_type,
            server.clone().unwrap_or_default(),
            port.unwrap_or_default()
        )
    });

    let mut proxy = match outbound_type.as_str() {
        "shadowsocks" | "ss" => {
            let mut proxy = base_proxy("ss", name, server?, port?);
            insert_string(&mut proxy, "cipher", get_str(outbound, &["method"]));
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            proxy
        }
        "vmess" => {
            let mut proxy = base_proxy("vmess", name, server?, port?);
            insert_string(&mut proxy, "uuid", get_str(outbound, &["uuid"]));
            insert_number(
                &mut proxy,
                "alterId",
                get_u64(outbound, &["alter_id", "alterId"]).or(Some(0)),
            );
            insert_string(
                &mut proxy,
                "cipher",
                get_str(outbound, &["security"]).or_else(|| Some("auto".into())),
            );
            apply_sing_box_tls(&mut proxy, outbound, "servername");
            apply_sing_box_transport(&mut proxy, outbound);
            proxy
        }
        "vless" => {
            let mut proxy = base_proxy("vless", name, server?, port?);
            insert_string(&mut proxy, "uuid", get_str(outbound, &["uuid"]));
            insert_string(&mut proxy, "flow", get_str(outbound, &["flow"]));
            apply_sing_box_tls(&mut proxy, outbound, "servername");
            apply_sing_box_transport(&mut proxy, outbound);
            proxy
        }
        "trojan" => {
            let mut proxy = base_proxy("trojan", name, server?, port?);
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            apply_sing_box_transport(&mut proxy, outbound);
            proxy
        }
        "hysteria" => {
            let mut proxy = base_proxy("hysteria", name, server?, port?);
            insert_string(&mut proxy, "auth", get_str(outbound, &["auth"]));
            insert_string(
                &mut proxy,
                "auth-str",
                get_str(outbound, &["auth_str", "authStr", "password"]),
            );
            insert_string(&mut proxy, "obfs", get_str(outbound, &["obfs"]));
            insert_string(&mut proxy, "up", get_str(outbound, &["up", "up_mbps", "upMbps"]));
            insert_string(
                &mut proxy,
                "down",
                get_str(outbound, &["down", "down_mbps", "downMbps"]),
            );
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            proxy
        }
        "hysteria2" | "hy2" => {
            let mut proxy = base_proxy("hysteria2", name, server?, port?);
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            let obfs = outbound.get("obfs").and_then(Value::as_object);
            insert_string(
                &mut proxy,
                "obfs",
                obfs.and_then(|o| get_str(o, &["type"]))
                    .or_else(|| get_str(outbound, &["obfs"])),
            );
            insert_string(
                &mut proxy,
                "obfs-password",
                obfs.and_then(|o| get_str(o, &["password"]))
                    .or_else(|| get_str(outbound, &["obfs_password", "obfs-password"])),
            );
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            proxy
        }
        "tuic" => {
            let mut proxy = base_proxy("tuic", name, server?, port?);
            insert_string(&mut proxy, "uuid", get_str(outbound, &["uuid"]));
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            insert_string(&mut proxy, "token", get_str(outbound, &["token"]));
            insert_string(
                &mut proxy,
                "congestion-controller",
                get_str(
                    outbound,
                    &["congestion_control", "congestionController", "congestion-controller"],
                ),
            );
            insert_string(
                &mut proxy,
                "udp-relay-mode",
                get_str(outbound, &["udp_relay_mode", "udpRelayMode", "udp-relay-mode"]),
            );
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            proxy
        }
        "anytls" => {
            let mut proxy = base_proxy("anytls", name, server?, port?);
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            proxy
        }
        "http" => {
            let mut proxy = base_proxy("http", name, server?, port?);
            insert_string(&mut proxy, "username", get_str(outbound, &["username"]));
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            proxy
        }
        "socks" | "socks5" => {
            let mut proxy = base_proxy("socks5", name, server?, port?);
            insert_string(&mut proxy, "username", get_str(outbound, &["username"]));
            insert_string(&mut proxy, "password", get_str(outbound, &["password"]));
            insert_bool(&mut proxy, "udp", get_bool(outbound, &["udp"]));
            apply_sing_box_tls(&mut proxy, outbound, "sni");
            proxy
        }
        "wireguard" => {
            let mut proxy = base_proxy("wireguard", name, server?, port?);
            insert_string(
                &mut proxy,
                "private-key",
                get_str(outbound, &["private_key", "privateKey"]),
            );
            insert_string(
                &mut proxy,
                "public-key",
                get_str(
                    outbound,
                    &["peer_public_key", "peerPublicKey", "public_key", "public-key"],
                ),
            );
            insert_string(
                &mut proxy,
                "pre-shared-key",
                get_str(outbound, &["pre_shared_key", "preSharedKey", "pre-shared-key"]),
            );
            insert_number(&mut proxy, "mtu", get_u64(outbound, &["mtu"]));
            insert_bool(&mut proxy, "udp", Some(true));
            if let Some(addresses) = get_string_array(outbound, &["local_address", "localAddress", "address"]) {
                for address in addresses {
                    let ip = address.split('/').next().unwrap_or_default();
                    if is_ipv4(ip) {
                        insert_string(&mut proxy, "ip", Some(ip.into()));
                    } else if ip.contains(':') {
                        insert_string(&mut proxy, "ipv6", Some(ip.into()));
                    }
                }
            }
            proxy
        }
        _ => return None,
    };

    insert_string(
        &mut proxy,
        "dialer-proxy",
        get_str(outbound, &["detour", "dialer_proxy", "dialer-proxy"]),
    );
    Some(proxy)
}

fn parse_vmess_uri(uri: &str) -> Option<JsonMap> {
    let raw = uri.strip_prefix("vmess://")?;
    let decoded = decode_base64_text(raw)?;
    let params = serde_json::from_str::<Value>(&decoded).ok()?;
    let params = params.as_object()?;
    let server = get_str(params, &["add"])?;
    let port = get_u16(params, &["port"])?;
    let name = get_str(params, &["ps", "remarks", "remark"]).unwrap_or_else(|| format!("VMess {server}:{port}"));

    let mut proxy = base_proxy("vmess", name, server, port);
    insert_string(&mut proxy, "uuid", get_str(params, &["id"]));
    insert_number(&mut proxy, "alterId", get_u64(params, &["aid", "alterId"]).or(Some(0)));
    insert_string(
        &mut proxy,
        "cipher",
        get_str(params, &["scy"]).or_else(|| Some("auto".into())),
    );

    let tls = get_str(params, &["tls"]).unwrap_or_default();
    if matches!(tls.as_str(), "tls" | "true" | "1") {
        insert_bool(&mut proxy, "tls", Some(true));
    }
    insert_string(&mut proxy, "servername", get_str(params, &["sni"]));

    let network = get_str(params, &["net", "type"]);
    apply_uri_transport(
        &mut proxy,
        network.as_deref(),
        get_str(params, &["host"]),
        get_str(params, &["path"]),
    );
    Some(proxy)
}

fn parse_vless_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default()?;
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("VLESS {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("vless", name, server, port);
    insert_string(&mut proxy, "uuid", Some(percent_decode(parsed.username())));
    insert_string(&mut proxy, "flow", get_hash_str(&query, &["flow"]));
    let security = get_hash_str(&query, &["security"])
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !security.is_empty() && security != "none" {
        insert_bool(&mut proxy, "tls", Some(true));
    }
    if get_hash_bool(&query, &["tls"]) == Some(true) {
        insert_bool(&mut proxy, "tls", Some(true));
    }
    insert_string(
        &mut proxy,
        "servername",
        get_hash_str(&query, &["sni", "servername", "peer"]),
    );
    insert_string(
        &mut proxy,
        "client-fingerprint",
        get_hash_str(&query, &["fp", "client-fingerprint"]),
    );
    insert_bool(
        &mut proxy,
        "skip-cert-verify",
        get_hash_bool(&query, &["skip-cert-verify", "allow-insecure", "insecure"]),
    );
    apply_reality_opts(&mut proxy, &query);
    apply_uri_transport(
        &mut proxy,
        get_hash_str(&query, &["type", "net", "network"]).as_deref(),
        get_hash_str(&query, &["host", "obfs-param"]),
        get_hash_str(&query, &["path", "service-name"]),
    );
    Some(proxy)
}

fn parse_trojan_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("Trojan {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("trojan", name, server, port);
    insert_string(&mut proxy, "password", Some(percent_decode(parsed.username())));
    insert_string(&mut proxy, "sni", get_hash_str(&query, &["sni", "peer"]));
    insert_bool(
        &mut proxy,
        "skip-cert-verify",
        get_hash_bool(&query, &["skip-cert-verify", "allow-insecure", "insecure"]),
    );
    apply_uri_transport(
        &mut proxy,
        get_hash_str(&query, &["type", "network"]).as_deref(),
        get_hash_str(&query, &["host"]),
        get_hash_str(&query, &["path", "service-name"]),
    );
    Some(proxy)
}

fn parse_anytls_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("AnyTLS {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("anytls", name, server, port);
    let password = parsed
        .password()
        .map(percent_decode)
        .or_else(|| Some(percent_decode(parsed.username())))
        .filter(|s| !s.is_empty());
    insert_string(
        &mut proxy,
        "password",
        get_hash_str(&query, &["password", "auth"]).or(password),
    );
    insert_string(&mut proxy, "sni", get_hash_str(&query, &["sni", "servername", "peer"]));
    insert_bool(
        &mut proxy,
        "skip-cert-verify",
        get_hash_bool(&query, &["skip-cert-verify", "allow-insecure", "insecure"]),
    );
    insert_bool(&mut proxy, "udp", Some(get_hash_bool(&query, &["udp"]).unwrap_or(true)));
    Some(proxy)
}

fn parse_hysteria2_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("Hysteria2 {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("hysteria2", name, server, port);
    insert_string(&mut proxy, "password", Some(percent_decode(parsed.username())));
    insert_string(&mut proxy, "sni", get_hash_str(&query, &["sni", "peer"]));
    insert_string(&mut proxy, "obfs", get_hash_str(&query, &["obfs"]));
    insert_string(
        &mut proxy,
        "obfs-password",
        get_hash_str(&query, &["obfs-password", "obfs_password"]),
    );
    insert_bool(
        &mut proxy,
        "skip-cert-verify",
        get_hash_bool(&query, &["insecure", "skip-cert-verify", "allow-insecure"]),
    );
    Some(proxy)
}

fn parse_hysteria_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("Hysteria {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("hysteria", name, server, port);
    insert_string(&mut proxy, "auth-str", get_hash_str(&query, &["auth", "auth-str"]));
    insert_string(&mut proxy, "sni", get_hash_str(&query, &["sni", "peer"]));
    insert_string(&mut proxy, "obfs", get_hash_str(&query, &["obfs", "obfsParam"]));
    insert_string(&mut proxy, "up", get_hash_str(&query, &["upmbps", "up"]));
    insert_string(&mut proxy, "down", get_hash_str(&query, &["downmbps", "down"]));
    insert_bool(
        &mut proxy,
        "skip-cert-verify",
        get_hash_bool(&query, &["insecure", "skip-cert-verify", "allow-insecure"]),
    );
    Some(proxy)
}

fn parse_tuic_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("TUIC {server}:{port}"));
    let query = query_map(&parsed);
    let (uuid, password) = parsed.username().split_once(':')?;

    let mut proxy = base_proxy("tuic", name, server, port);
    insert_string(&mut proxy, "uuid", Some(percent_decode(uuid)));
    insert_string(&mut proxy, "password", Some(percent_decode(password)));
    insert_string(&mut proxy, "sni", get_hash_str(&query, &["sni"]));
    insert_bool(
        &mut proxy,
        "skip-cert-verify",
        get_hash_bool(&query, &["skip-cert-verify", "allow-insecure"]),
    );
    Some(proxy)
}

fn parse_wireguard_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("WireGuard {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("wireguard", name, server, port);
    insert_string(&mut proxy, "private-key", Some(percent_decode(parsed.username())));
    insert_string(
        &mut proxy,
        "public-key",
        get_hash_str(&query, &["publickey", "public-key"]),
    );
    insert_string(&mut proxy, "pre-shared-key", get_hash_str(&query, &["pre-shared-key"]));
    insert_bool(&mut proxy, "udp", Some(get_hash_bool(&query, &["udp"]).unwrap_or(true)));
    Some(proxy)
}

fn parse_http_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("HTTP {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("http", name, server, port);
    if !parsed.username().is_empty() {
        insert_string(&mut proxy, "username", Some(percent_decode(parsed.username())));
    }
    if let Some(password) = parsed.password() {
        insert_string(&mut proxy, "password", Some(percent_decode(password)));
    }
    insert_bool(
        &mut proxy,
        "tls",
        Some(parsed.scheme() == "https").or_else(|| get_hash_bool(&query, &["tls"])),
    );
    Some(proxy)
}

fn parse_socks_uri(uri: &str) -> Option<JsonMap> {
    let parsed = Url::parse(uri).ok()?;
    let server = parsed.host_str()?.to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let name = decoded_fragment(&parsed).unwrap_or_else(|| format!("SOCKS5 {server}:{port}"));
    let query = query_map(&parsed);

    let mut proxy = base_proxy("socks5", name, server, port);
    if !parsed.username().is_empty() {
        insert_string(&mut proxy, "username", Some(percent_decode(parsed.username())));
    }
    if let Some(password) = parsed.password() {
        insert_string(&mut proxy, "password", Some(percent_decode(password)));
    }
    insert_bool(&mut proxy, "udp", get_hash_bool(&query, &["udp"]));
    Some(proxy)
}

fn parse_ss_uri(uri: &str) -> Option<JsonMap> {
    let after_scheme = uri.strip_prefix("ss://")?;
    let (without_fragment, fragment) = after_scheme.split_once('#').unwrap_or((after_scheme, ""));
    let (main_raw, _) = without_fragment.split_once('?').unwrap_or((without_fragment, ""));
    let main = if main_raw.contains('@') {
        main_raw.to_owned()
    } else {
        decode_base64_text(main_raw)?
    };
    let at = main.rfind('@')?;
    let user_info = normalize_ss_user_info(&main[..at])?;
    let server_port = main[at + 1..].split('/').next()?;
    let port_idx = server_port.rfind(':')?;
    let server = server_port[..port_idx].to_owned();
    let port = server_port[port_idx + 1..].parse::<u16>().ok()?;
    let (cipher, password) = user_info.split_once(':')?;
    let cipher = normalize_ss_cipher(cipher)?;
    let name = percent_decode(fragment);
    let name = if name.is_empty() {
        format!("SS {server}:{port}")
    } else {
        name
    };

    let mut proxy = base_proxy("ss", name, server, port);
    insert_string(&mut proxy, "cipher", Some(cipher));
    insert_string(&mut proxy, "password", Some(percent_decode(password)));
    Some(proxy)
}

fn normalize_ss_user_info(raw: &str) -> Option<String> {
    let mut current = decode_base64_text(raw).unwrap_or_else(|| raw.to_owned());

    // Some public V2Ray subscriptions contain malformed nested SS userinfo like:
    // ss://base64("ss://base64(method:password)")@server:port#name
    // Unwrap it before splitting cipher/password; otherwise the cipher becomes
    // "ss" and mihomo rejects the generated config.
    for _ in 0..3 {
        let trimmed = current.trim();
        if !trimmed.to_ascii_lowercase().starts_with("ss://") {
            break;
        }

        let after_scheme = &trimmed[5..];
        let (without_fragment, _) = after_scheme.split_once('#').unwrap_or((after_scheme, ""));
        let (without_query, _) = without_fragment.split_once('?').unwrap_or((without_fragment, ""));
        let nested_user_info = without_query
            .split_once('@')
            .map_or(without_query, |(user_info, _)| user_info);
        let decoded = decode_base64_text(nested_user_info).unwrap_or_else(|| nested_user_info.to_owned());
        if decoded == current {
            break;
        }
        current = decoded;
    }

    current.contains(':').then_some(current)
}

fn normalize_ss_cipher(cipher: &str) -> Option<String> {
    let cipher = percent_decode(cipher).trim().to_ascii_lowercase();
    let cipher = match cipher.as_str() {
        "chacha20-poly1305" => "chacha20-ietf-poly1305",
        value => value,
    };

    matches!(
        cipher,
        "dummy"
            | "aes-128-gcm"
            | "aes-192-gcm"
            | "aes-256-gcm"
            | "lea-128-gcm"
            | "lea-192-gcm"
            | "lea-256-gcm"
            | "aes-128-gcm-siv"
            | "aes-256-gcm-siv"
            | "2022-blake3-aes-128-gcm"
            | "2022-blake3-aes-256-gcm"
            | "aes-128-cfb"
            | "aes-192-cfb"
            | "aes-256-cfb"
            | "aes-128-ctr"
            | "aes-192-ctr"
            | "aes-256-ctr"
            | "chacha20"
            | "chacha20-ietf"
            | "chacha20-ietf-poly1305"
            | "2022-blake3-chacha20-poly1305"
            | "rabbit128-poly1305"
            | "xchacha20-ietf-poly1305"
            | "xchacha20"
            | "aegis-128l"
            | "aegis-256"
            | "aez-384"
            | "deoxys-ii-256-128"
            | "rc4-md5"
    )
    .then_some(cipher.to_owned())
}

fn base_proxy(proxy_type: &str, name: String, server: String, port: u16) -> JsonMap {
    let mut proxy = JsonMap::new();
    proxy.insert("type".into(), Value::String(proxy_type.into()));
    proxy.insert("name".into(), Value::String(name));
    proxy.insert("server".into(), Value::String(server));
    proxy.insert("port".into(), Value::Number(port.into()));
    proxy
}

fn apply_sing_box_tls(proxy: &mut JsonMap, outbound: &JsonMap, server_name_key: &str) {
    let Some(tls) = outbound.get("tls").and_then(Value::as_object) else {
        return;
    };

    if get_bool(tls, &["enabled"]) == Some(true)
        && matches!(
            proxy.get("type").and_then(Value::as_str),
            Some("vmess" | "vless" | "http" | "socks5")
        )
    {
        insert_bool(proxy, "tls", Some(true));
    }
    insert_string(
        proxy,
        server_name_key,
        get_str(tls, &["server_name", "serverName", "sni"]),
    );
    insert_bool(
        proxy,
        "skip-cert-verify",
        get_bool(tls, &["insecure", "allow_insecure", "allowInsecure"]),
    );
    insert_string_array(proxy, "alpn", get_string_array(tls, &["alpn"]));

    if let Some(utls) = tls.get("utls").and_then(Value::as_object) {
        insert_string(proxy, "client-fingerprint", get_str(utls, &["fingerprint"]));
    }

    if let Some(reality) = tls.get("reality").and_then(Value::as_object)
        && get_bool(reality, &["enabled"]) != Some(false)
    {
        let public_key = get_str(reality, &["public_key", "publicKey", "public-key"]);
        let short_id = get_str(reality, &["short_id", "shortId", "short-id"]);
        let has_public_key = ["public_key", "publicKey", "public-key"]
            .iter()
            .any(|key| reality.contains_key(*key));
        let has_short_id = ["short_id", "shortId", "short-id"]
            .iter()
            .any(|key| reality.contains_key(*key));
        if has_public_key || has_short_id {
            insert_bool(proxy, "tls", Some(true));
            let mut opts = JsonMap::new();
            let empty_short_id = has_short_id && short_id.is_none();
            insert_string(&mut opts, "public-key", public_key);
            insert_string(&mut opts, "short-id", short_id);
            // Empty short_id is meaningful: Xray/sing-box configs use "" to
            // indicate that the client sends no short ID. Preserve the explicit
            // empty value instead of silently dropping the field.
            if empty_short_id {
                opts.insert("short-id".into(), Value::String("".to_owned()));
            }
            insert_bool(
                &mut opts,
                "support-x25519mlkem768",
                get_bool(reality, &["support_x25519mlkem768", "support-x25519mlkem768"]),
            );
            proxy.insert("reality-opts".into(), Value::Object(opts));
        }
    }
}

fn apply_sing_box_transport(proxy: &mut JsonMap, outbound: &JsonMap) {
    let Some(transport) = outbound.get("transport").and_then(Value::as_object) else {
        return;
    };
    let transport_type = get_str(transport, &["type"])
        .unwrap_or_else(|| "tcp".into())
        .to_ascii_lowercase();
    if transport_type == "tcp" {
        insert_string(proxy, "network", Some("tcp".into()));
        return;
    }

    let path = get_str(transport, &["path"]);
    let headers = transport.get("headers").and_then(Value::as_object);
    match transport_type.as_str() {
        "ws" | "websocket" => {
            insert_string(proxy, "network", Some("ws".into()));
            let mut opts = JsonMap::new();
            insert_string(&mut opts, "path", path);
            if let Some(headers) = headers {
                opts.insert("headers".into(), normalize_headers_for_ws(headers));
            }
            proxy.insert("ws-opts".into(), Value::Object(opts));
        }
        "grpc" => {
            insert_string(proxy, "network", Some("grpc".into()));
            if let Some(service_name) = get_str(transport, &["service_name", "serviceName", "grpc_service_name"]) {
                proxy.insert("grpc-opts".into(), json!({ "grpc-service-name": service_name }));
            }
        }
        "httpupgrade" | "http_upgrade" => {
            insert_string(proxy, "network", Some("ws".into()));
            let mut opts = JsonMap::new();
            insert_bool(&mut opts, "v2ray-http-upgrade", Some(true));
            insert_bool(&mut opts, "v2ray-http-upgrade-fast-open", Some(true));
            insert_string(&mut opts, "path", path);
            if let Some(headers) = headers {
                opts.insert("headers".into(), normalize_headers_for_ws(headers));
            }
            proxy.insert("ws-opts".into(), Value::Object(opts));
        }
        "http" | "h2" => {
            insert_string(
                proxy,
                "network",
                Some(if transport_type == "h2" { "h2" } else { "http" }.into()),
            );
            let mut opts = JsonMap::new();
            if transport_type == "h2" {
                insert_string(&mut opts, "path", path);
                insert_string(&mut opts, "host", get_str(transport, &["host"]));
                if !opts.is_empty() {
                    proxy.insert("h2-opts".into(), Value::Object(opts));
                }
            } else {
                if let Some(path) = path {
                    opts.insert("path".into(), Value::Array(vec![Value::String(path)]));
                }
                if let Some(headers) = headers {
                    opts.insert("headers".into(), normalize_headers_for_http(headers));
                }
                if !opts.is_empty() {
                    proxy.insert("http-opts".into(), Value::Object(opts));
                }
            }
        }
        _ => {}
    }
}

fn apply_uri_transport(proxy: &mut JsonMap, network: Option<&str>, host: Option<String>, path: Option<String>) {
    let network = network
        .map(|s| if s == "websocket" { "ws" } else { s })
        .unwrap_or("tcp");
    if !matches!(network, "tcp" | "ws" | "grpc" | "http" | "h2" | "httpupgrade") {
        return;
    }
    let mihomo_network = if network == "httpupgrade" { "ws" } else { network };
    insert_string(proxy, "network", Some(mihomo_network.into()));

    match network {
        "ws" | "httpupgrade" => {
            let mut opts = JsonMap::new();
            insert_string(&mut opts, "path", path);
            if let Some(host) = host {
                opts.insert("headers".into(), json!({ "Host": host }));
            }
            if network == "httpupgrade" {
                insert_bool(&mut opts, "v2ray-http-upgrade", Some(true));
                insert_bool(&mut opts, "v2ray-http-upgrade-fast-open", Some(true));
            }
            if !opts.is_empty() {
                proxy.insert("ws-opts".into(), Value::Object(opts));
            }
        }
        "grpc" => {
            if let Some(service_name) = path {
                proxy.insert("grpc-opts".into(), json!({ "grpc-service-name": service_name }));
            }
        }
        _ => {}
    }
}

fn apply_reality_opts(proxy: &mut JsonMap, query: &HashMap<String, String>) {
    let public_key = get_hash_str(query, &["pbk", "public-key"]);
    let short_id = get_hash_str(query, &["sid", "short-id"]);
    let short_id_present = ["sid", "short-id"].iter().any(|key| query.contains_key(*key));
    let support_mlkem = get_hash_bool(query, &["support-x25519mlkem768"]);
    if public_key.is_some() || short_id_present || support_mlkem.is_some() {
        insert_bool(proxy, "tls", Some(true));
        let mut opts = JsonMap::new();
        let empty_short_id = short_id_present && short_id.is_none();
        insert_string(&mut opts, "public-key", public_key);
        insert_string(&mut opts, "short-id", short_id);
        // 显式空 sid 表示客户端不发送 short ID，需保留空字符串而非丢弃字段。
        if empty_short_id {
            opts.insert("short-id".into(), Value::String("".to_owned()));
        }
        insert_bool(&mut opts, "support-x25519mlkem768", support_mlkem);
        proxy.insert("reality-opts".into(), Value::Object(opts));
    }
}

fn query_map(parsed: &Url) -> HashMap<String, String> {
    parsed
        .query_pairs()
        .map(|(key, value)| (key.replace('_', "-").to_ascii_lowercase(), value.into_owned()))
        .collect()
}

fn decoded_fragment(parsed: &Url) -> Option<String> {
    parsed.fragment().map(percent_decode).filter(|s| !s.trim().is_empty())
}

fn get_hash_str(query: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .map(|key| key.replace('_', "-").to_ascii_lowercase())
        .find_map(|key| query.get(&key).cloned())
        .filter(|s| !s.trim().is_empty())
}

fn get_hash_bool(query: &HashMap<String, String>, keys: &[&str]) -> Option<bool> {
    get_hash_str(query, keys).and_then(|value| parse_bool(&value))
}

fn get_str(map: &JsonMap, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| map.get(*key)).and_then(|value| match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

fn get_u16(map: &JsonMap, keys: &[&str]) -> Option<u16> {
    get_u64(map, keys).and_then(|value| u16::try_from(value).ok())
}

fn get_u64(map: &JsonMap, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|key| {
        let value = map.get(*key)?;
        match value {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.parse::<u64>().ok(),
            _ => None,
        }
    })
}

fn get_bool(map: &JsonMap, keys: &[&str]) -> Option<bool> {
    keys.iter().find_map(|key| {
        let value = map.get(*key)?;
        match value {
            Value::Bool(b) => Some(*b),
            Value::Number(n) => Some(n.as_u64().unwrap_or_default() != 0),
            Value::String(s) => parse_bool(s),
            _ => None,
        }
    })
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

fn get_string_array(map: &JsonMap, keys: &[&str]) -> Option<Vec<String>> {
    keys.iter().find_map(|key| {
        let value = map.get(*key)?;
        match value {
            Value::Array(arr) => Some(
                arr.iter()
                    .filter_map(|item| item.as_str().map(str::to_owned).or_else(|| Some(item.to_string())))
                    .filter(|item| !item.trim().is_empty())
                    .collect::<Vec<_>>(),
            ),
            Value::String(s) => Some(
                s.split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        }
    })
}

fn insert_string(map: &mut JsonMap, key: &str, value: Option<String>) {
    if let Some(value) = value.filter(|s| !s.trim().is_empty()) {
        map.insert(key.into(), Value::String(value));
    }
}

fn insert_number(map: &mut JsonMap, key: &str, value: Option<u64>) {
    if let Some(value) = value {
        map.insert(key.into(), Value::Number(value.into()));
    }
}

fn insert_bool(map: &mut JsonMap, key: &str, value: Option<bool>) {
    if let Some(value) = value {
        map.insert(key.into(), Value::Bool(value));
    }
}

fn insert_string_array(map: &mut JsonMap, key: &str, value: Option<Vec<String>>) {
    if let Some(value) = value.filter(|arr| !arr.is_empty()) {
        map.insert(key.into(), Value::Array(value.into_iter().map(Value::String).collect()));
    }
}

fn normalize_headers_for_ws(headers: &JsonMap) -> Value {
    Value::Object(
        headers
            .iter()
            .filter_map(|(key, value)| {
                let value = match value {
                    Value::String(s) => s.clone(),
                    Value::Array(arr) => arr
                        .iter()
                        .find_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .unwrap_or_default(),
                    _ => value.to_string(),
                };
                (!value.is_empty()).then(|| (key.clone(), Value::String(value)))
            })
            .collect(),
    )
}

fn normalize_headers_for_http(headers: &JsonMap) -> Value {
    Value::Object(
        headers
            .iter()
            .map(|(key, value)| {
                let values = match value {
                    Value::Array(arr) => arr
                        .iter()
                        .map(|item| item.as_str().map(ToOwned::to_owned).unwrap_or_else(|| item.to_string()))
                        .collect::<Vec<_>>(),
                    Value::String(s) => vec![s.clone()],
                    _ => vec![value.to_string()],
                };
                (
                    key.clone(),
                    Value::Array(values.into_iter().map(Value::String).collect()),
                )
            })
            .collect(),
    )
}

fn percent_decode(value: &str) -> String {
    percent_encoding::percent_decode_str(value)
        .decode_utf8_lossy()
        .to_string()
}

fn unique_name(name: &str, used_names: &mut HashSet<String>) -> String {
    let base = if name.trim().is_empty() { "Proxy" } else { name.trim() };
    if used_names.insert(base.to_owned()) {
        return base.to_owned();
    }

    let mut index = 2;
    loop {
        let candidate = format!("{base} {index}");
        if used_names.insert(candidate.clone()) {
            return candidate;
        }
        index += 1;
    }
}

fn proxy_fingerprint(proxy: &JsonMap) -> String {
    ["type", "server", "port", "uuid", "password", "cipher", "name"]
        .iter()
        .map(|key| proxy.get(*key).map(Value::to_string).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("|")
}

fn is_ipv4(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 4 && parts.iter().all(|part| part.parse::<u8>().is_ok())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn extra_rules_are_placed_before_template_rules() -> Result<(), Box<dyn std::error::Error>> {
        // 用户补充规则优先级高于默认模板：必须排在模板规则之前，MATCH 仍在最后。
        let template_str = r"proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
rules:
  - GEOSITE,cn,全球直连
  - MATCH,节点选择
";
        let mut template = serde_yaml_ng::from_str::<Mapping>(template_str)?;
        let extra = vec![IRuleTemplateExtraRule {
            id: None,
            rule: Some("DOMAIN,extra.example,节点选择".into()),
            enabled: Some(true),
            source: None,
            created_at: None,
            updated_at: None,
        }];
        apply_extra_rules_to_default_rule_template(&mut template, Some(&extra));

        let rules = template
            .get("rules")
            .and_then(YamlValue::as_sequence)
            .ok_or("missing rules")?;
        let values: Vec<&str> = rules.iter().filter_map(YamlValue::as_str).collect();
        assert_eq!(
            values,
            vec!["DOMAIN,extra.example,节点选择", "GEOSITE,cn,全球直连", "MATCH,节点选择",]
        );
        Ok(())
    }

    #[test]
    fn builtin_templates_contain_dns_config() -> Result<(), Box<dyn std::error::Error>> {
        for template in [DEFAULT_RULE_TEMPLATE, UNIVERSAL_RECOMMENDED_RULE_TEMPLATE] {
            let parsed = serde_yaml_ng::from_str::<Mapping>(template)?;
            let dns = parsed
                .get("dns")
                .and_then(YamlValue::as_mapping)
                .ok_or("builtin template missing dns mapping")?;
            assert_eq!(dns.get("enhanced-mode").and_then(YamlValue::as_str), Some("fake-ip"));
            assert!(
                dns.get("nameserver")
                    .and_then(YamlValue::as_sequence)
                    .is_some_and(|v| !v.is_empty())
            );
        }
        Ok(())
    }

    #[test]
    fn pure_node_profile_gets_dns_with_default_template() -> Result<(), Box<dyn std::error::Error>> {
        let mut config = serde_yaml_ng::from_str::<Mapping>(
            r"proxies:
  - name: Node A
    type: socks5
    server: 127.0.0.1
    port: 1080
",
        )?;
        ensure_default_rule_template_with_template(&mut config, None, None);
        let dns = config
            .get("dns")
            .and_then(YamlValue::as_mapping)
            .ok_or("pure node profile should get dns from default template")?;
        assert_eq!(dns.get("enhanced-mode").and_then(YamlValue::as_str), Some("fake-ip"));
        Ok(())
    }

    #[test]
    fn placeholder_clipboard_profile_gets_dns_with_default_template() -> Result<(), Box<dyn std::error::Error>> {
        let mut config = serde_yaml_ng::from_str::<Mapping>(
            r"proxies:
  - name: Node A
    type: socks5
    server: 127.0.0.1
    port: 1080
proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - Node A
rules:
  - MATCH,节点选择
",
        )?;
        ensure_default_rule_template_with_template(&mut config, None, None);
        assert!(config.get("dns").and_then(YamlValue::as_mapping).is_some());
        let groups = config
            .get("proxy-groups")
            .and_then(YamlValue::as_sequence)
            .ok_or("missing proxy-groups")?;
        assert!(groups.len() >= 5, "placeholder profile should expand to 5 groups");
        Ok(())
    }

    #[test]
    fn stale_template_snapshot_still_gets_dns() -> Result<(), Box<dyn std::error::Error>> {
        // 模拟老用户保存的旧模板快照：有完整规则但没有 dns 段
        let stale_template = r"proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
rules:
  - MATCH,节点选择
";
        let mut config = serde_yaml_ng::from_str::<Mapping>(
            r"proxies:
  - name: Node A
    type: socks5
    server: 127.0.0.1
    port: 1080
",
        )?;
        ensure_default_rule_template_with_template(&mut config, Some(stale_template), None);
        let dns = config
            .get("dns")
            .and_then(YamlValue::as_mapping)
            .ok_or("stale template snapshot should still get dns fallback")?;
        assert_eq!(dns.get("enhanced-mode").and_then(YamlValue::as_str), Some("fake-ip"));
        Ok(())
    }

    #[test]
    fn normalizes_base64_v2ray_subscription() -> Result<(), Box<dyn std::error::Error>> {
        let vmess = general_purpose::STANDARD.encode(
            r#"{"v":"2","ps":"VMess Test","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","aid":"0","scy":"auto","net":"ws","type":"none","host":"example.com","path":"/ws","tls":"tls","sni":"example.com"}"#,
        );
        let raw = format!(
            "vmess://{}\nhysteria2://password@example.org:8443?sni=example.org#HY2%20Test",
            vmess
        );
        let encoded = general_purpose::STANDARD.encode(raw.as_bytes());

        let normalized = normalize_remote_profile_data(&encoded)?;

        assert!(normalized.contains("proxies:"));
        assert!(normalized.contains("proxy-groups:"));
        assert!(normalized.contains("VMess Test"));
        assert!(normalized.contains("HY2 Test"));
        Ok(())
    }

    #[test]
    fn normalizes_sing_box_json_subscription() -> Result<(), Box<dyn std::error::Error>> {
        let raw = r#"{
          "outbounds": [
            { "type": "selector", "tag": "auto", "outbounds": ["SS Test"] },
            {
              "type": "shadowsocks",
              "tag": "SS Test",
              "server": "example.com",
              "server_port": 8388,
              "method": "aes-128-gcm",
              "password": "secret"
            }
          ]
        }"#;

        let normalized = normalize_remote_profile_data(raw)?;

        assert!(normalized.contains("proxies:"));
        assert!(normalized.contains("proxy-groups:"));
        assert!(normalized.contains("SS Test"));
        assert!(normalized.contains("aes-128-gcm"));
        Ok(())
    }

    #[test]
    fn normalizes_xray_vless_reality_json_and_enables_mlkem_for_xray_fingerprint()
    -> Result<(), Box<dyn std::error::Error>> {
        let raw = r#"{
          "outbounds": [{
            "tag": "proxy",
            "protocol": "vless",
            "settings": { "vnext": [{
              "address": "node.example.com",
              "port": 443,
              "users": [{
                "id": "00000000-0000-0000-0000-000000000001",
                "encryption": "none",
                "flow": "xtls-rprx-vision"
              }]
            }]},
            "streamSettings": {
              "network": "raw",
              "security": "reality",
              "realitySettings": {
                "serverName": "galgamer.xyz",
                "fingerprint": "firefox",
                "publicKey": "reality-public-key",
                "shortId": "",
                "mldsa65Verify": ""
              }
            }
          }]
        }"#;
        let proxies = parse_xray_json(raw);
        assert_eq!(proxies.len(), 1);
        let proxy = &proxies[0];
        assert_eq!(proxy.get("type").and_then(Value::as_str), Some("vless"));
        assert_eq!(proxy.get("flow").and_then(Value::as_str), Some("xtls-rprx-vision"));
        assert_eq!(proxy.get("servername").and_then(Value::as_str), Some("galgamer.xyz"));
        assert_eq!(proxy.get("client-fingerprint").and_then(Value::as_str), Some("firefox"));
        assert_eq!(proxy.get("network").and_then(Value::as_str), Some("tcp"));
        let reality = proxy
            .get("reality-opts")
            .and_then(Value::as_object)
            .ok_or("missing Reality options")?;
        assert_eq!(
            reality.get("public-key").and_then(Value::as_str),
            Some("reality-public-key")
        );
        assert_eq!(reality.get("short-id").and_then(Value::as_str), Some(""));
        assert_eq!(
            reality.get("support-x25519mlkem768").and_then(Value::as_bool),
            Some(true)
        );
        assert!(reality.get("mldsa65-verify").is_none());

        let yaml = normalize_remote_profile_data(raw)?;
        assert!(yaml.contains("support-x25519mlkem768: true"));
        Ok(())
    }

    #[test]
    fn vless_reality_uri_fields_map_to_mihomo_without_losing_empty_short_id() -> Result<(), Box<dyn std::error::Error>>
    {
        let proxy = parse_vless_uri(
            "vless://00000000-0000-0000-0000-000000000001@node.example.com:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=galgamer.xyz&fp=firefox&pbk=reality-public-key&sid=&type=tcp#Singapore%202",
        )
        .ok_or("VLESS Reality URI should parse")?;
        assert_eq!(proxy.get("type").and_then(Value::as_str), Some("vless"));
        assert_eq!(
            proxy.get("uuid").and_then(Value::as_str),
            Some("00000000-0000-0000-0000-000000000001")
        );
        assert_eq!(proxy.get("flow").and_then(Value::as_str), Some("xtls-rprx-vision"));
        assert_eq!(proxy.get("tls").and_then(Value::as_bool), Some(true));
        assert_eq!(proxy.get("servername").and_then(Value::as_str), Some("galgamer.xyz"));
        assert_eq!(proxy.get("client-fingerprint").and_then(Value::as_str), Some("firefox"));
        assert_eq!(proxy.get("network").and_then(Value::as_str), Some("tcp"));
        let reality = proxy
            .get("reality-opts")
            .and_then(Value::as_object)
            .ok_or("URI REALITY options should be mapped")?;
        assert_eq!(
            reality.get("public-key").and_then(Value::as_str),
            Some("reality-public-key")
        );
        assert_eq!(reality.get("short-id").and_then(Value::as_str), Some(""));
        Ok(())
    }

    #[test]
    fn sing_box_vless_reality_fields_map_to_mihomo_without_losing_empty_short_id()
    -> Result<(), Box<dyn std::error::Error>> {
        let raw = r#"{
          "outbounds": [{
            "type": "vless",
            "tag": "Singapore 2",
            "server": "node.example.com",
            "server_port": 443,
            "uuid": "00000000-0000-0000-0000-000000000001",
            "flow": "xtls-rprx-vision",
            "tls": {
              "enabled": true,
              "server_name": "galgamer.xyz",
              "utls": { "enabled": true, "fingerprint": "firefox" },
                "reality": {
                "enabled": true,
                "public_key": "reality-public-key",
                "short_id": "",
                "support_x25519mlkem768": true
              }
            },
            "transport": { "type": "tcp" }
          }]
        }"#;

        let proxies = parse_sing_box_json(raw);
        assert_eq!(proxies.len(), 1);
        let proxy = &proxies[0];
        assert_eq!(proxy.get("type").and_then(Value::as_str), Some("vless"));
        assert_eq!(
            proxy.get("uuid").and_then(Value::as_str),
            Some("00000000-0000-0000-0000-000000000001")
        );
        assert_eq!(proxy.get("flow").and_then(Value::as_str), Some("xtls-rprx-vision"));
        assert_eq!(proxy.get("tls").and_then(Value::as_bool), Some(true));
        assert_eq!(proxy.get("servername").and_then(Value::as_str), Some("galgamer.xyz"));
        assert_eq!(proxy.get("client-fingerprint").and_then(Value::as_str), Some("firefox"));
        assert_eq!(proxy.get("network").and_then(Value::as_str), Some("tcp"));

        let reality = proxy
            .get("reality-opts")
            .and_then(Value::as_object)
            .ok_or("sing-box REALITY options should be mapped")?;
        assert_eq!(
            reality.get("public-key").and_then(Value::as_str),
            Some("reality-public-key")
        );
        assert_eq!(reality.get("short-id").and_then(Value::as_str), Some(""));
        assert_eq!(
            reality.get("support-x25519mlkem768").and_then(Value::as_bool),
            Some(true)
        );
        Ok(())
    }

    #[test]
    fn migrates_loyalsoldier_http_rule_providers_to_builtin_online_cache() -> Result<(), Box<dyn std::error::Error>> {
        let mut template = serde_yaml_ng::from_str::<Mapping>(
            r"rule-providers:
  Reject:
    type: http
    behavior: domain
    format: yaml
    url: https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt
    path: ./ruleset/reject.yaml
    interval: 86400
",
        )?;

        normalize_default_rule_template_mapping(&mut template);
        let normalized = serde_yaml_ng::to_string(&template)?;

        assert!(normalized.contains("type: http"));
        assert!(normalized.contains("path: ./ruleset/builtin/loyalsoldier/reject.yaml"));
        assert!(normalized.contains("url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt"));
        assert!(normalized.contains("interval: 86400"));
        Ok(())
    }

    #[test]
    fn migrates_builtin_file_rule_provider_to_online_cache() -> Result<(), Box<dyn std::error::Error>> {
        let mut template = serde_yaml_ng::from_str::<Mapping>(
            r"rule-providers:
  Reject:
    type: file
    behavior: domain
    format: yaml
    path: ./ruleset/builtin/loyalsoldier/reject.yaml
",
        )?;

        normalize_default_rule_template_mapping(&mut template);
        let normalized = serde_yaml_ng::to_string(&template)?;

        assert!(normalized.contains("type: http"));
        assert!(normalized.contains("url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt"));
        assert!(normalized.contains("path: ./ruleset/builtin/loyalsoldier/reject.yaml"));
        Ok(())
    }

    #[test]
    fn universal_recommended_template_contains_builtin_rule_sets() -> Result<(), Box<dyn std::error::Error>> {
        let template = serde_yaml_ng::from_str::<Mapping>(UNIVERSAL_RECOMMENDED_RULE_TEMPLATE)?;
        let normalized = serde_yaml_ng::to_string(&template)?;

        assert!(normalized.contains("rule-providers:"));
        assert!(normalized.contains("url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt"));
        assert!(normalized.contains("path: ./ruleset/builtin/loyalsoldier/direct.yaml"));
        assert!(normalized.contains("RULE-SET,Reject,全球拦截"));
        assert!(normalized.contains("RULE-SET,Direct,全球直连"));
        assert!(normalized.contains("RULE-SET,Proxy,节点选择"));
        Ok(())
    }

    #[test]
    fn normalizes_universal_template_to_include_builtin_rule_sets() -> Result<(), Box<dyn std::error::Error>> {
        let mut template = serde_yaml_ng::from_str::<Mapping>(
            r"proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - 自动选择
      - __ALL_PROXIES__
  - name: 全球直连
    type: select
    proxies:
      - DIRECT
  - name: 全球拦截
    type: select
    proxies:
      - REJECT
rules:
  - GEOSITE,category-ads-all,全球拦截
  - GEOSITE,apple,节点选择
  - GEOSITE,geolocation-!cn,节点选择
  - GEOSITE,cn,全球直连
  - GEOIP,CN,全球直连
  - MATCH,节点选择
",
        )?;

        normalize_default_rule_template_mapping(&mut template);
        let normalized = serde_yaml_ng::to_string(&template)?;

        assert!(normalized.contains("rule-providers:"));
        assert!(normalized.contains("path: ./ruleset/builtin/loyalsoldier/reject.yaml"));
        assert!(normalized.contains("path: ./ruleset/builtin/loyalsoldier/direct.yaml"));
        assert!(normalized.contains("path: ./ruleset/builtin/loyalsoldier/proxy.yaml"));
        assert!(
            normalized.find("RULE-SET,Reject,全球拦截").unwrap()
                < normalized.find("GEOSITE,category-ads-all,全球拦截").unwrap()
        );
        assert!(
            normalized.find("RULE-SET,Direct,全球直连").unwrap() < normalized.find("GEOSITE,apple,节点选择").unwrap()
        );
        assert!(normalized.find("RULE-SET,Proxy,节点选择").unwrap() < normalized.find("MATCH,节点选择").unwrap());
        assert!(normalized.contains("GEOIP,CN,全球直连,no-resolve"));
        Ok(())
    }

    #[test]
    fn does_not_restore_reject_rule_when_adblock_removed() -> Result<(), Box<dyn std::error::Error>> {
        let mut template = serde_yaml_ng::from_str::<Mapping>(
            r"proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
  - name: 全球直连
    type: select
    proxies:
      - DIRECT
  - name: 全球拦截
    type: select
    proxies:
      - REJECT
rule-providers:
  Reject:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt
    path: ./ruleset/builtin/loyalsoldier/reject.yaml
    interval: 86400
rules:
  - GEOSITE,apple,节点选择
  - GEOSITE,geolocation-!cn,节点选择
  - GEOSITE,cn,全球直连
  - GEOIP,CN,全球直连,no-resolve
  - RULE-SET,Proxy,节点选择
  - MATCH,节点选择
",
        )?;

        normalize_default_rule_template_mapping(&mut template);
        let normalized = serde_yaml_ng::to_string(&template)?;

        assert!(!normalized.contains("RULE-SET,Reject,全球拦截"));
        assert!(!normalized.contains("GEOSITE,category-ads-all,全球拦截"));
        Ok(())
    }

    #[test]
    fn extracts_html_soft_redirects() {
        let js = r#"<html><body><script>document.location.replace("https:\/\/example.com\/sub.yaml");</script></body></html>"#;
        assert_eq!(
            super::extract_html_soft_redirect(js).as_deref(),
            Some("https://example.com/sub.yaml")
        );

        let meta = r#"<meta http-equiv="refresh" content="1;URL=https://example.com/a.yaml">"#;
        assert_eq!(
            super::extract_html_soft_redirect(meta).as_deref(),
            Some("https://example.com/a.yaml")
        );

        let plain_yaml = "proxies:\n  - name: test\nrules: []\n";
        assert!(super::extract_html_soft_redirect(plain_yaml).is_none());
    }

    #[test]
    fn extracts_refresh_header_and_resolves_redirect() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            super::extract_refresh_header_redirect("1;URL=https://example.com/sub.yaml").as_deref(),
            Some("https://example.com/sub.yaml")
        );
        assert!(super::extract_refresh_header_redirect("no redirect here").is_none());

        assert_eq!(
            super::resolve_soft_redirect("https://example.com/a.yaml", "https://l.meta.ai/?u=x")?,
            "https://example.com/a.yaml"
        );
        assert_eq!(
            super::resolve_soft_redirect("/a.yaml", "https://l.meta.ai/x")?,
            "https://l.meta.ai/a.yaml"
        );
        assert!(super::resolve_soft_redirect("javascript:alert(1)", "https://l.meta.ai/").is_err());
        Ok(())
    }

    #[test]
    fn prepends_private_direct_rules_to_templates_with_direct_group() -> Result<(), Box<dyn std::error::Error>> {
        let mut template = serde_yaml_ng::from_str::<Mapping>(
            r"proxy-groups:
  - name: 全球直连
    type: select
    proxies:
      - DIRECT
rules:
  - MATCH,节点选择
",
        )?;

        normalize_default_rule_template_mapping(&mut template);
        let normalized = serde_yaml_ng::to_string(&template)?;

        assert!(normalized.contains("IP-CIDR,192.168.0.0/16,全球直连,no-resolve"));
        assert!(normalized.find("IP-CIDR,192.168.0.0/16").unwrap() < normalized.find("MATCH,节点选择").unwrap());
        Ok(())
    }
}
