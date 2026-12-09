//! Exercise the real transport over a private loopback port, never the user's singleton or credential store.
use super::{route_with, tools::McpTools};
use reqwest::{Client, StatusCode};
use rmcp::{
    ServiceExt as _,
    model::CallToolRequestParams,
    transport::{StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig},
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::net::TcpListener;

#[derive(Default)]
pub(super) struct Fixture {
    pub allowed: AtomicBool,
    pub tests: AtomicBool,
    writes: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl super::control::Backend for Fixture {
    async fn select_node(&self, group: &str, node: &str) -> Result<serde_json::Value, &'static str> {
        if (group, node) != ("group A", "member B") {
            return Err("Not a selectable group member");
        }
        self.writes.fetch_add(1, Ordering::Relaxed);
        Ok(json!({"group":group,"node":node}))
    }
    async fn switch_profile(&self, uid: &str) -> Result<serde_json::Value, &'static str> {
        self.writes.fetch_add(1, Ordering::Relaxed);
        Ok(json!({"uid":uid}))
    }
    async fn set_mode(&self, mode: &str) -> Result<serde_json::Value, &'static str> {
        self.writes.fetch_add(1, Ordering::Relaxed);
        Ok(json!({"mode":mode}))
    }
}

#[tokio::test]
async fn gated_tools_over_http() -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let endpoint = format!("http://{addr}/mcp");
    let profiles = serde_json::from_value(json!({"current":"R1","items":[
        {"uid":"R1","type":"remote","name":"First","url":"https://example.invalid/fixture-secret","file":"fixture-secret"},
        {"uid":"Merge","type":"merge","name":"Merge"},
        {"uid":"L2","type":"local","name":"https://fixture-secret.invalid"}
    ]}))?;
    let enabled = Arc::new(AtomicBool::new(false));
    let rotated = Arc::new(AtomicBool::new(false));
    let control = Arc::new(Fixture::default());
    let routes = route_with(
        addr.port(),
        McpTools {
            control: Some(control.clone()),
            profiles: Some(Arc::new(profiles)),
        },
        {
            let enabled = enabled.clone();
            move || std::future::ready(enabled.load(Ordering::Acquire))
        },
        {
            let rotated = rotated.clone();
            move |token| std::future::ready(token == if rotated.load(Ordering::Acquire) { "new" } else { "old" })
        },
    );
    let server = tokio::spawn(async move { warp::serve(routes).incoming(listener).run().await });
    let http = Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(8))
        .build()?;
    let post = || {
        http.post(&endpoint)
            .bearer_auth("old")
            .header("Accept", "application/json, text/event-stream")
    };
    assert_eq!(post().send().await?.status(), StatusCode::NOT_FOUND);
    enabled.store(true, Ordering::Release);
    assert_eq!(http.get(&endpoint).send().await?.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        post()
            .header("Origin", "https://example.invalid")
            .send()
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post().header("Host", "example.invalid").send().await?.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        http.get(&endpoint).bearer_auth("old").send().await?.status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    assert_eq!(
        post().body(vec![0; super::MAX_BODY + 1]).send().await?.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // Optional interoperability check with an independently installed Inspector CLI.
    // The header below is only a fixture, not a local user's access token.
    if let Some(inspector) = std::env::var_os("MCP_INSPECTOR_CLI") {
        let output = tokio::process::Command::new(inspector)
            .args([
                "--cli",
                &endpoint,
                "--transport",
                "http",
                "--header",
                "Authorization: Bearer old",
                "--method",
                "tools/call",
                "--tool-name",
                "get_profiles",
            ])
            .kill_on_drop(true)
            .output();
        let reply = tokio::time::timeout(std::time::Duration::from_secs(30), output).await??;
        assert!(reply.status.success(), "{}", String::from_utf8_lossy(&reply.stderr));
        let reply = String::from_utf8(reply.stdout)?;
        assert!(reply.contains("First") && reply.contains("isCurrent") && !reply.contains("fixture-secret"));
    }
    let transport = StreamableHttpClientTransport::with_client(
        http.clone(),
        StreamableHttpClientTransportConfig::with_uri(endpoint.clone()).auth_header("old"),
    );
    let client = ().serve(transport).await?;
    let tools = client.list_all_tools().await?;
    assert_eq!(tools.len(), 12);
    for name in [
        "list_profile_presets",
        "get_profiles",
        "preview_port_rebind",
        "explain_port_route",
        "get_port_rule_overrides",
    ] {
        assert!(tools.iter().any(|t| t.name == name));
    }
    let args = JsonArgs::from_iter([("limit".into(), json!(1))]);
    let first = client
        .call_tool(CallToolRequestParams::new("get_profiles").with_arguments(args))
        .await?;
    assert_eq!(
        first.structured_content,
        Some(json!({"items":[{"uid":"R1","name":"First","isCurrent":true}],"nextOffset":1}))
    );
    let second = client
        .call_tool(
            CallToolRequestParams::new("get_profiles")
                .with_arguments(JsonArgs::from_iter([("offset".into(), json!(1))])),
        )
        .await?;
    assert_eq!(
        second.structured_content,
        Some(json!({"items":[{"uid":"L2","name":"[redacted]","isCurrent":false}],"nextOffset":null}))
    );
    let raw = serde_json::to_string(&(first, second))?;
    assert!(!raw.contains("fixture-secret"));
    for (name, args) in [
        ("switch_profile", json!({})),
        (
            "set_port_rule_overrides",
            json!({"scope":{"profileUid":"R","portId":"a"},"revision":"r","rules":[]}),
        ),
        (
            "set_port_route_mode",
            json!({"scope":{"profileUid":"R","portId":"a"},"revision":"r","mode":"direct","applyNow":false}),
        ),
        ("get_profiles", json!({"limit":101})),
        ("get_profiles", json!({"url":"fixture-secret"})),
    ] {
        let reply: serde_json::Value = post()
            .json(&json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":name,"arguments":args}}))
            .send()
            .await?
            .json()
            .await?;
        assert_eq!(reply["error"]["code"], -32602);
        assert!(!reply.to_string().contains("fixture-secret"));
    }
    control.allowed.store(true, Ordering::Release);
    let controls = client.list_all_tools().await?;
    assert_eq!(controls.len(), 21);
    assert!(controls.iter().any(|t| t.name == "set_profile_preset"));
    for (name, args) in [
        (
            "rebind_disabled_port",
            json!({"scope":{"profileUid":"R"},"targetProfileUid":"T","revision":"r","resetPortOverrides":true}),
        ),
        (
            "set_group_sort_preference",
            json!({"scope":{"profileUid":"R"},"groupId":"G","revision":"r","sortBy":"unknown"}),
        ),
        (
            "set_port_rule_overrides",
            json!({"scope":{"profileUid":"R","portId":"a"},"revision":"r","rules":[{"kind":"DOMAIN","domain":"injected,test","target":"DIRECT"}]}),
        ),
        ("select_node", json!({"group":"." ,"node":"n"})),
        (
            "set_port_route_mode",
            json!({"scope":{"profileUid":"R","portId":"a"},"revision":"r","mode":"invalid","applyNow":true}),
        ),
        (
            "set_port_route_mode",
            json!({"scope":{"profileUid":"R","portId":"a"},"revision":"r","mode":"direct"}),
        ),
        ("set_mode", json!({"mode":"invalid"})),
        ("switch_profile", json!({"uid":"../x"})),
    ] {
        assert!(controls.iter().any(|t| t.name == name));
        let result = client
            .call_tool(CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone()))
            .await;
        assert!(result.is_err());
    }
    assert_eq!(control.writes.load(Ordering::Relaxed), 0);
    for (name, args) in [
        ("select_node", json!({"group":"group A", "node":"member B"})),
        ("switch_profile", json!({"uid":"L2"})),
        ("set_mode", json!({"mode":"global"})),
    ] {
        let reply = client
            .call_tool(CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone()))
            .await?;
        assert_eq!(reply.structured_content.as_ref(), Some(&args));
    }
    let failure = client
        .call_tool(
            CallToolRequestParams::new("select_node")
                .with_arguments(json!({"group":"group A","node":"wrong"}).as_object().unwrap().clone()),
        )
        .await?;
    assert_eq!(failure.is_error, Some(true));
    control.allowed.store(false, Ordering::Release);
    assert_eq!(client.list_all_tools().await?.len(), 12);
    assert!(
        client
            .call_tool(
                CallToolRequestParams::new("set_mode")
                    .with_arguments(JsonArgs::from_iter([("mode".into(), json!("direct"))]))
            )
            .await
            .is_err()
    );
    assert_eq!(control.writes.load(Ordering::Relaxed), 3);
    control.tests.store(true, Ordering::Release);
    assert_eq!(client.list_all_tools().await?.len(), 15);
    assert!(
        client
            .call_tool(CallToolRequestParams::new("test_group_nodes"))
            .await
            .is_err()
    );
    control.allowed.store(true, Ordering::Release);
    let both = client.list_all_tools().await?;
    assert_eq!(both.len(), 25);
    assert!(both.iter().any(|t| t.name == "select_fastest_tested_node"));
    let fastest = || {
        CallToolRequestParams::new("select_fastest_tested_node").with_arguments(
            json!({"scope":{"profileUid":"R"},"groupId":"G","revision":"rev","jobId":"test"})
                .as_object()
                .unwrap()
                .clone(),
        )
    };
    control.allowed.store(false, Ordering::Release);
    assert!(client.call_tool(fastest()).await.is_err());
    control.allowed.store(true, Ordering::Release);
    control.tests.store(false, Ordering::Release);
    assert!(client.call_tool(fastest()).await.is_err());
    assert!(
        client
            .call_tool(
                CallToolRequestParams::new("get_node_test_job")
                    .with_arguments(JsonArgs::from_iter([("jobId".into(), json!("fixture"))]))
            )
            .await
            .is_err()
    );
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    assert_eq!(
        post()
            .header("MCP-Protocol-Version", "invalid")
            .json(&list)
            .send()
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    rotated.store(true, Ordering::Release);
    assert_eq!(post().json(&list).send().await?.status(), StatusCode::UNAUTHORIZED);
    enabled.store(false, Ordering::Release);
    assert_eq!(post().json(&list).send().await?.status(), StatusCode::NOT_FOUND);
    server.abort();
    Ok(())
}

type JsonArgs = serde_json::Map<String, serde_json::Value>;
