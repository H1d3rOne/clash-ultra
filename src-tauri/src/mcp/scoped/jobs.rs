//! One bounded, cancellable batch shared by all token holders. No arbitrary URL or listeners.
use super::{label, page};
use crate::{config::Config, core::handle::Handle, mcp::auth};
use futures::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;

static JOB: Mutex<Option<Job>> = Mutex::new(None);
struct Job {
    id: String,
    revision: String,
    total: usize,
    results: Vec<ProbeResult>,
    state: &'static str,
    started: Instant,
    worker: JoinHandle<()>,
}
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ProbeResult {
    node_id: String,
    name: String,
    latency_ms: Option<u32>,
    status: &'static str,
    #[serde(skip)]
    position: usize,
}

impl ProbeResult {
    fn rank(&self) -> (bool, u32, usize) {
        (
            self.latency_ms.is_none(),
            self.latency_ms.unwrap_or_default(),
            self.position,
        )
    }
}

pub(in crate::mcp) fn clear() {
    if let Some(job) = JOB.lock().unwrap_or_else(|e| e.into_inner()).take() {
        job.worker.abort();
    }
}
pub(super) fn start(
    revision: String,
    nodes: Vec<(String, String)>,
    generation: String,
    uid: String,
    port: Option<String>,
) -> Result<Value, &'static str> {
    start_with(revision, nodes, move |name| {
        let generation = generation.clone();
        let uid = uid.clone();
        let port = port.clone();
        async move {
            if !auth::tests_allowed().await || Config::runtime().await.data_arc().generation.as_str() != generation {
                return (None, "stale");
            }
            let app = Config::app_config().await.data_arc();
            let profiles = Config::profiles().await.data_arc();
            if super::scope_selection(&app, &profiles, &uid, port.as_deref()).is_err() {
                return (None, "stale");
            }
            let result = tokio::time::timeout(Duration::from_secs(5), async {
                Handle::mihomo()
                    .await
                    .delay_proxy_by_name(&name, "https://www.gstatic.com/generate_204", 4000)
                    .await
            })
            .await;
            match result {
                Ok(Ok(d)) if d.delay > 0 => (Some(d.delay), "ok"),
                Err(_) => (None, "timeout"),
                _ => (None, "failed"),
            }
        }
    })
}

