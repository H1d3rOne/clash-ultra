//! An ordered, port-local prefix to the subscription's rule list.
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use std::collections::HashSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "SCREAMING-KEBAB-CASE", deny_unknown_fields)]
pub enum PortRule {
    Domain { domain: String, target: Target },
    DomainSuffix { domain: String, target: Target },
    DomainKeyword { domain: String, target: Target },
    DstPort { port: u16, target: Target },
    Network { network: Transport, target: Target },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING-KEBAB-CASE")]
pub enum Target {
    Direct,
    Reject,
    PortDefault,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Tcp,
    Udp,
}

impl PortRule {
    fn fields(&self) -> Option<(&'static str, String, Target)> {
        match self {
            Self::Domain { domain, target } if valid_domain(domain) => {
                Some(("DOMAIN", domain.to_ascii_lowercase(), *target))
            }
            Self::DomainSuffix { domain, target } if valid_domain(domain) => {
                Some(("DOMAIN-SUFFIX", domain.to_ascii_lowercase(), *target))
            }
            Self::DomainKeyword { domain, target }
                if (1..=253).contains(&domain.len())
                    && domain
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) =>
            {
                Some(("DOMAIN-KEYWORD", domain.to_ascii_lowercase(), *target))
            }
            Self::DstPort { port, target } if *port != 0 => Some(("DST-PORT", port.to_string(), *target)),
            Self::Network { network, target } => Some((
                "NETWORK",
                match network {
                    Transport::Tcp => "tcp",
                    Transport::Udp => "udp",
                }
                .into(),
                *target,
            )),
            _ => None,
        }
    }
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
        && rules
            .iter()
            .all(|rule| rule.fields().is_some_and(|(kind, value, _)| seen.insert((kind, value))))
}

pub(super) fn prepend(rules: &[PortRule], fallback: &str, base: &mut Vec<Value>) -> anyhow::Result<()> {
    anyhow::ensure!(validate(rules), "Invalid port rule overrides");
    let prefix = rules
        .iter()
        .map(|r| {
            let (kind, condition, target) = r.fields().ok_or_else(|| anyhow::anyhow!("Invalid port rule"))?;
            let target = match target {
                Target::Direct => "DIRECT",
                Target::Reject => "REJECT",
                Target::PortDefault => fallback,
            };
            anyhow::ensure!(!target.contains([',', '\r', '\n']), "Invalid port rule target");
            Ok(Value::String(format!("{kind},{condition},{target}")))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    base.splice(..0, prefix);
    Ok(())
}
