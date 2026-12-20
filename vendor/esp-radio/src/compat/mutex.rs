use esp_radio_rtos_driver::semaphore::SemaphoreKind;

use crate::{
    preempt::semaphore::{SemaphoreHandle, SemaphorePtr},
    sys::c_types::c_void,
};

pub(crate) fn mutex_create(recursive: bool) -> *mut c_void {
    let ptr = SemaphoreHandle::new(if recursive {
        SemaphoreKind::RecursiveMutex
    } else {
        SemaphoreKind::Mutex
    })
    .leak()
    .as_ptr()
    .cast();

    trace!("mutex_create -> {:?}", ptr);

    ptr
}

pub(crate) fn mutex_delete(mutex: *mut c_void) {
    let ptr = unwrap!(SemaphorePtr::new(mutex.cast()), "mutex is null");

    let handle = unsafe { SemaphoreHandle::from_ptr(ptr) };
    core::mem::drop(handle);
}

pub(crate) fn mutex_lock(mutex: *mut c_void) -> i32 {
    mutex_lock_from(mutex, 0)
}

/// [`mutex_lock`] for the blob's `caller` (t-453, `wait-watch`).
pub(crate) fn mutex_lock_from(mutex: *mut c_void, _caller: usize) -> i32 {
    let ptr = unwrap!(SemaphorePtr::new(mutex.cast()), "mutex is null");

    let handle = unsafe { SemaphoreHandle::ref_from_ptr(&ptr) };

    #[cfg(feature = "wait-watch")]
    return crate::wait_watch::wait("mutex", mutex as usize, _caller, None, |t| handle.take(t))
        as i32;
    #[cfg(not(feature = "wait-watch"))]
    return handle.take(None) as i32;
}

pub(crate) fn mutex_unlock(mutex: *mut c_void) -> i32 {
    let ptr = unwrap!(SemaphorePtr::new(mutex.cast()), "mutex is null");

    let handle = unsafe { SemaphoreHandle::ref_from_ptr(&ptr) };

    handle.give() as i32
}
