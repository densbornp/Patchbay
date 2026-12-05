use std::sync::Arc;

use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::{ExecEvent, JobId, RunRequest, RunStatus, run_on_server};

/// Runs one job: the same command on many servers, at most `max_parallel` at a
/// time. Every server ends with exactly one [`ExecEvent::Finished`]; the job ends
/// with [`ExecEvent::JobDone`].
///
/// Cancelling `cancel` stops servers still waiting for a slot immediately and sends
/// `SIGTERM` to commands that are already running.
pub async fn run_job(
    job: JobId,
    requests: Vec<RunRequest>,
    max_parallel: usize,
    events: mpsc::Sender<ExecEvent>,
    cancel: CancellationToken,
) {
    let slots = Arc::new(Semaphore::new(max_parallel.max(1)));
    let mut tasks = JoinSet::new();
    // Which server each task belongs to, so a panicking task still gets a Finished event.
    let mut servers = std::collections::HashMap::new();

    for req in requests {
        let (slots, events, cancel) = (slots.clone(), events.clone(), cancel.clone());
        let server = req.server.id;
        let handle = tasks.spawn(async move {
            let _permit = tokio::select! {
                permit = slots.acquire_owned() => permit.expect("semaphore never closed"),
                _ = cancel.cancelled() => {
                    let _ = events.send(ExecEvent::Finished {
                        job,
                        server,
                        status: RunStatus::Cancelled,
                        duration: Default::default(),
                    }).await;
                    return;
                }
            };
            run_on_server(req, events, cancel).await;
        });
        servers.insert(handle.id(), server);
    }
    while let Some(result) = tasks.join_next_with_id().await {
        if let Err(e) = result {
            tracing::error!(error = %e, "server task panicked");
            if let Some(&server) = servers.get(&e.id()) {
                let _ = events
                    .send(ExecEvent::Finished {
                        job,
                        server,
                        status: RunStatus::Failed {
                            error: format!("internal error: {e}"),
                        },
                        duration: Default::default(),
                    })
                    .await;
            }
        }
    }
    let _ = events.send(ExecEvent::JobDone { job }).await;
}