fn start_with<F, Fut>(revision: String, nodes: Vec<(String, String)>, probe: F) -> Result<Value, &'static str>
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = (Option<u32>, &'static str)> + Send,
{
    let mut slot = JOB.lock().map_err(|_| "Test service unavailable")?;
    if slot.as_ref().is_some_and(|j| j.state == "running") {
        return Err("A node test is already running");
    }
    let id = nanoid::nanoid!();
    let worker_id = id.clone();
    let total = nodes.len();
    let worker = tokio::spawn(async move {
        let mut work = stream::iter(nodes.into_iter().enumerate())
            .map(|(position, (id, name))| {
                let display = label(&name);
                let future = probe(name);
                async move {
                    let (ms, status) = future.await;
                    ProbeResult {
                        node_id: id,
                        name: display,
                        latency_ms: ms,
                        status,
                        position,
                    }
                }
            })
            .buffer_unordered(4);
        while let Some(row) = work.next().await {
            let Ok(mut slot) = JOB.lock() else { return };
            let Some(job) = slot.as_mut().filter(|j| j.id == worker_id && j.state == "running") else {
                return;
            };
            job.results.push(row);
            if job.results.len() == job.total {
                job.state = "complete";
            }
        }
    });
    *slot = Some(Job {
        id: id.clone(),
        revision: revision.clone(),
        total,
        results: Vec::new(),
        state: "running",
        started: Instant::now(),
        worker,
    });
    Ok(json!({"jobId":id,"revision":revision,"total":total}))
}
impl Job {
    fn current(&self, id: &str) -> bool {
        self.id == id && self.started.elapsed() < Duration::from_secs(600)
    }
}
pub(super) fn fastest(id: &str, revision: &str) -> Result<(String, u32), &'static str> {
    let slot = JOB.lock().map_err(|_| "Test service unavailable")?;
    let job = slot
        .as_ref()
        .filter(|j| j.current(id) && j.revision == revision)
        .ok_or("Test expired, replaced or from another group revision")?;
    if job.state != "complete" {
        return Err("A completed test job is required");
    }
    job.results
        .iter()
        .filter(|r| r.status == "ok")
        .min_by_key(|r| r.rank())
        .and_then(|r| Some((r.node_id.clone(), r.latency_ms?)))
        .ok_or("No successful node in this job")
}
pub(super) fn inspect(args: &Value, cancel: bool) -> Result<Value, &'static str> {
    let mut slot = JOB.lock().map_err(|_| "Test service unavailable")?;
    let job = slot
        .as_mut()
        .filter(|j| args["jobId"].as_str().is_some_and(|id| j.current(id)))
        .ok_or("Unknown or expired job")?;
    if cancel && job.state == "running" {
        job.worker.abort();
        job.state = "cancelled";
    }
    let mut rows = job.results.clone();
    rows.sort_by_key(ProbeResult::rank);
    let mut out = page(args, rows.into_iter().map(|r| json!(r)));
    out["revision"] = json!(job.revision);
    out["status"] = json!(job.state);
    out["total"] = json!(job.total);
    out["finished"] = json!(job.results.len());
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    async fn completed(launch: &Value) -> Value {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let v = inspect(launch, false).unwrap();
                if v["status"] == "complete" {
                    break v;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    }
    #[tokio::test]
    async fn job_ranks_pages_cancels_and_clears_without_network() {
        let nodes = [("a", "slow"), ("b", "fast"), ("c", "token=fixture"), ("d", "tied")]
            .map(|(id, n)| (id.to_owned(), n.to_owned()))
            .to_vec();
        let launch = start_with("rev".into(), nodes.clone(), |name| async move {
            match name.as_str() {
                "fast" => {
                    tokio::task::yield_now().await;
                    (Some(7), "ok")
                }
                "tied" => (Some(7), "ok"),
                "slow" => (Some(70), "ok"),
                _ => (None, "failed"),
            }
        })
        .unwrap();
        let result = completed(&launch).await;
        let id = launch["jobId"].as_str().unwrap();
        assert_eq!(fastest(id, "rev").unwrap(), ("b".into(), 7));
        assert!(fastest(id, "other-port-revision").is_err());
        assert!(fastest("other-job", "rev").is_err());
        assert_eq!(result["revision"], "rev");
        assert_eq!(result["items"][0]["nodeId"], "b");
        assert_eq!(result["items"][1]["nodeId"], "d");
        assert!(result["items"][3]["latencyMs"].is_null());
        assert!(!result.to_string().contains("token=fixture"));
        let page = inspect(&json!({"jobId":launch["jobId"],"offset":1,"limit":1}), false).unwrap();
        assert_eq!(page["items"][0]["nodeId"], "d");
        assert_eq!(page["nextOffset"], 2);
        let pending = start_with("rev".into(), nodes.clone(), |_| std::future::pending()).unwrap();
        let pending_id = pending["jobId"].as_str().unwrap();
        assert!(fastest(pending_id, "rev").is_err());
        assert!(fastest(id, "rev").is_err());
        assert!(inspect(&launch, false).is_err());
        assert!(start_with("rev".into(), nodes, |_| std::future::pending()).is_err());
        assert_eq!(inspect(&pending, true).unwrap()["status"], "cancelled");
        assert!(fastest(pending_id, "rev").is_err());
        let failed = start_with("rev".into(), vec![("x".into(), "x".into())], |_| {
            std::future::ready((None, "timeout"))
        })
        .unwrap();
        completed(&failed).await;
        assert!(fastest(failed["jobId"].as_str().unwrap(), "rev").is_err());
        clear();
        assert!(inspect(&pending, false).is_err());
    }
}
