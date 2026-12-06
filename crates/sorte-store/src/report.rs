//! Reports from background I/O to the UI thread: which operations failed and which recovered.
//! An I/O thread sends each [`IoReport`] through an [`IoReporter`], whose wake closure then tells
//! the UI thread to drain [`IoChannel::reports`].

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use sorte_core::ListId;

use crate::FailureKind;

/// A background I/O operation whose failures the UI is told about.
///
/// Later jobs, such as imports, exports and asset copies, add their own variants. Those that
/// write into the data folder run on the autosave thread, so they stay ordered with list saves;
/// heavy work runs on another thread and reports through a clone of the [`IoReporter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IoOp {
    /// Saving `settings.json`.
    SaveSettings,
    /// Saving a list to `lists/<id>.json`.
    SaveList(ListId),
}

/// A change in how an [`IoOp`] fares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IoReport {
    /// The operation failed: for the first time, or in another way than the last time.
    Failed {
        /// The operation that failed.
        op: IoOp,
        /// The file or folder the failure is about, when the error names one.
        path: Option<PathBuf>,
        /// What kind of failure it is.
        kind: FailureKind,
    },
    /// The operation succeeded after failing.
    Recovered {
        /// The operation that recovered.
        op: IoOp,
    },
}

/// The sending half of an [`IoChannel`]: each I/O thread reports through a clone of it.
#[derive(Clone)]
pub struct IoReporter {
    tx: mpsc::Sender<IoReport>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl IoReporter {
    /// Queues `report` for the UI thread, then calls the wake closure so the UI thread drains
    /// the queue. Once the receiving half is gone the report is dropped and nothing is woken.
    pub fn report(&self, report: IoReport) {
        if self.tx.send(report).is_ok() {
            (self.wake)();
        }
    }
}

impl fmt::Debug for IoReporter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IoReporter").finish_non_exhaustive()
    }
}

/// Carries [`IoReport`]s from I/O threads to the UI thread.
#[derive(Debug)]
pub struct IoChannel {
    /// What I/O threads report through.
    pub reporter: IoReporter,
    /// What the UI thread drains when woken.
    pub reports: mpsc::Receiver<IoReport>,
}

impl IoChannel {
    /// Creates a channel whose reporter calls `wake` after queuing each report. In the app `wake`
    /// asks the event loop to drain [`reports`](Self::reports); a channel nobody drains can pass
    /// `|| {}`.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, reports) = mpsc::channel();
        Self { reporter: IoReporter { tx, wake: Arc::new(wake) }, reports }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn a_report_is_queued_before_the_wake_and_dropped_once_nobody_listens() {
        let receiver = Arc::new(Mutex::new(None::<mpsc::Receiver<IoReport>>));
        let drained = Arc::new(Mutex::new(Vec::new()));
        let wakes = Arc::new(AtomicUsize::new(0));
        let io = IoChannel::new({
            let (receiver, drained, wakes) = (receiver.clone(), drained.clone(), wakes.clone());
            move || {
                wakes.fetch_add(1, Ordering::SeqCst);
                // Drain on waking, as the UI thread does: the report must be queued by then.
                if let Some(reports) = receiver.lock().unwrap().as_ref() {
                    drained.lock().unwrap().extend(reports.try_iter());
                }
            }
        });
        *receiver.lock().unwrap() = Some(io.reports);
        let recovered = || IoReport::Recovered { op: IoOp::SaveSettings };

        io.reporter.report(recovered());
        assert_eq!(*drained.lock().unwrap(), [recovered()]);
        assert_eq!(wakes.load(Ordering::SeqCst), 1);

        // Once the receiver is gone a report goes nowhere: no panic, and nothing to wake.
        drop(receiver.lock().unwrap().take());
        io.reporter.report(recovered());
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
    }
}
