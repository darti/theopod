//! Theo diagnostic (t-453, feature `wait-watch`): the blob's forever waits.
//!
//! A wait the blob asks without a bound (`OSI_FUNCS_TIME_BLOCKING`) runs
//! as 1 s slices; after each slice that ends empty, and once when such a
//! wait finally succeeds, the firmware's hook hears of it with the blob's
//! return address. Same semantics: the wait still never gives up.

use core::sync::atomic::{AtomicUsize, Ordering};

/// What the hook gets: the wait's kind, its object, the blob's return
/// address (raw `a0`), the milliseconds waited and whether it ended.
pub type Hook = fn(kind: &'static str, object: usize, caller: usize, waited_ms: u32, done: bool);

const SLICE_US: u32 = 1_000_000;

static HOOK: AtomicUsize = AtomicUsize::new(0);

/// What the mark hook gets: a fixed label and a value.
pub type MarkHook = fn(label: &'static str, value: i32);

static MARK: AtomicUsize = AtomicUsize::new(0);

/// Installs the hooks; until then the slices and marks stay silent.
pub fn set_hook(hook: Hook, mark: MarkHook) {
    HOOK.store(hook as usize, Ordering::Release);
    MARK.store(mark as usize, Ordering::Release);
}

/// Reports a point the blob passed (the crate's own log is off).
pub(crate) fn mark(label: &'static str, value: i32) {
    let raw = MARK.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: only `set_hook` stores a non-zero value, a `MarkHook`.
        let hook: MarkHook = unsafe { core::mem::transmute::<usize, MarkHook>(raw) };
        hook(label, value);
    }
}

fn report(kind: &'static str, object: usize, caller: usize, waited_ms: u32, done: bool) {
    let raw = HOOK.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: only `set_hook` stores a non-zero value, a `Hook`.
        let hook: Hook = unsafe { core::mem::transmute::<usize, Hook>(raw) };
        hook(kind, object, caller, waited_ms, done);
    }
}

/// Runs `wait` with `timeout`, sliced when it is `None` (forever).
pub(crate) fn wait(
    kind: &'static str,
    object: usize,
    caller: usize,
    timeout: Option<u32>,
    mut wait: impl FnMut(Option<u32>) -> bool,
) -> bool {
    if timeout.is_some() {
        return wait(timeout);
    }
    let mut waited_ms = 0u32;
    loop {
        if wait(Some(SLICE_US)) {
            if waited_ms > 0 {
                report(kind, object, caller, waited_ms, true);
            }
            return true;
        }
        waited_ms = waited_ms.saturating_add(SLICE_US / 1_000);
        report(kind, object, caller, waited_ms, false);
    }
}

/// The raw return address (`a0`) of the enclosing function, 0 elsewhere.
#[macro_export]
#[doc(hidden)]
macro_rules! wait_caller {
    () => {{
        #[cfg(target_arch = "xtensa")]
        {
            let ra: usize;
            // SAFETY: reads a register, touches no memory.
            unsafe { core::arch::asm!("mov {0}, a0", out(reg) ra, options(nomem, nostack, preserves_flags)) };
            ra
        }
        #[cfg(not(target_arch = "xtensa"))]
        {
            0usize
        }
    }};
}
