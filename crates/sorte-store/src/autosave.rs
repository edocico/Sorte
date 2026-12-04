//! Debounced background writer so interactive edits never block the UI thread while remaining
//! durable via synchronous `flush()` and clean `Drop`.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use sorte_core::{ListDoc, ListId};

use crate::{AppSettings, Store, StoreError};

/// Default trailing debounce delay before flushing pending edits to disk.
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(500);

#[derive(Debug)]
enum WorkerCmd {
    ScheduleList(Box<ListDoc>),
    ScheduleSettings(AppSettings),
    Flush(Sender<Result<(), StoreError>>),
    Shutdown(Sender<Result<(), StoreError>>),
}

/// Coalesces rapid list and settings updates on a dedicated background I/O thread.
#[derive(Debug)]
pub struct AutosaveWorker {
    tx: Option<Sender<WorkerCmd>>,
    handle: Option<JoinHandle<()>>,
}

impl AutosaveWorker {
    /// Spawns a background worker with [`DEFAULT_DEBOUNCE`] (500 ms).
    pub fn new(store: Store) -> Self {
        Self::with_debounce(store, DEFAULT_DEBOUNCE)
    }

    /// Spawns a background worker with a custom debounce interval (useful in tests).
    pub fn with_debounce(store: Store, debounce: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("sorte-autosave".to_owned())
            .spawn(move || worker_loop(&store, &rx, debounce))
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

    /// Blocks until every queued list and settings update has been flushed atomically to disk.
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

fn worker_loop(store: &Store, rx: &mpsc::Receiver<WorkerCmd>, debounce: Duration) {
    let mut pending_lists: HashMap<ListId, ListDoc> = HashMap::new();
    let mut pending_settings: Option<AppSettings> = None;
    let mut deadline: Option<Instant> = None;

    loop {
        let cmd = match deadline {
            Some(target) => {
                let wait = target.saturating_duration_since(Instant::now());
                match rx.recv_timeout(wait) {
                    Ok(cmd) => cmd,
                    Err(RecvTimeoutError::Timeout) => {
                        let _ = flush_pending(store, &mut pending_lists, &mut pending_settings);
                        deadline = None;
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
                pending_lists.insert(doc.id, *doc);
                deadline = Some(Instant::now() + debounce);
            }
            WorkerCmd::ScheduleSettings(settings) => {
                pending_settings = Some(settings);
                deadline = Some(Instant::now() + debounce);
            }
            WorkerCmd::Flush(reply) => {
                let res = flush_pending(store, &mut pending_lists, &mut pending_settings);
                deadline = None;
                let _ = reply.send(res);
            }
            WorkerCmd::Shutdown(reply) => {
                let res = flush_pending(store, &mut pending_lists, &mut pending_settings);
                let _ = reply.send(res);
                break;
            }
        }
    }

    let _ = flush_pending(store, &mut pending_lists, &mut pending_settings);
}

fn flush_pending(
    store: &Store,
    pending_lists: &mut HashMap<ListId, ListDoc>,
    pending_settings: &mut Option<AppSettings>,
) -> Result<(), StoreError> {
    let mut first_err: Option<StoreError> = None;

    if let Some(settings) = pending_settings.take()
        && let Err(err) = store.save_settings(&settings)
    {
        first_err.get_or_insert(err);
    }

    for (_, doc) in pending_lists.drain() {
        if let Err(err) = store.save_list(&doc) {
            first_err.get_or_insert(err);
        }
    }

    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}
