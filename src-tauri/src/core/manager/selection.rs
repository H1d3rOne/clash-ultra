//! Reconcile application-owned selections with mihomo; subscription YAML is not an instruction.
use crate::{
    config::{Config, IProfiles, IVerge, PrfSelected, runtime::IRuntime},
    core::handle::Handle,
};
use clash_ultra_logging::{Type, logging};
use std::{collections::BTreeMap, time::Duration};
use tauri_plugin_mihomo::{Mihomo, models::ProxyType};

type Plan = BTreeMap<String, String>;

fn entries(saved: Option<&[PrfSelected]>) -> impl Iterator<Item = (&str, &str)> {
    saved
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s.name.as_deref()?, s.now.as_deref()?)))
}

fn plan(rt: &IRuntime, profiles: &IProfiles, app: &IVerge) -> Plan {
    let owned = |name: &str, uid: &str, id: Option<&str>| {
        rt.group_owners
            .get(name)
            .is_some_and(|(u, p)| u == uid && p.as_deref() == id)
    };
    let mut desired = Plan::new();
    if let Some(uid) = profiles.current.as_deref()
        && let Ok(profile) = profiles.get_item(uid)
    {
        for (g, n) in entries(profile.selected.as_deref()).filter(|(g, _)| owned(g, uid, None)) {
            desired.insert(g.into(), n.into());
        }
    }
    let ports = app.port_proxies.as_deref().unwrap_or_default();
    for port in ports {
        let (Some(id), Some(uid)) = (port.id.as_deref(), port.subscription_uid.as_deref()) else {
            continue;
        };
        if !port.enabled.unwrap_or(true)
            || ports.iter().filter(|p| p.id.as_deref() == Some(id)).count() != 1
            || !app.enabled_profile_uids.iter().flatten().any(|u| u == uid)
        {
            continue;
        }
        let Ok(profile) = profiles.get_item(uid) else { continue };
        let presets: BTreeMap<_, _> = entries(profile.selected.as_deref()).collect();
        for (g, (raw, node, mapped)) in &rt.inherited {
            if owned(g, uid, Some(id)) && presets.get(raw.as_str()).copied() == Some(node.as_str()) {
                desired.insert(g.to_string(), mapped.to_string());
            }
        }
        for (g, n) in entries(port.selected.as_deref()).filter(|(g, _)| owned(g, uid, Some(id))) {
            desired.insert(g.into(), n.into());
        }
    }
    desired
}

pub(super) async fn restore() {
    let runtime = Config::runtime().await.latest_arc();
    let profiles = Config::profiles().await.latest_arc();
    let app = Config::app_config().await.latest_arc();
    let desired = plan(&runtime, &profiles, &app);
    if desired.is_empty() {
        return;
    }
    let result = tokio::time::timeout(Duration::from_secs(8), async {
        let core = Handle::mihomo().await;
        reconcile(&core, &desired).await
    })
    .await;
    if !matches!(result, Ok(Ok(0))) {
        logging!(
            warn,
            Type::Core,
            "Could not verify all saved selector choices after loading configuration"
        );
    }
}

