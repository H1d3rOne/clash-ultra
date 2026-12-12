//! Offline profile selections use a distinct ID namespace, and never call mihomo.
use super::{label, opaque, page, store};
use crate::{
    config::{Config, IProfiles, IVerge, PrfItem, load_subscription_mapping},
    core::handle::Handle,
};
use serde_json::{Value, json};
use serde_yaml_ng::{Mapping, Value as Yaml};
use std::collections::{BTreeMap, HashSet};

fn inactive<'a>(app: &IVerge, profiles: &'a IProfiles, uid: &str) -> Result<&'a PrfItem, &'static str> {
    if profiles.current.as_deref() == Some(uid)
        || app
            .port_proxies
            .iter()
            .flatten()
            .any(|p| p.enabled.unwrap_or(true) && p.subscription_uid.as_deref() == Some(uid))
    {
        return Err("Profile is active or port-bound; use live scoped tools");
    }
    profiles
        .get_item(uid)
        .ok()
        .filter(|p| matches!(p.itype.as_deref(), Some("remote" | "local" | "combo")))
        .ok_or("Unknown subscription")
}

struct Groups<'a>(BTreeMap<&'a str, Vec<&'a str>>);
impl<'a> Groups<'a> {
    fn parse(cfg: &'a Mapping) -> Self {
        let mut groups = BTreeMap::new();
        let mut seen = HashSet::new();
        for group in cfg
            .get("proxy-groups")
            .and_then(Yaml::as_sequence)
            .into_iter()
            .flatten()
        {
            let Some(name) = group.get("name").and_then(Yaml::as_str).filter(|n| !n.is_empty()) else {
                continue;
            };
            if !seen.insert(name) {
                groups.remove(name);
                continue;
            }
            if group.get("type").and_then(Yaml::as_str) != Some("select") {
                continue;
            }
            // A provider name in use[] is not a statically verified member.
            let mut unique = HashSet::new();
            let members = group
                .get("proxies")
                .or_else(|| group.get("all"))
                .and_then(Yaml::as_sequence)
                .into_iter()
                .flatten()
                .filter_map(Yaml::as_str)
                .filter(|s| !s.is_empty() && unique.insert(*s))
                .collect();
            groups.insert(name, members);
        }
        Self(groups)
    }
    fn group_id(uid: &str, name: &str) -> String {
        opaque(("preset-group", uid, name))
    }
    fn find(&self, uid: &str, id: &str) -> Result<(&str, &[&str]), &'static str> {
        self.0
            .iter()
            .find(|(g, _)| Self::group_id(uid, g) == id)
            .map(|(g, m)| (*g, m.as_slice()))
            .ok_or("Unknown preset group")
    }
}
fn saved<'a>(item: &'a PrfItem, g: &str) -> Option<&'a str> {
    item.selected
        .iter()
        .flatten()
        .find(|e| e.name.as_deref() == Some(g))
        .and_then(|e| e.now.as_deref())
}
fn inspect(cfg: &Mapping, item: &PrfItem, uid: &str, args: &Value) -> Result<Value, &'static str> {
    let groups = Groups::parse(cfg);
    let Some(id) = args["groupId"].as_str() else {
        let mut v = page(
            args,
            groups
                .0
                .iter()
                .map(|(g, m)| json!({"groupId":Groups::group_id(uid,g),"name":label(g),"explicitMemberCount":m.len()})),
        );
        v["source"] = json!("offlineProfile");
        return Ok(v);
    };
    let (g, m) = groups.find(uid, id)?;
    let selection = saved(item, g);
    let rev = opaque(("preset-revision", uid, item.active_file(), g, m, selection));
    let mut v = page(
        args,
        m.iter()
            .map(|n| json!({"nodeId":opaque((&rev,n)),"name":label(n),"selected":selection==Some(*n)})),
    );
    v["source"] = json!("offlineProfile");
    v["revision"] = json!(rev);
    v["savedSelection"] = json!(selection.map(label));
    Ok(v)
}
fn resolve<'a>(
    groups: &'a Groups<'a>,
    item: &PrfItem,
    uid: &str,
    args: &Value,
) -> Result<(&'a str, &'a str), &'static str> {
    let (g, m) = groups.find(uid, args["groupId"].as_str().ok_or("Missing group")?)?;
    let rev = opaque(("preset-revision", uid, item.active_file(), g, m, saved(item, g)));
    if args["revision"].as_str() != Some(&rev) {
        return Err("Preset changed; refresh members");
    }
    m.iter()
        .find(|n| args["nodeId"].as_str() == Some(opaque((&rev, n)).as_str()))
        .map(|n| (g, *n))
        .ok_or("Unknown preset member")
}

