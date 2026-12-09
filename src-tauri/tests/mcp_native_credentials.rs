//! Opt in from an unlocked desktop session. Never access a production entry.
#[path = "../src/mcp/credential.rs"]
mod credential;

use credential::{Action, NativeToken};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

const SERVICE: &str = "app.clash-ultra.test.mcp-native";
const CHILD: &str = "ULTRA_MCP_NATIVE_TEST_CHILD";

// Re-execute the exact same test binary so OS access controls see the same client.
#[tokio::test]
#[ignore = "requires an unlocked native credential store"]
async fn native_rotation_across_processes() -> anyhow::Result<()> {
    if let Some(account) = std::env::var_os(CHILD) {
        let mut old = String::new();
        std::io::stdin().read_to_string(&mut old)?;
        let store = NativeToken::new(
            SERVICE,
            account.into_string().map_err(|_| anyhow::anyhow!("bad test account"))?,
        );
        anyhow::ensure!(store.matches(&old).await, "cold read failed");
        let new = store.get(Action::Rotate).await.map_err(anyhow::Error::msg)?;
        anyhow::ensure!(
            !store.matches(&old).await && store.matches(&new).await,
            "rotation failed"
        );
        return Ok(());
    }

    let account = nanoid::nanoid!();
    let entry = keyring::Entry::new(SERVICE, &account)?;
    anyhow::ensure!(
        matches!(entry.get_password(), Err(keyring::Error::NoEntry)),
        "fixture unavailable or already exists"
    );
    let store = NativeToken::new(SERVICE, account.clone());
    let old = store.get(Action::ReadOrCreate).await.map_err(anyhow::Error::msg)?;
    let cleanup = scopeguard::guard(entry, |e| {
        let _ = e.delete_credential();
    });
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--ignored", "--exact", "native_rotation_across_processes"])
        .env(CHILD, &account)
        .stdin(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("missing pipe"))?
        .write_all(old.as_bytes())?;
    anyhow::ensure!(child.wait()?.success(), "cold-start rotation process failed");
    let cold = NativeToken::new(SERVICE, account);
    let current = cold.get(Action::Read).await.map_err(anyhow::Error::msg)?;
    anyhow::ensure!(
        cold.matches(&current).await && !cold.matches(&old).await,
        "persisted token mismatch"
    );
    cleanup.delete_credential()?;
    anyhow::ensure!(
        matches!(cleanup.get_password(), Err(keyring::Error::NoEntry)),
        "fixture cleanup failed"
    );
    let _ = scopeguard::ScopeGuard::into_inner(cleanup);
    Ok(())
}
