//! Bounded retries of a fallible async step.

/// Runs `step` until it succeeds, at most `count` times.
///
/// `step` gets the attempt number, from 1. Returns `false` when every
/// attempt failed (or `count` is 0). Bound each attempt inside `step`.
pub async fn attempts<F, Fut>(count: u8, mut step: F) -> bool
where
    F: FnMut(u8) -> Fut,
    Fut: core::future::Future<Output = bool>,
{
    for attempt in 1..=count {
        if step(attempt).await {
            return true;
        }
    }
    false
}
