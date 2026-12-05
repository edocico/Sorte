//! Debounced background writer so interactive edits never block the UI thread while remaining
//! durable via synchronous `flush()` and clean `Drop`. A save that fails with an I/O error is kept
//! and retried, and each failure and recovery is reported through an [`IoReporter`].

use std::collections::HashMap;
use std::mem;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use sorte_core::{ListDoc, ListId};

use crate::{AppSettings, FailureKind, IoChannel, IoOp, IoReport, IoReporter, Store, StoreError};

/// Default trailing debounce delay before flushing pending edits to disk.
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(500);

/// Updates kept from failed saves are retried this many debounce delays after the flush that
/// failed: every 5 s with [`DEFAULT_DEBOUNCE`].
const RETRY_FACTOR: u32 = 10;

#[derive(Debug)]
enum WorkerCmd {
    ScheduleList(Box<ListDoc>),
    ScheduleSettings(AppSettings),
    Flush(Sender<Result<(), StoreError>>),
    Shutdown(Sender<Result<(), StoreError>>),
}

/// Coalesces rapid list and settings updates on a dedicated background I/O thread.
///
/// An update whose save fails with an I/O error is kept and retried every 10 debounce delays,
/// until it is saved or a newer update of the same file replaces it. One that fails otherwise,
/// because the document does not validate or serialize, is dropped. The worker reports each
/// failure once, and each recovery, through its [`IoReporter`].
#[derive(Debug)]
pub struct AutosaveWorker {
    tx: Option<Sender<WorkerCmd>>,
    handle: Option<JoinHandle<()>>,
}

impl AutosaveWorker {
    /// Spawns a background worker with [`DEFAULT_DEBOUNCE`] (500 ms) whose reports nobody
    /// receives. Failed saves are still kept and retried.
    pub fn new(store: Store) -> Self {
        Self::with_reporter(store, IoChannel::new(|| {}).reporter)
    }

    /// Spawns a background worker with [`DEFAULT_DEBOUNCE`] (500 ms) that reports failed and
    /// recovered saves through `reporter`.
    pub fn with_reporter(store: Store, reporter: IoReporter) -> Self {
        Self::with_debounce(store, DEFAULT_DEBOUNCE, reporter)
    }

    /// Spawns a background worker with a custom debounce interval (useful in tests). It retries
    /// failed saves every 10 × `debounce` and reports through `reporter`.
    pub fn with_debounce(store: Store, debounce: Duration, reporter: IoReporter) -> Self {
        let (tx, rx) = mpsc::channel();
        let worker = Worker::new(store, reporter);
        let handle = thread::Builder::new()
            .name("sorte-autosave".to_owned())
            .spawn(move || worker.run(&rx, debounce))
            .expect("spawn autosave worker thread");
        Self { tx: Some(tx), handle: Some(handle) }
    }

    /// Queues a list update to be persisted once the debounce window settles (coalescing repeated edits per `ListId`).
    pub fn schedule_list(&self, doc: ListDoc) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCmd::ScheduleList(Box::new(doc)));
        }
    }

    /// Queues an `AppSettings` update to be persisted once the debounce window settles.
    pub fn schedule_settings(&self, settings: AppSettings) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCmd::ScheduleSettings(settings));
        }
    }

    /// Writes every queued list and settings update, and every update kept from a failed save,
    /// atomically to disk, blocking until done, and returns the first error. Updates whose save
    /// fails with an I/O error are kept for the next attempt. The reports this flush causes are
    /// sent before it returns.
    pub fn flush(&self) -> Result<(), StoreError> {
        let Some(tx) = &self.tx else {
            return Err(StoreError::WorkerStopped);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(WorkerCmd::Flush(reply_tx)).map_err(|_| StoreError::WorkerStopped)?;
        reply_rx.recv().map_err(|_| StoreError::WorkerStopped)?
    }
}

impl Drop for AutosaveWorker {
    /// Writes the updates queued since the last flush, once, and stops the thread. Updates kept
    /// from a failed save are dropped unwritten: a [`flush`](Self::flush) just before makes one
    /// last attempt at them.
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx.send(WorkerCmd::Shutdown(reply_tx)).is_ok() {
                let _ = reply_rx.recv();
            }
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The worker thread's state: what it still has to write, and which saves are failing.
struct Worker {
    store: Store,
    reporter: IoReporter,
    /// Updates queued since the last flush.
    scheduled: Pending,
    /// Updates whose last save failed with an I/O error. The next flush writes them again,
    /// unless a newer update of the same file replaces them.
    retrying: Pending,
    /// The saves whose last attempt failed, with the kind of failure last reported.
    failing: HashMap<IoOp, FailureKind>,
}

/// Settings and list updates waiting to be written, the latest one per file.
#[derive(Default)]
struct Pending {
    settings: Option<AppSettings>,
    lists: HashMap<ListId, ListDoc>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.settings.is_none() && self.lists.is_empty()
    }
}

