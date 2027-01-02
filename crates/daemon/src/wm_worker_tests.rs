use super::*;
use config::{action::WmAction, model::ActionOptions};
use executor::{
    ExecutorConfig,
    wm_adapter::{WmAdapter, WmBackendKind},
};
use pressflow_core::ExecutionError;

struct BlockingWmAdapter {
    started: mpsc::Sender<()>,
    release: Mutex<Option<mpsc::Receiver<()>>>,
}

impl WmAdapter for BlockingWmAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Hyprland
    }

    fn execute(&self, _action: WmAction) -> Result<(), ExecutionError> {
        let _ = self.started.send(());
        if let Some(release) = self.release.lock().unwrap().take() {
            let _ = release.recv();
        }
        Ok(())
    }
}

struct PanicWmAdapter;

impl WmAdapter for PanicWmAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Hyprland
    }

    fn execute(&self, _action: WmAction) -> Result<(), ExecutionError> {
        panic!("boom");
    }
}

struct ErrorWmAdapter;

impl WmAdapter for ErrorWmAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Hyprland
    }

    fn execute(&self, _action: WmAction) -> Result<(), ExecutionError> {
        Err(ExecutionError::CommandFailed("mock failure".into()))
    }
}

struct OkWmAdapter;

impl WmAdapter for OkWmAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Hyprland
    }

    fn execute(&self, _action: WmAction) -> Result<(), ExecutionError> {
        Ok(())
    }
}

fn test_config() -> ExecutorConfig {
    ExecutorConfig {
        default_terminal: "true".into(),
        allow_external_url_triggers: false,
    }
}

fn test_executor() -> PressflowExecutor {
    PressflowExecutor::new(test_config())
}

fn wm_executor(adapter: Arc<dyn WmAdapter>) -> PressflowExecutor {
    PressflowExecutor::with_wm_adapter(test_config(), adapter)
}

fn test_action(command: &str) -> ActionNode {
    ActionNode {
        command: command.into(),
        label: "Test".into(),
        options: ActionOptions::default(),
    }
}

fn test_slot() -> LastActionSlot {
    LastActionSlot::new()
}

fn wait_for_completion(done_rx: &calloop::channel::Channel<()>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if done_rx.try_recv().is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    false
}

fn count_completions(done_rx: &calloop::channel::Channel<()>) -> usize {
    let mut completions = 0;
    while done_rx.try_recv().is_ok() {
        completions += 1;
    }
    completions
}

fn blocking_dispatcher() -> (
    WmDispatcher,
    Arc<dyn WmAdapter>,
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
) {
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let adapter = Arc::new(BlockingWmAdapter {
        started: started_tx,
        release: Mutex::new(Some(release_rx)),
    });
    (WmDispatcher::new(), adapter, started_rx, release_tx)
}

#[test]
fn stray_completion_is_rejected_without_underflow() {
    let mut dispatcher = WmDispatcher::new();
    assert_eq!(dispatcher.complete_one(), None);
    assert_eq!(dispatcher.in_flight(), 0);
}

#[test]
fn dispatched_job_reports_completion_and_is_not_dropped_while_another_is_in_flight() {
    let mut dispatcher = WmDispatcher::new();
    let (done_tx, done_rx) = calloop::channel::channel();
    dispatcher.in_flight = 1;

    dispatcher.dispatch(
        test_executor(),
        test_action("cmd:true"),
        None,
        test_slot(),
        None,
        Some(done_tx),
    );
    assert_eq!(dispatcher.in_flight(), 2);
    assert!(wait_for_completion(&done_rx, Duration::from_secs(2)));
    assert_eq!(dispatcher.complete_one(), Some(1));
    assert_eq!(dispatcher.complete_one(), Some(0));
    dispatcher.shutdown(Duration::from_secs(2));
}

#[test]
fn panic_is_reported_and_completion_is_still_sent() {
    let mut dispatcher = WmDispatcher::new();
    let (done_tx, done_rx) = calloop::channel::channel();
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let slot = test_slot();
    let adapter: Arc<dyn WmAdapter> = Arc::new(PanicWmAdapter);

    dispatcher.dispatch(
        wm_executor(adapter),
        test_action("wm:focus_left"),
        None,
        slot.clone(),
        Some(reply_tx),
        Some(done_tx.clone()),
    );
    assert_eq!(dispatcher.in_flight(), 1);
    assert!(wait_for_completion(&done_rx, Duration::from_secs(2)));
    let reply = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(reply, Err(msg) if msg.contains("panicked: boom")));
    assert!(slot.get().is_none());
    assert_eq!(dispatcher.complete_one(), Some(0));

    let (ok_reply_tx, ok_reply_rx) = mpsc::sync_channel(1);
    let ok_action = test_action("wm:focus_right");
    dispatcher.dispatch(
        wm_executor(Arc::new(OkWmAdapter)),
        ok_action.clone(),
        Some("ctx".into()),
        slot.clone(),
        Some(ok_reply_tx),
        Some(done_tx),
    );
    assert!(wait_for_completion(&done_rx, Duration::from_secs(2)));
    assert!(matches!(
        ok_reply_rx.recv_timeout(Duration::from_secs(1)),
        Ok(Ok(()))
    ));
    let recorded = slot.get();
    assert_eq!(
        recorded
            .as_ref()
            .map(|(a, i)| (a.command.as_str(), i.as_deref())),
        Some((ok_action.command.as_str(), Some("ctx")))
    );
    assert_eq!(dispatcher.complete_one(), Some(0));
    dispatcher.shutdown(Duration::from_secs(2));
}