async fn reconcile(core: &Mihomo, desired: &Plan) -> tauri_plugin_mihomo::Result<usize> {
    let mut attempts = 0;
    let live = loop {
        match core.get_proxies().await {
            Ok(p) => break p,
            Err(_) if attempts < 12 => {
                tokio::time::sleep(Duration::from_millis(150)).await;
                attempts += 1;
            }
            Err(e) => return Err(e),
        }
    };
    let mut missed = 0;
    let mut changed = Vec::new();
    for (group, node) in desired {
        let Some(p) = live.proxies.get(group) else {
            missed += 1;
            continue;
        };
        if p.proxy_type != ProxyType::Selector {
            continue;
        }
        if p.name != *group
            || matches!(group.as_str(), "." | "..")
            || !p.all.as_ref().is_some_and(|all| all.contains(node))
        {
            missed += 1;
            continue;
        }
        if p.now.as_ref() != Some(node) {
            if core.select_node_for_group(group, node).await.is_ok() {
                changed.push((group, node))
            } else {
                missed += 1;
            }
        }
    }
    if !changed.is_empty() {
        let after = core.get_proxies().await?;
        for (g, n) in changed {
            if after.proxies.get(g).and_then(|p| p.now.as_ref()) != Some(n) {
                missed += 1;
            }
        }
    }
    Ok(missed)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        process::{Child, Command, Stdio},
    };
    use tauri_plugin_mihomo::{IpcConnectionPool, IpcPoolConfigBuilder, models::Protocol};

    fn shared_subscription() -> (IRuntime, IProfiles, IVerge) {
        let profiles = serde_yaml_ng::from_str("items: [{uid: R1, selected: [{name: Pick, now: DIRECT}]}]").unwrap();
        let app = serde_yaml_ng::from_str("enabled_profile_uids: [R1]\nport_proxies:\n- {id: A, subscriptionUid: R1, selected: [{name: FixtureA, now: REJECT}]}\n- {id: B, subscriptionUid: R1}").unwrap();
        let mut rt = IRuntime::default();
        for (g, id) in [("FixtureA", "A"), ("FixtureB", "B")] {
            rt.group_owners.insert(g.into(), ("R1".into(), Some(id.into())));
            rt.inherited
                .insert(g.into(), ("Pick".into(), "DIRECT".into(), "DIRECT".into()));
        }
        (rt, profiles, app)
    }

    #[test]
    fn mcp_restore_requires_current_binding_and_preset() {
        let (rt, mut profiles, mut app) = shared_subscription();
        let ports = app.port_proxies.as_mut().unwrap();
        ports[0].subscription_uid = Some("R2".into());
        profiles.items.as_mut().unwrap()[0].selected = None;
        assert!(plan(&rt, &profiles, &app).is_empty());
    }

    struct Fixture(PathBuf, Option<Child>);
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Some(child) = self.1.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    #[ignore = "requires ULTRA_TEST_MIHOMO pointing to a bundled mihomo executable"]
    async fn mcp_restore_two_live_selectors() {
        let bin = std::env::var_os("ULTRA_TEST_MIHOMO").expect("set ULTRA_TEST_MIHOMO");
        // Keep the Unix socket path below the platform length limit.
        let dir = PathBuf::from("/tmp").join(format!("ultra-select-{}", nanoid::nanoid!()));
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut fixture = Fixture(dir.clone(), None);
        let socket = dir.join("core.sock");
        let file = dir.join("config.yaml");
        fs::write(&file, format!("external-controller-unix: {}\nprofile: {{store-selected: false}}\nproxy-groups:\n- {{name: FixtureA, type: select, proxies: [DIRECT, REJECT], now: REJECT}}\n- {{name: FixtureB, type: select, proxies: [DIRECT, REJECT]}}\nrules: [\"MATCH,DIRECT\"]\n",socket.display())).unwrap();
        fixture.1 = Some(
            Command::new(bin)
                .arg("-d")
                .arg(&dir)
                .arg("-f")
                .arg(&file)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        IpcConnectionPool::init(IpcPoolConfigBuilder::new().build()).unwrap();
        let core = Mihomo {
            protocol: Protocol::LocalSocket,
            external_host: None,
            external_port: None,
            secret: None,
            socket_path: Some(socket.to_str().unwrap().into()),
            connection_manager: Default::default(),
        };
        let (rt, profiles, app) = shared_subscription();
        let desired = plan(&rt, &profiles, &app);
        assert_eq!(
            desired,
            Plan::from([
                ("FixtureA".into(), "REJECT".into()),
                ("FixtureB".into(), "DIRECT".into()),
            ])
        );
        tokio::time::timeout(Duration::from_secs(8), async {
            while core.get_proxies().await.is_err() {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            assert_eq!(
                core.get_proxy_by_name("FixtureA").await.unwrap().now.as_deref(),
                Some("DIRECT")
            );
            for reload in [false, true] {
                if reload {
                    core.select_node_for_group("FixtureA", "DIRECT").await.unwrap();
                    core.reload_config(true, file.to_str().unwrap()).await.unwrap();
                }
                assert_eq!(reconcile(&core, &desired).await.unwrap(), 0);
                let live = core.get_proxies().await.unwrap();
                assert_eq!(live.proxies["FixtureA"].now.as_deref(), Some("REJECT"));
                assert_eq!(live.proxies["FixtureB"].now.as_deref(), Some("DIRECT"));
            }
        })
        .await
        .unwrap();
    }
}
