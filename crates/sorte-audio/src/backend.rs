//! Custom `cpal` Kira backend exposing per-callback timestamps, output latency and xruns.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use kira::backend::cpal::cpal;
use kira::backend::cpal::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use kira::backend::{Backend, Renderer};
use kira::clock::ClockHandle;

const WARMUP_CALLBACKS: u32 = 3;

#[derive(Debug, Clone, Copy)]
pub(crate) struct AnchorSnapshot {
    pub cb_wall: Instant,
    pub clock_ticks: u64,
    pub clock_fraction: f64,
    pub latency_ns: u64,
    pub epoch: u64,
    pub buffer_frames: u32,
    pub sample_rate: u32,
}

impl AnchorSnapshot {
    pub fn clock_ms(self) -> f64 {
        (self.clock_ticks as f64) + self.clock_fraction
    }
}

/// Lock-free seqlock sharing callback timestamps, latency and xrun telemetry with the UI thread.
#[derive(Debug)]
pub(crate) struct AudioAnchor {
    origin: Instant,
    seq: AtomicU64,
    cb_elapsed_ns: AtomicU64,
    clock_ticks: AtomicU64,
    clock_frac_bits: AtomicU64,
    latency_ns: AtomicU64,
    callback_count: AtomicU64,
    warmup_remaining: AtomicU32,
    xrun_count: AtomicU64,
    error_count: AtomicU64,
    anchor_epoch: AtomicU64,
    buffer_frames: AtomicU32,
    sample_rate: AtomicU32,
    paused: AtomicBool,
}

impl AudioAnchor {
    pub fn new(origin: Instant) -> Self {
        Self {
            origin,
            seq: AtomicU64::new(0),
            cb_elapsed_ns: AtomicU64::new(0),
            clock_ticks: AtomicU64::new(0),
            clock_frac_bits: AtomicU64::new(0),
            latency_ns: AtomicU64::new(0),
            callback_count: AtomicU64::new(0),
            warmup_remaining: AtomicU32::new(WARMUP_CALLBACKS),
            xrun_count: AtomicU64::new(0),
            error_count: AtomicU64::new(0),
            anchor_epoch: AtomicU64::new(1),
            buffer_frames: AtomicU32::new(512),
            sample_rate: AtomicU32::new(48_000),
            paused: AtomicBool::new(false),
        }
    }

    /// Publishes one callback's clock reading. The audio callback is the only writer.
    ///
    /// An odd `seq` marks the write in progress. Release on that odd store would order only the stores
    /// before it, so `fence(Release)` keeps the data stores after it: a reader whose data load sees any
    /// of them synchronizes with this fence through its own acquire fence, so its second `seq` load
    /// sees this odd value or a later one, never the even value it read before this write began.
    fn publish(&self, cb_inst: Instant, clock_ticks: u64, clock_fraction: f64, latency_ns: u64, actual_frames: u32) {
        let elapsed_ns = cb_inst.saturating_duration_since(self.origin).as_nanos() as u64;
        if actual_frames > 0 {
            self.buffer_frames.store(actual_frames, Ordering::Relaxed);
        }
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        self.cb_elapsed_ns.store(elapsed_ns, Ordering::Relaxed);
        self.clock_ticks.store(clock_ticks, Ordering::Relaxed);
        self.clock_frac_bits.store(clock_fraction.to_bits(), Ordering::Relaxed);
        self.latency_ns.store(latency_ns, Ordering::Relaxed);
        self.seq.store(s + 2, Ordering::Release);
    }

    /// Returns the last published callback, or `None` before the first one or when 8 tries in a row
    /// overlap a write.
    ///
    /// The Acquire first load makes every data store of the write it sees visible to the data loads.
    /// Acquire on the second load would order only what follows it, so `fence(Acquire)` keeps the
    /// data loads before it (the crossbeam-utils `SeqLock` pattern). `epoch`, `buffer_frames` and
    /// `sample_rate` stay outside the seqlock, read once it succeeds: each is meaningful on its own.
    pub fn read_snapshot(&self) -> Option<AnchorSnapshot> {
        for _ in 0..8 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 || s1 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let elapsed_ns = self.cb_elapsed_ns.load(Ordering::Relaxed);
            let ticks = self.clock_ticks.load(Ordering::Relaxed);
            let frac = f64::from_bits(self.clock_frac_bits.load(Ordering::Relaxed));
            let latency_ns = self.latency_ns.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Relaxed);
            if s1 == s2 {
                return Some(AnchorSnapshot {
                    cb_wall: self.origin + Duration::from_nanos(elapsed_ns),
                    clock_ticks: ticks,
                    clock_fraction: frac,
                    latency_ns,
                    epoch: self.anchor_epoch.load(Ordering::Acquire),
                    buffer_frames: self.buffer_frames.load(Ordering::Relaxed),
                    sample_rate: self.sample_rate.load(Ordering::Relaxed),
                });
            }
        }
        None
    }

    pub fn xrun_count(&self) -> u64 {
        self.xrun_count.load(Ordering::Acquire)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Acquire)
    }

    pub fn buffer_frames(&self) -> u32 {
        self.buffer_frames.load(Ordering::Acquire)
    }
}

pub(crate) struct TelemetryBackendSettings {
    pub anchor: Arc<AudioAnchor>,
    pub clock_slot: Arc<OnceLock<ClockHandle>>,
}

/// Custom `cpal` backend capturing hardware callback timestamps directly inside `build_output_stream`.
pub(crate) struct TelemetryCpalBackend {
    device: cpal::Device,
    config: cpal::StreamConfig,
    stream: Option<cpal::Stream>,
    anchor: Arc<AudioAnchor>,
    clock_slot: Arc<OnceLock<ClockHandle>>,
}