#[test]
fn error_is_reported_without_updating_last_action() {
    let mut dispatcher = WmDispatcher::new();
    let (done_tx, done_rx) = calloop::channel::channel();
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let slot = test_slot();

    dispatcher.dispatch(
        wm_executor(Arc::new(ErrorWmAdapter)),
        test_action("wm:focus_left"),
        None,
        slot.clone(),
        Some(reply_tx),
        Some(done_tx),
    );
    assert!(wait_for_completion(&done_rx, Duration::from_secs(2)));
    let reply = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(reply, Err(msg) if msg.contains("mock failure")));
    assert!(slot.get().is_none());
    assert_eq!(dispatcher.complete_one(), Some(0));
    dispatcher.shutdown(Duration::from_secs(2));
}

#[test]
fn shutdown_returns_after_timeout_when_worker_is_blocked() {
    let (mut dispatcher, adapter, started_rx, release_tx) = blocking_dispatcher();
    dispatcher.dispatch(
        wm_executor(adapter),
        test_action("wm:focus_left"),
        None,
        test_slot(),
        None,
        None,
    );
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("blocking job should start");

    let start = Instant::now();
    dispatcher.shutdown(Duration::from_millis(50));
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "shutdown should return promptly after timeout, took {elapsed:?}"
    );
    let _ = release_tx.send(());
}

#[test]
fn shutdown_cancels_queued_jobs_and_replies_errors() {
    let (mut dispatcher, adapter, started_rx, release_tx) = blocking_dispatcher();
    let (done_tx, done_rx) = calloop::channel::channel();
    let (first_reply_tx, first_reply_rx) = mpsc::sync_channel(1);
    dispatcher.dispatch(
        wm_executor(adapter.clone()),
        test_action("wm:focus_left"),
        None,
        test_slot(),
        Some(first_reply_tx),
        Some(done_tx.clone()),
    );
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("first job should start");

    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    dispatcher.dispatch(
        wm_executor(adapter),
        test_action("wm:focus_left"),
        None,
        test_slot(),
        Some(reply_tx),
        Some(done_tx),
    );
    let shutdown_flag = Arc::clone(&dispatcher.shutdown);
    let shutdown_thread = thread::spawn(move || {
        dispatcher.shutdown(Duration::from_secs(3));
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while !shutdown_flag.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "shutdown did not set its flag before timeout"
        );
        thread::yield_now();
    }
    let _ = release_tx.send(());
    shutdown_thread.join().unwrap();

    assert!(matches!(
        first_reply_rx.recv_timeout(Duration::from_secs(1)),
        Ok(Ok(()))
    ));
    let reply = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(reply, Err(msg) if msg.contains("shutting down")));
    assert_eq!(count_completions(&done_rx), 2);
}

#[test]
fn full_queue_is_rejected_without_tracking_or_completion_spam() {
    let (mut dispatcher, adapter, started_rx, release_tx) = blocking_dispatcher();
    let (done_tx, done_rx) = calloop::channel::channel();
    dispatcher.dispatch(
        wm_executor(adapter.clone()),
        test_action("wm:focus_left"),
        None,
        test_slot(),
        None,
        Some(done_tx.clone()),
    );
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("blocking job should start");
    for _ in 0..WM_QUEUE_CAPACITY {
        dispatcher.dispatch(
            wm_executor(adapter.clone()),
            test_action("wm:focus_left"),
            None,
            test_slot(),
            None,
            Some(done_tx.clone()),
        );
    }
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    dispatcher.dispatch(
        wm_executor(adapter),
        test_action("wm:focus_left"),
        None,
        test_slot(),
        Some(reply_tx),
        Some(done_tx),
    );
    assert_eq!(dispatcher.in_flight(), WM_QUEUE_CAPACITY + 1);
    let reply = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(reply, Err(msg) if msg.contains("queue is full")));
    let _ = release_tx.send(());
    dispatcher.shutdown(Duration::from_secs(3));
    assert_eq!(count_completions(&done_rx), WM_QUEUE_CAPACITY + 1);
}

#[test]
fn dispatch_after_shutdown_errors_without_starting_job() {
    let mut dispatcher = WmDispatcher::new();
    dispatcher.shutdown(Duration::from_secs(1));
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = calloop::channel::channel();
    dispatcher.dispatch(
        test_executor(),
        test_action("cmd:true"),
        None,
        test_slot(),
        Some(reply_tx),
        Some(done_tx),
    );
    let reply = reply_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(reply, Err(msg) if msg.contains("unavailable")));
    assert_eq!(dispatcher.in_flight(), 0);
    assert_eq!(count_completions(&done_rx), 0);
}
