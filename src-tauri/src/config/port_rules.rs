//! An ordered, port-local prefix to the subscription's rule list.
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use std::collections::HashSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PortRule {
    pub kind: String,
    pub domain: String,
    pub target: String,
}

pub(crate) fn valid_domain(s: &str) -> bool {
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

pub(crate) fn validate(rules: &[PortRule]) -> bool {
    let mut seen = HashSet::new();
    rules.len() <= 64
        && rules.iter().all(|r| {
            matches!(r.kind.as_str(), "DOMAIN" | "DOMAIN-SUFFIX")
                && valid_domain(&r.domain)
                && matches!(r.target.as_str(), "DIRECT" | "REJECT" | "PORT-DEFAULT")
                && seen.insert((&r.kind, r.domain.to_ascii_lowercase()))
        })
}

pub(super) fn prepend(rules: &[PortRule], fallback: &str, base: &mut Vec<Value>) -> anyhow::Result<()> {
    anyhow::ensure!(validate(rules), "Invalid port rule overrides");
    let prefix = rules.iter().map(|r| {
        let target = if r.target == "PORT-DEFAULT" {
            fallback
        } else {
            &r.target
        };
        Value::String(format!("{},{},{}", r.kind, r.domain.to_ascii_lowercase(), target))
    });
    base.splice(..0, prefix);
    Ok(())
}
