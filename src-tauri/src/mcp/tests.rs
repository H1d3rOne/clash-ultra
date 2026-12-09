//! Exercise the real transport over a private loopback port, never the user's singleton or credential store.
use super::{route_with, tools::ReadTools};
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

#[tokio::test]
async fn read_only_over_http() -> anyhow::Result<()> {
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
    let routes = route_with(
        addr.port(),
        ReadTools {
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
    assert_eq!(tools.len(), 5);
    assert!(tools.iter().any(|t| t.name == "get_profiles"));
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
