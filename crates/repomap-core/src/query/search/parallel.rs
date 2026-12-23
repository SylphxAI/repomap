//! A lone large hybrid search can use the entire Rayon pool. Under load
//! independent caller threads already supply parallelism. Keep those queries
//! local so their lexical scans and dense tiles don't queue behind one another.
use std::sync::atomic::{AtomicUsize, Ordering};

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Request {
    active: Option<&'static AtomicUsize>,
    first: bool,
}

impl Request {
    pub(super) fn enter(eligible: bool) -> Self {
        Self::register(eligible && rayon::current_num_threads() > 1, &ACTIVE)
    }

    fn register(eligible: bool, counter: &'static AtomicUsize) -> Self {
        // This counter is only a scheduling hint. It publishes no search data.
        // Count serial requests too, so finishing the first does not put the
        // next arrival back onto Rayon while the server is still busy.
        let first = eligible && counter.fetch_add(1, Ordering::Relaxed) == 0;
        Self { active: eligible.then_some(counter), first }
    }

    pub(super) fn enabled(&self) -> bool {
        // A new search may have arrived while we analyzed the query or scored
        // an earlier embedding. Suppress further fan-out in that case.
        self.first && self.active.is_some_and(|counter| counter.load(Ordering::Relaxed) == 1)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(counter) = self.active {
            counter.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_disables_nested_scans_until_idle() {
        static TEST: AtomicUsize = AtomicUsize::new(0);
        let first = Request::register(true, &TEST);
        assert!(first.enabled());
        let second = std::thread::spawn(|| Request::register(true, &TEST)).join().unwrap();
        assert!(!first.enabled() && !second.enabled());
        drop(first);
        let third = Request::register(true, &TEST);
        assert!(!third.enabled());
        drop(second);
        drop(third);
        assert!(Request::register(true, &TEST).enabled());
        assert_eq!(TEST.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn small_requests_leave_parallel_budget_alone() {
        static TEST: AtomicUsize = AtomicUsize::new(0);
        let small = Request::register(false, &TEST);
        let large = Request::register(true, &TEST);
        assert!(!small.enabled());
        assert!(large.enabled());
        drop(small);
        assert!(large.enabled());
    }
}
