use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use config::model::ActionNode;
use executor::PressflowExecutor;

const WM_QUEUE_CAPACITY: usize = 16;

type LastActionEntry = (u64, ActionNode, Option<String>);

#[derive(Clone, Default)]
pub(crate) struct LastActionSlot {
    next_seq: Arc<AtomicU64>,
    inner: Arc<Mutex<Option<LastActionEntry>>>,
}

impl LastActionSlot {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn next_seq(&self) -> u64 {
        self.next_seq.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn record_if_newer(&self, seq: u64, action: ActionNode, input: Option<String>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_none_or(|(prev, _, _)| seq >= *prev) {
            *guard = Some((seq, action, input));
        }
    }

    pub(crate) fn record(&self, action: ActionNode, input: Option<String>) {
        let seq = self.next_seq();
        self.record_if_newer(seq, action, input);
    }

    pub(crate) fn get(&self) -> Option<(ActionNode, Option<String>)> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|(_, action, input)| (action.clone(), input.clone()))
    }
}
type ReplySender = mpsc::SyncSender<Result<(), String>>;

enum WmJobReply {
    FireAndForget,
    RequestReply(ReplySender),
}

struct WmDispatchJob {
    executor: PressflowExecutor,
    action: ActionNode,
    input: Option<String>,
    seq: u64,
    last_action: LastActionSlot,
    reply: WmJobReply,
    done: Option<DoneGuard>,
}

impl WmDispatchJob {
    fn take_reply(&mut self) -> Option<ReplySender> {
        match std::mem::replace(&mut self.reply, WmJobReply::FireAndForget) {
            WmJobReply::FireAndForget => None,
            WmJobReply::RequestReply(reply) => Some(reply),
        }
    }

    fn send_result(&mut self, result: Result<(), String>) {
        send_reply(self.take_reply(), result);
    }
}

struct DoneGuard(Option<calloop::channel::Sender<()>>);

impl DoneGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for WmDispatchJob {
    fn drop(&mut self) {
        if let Some(reply) = self.take_reply() {
            send_reply(
                Some(reply),
                Err("wm worker stopped before executing action".into()),
            );
        }
    }
}

impl Drop for DoneGuard {
    fn drop(&mut self) {
        if let Some(done_tx) = self.0.take()
            && let Err(err) = done_tx.send(())
        {
            eprintln!("[daemon] failed to notify WM job completion: {err}");
        }
    }
}

fn send_reply(reply: Option<ReplySender>, result: Result<(), String>) {
    if let Some(reply) = reply
        && let Err(err) = reply.send(result)
    {
        eprintln!("[daemon] wm reply receiver dropped before delivery: {err}");
    }
}

fn worker_loop(rx: mpsc::Receiver<WmDispatchJob>, shutdown: Arc<AtomicBool>) {
    while let Ok(mut job) = rx.recv() {
        if shutdown.load(Ordering::Acquire) {
            eprintln!("[daemon] canceling queued wm action during shutdown");
            job.send_result(Err("daemon shutting down; wm action canceled".into()));
            continue;
        }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            job.executor
                .execute_with_input(&job.action, job.input.as_deref())
        }))
        .map_err(|payload| {
            let msg = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("unknown panic");
            format!("wm action panicked: {msg}")
        })
        .and_then(|inner| inner.map(|_| ()).map_err(|err| err.to_string()));
        match &res {
            Ok(()) => {
                job.last_action
                    .record_if_newer(job.seq, job.action.clone(), job.input.clone());
            }
            Err(err) => {
                eprintln!("[daemon] wm action execution failed: {err}");
            }
        }
        job.send_result(res);
    }
}

pub(crate) struct WmDispatcher {
    tx: Option<mpsc::SyncSender<WmDispatchJob>>,
    worker: Option<JoinHandle<()>>,
    shutdown: Arc<AtomicBool>,
    in_flight: usize,
}

impl WmDispatcher {
    pub(crate) fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel::<WmDispatchJob>(WM_QUEUE_CAPACITY);
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shutdown = Arc::clone(&shutdown);
        let worker = thread::Builder::new()
            .name("pressflow-wm-worker".into())
            .spawn(move || worker_loop(rx, worker_shutdown));
        match worker {
            Ok(worker) => Self {
                tx: Some(tx),
                worker: Some(worker),
                shutdown,
                in_flight: 0,
            },
            Err(err) => {
                eprintln!("[daemon] failed to spawn WM worker: {err}");
                Self {
                    tx: None,
                    worker: None,
                    shutdown,
                    in_flight: 0,
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight
    }

    pub(crate) fn dispatch(
        &mut self,
        executor: PressflowExecutor,
        action: ActionNode,
        input: Option<String>,
        last_action: LastActionSlot,
        reply: Option<ReplySender>,
        done_tx: Option<calloop::channel::Sender<()>>,
    ) {
        let Some(wm_tx) = self.tx.clone() else {
            let msg = "wm worker unavailable";
            eprintln!("[daemon] {msg}");
            send_reply(reply, Err(msg.into()));
            return;
        };
        let done = done_tx.map(|tx| DoneGuard(Some(tx)));
        let tracked = done.is_some();
        let reply = match reply {
            Some(reply) => WmJobReply::RequestReply(reply),
            None => WmJobReply::FireAndForget,
        };
        let seq = last_action.next_seq();
        let job = WmDispatchJob {
            executor,
            action,
            input,
            seq,
            last_action,
            reply,
            done,
        };
        match wm_tx.try_send(job) {
            Ok(()) => {
                if tracked {
                    self.in_flight += 1;
                }
            }
            Err(err) => {
                let (msg, mut job) = match err {
                    mpsc::TrySendError::Full(job) => {
                        ("wm action queue is full; dropping request", job)
                    }
                    mpsc::TrySendError::Disconnected(job) => ("wm worker channel closed", job),
                };
                eprintln!("[daemon] {msg}");
                if let Some(done) = job.done.as_mut() {
                    done.disarm();
                }
                job.send_result(Err(msg.into()));
            }
        }
    }

    /// Returns `None` for a stray completion, otherwise the remaining in-flight
    /// count after decrementing.
    pub(crate) fn complete_one(&mut self) -> Option<usize> {
        if self.in_flight == 0 {
            return None;
        }
        self.in_flight -= 1;
        Some(self.in_flight)
    }

    pub(crate) fn shutdown(&mut self, timeout: Duration) {
        self.shutdown.store(true, Ordering::Release);
        self.tx = None;
        let Some(worker) = self.worker.take() else {
            return;
        };
        let deadline = Instant::now() + timeout;
        loop {
            if worker.is_finished() {
                if worker.join().is_err() {
                    eprintln!("[daemon] WM worker thread panicked");
                }
                return;
            }
            let now = Instant::now();
            if now >= deadline {
                eprintln!(
                    "[daemon] warning: timed out after {timeout:?} waiting for WM worker to finish"
                );
                return;
            }
            let remaining = deadline.saturating_duration_since(now);
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }
}

impl Drop for WmDispatcher {
    fn drop(&mut self) {
        if self.worker.is_some() || self.tx.is_some() {
            self.shutdown(Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
#[path = "wm_worker_tests.rs"]
mod tests;
