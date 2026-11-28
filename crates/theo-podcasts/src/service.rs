//! Host-testable admission and fairness for the firmware's background services.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Control,
    Log,
    Data,
}
/// Invoke between bounded storage work units, never around an entire library
/// traversal. Control has priority; continuously pending logs/data alternate.
#[derive(Default)]
pub struct Scheduler {
    prefer_data: bool,
}
impl Scheduler {
    pub fn next(&mut self, control: bool, logs: bool, data: bool) -> Option<Work> {
        if control {
            return Some(Work::Control);
        }
        if logs && (!data || !self.prefer_data) {
            self.prefer_data = true;
            return Some(Work::Log);
        }
        if data {
            self.prefer_data = false;
            return Some(Work::Data);
        }
        None
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Sync,
    Download,
}
/// One network job, coalesced sync triggers and a capacity gate independent of
/// connectivity. Failure/stop are permanent for this boot's owner instance.
#[derive(Default)]
pub struct Admission {
    configured: bool,
    storage: bool,
    network: bool,
    failed: bool,
    stopped: bool,
    active: Option<Job>,
    pending_sync: bool,
    waiting: bool,
}
impl Admission {
    pub fn ready(&mut self, configured: bool, storage: bool, network: bool) {
        self.configured = configured;
        self.storage = storage;
        self.network = network;
    }
    pub fn request_sync(&mut self) {
        self.pending_sync = true;
    }
    pub fn begin(&mut self, job: Job) -> bool {
        if !self.configured
            || !self.storage
            || !self.network
            || self.failed
            || self.stopped
            || self.active.is_some()
        {
            return false;
        }
        match job {
            Job::Sync => {
                if !self.pending_sync {
                    return false;
                }
                self.pending_sync = false;
            }
            Job::Download => {
                if self.waiting || self.pending_sync {
                    return false;
                }
            }
        }
        self.active = Some(job);
        true
    }
    pub fn finish(&mut self, waiting_for_space: bool) {
        if self.active == Some(Job::Download) {
            self.waiting = waiting_for_space;
        }
        self.active = None;
    }
    /// Mark-read, released active lease, increased free space or explicit retry.
    /// Ordinary ticks/reconnects deliberately do not call this method.
    pub fn space_changed(&mut self) {
        self.waiting = false;
    }
    /// Caller cancels any active socket/future before bounded final flush.
    pub fn stop(&mut self) -> bool {
        self.stopped = true;
        self.active.take().is_some()
    }
    pub fn storage_failed(&mut self) {
        self.failed = true;
        self.active = None;
    }
}
/// Counts callers waiting for a shared client lock.
///
/// A caller that releases the lock and re-takes it without an await point
/// in between (a download storing chunks between buffered TLS reads) keeps
/// it from a woken waiter forever: the waiter is only polled once the lock
/// is taken again (t-206). Waiters `enter` before locking; the releasing
/// caller then calls `yield_to_waiters`.
#[derive(Default)]
pub struct Contention(core::sync::atomic::AtomicUsize);
/// One caller waiting for the lock; dropping it, on success or on
/// cancellation, ends the wait.
pub struct Waiting<'a>(&'a Contention);
impl Contention {
    pub const fn new() -> Self {
        Self(core::sync::atomic::AtomicUsize::new(0))
    }
    pub fn enter(&self) -> Waiting<'_> {
        self.0.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
        Waiting(self)
    }
    pub fn waiters(&self) -> usize {
        self.0.load(core::sync::atomic::Ordering::Acquire)
    }
    /// Yield until no caller waits, at most `max` times.
    pub async fn yield_to_waiters(&self, max: usize) {
        for _ in 0..max {
            if self.waiters() == 0 {
                return;
            }
            embassy_futures::yield_now().await;
        }
    }
}
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, core::sync::atomic::Ordering::AcqRel);
    }
}
#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