pub(super) async fn run(write: bool, args: &Value, app: &IVerge) -> Result<Value, &'static str> {
    let uid = args["profileUid"].as_str().ok_or("Missing profile")?;
    let config = Config::profiles().await;
    if !write {
        let profiles = config.data_arc();
        let item = inactive(app, &profiles, uid)?;
        let mapping = load_subscription_mapping(app, &profiles, item)
            .await
            .map_err(|_| "Local subscription unavailable")?;
        return inspect(&mapping, item, uid, args);
    }
    config
        .with_data_modify(|mut profiles| async move {
            let app = Config::app_config().await.data_arc();
            let item = inactive(&app, &profiles, uid).map_err(anyhow::Error::msg)?;
            let mapping = load_subscription_mapping(&app, &profiles, item).await?;
            let groups = Groups::parse(&mapping);
            let (g, n) = resolve(&groups, item, uid, args).map_err(anyhow::Error::msg)?;
            inactive(&Config::app_config().await.data_arc(), &profiles, uid).map_err(anyhow::Error::msg)?;
            let item = profiles
                .items
                .iter_mut()
                .flatten()
                .find(|p| p.uid.as_deref() == Some(uid))
                .ok_or_else(|| anyhow::anyhow!("Profile removed"))?;
            store(&mut item.selected, g, n);
            Ok((profiles, ()))
        })
        .await
        .map_err(|_| "Preset unavailable or changed; refresh offline members")?;
    config
        .data_arc()
        .save_file()
        .await
        .map_err(|_| "Preset changed in memory but not saved")?;
    Handle::notify_profile_changed(&uid.into());
    Ok(json!({"saved":true,"appliedToCore":false,"groupId":args["groupId"],"nodeId":args["nodeId"]}))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn offline_discovery_selection_and_stale_rejection() {
        let cfg:Mapping=serde_yaml_ng::from_str("proxy-groups: [{name: Pick, type: select, proxies: [A, B], use: [private]}, {name: Auto, type: url-test}, {name: Dup, type: select}, {name: Dup, type: select}]").unwrap();
        let mut item = PrfItem::default();
        let index = inspect(&cfg, &item, "R1", &json!({})).unwrap();
        assert_eq!(index["items"].as_array().unwrap().len(), 1);
        let mut args = json!({"groupId":index["items"][0]["groupId"]});
        let view = inspect(&cfg, &item, "R1", &args).unwrap();
        assert_eq!(view["items"].as_array().unwrap().len(), 2);
        assert!(inspect(&cfg, &item, "R2", &args).is_err());
        args["revision"] = view["revision"].clone();
        args["nodeId"] = view["items"][1]["nodeId"].clone();
        let groups = Groups::parse(&cfg);
        let (g, n) = resolve(&groups, &item, "R1", &args).unwrap();
        assert_eq!((g, n), ("Pick", "B"));
        store(&mut item.selected, g, n);
        assert!(resolve(&groups, &item, "R1", &args).is_err());
        assert_eq!(inspect(&cfg, &item, "R1", &args).unwrap()["savedSelection"], "B");
        assert!(!view.to_string().contains("private"));
    }

    #[test]
    fn live_and_bound_profiles_are_never_offline_targets() {
        let profiles:IProfiles=serde_json::from_value(json!({"current":"C","items":[{"uid":"C","type":"local"},{"uid":"P","type":"remote"},{"uid":"S","type":"local"},{"uid":"M","type":"merge"}]})).unwrap();
        let app: IVerge = serde_json::from_value(json!({"port_proxies":[{"id":"a","subscriptionUid":"P"}]})).unwrap();
        for uid in ["C", "P", "M", "missing"] {
            assert!(inactive(&app, &profiles, uid).is_err());
        }
        assert!(inactive(&app, &profiles, "S").is_ok());
    }
}
