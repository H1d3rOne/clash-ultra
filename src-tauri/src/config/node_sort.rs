//! Shared presentation preferences. No core calls or generated-config edits.
use super::{Config, IProfiles, IVerge};
use crate::core::handle::Handle;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

static WRITE: Mutex<()> = Mutex::const_new(());
const LIMIT: usize = 2048;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeSort {
    pub profile_uid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port_id: Option<String>,
    pub group: String,
    pub sort_by: String,
}

pub fn valid(sort: &str) -> bool {
    matches!(sort, "default" | "latency" | "name" | "speed")
}

impl NodeSort {
    fn matches(&self, uid: &str, port: Option<&str>, group: &str) -> bool {
        self.profile_uid == uid && self.port_id.as_deref() == port && self.group == group
    }
}

pub fn saved<'a>(app: &'a IVerge, uid: &str, port: Option<&str>, group: &str) -> Option<&'a str> {
    app.node_sort_preferences
        .iter()
        .find(|p| p.matches(uid, port, group) && valid(&p.sort_by))
        .map(|p| p.sort_by.as_str())
}

fn set(
    app: &mut IVerge,
    profiles: &IProfiles,
    uid: &str,
    port: Option<&str>,
    group: &str,
    sort: &str,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        valid(sort) && !group.is_empty() && group.len() <= 1024 && !group.chars().any(char::is_control),
        "Invalid node sort preference"
    );
    anyhow::ensure!(
        profiles
            .get_item(uid)
            .is_ok_and(|p| matches!(p.itype.as_deref(), Some("local" | "remote" | "combo"))),
        "Profile not available"
    );
    if let Some(id) = port {
        let mut ports = app
            .port_proxies
            .iter()
            .flatten()
            .filter(|p| p.id.as_deref() == Some(id));
        anyhow::ensure!(
            ports.next().is_some_and(|p| p.subscription_uid.as_deref() == Some(uid)) && ports.next().is_none(),
            "Port binding changed"
        );
    }
    app.node_sort_preferences.retain(|p| !p.matches(uid, port, group));
    anyhow::ensure!(
        app.node_sort_preferences.len() < LIMIT,
        "Too many saved group preferences"
    );
    app.node_sort_preferences.push(NodeSort {
        profile_uid: uid.into(),
        port_id: port.map(str::to_owned),
        group: group.into(),
        sort_by: sort.into(),
    });
    Ok(())
}

pub async fn save(uid: &str, port: Option<&str>, group: &str, sort: &str) -> Result<(), &'static str> {
    let _write = WRITE.lock().await;
    let config = Config::app_config().await;
    config
        .with_clean_data_modify(|mut app| async move {
            let profiles = Config::profiles().await.data_arc();
            set(&mut app, &profiles, uid, port, group, sort)?;
            Ok((app, ()))
        })
        .await
        .map_err(|_| "Cannot save preference; refresh the group and check settings")?;
    config
        .data_arc()
        .save_file()
        .await
        .map_err(|_| "Sort changed in memory but not saved")?;
    Handle::refresh_verge();
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn mcp_sort_preferences_roundtrip_and_isolate_ports() {
        let mut app: IVerge =
            serde_yaml_ng::from_str("port_proxies: [{id: A, subscriptionUid: R}, {id: B, subscriptionUid: R}]")
                .unwrap();
        let profiles = serde_yaml_ng::from_str(
            "items: [{uid: R, type: local}, {uid: Other, type: remote}, {uid: C, type: combo}]",
        )
        .unwrap();
        for (port, sort) in [
            (None, "latency"),
            (Some("A"), "speed"),
            (Some("B"), "default"),
            (Some("A"), "name"),
        ] {
            set(&mut app, &profiles, "R", port, "Same", sort).unwrap();
        }
        let mut reload: IVerge = serde_yaml_ng::from_str(&serde_yaml_ng::to_string(&app).unwrap()).unwrap();
        assert_eq!(reload.node_sort_preferences.len(), 3);
        assert!(set(&mut reload, &profiles, "Other", Some("B"), "Same", "speed").is_err());
        assert_eq!(saved(&reload, "R", None, "Same"), Some("latency"));
        assert_eq!(saved(&reload, "R", Some("A"), "Same"), Some("name"));
        assert_eq!(saved(&reload, "R", Some("B"), "Same"), Some("default"));
        assert_eq!(saved(&reload, "Other", Some("A"), "Same"), None);
        assert!(set(&mut reload, &profiles, "R", None, "Same", "invalid").is_err());
    }

    #[test]
    fn combo_profile_can_save_sort_preference() {
        let mut app: IVerge = serde_yaml_ng::from_str("{}").unwrap();
        let profiles = serde_yaml_ng::from_str("items: [{uid: C, type: combo}]").unwrap();
        set(&mut app, &profiles, "C", None, "组合代理组", "latency").unwrap();
        assert_eq!(saved(&app, "C", None, "组合代理组"), Some("latency"));
    }
}