impl fmt::Debug for TelemetryCpalBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelemetryCpalBackend")
            .field("sample_rate", &self.config.sample_rate)
            .field("channels", &self.config.channels)
            .finish_non_exhaustive()
    }
}

impl Backend for TelemetryCpalBackend {
    type Settings = TelemetryBackendSettings;
    type Error = String;

    fn setup(settings: Self::Settings, _internal_buffer_size: usize) -> Result<(Self, u32), Self::Error> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or_else(|| "no default audio output device".to_owned())?;
        let supported = device.default_output_config().map_err(|e| format!("default_output_config failed: {e}"))?;
        let config: cpal::StreamConfig = supported.config();
        let sample_rate = config.sample_rate;
        settings.anchor.sample_rate.store(sample_rate, Ordering::Release);

        Ok((
            Self { device, config, stream: None, anchor: settings.anchor, clock_slot: settings.clock_slot },
            sample_rate,
        ))
    }

    fn start(&mut self, mut renderer: Renderer) -> Result<(), Self::Error> {
        let channels = self.config.channels;
        let anchor = Arc::clone(&self.anchor);
        let clock_slot = Arc::clone(&self.clock_slot);
        let err_anchor = Arc::clone(&self.anchor);

        let stream = self
            .device
            .build_output_stream(
                self.config,
                move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let cb_inst = Instant::now();
                    let ts = info.timestamp();
                    let latency_ns = ts.playback.checked_duration_since(ts.callback).map_or(0, |d| d.as_nanos() as u64);

                    renderer.on_start_processing();
                    anchor.callback_count.fetch_add(1, Ordering::Relaxed);

                    let frames_in_cb = (data.len() / usize::from(channels.max(1))) as u32;
                    if let Some(clock) = clock_slot.get() {
                        let rem = anchor.warmup_remaining.load(Ordering::Relaxed);
                        if rem > 0 {
                            anchor.warmup_remaining.store(rem - 1, Ordering::Relaxed);
                        } else if !anchor.paused.load(Ordering::Relaxed) {
                            let time = clock.time();
                            anchor.publish(cb_inst, time.ticks, time.fraction, latency_ns, frames_in_cb);
                        }
                    }

                    renderer.process(data, channels);
                },
                move |err: cpal::Error| {
                    err_anchor.error_count.fetch_add(1, Ordering::Relaxed);
                    if err.kind() == cpal::ErrorKind::Xrun {
                        err_anchor.xrun_count.fetch_add(1, Ordering::Relaxed);
                    }
                    err_anchor.anchor_epoch.fetch_add(1, Ordering::AcqRel);
                },
                None,
            )
            .map_err(|e| format!("build_output_stream failed: {e}"))?;

        if let Ok(buf_frames) = stream.buffer_size() {
            self.anchor.buffer_frames.store(buf_frames, Ordering::Release);
        }

        stream.play().map_err(|e| format!("stream.play failed: {e}"))?;
        self.stream = Some(stream);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::AudioAnchor;

    /// Sets the flag when dropped, so a failing reader still stops the writer and the scope can join it.
    struct StopOnDrop<'a>(&'a AtomicBool);

    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_snapshot_reads_back_what_the_callback_published() {
        let origin = Instant::now();
        let anchor = AudioAnchor::new(origin);
        assert!(anchor.read_snapshot().is_none());

        anchor.publish(origin + Duration::from_micros(1500), 9000, 0.25, 31_938_000, 512);
        let snap = anchor.read_snapshot().expect("a published callback gives a snapshot");
        assert_eq!(snap.cb_wall - origin, Duration::from_micros(1500));
        assert_eq!(snap.clock_ms(), 9000.25);
        assert_eq!(snap.latency_ns, 31_938_000);
        assert_eq!(snap.buffer_frames, 512);

        // 512 is also the frame count before any callback: another size shows publish stored it.
        anchor.publish(origin + Duration::from_millis(2), 9001, 0.5, 31_938_000, 256);
        assert_eq!(anchor.read_snapshot().map(|s| s.buffer_frames), Some(256));
    }

    #[test]
    fn a_reader_never_sees_a_snapshot_mixing_two_callbacks() {
        let origin = Instant::now();
        let anchor = AudioAnchor::new(origin);
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let writer = scope.spawn(|| {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    n += 1;
                    anchor.publish(origin + Duration::from_micros(n), n, (n % 1000) as f64 / 1000.0, 7 * n, 512);
                    for _ in 0..4 {
                        std::hint::spin_loop();
                    }
                }
                n
            });
            let stop_writer = StopOnDrop(&stop);

            let mut reads = 0;
            let mut last_ticks = 0;
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(300) {
                let Some(snap) = anchor.read_snapshot() else { continue };
                let ticks = snap.clock_ticks;
                let elapsed_ns = (snap.cb_wall - origin).as_nanos();
                assert_eq!(elapsed_ns, 1000 * u128::from(ticks), "callback time paired with ticks {ticks}");
                assert_eq!(snap.latency_ns, 7 * ticks, "latency paired with ticks {ticks}");
                assert_eq!(snap.clock_fraction, (ticks % 1000) as f64 / 1000.0, "fraction paired with ticks {ticks}");
                assert!(ticks >= last_ticks, "ticks went back from {last_ticks} to {ticks}");
                last_ticks = ticks;
                reads += 1;
            }
            drop(stop_writer);
            let published = writer.join().expect("the writer thread panicked");
            assert!(reads >= 1000, "only {reads} snapshots read: the threads barely overlapped");
            assert!(published >= 1000, "only {published} callbacks published: the threads barely overlapped");
        });
    }
}