impl Worker {
    fn new(store: Store, reporter: IoReporter) -> Self {
        Self { store, reporter, scheduled: Pending::default(), retrying: Pending::default(), failing: HashMap::new() }
    }

    fn run(mut self, rx: &mpsc::Receiver<WorkerCmd>, debounce: Duration) {
        let retry_delay = debounce * RETRY_FACTOR;
        let mut deadline: Option<Instant> = None;

        loop {
            let cmd = match deadline {
                Some(target) => {
                    let wait = target.saturating_duration_since(Instant::now());
                    match rx.recv_timeout(wait) {
                        Ok(cmd) => cmd,
                        Err(RecvTimeoutError::Timeout) => {
                            let _ = self.flush();
                            deadline = self.retry_deadline(retry_delay);
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                None => match rx.recv() {
                    Ok(cmd) => cmd,
                    Err(_) => break,
                },
            };

            match cmd {
                WorkerCmd::ScheduleList(doc) => {
                    self.scheduled.lists.insert(doc.id, *doc);
                    deadline = Some(Instant::now() + debounce);
                }
                WorkerCmd::ScheduleSettings(settings) => {
                    self.scheduled.settings = Some(settings);
                    deadline = Some(Instant::now() + debounce);
                }
                WorkerCmd::Flush(reply) => {
                    let res = self.flush();
                    deadline = self.retry_deadline(retry_delay);
                    let _ = reply.send(res);
                }
                WorkerCmd::Shutdown(reply) => {
                    let res = self.flush_final();
                    let _ = reply.send(res);
                    break;
                }
            }
        }

        let _ = self.flush_final();
    }

    /// When to retry the updates kept from failed saves: `delay` from now, or never when there
    /// are none.
    fn retry_deadline(&self, delay: Duration) -> Option<Instant> {
        (!self.retrying.is_empty()).then(|| Instant::now() + delay)
    }

    /// Writes the updates queued since the last flush and those kept from failed saves, and
    /// keeps the ones whose save fails with an I/O error for the next flush. Returns the first
    /// error.
    fn flush(&mut self) -> Result<(), StoreError> {
        let mut batch = mem::take(&mut self.retrying);
        let scheduled = mem::take(&mut self.scheduled);
        // A newer update of a file replaces the one kept for it.
        batch.settings = scheduled.settings.or(batch.settings);
        batch.lists.extend(scheduled.lists);
        let (result, kept) = self.write(batch);
        self.retrying = kept;
        result
    }

    /// The flush before the thread stops: writes the updates queued since the last flush, once.
    /// Those kept from failed saves are dropped unwritten, since the last flush already made its
    /// attempt at them, and a save that fails now is not kept.
    fn flush_final(&mut self) -> Result<(), StoreError> {
        self.retrying = Pending::default();
        let scheduled = mem::take(&mut self.scheduled);
        let (result, _unwritten) = self.write(scheduled);
        result
    }

    /// Writes `batch`, settings first, and reports each save whose outcome changed. Returns the
    /// first error, and the updates whose save failed with an I/O error, which a retry can fix.
    fn write(&mut self, batch: Pending) -> (Result<(), StoreError>, Pending) {
        let mut first_err: Option<StoreError> = None;
        let mut kept = Pending::default();

        if let Some(settings) = batch.settings {
            let result = self.store.save_settings(&settings);
            if let Err(err) = self.record(IoOp::SaveSettings, result) {
                if worth_retrying(&err) {
                    kept.settings = Some(settings);
                }
                first_err.get_or_insert(err);
            }
        }

        for (id, doc) in batch.lists {
            let result = self.store.save_list(&doc);
            if let Err(err) = self.record(IoOp::SaveList(id), result) {
                if worth_retrying(&err) {
                    kept.lists.insert(id, doc);
                }
                first_err.get_or_insert(err);
            }
        }

        let result = match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        };
        (result, kept)
    }

    /// Notes the outcome of one save of `op` and reports a change: [`IoReport::Failed`] when it
    /// fails for the first time or in another way than the last time, and [`IoReport::Recovered`]
    /// when it succeeds after failing. Returns `result` unchanged.
    fn record(&mut self, op: IoOp, result: Result<(), StoreError>) -> Result<(), StoreError> {
        match &result {
            Ok(()) => {
                if self.failing.remove(&op).is_some() {
                    self.reporter.report(IoReport::Recovered { op });
                }
            }
            Err(err) => {
                let kind = err.failure_kind();
                if self.failing.insert(op, kind) != Some(kind) {
                    self.reporter.report(IoReport::Failed { op, path: err.path().map(Path::to_path_buf), kind });
                }
            }
        }
        result
    }
}

/// Whether a retry can fix a failed save: only an I/O error may go away by itself. A document
/// that does not validate or serialize fails the same way every time.
fn worth_retrying(err: &StoreError) -> bool {
    matches!(err.failure_kind(), FailureKind::Io(_))
}
