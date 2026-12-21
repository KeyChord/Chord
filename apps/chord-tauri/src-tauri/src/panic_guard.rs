//! Keeps the threads Chord can't do without alive through a panic.

use std::panic::{AssertUnwindSafe, catch_unwind};

/// Runs `work`, and returns `None` if it panicked. The panic hook has logged the panic itself.
///
/// For the loop of a thread that nothing restarts: one bad event must cost that event, not
/// every one after it. What `work` was changing may be half done, so callers put their state
/// back to a known one.
pub fn guard<R>(what: &str, work: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(work))
        .inspect_err(|_| log::error!("{what} panicked; carrying on"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::guard;

    #[test]
    fn a_loop_outlives_the_event_that_panics() {
        let handled: Vec<_> = (0..3)
            .map(|event| {
                guard("This test", || {
                    assert_ne!(event, 1, "expected by this test");
                    event
                })
            })
            .collect();
        assert_eq!(handled, [Some(0), None, Some(2)]);
    }
}
