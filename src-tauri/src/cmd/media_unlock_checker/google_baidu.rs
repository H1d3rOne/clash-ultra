use reqwest::Client;

use super::UnlockItem;

/// Google / 百度连通性检测。
/// 通过 GET 请求判断服务是否可达，并从响应头/响应体里尝试提取地区码。
async fn check_reachable(client: &Client, name: &str, url: &str) -> UnlockItem {
    let response = match client.get(url).send().await {
        Ok(r) => r,
        Err(_) => return UnlockItem::checked(name, "Failed", None),
    };

    let status = response.status().as_u16();

    // 尝试从 cdn-cgi/trace 风格的响应体里提取 loc= 地区码
    let body = response.text().await.unwrap_or_default();
    let region = body
        .lines()
        .find_map(|line| line.strip_prefix("loc="))
        .map(|code| code.trim().to_uppercase())
        .filter(|code| code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()));

    if status < 500 {
        match region {
            Some(code) => UnlockItem::checked_region(name, "Yes", &code),
            None => UnlockItem::checked(name, "Yes", None),
        }
    } else {
        UnlockItem::checked(name, "Failed", None)
    }
}

pub(super) async fn check_google(client: &Client) -> UnlockItem {
    check_reachable(client, "Google", "https://www.google.com/generate_204").await
}

pub(super) async fn check_baidu(client: &Client) -> UnlockItem {
    check_reachable(client, "百度", "https://www.baidu.com").await
}
