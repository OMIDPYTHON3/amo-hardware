//! Continuous monitoring: one worker thread collecting snapshots at a
//! configurable interval, with no polling when idle.

use super::HardwareEngine;
use crate::error::{Error, Result};
use crate::models::telemetry::Snapshot;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Monitoring configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorConfig {
    /// Interval between snapshots.
    pub interval: Duration,
}

impl MonitorConfig {
    /// Configure an interval (clamped to at least 10 ms).
    pub fn new(interval: Duration) -> Self {
        MonitorConfig {
            interval: interval.max(Duration::from_millis(10)),
        }
    }
}

impl Default for MonitorConfig {
    fn default() -> Self {
        MonitorConfig::new(Duration::from_secs(1))
    }
}

/// Handle to a running monitor.
///
/// Snapshots are delivered on the channel from [`Monitor::recv`]. Dropping the
/// monitor stops the worker thread.
pub struct Monitor {
    rx: Receiver<Snapshot>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Monitor {
    /// Block until the next snapshot.
    pub fn recv(&self) -> Result<Snapshot> {
        self.rx.recv().map_err(|_| Error::MonitorStopped)
    }

    /// Wait at most `timeout` for the next snapshot.
    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> std::result::Result<Snapshot, RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }

    /// Return a snapshot if one is queued.
    pub fn try_recv(&self) -> std::result::Result<Snapshot, TryRecvError> {
        self.rx.try_recv()
    }

    /// Ask the worker to stop. It stops after the current collection.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    /// True while the worker thread runs.
    pub fn is_running(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    /// Join the worker (it stops when the monitor is dropped or stopped).
    pub fn join(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Spawn the monitor worker.
pub fn spawn(engine: HardwareEngine, config: MonitorConfig) -> Monitor {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let interval = config.interval.max(Duration::from_millis(10));
    let handle = thread::Builder::new()
        .name("amo-hardware-monitor".into())
        .spawn(move || {
            // Prime the static inventory so GPU telemetry knows its devices.
            let _ = engine.discover();
            while !worker_stop.load(Ordering::Relaxed) {
                match engine.collect() {
                    Ok(snapshot) => {
                        if tx.send(snapshot).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                let deadline = Instant::now() + interval;
                while !worker_stop.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    thread::sleep((deadline - now).min(Duration::from_millis(50)));
                }
            }
        })
        .ok();
    Monitor { rx, stop, handle }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_emits_snapshots_and_stops() {
        let engine = HardwareEngine::new();
        let mut monitor = engine.monitor(Duration::from_millis(30));
        let first = monitor
            .recv_timeout(Duration::from_secs(10))
            .expect("first snapshot");
        assert!(!first.schema_version.is_empty());
        let second = monitor
            .recv_timeout(Duration::from_secs(10))
            .expect("second snapshot");
        assert!(second.captured_at.unix_ms >= first.captured_at.unix_ms);
        monitor.stop();
        assert!(!monitor.is_running());
    }

    #[test]
    fn interval_is_clamped() {
        assert_eq!(
            MonitorConfig::new(Duration::ZERO).interval,
            Duration::from_millis(10)
        );
    }
}
