use crate::{
    compat::OSI_FUNCS_TIME_BLOCKING,
    preempt::queue::{QueueHandle, QueuePtr},
    sys::c_types::*,
};

pub(crate) fn queue_create(queue_len: c_int, item_size: c_int) -> *mut c_void {
    trace!("queue_create len={} size={}", queue_len, item_size);
    let queue = QueueHandle::new(queue_len as usize, item_size as usize)
        .leak()
        .as_ptr()
        .cast();

    trace!("created queue @{:?}", queue);

    queue
}

pub(crate) fn queue_delete(queue: *mut c_void) {
    trace!("delete_queue {:?}", queue);

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::from_ptr(ptr) };
    core::mem::drop(handle);
}

pub(crate) fn queue_send_to_back(queue: *mut c_void, item: *const c_void, tick: u32) -> i32 {
    queue_send_to_back_from(queue, item, tick, 0)
}

/// [`queue_send_to_back`] for the blob's `caller` (t-453, `wait-watch`).
pub(crate) fn queue_send_to_back_from(
    queue: *mut c_void,
    item: *const c_void,
    tick: u32,
    _caller: usize,
) -> i32 {
    trace!(
        "queue_send queue {:?} item {:x} tick {}",
        queue, item as usize, tick
    );

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };
    // Assuming `tick` is in microseconds
    let timeout = if tick == OSI_FUNCS_TIME_BLOCKING {
        None
    } else {
        Some(tick)
    };

    #[cfg(feature = "wait-watch")]
    return crate::wait_watch::wait("queue-send", queue as usize, _caller, timeout, |t| unsafe {
        handle.send_to_back(item.cast(), t)
    }) as i32;
    #[cfg(not(feature = "wait-watch"))]
    return unsafe { handle.send_to_back(item.cast(), timeout) as i32 };
}

pub(crate) fn queue_try_send_to_back_from_isr(
    queue: *mut c_void,
    item: *const c_void,
    higher_priority_task_waken: *mut bool,
) -> i32 {
    trace!(
        "queue_try_send_to_back_from_isr queue {:?} item {:x}",
        queue, item as usize
    );

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };

    unsafe {
        handle.try_send_to_back_from_isr(item.cast(), higher_priority_task_waken.as_mut()) as i32
    }
}

pub(crate) fn queue_send_to_front(queue: *mut c_void, item: *const c_void, tick: u32) -> i32 {
    trace!(
        "queue_send_to_front {:?} item {:?} tick {}",
        queue, item, tick
    );
    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };
    // Assuming `tick` is in microseconds
    let timeout = if tick == OSI_FUNCS_TIME_BLOCKING {
        None
    } else {
        Some(tick)
    };

    unsafe { handle.send_to_front(item.cast(), timeout) as i32 }
}

pub(crate) fn queue_receive(queue: *mut c_void, item: *mut c_void, tick: u32) -> i32 {
    queue_receive_from(queue, item, tick, 0)
}

/// [`queue_receive`] for the blob's `caller` (t-453, `wait-watch`).
pub(crate) fn queue_receive_from(
    queue: *mut c_void,
    item: *mut c_void,
    tick: u32,
    _caller: usize,
) -> i32 {
    trace!("queue_recv {:?} item {:?} tick {}", queue, item, tick);

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };
    // Assuming `tick` is in microseconds
    let timeout = if tick == OSI_FUNCS_TIME_BLOCKING {
        None
    } else {
        Some(tick)
    };

    #[cfg(feature = "wait-watch")]
    return crate::wait_watch::wait("queue-recv", queue as usize, _caller, timeout, |t| unsafe {
        handle.receive(item.cast(), t)
    }) as i32;
    #[cfg(not(feature = "wait-watch"))]
    return unsafe { handle.receive(item.cast(), timeout) as i32 };
}

pub(crate) fn queue_try_receive_from_isr(
    queue: *mut c_void,
    item: *mut c_void,
    higher_priority_task_waken: *mut bool,
) -> i32 {
    trace!("queue_try_recv_from_isr {:?} item {:?}", queue, item);

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };

    unsafe { handle.try_receive_from_isr(item.cast(), higher_priority_task_waken.as_mut()) as i32 }
}

pub(crate) fn queue_remove(queue: *mut c_void, item: *const c_void) {
    trace!("queue_remove queue {:?} item {:x}", queue, item as usize);

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };

    unsafe { handle.remove(item.cast()) }
}

pub(crate) fn queue_messages_waiting(queue: *mut c_void) -> u32 {
    trace!("queue_msg_waiting {:?}", queue);

    let ptr = unwrap!(QueuePtr::new(queue.cast()), "queue is null");

    let handle = unsafe { QueueHandle::ref_from_ptr(&ptr) };
    handle.messages_waiting() as u32
}
