//! Native clients only. Authentication is scoped to /mcp, not the shared listener.
pub(crate) mod auth;
mod control;
mod credential;
mod scoped;
mod tools;

use bytes::{Buf, Bytes, BytesMut};
use futures::{Stream, TryStreamExt};
use http_body_util::{BodyExt as _, Full};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use std::{convert::Infallible, time::Duration};
use warp::{
    Filter, Reply,
    http::{HeaderMap, Method, Request, Response, StatusCode, header},
};

const MAX_BODY: usize = 64 * 1024;
type Service = StreamableHttpService<tools::McpTools, LocalSessionManager>;

fn status(code: StatusCode) -> warp::reply::Response {
    warp::reply::with_status(warp::reply(), code).into_response()
}

fn local_headers(headers: &HeaderMap, port: u16) -> bool {
    !headers.contains_key(header::ORIGIN)
        && headers.get_all(header::HOST).iter().count() == 1
        && headers.get(header::HOST).and_then(|h| h.to_str().ok()) == Some(format!("127.0.0.1:{port}").as_str())
}

async fn bounded<S, B>(stream: S) -> Result<Bytes, StatusCode>
where
    S: Stream<Item = Result<B, warp::Error>>,
    B: Buf,
{
    let read = stream
        .map_err(|_| StatusCode::BAD_REQUEST)
        .try_fold(BytesMut::new(), |mut acc, mut chunk| async move {
            if chunk.remaining() > MAX_BODY - acc.len() {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            acc.extend_from_slice(&chunk.copy_to_bytes(chunk.remaining()));
            Ok(acc)
        });
    tokio::time::timeout(Duration::from_secs(5), read)
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map(|b| b.freeze())
}

fn service(tools: tools::McpTools) -> Service {
    Service::new(
        move || Ok(tools.clone()),
        Default::default(),
        StreamableHttpServerConfig::default()
            .with_stateful_mode(false)
            .with_json_response(true)
            .with_sse_keep_alive(None),
    )
}

pub(crate) fn route(port: u16) -> impl Filter<Extract = (impl Reply,), Error = warp::Rejection> + Clone {
    route_with(
        port,
        tools::McpTools::default(),
        || async { crate::utils::resolve::is_resolve_done() && auth::enabled().await },
        |token| async move { auth::matches(&token).await },
    )
}

// Keep test credentials and profile fixtures out of user configuration and the keychain.
fn route_with<E, EF, A, AF>(
    port: u16,
    tools: tools::McpTools,
    enabled: E,
    authenticate: A,
) -> impl Filter<Extract = (impl Reply,), Error = warp::Rejection> + Clone
where
    E: Fn() -> EF + Clone + Send + Sync + 'static,
    EF: Future<Output = bool> + Send,
    A: Fn(String) -> AF + Clone + Send + Sync + 'static,
    AF: Future<Output = bool> + Send,
{
    let service = service(tools);
    warp::path!("mcp")
        .and(warp::method())
        .and(warp::header::headers_cloned())
        .and(warp::body::stream())
        .then(move |method: Method, headers: HeaderMap, stream| {
            let service = service.clone();
            let enabled = enabled.clone();
            let authenticate = authenticate.clone();
            async move {
                if !enabled().await {
                    return status(StatusCode::NOT_FOUND);
                }
                if !local_headers(&headers, port) {
                    return status(StatusCode::FORBIDDEN);
                }
                let bearer = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|h| h.to_str().ok())
                    .and_then(|s| s.strip_prefix("Bearer "));
                if headers.get_all(header::AUTHORIZATION).iter().count() != 1
                    || !authenticate(bearer.unwrap_or("").to_owned()).await
                {
                    let mut r = status(StatusCode::UNAUTHORIZED);
                    r.headers_mut()
                        .insert(header::WWW_AUTHENTICATE, header::HeaderValue::from_static("Bearer"));
                    return r;
                }
                if method != Method::POST {
                    return warp::reply::with_header(status(StatusCode::METHOD_NOT_ALLOWED), header::ALLOW, "POST")
                        .into_response();
                }
                let body = match bounded(stream).await {
                    Ok(b) => b,
                    Err(code) => return status(code),
                };
                dispatch(&service, &headers, body).await
            }
        })
}

async fn dispatch(service: &Service, headers: &HeaderMap, body: Bytes) -> warp::reply::Response {
    // Don't forward the bearer token (or any unrelated client headers) to SDK extensions.
    let mut request = Request::new(Full::new(body));
    *request.method_mut() = Method::POST;
    for key in ["accept", "content-type", "mcp-protocol-version"] {
        if let Some(v) = headers.get(key) {
            request.headers_mut().insert(key, v.clone());
        }
    }
    let (parts, body) = service.handle(request).await.into_parts();
    if !parts.status.is_success() {
        // SDK parse/version errors may quote untrusted request fields.
        return status(parts.status);
    }
    let Ok::<_, Infallible>(collected) = body.collect().await;
    Response::from_parts(parts, collected.to_bytes().into())
}

#[cfg(test)]
mod tests;
