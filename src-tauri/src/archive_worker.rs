//! Bounded blocking work for the Android chart archive.
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WorkerError { Busy, Failed }

struct Permit(&'static AtomicBool);
impl Drop for Permit {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}

// Admit before spawning; the worker owns the permit until it really exits,
// even if the caller stops awaiting its response.
pub(crate) async fn run<T: Send + 'static>(
    gate: &'static AtomicBool,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, WorkerError> {
    if gate.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        return Err(WorkerError::Busy);
    }
    let permit = Permit(gate);
    tauri::async_runtime::spawn_blocking(move || { let _permit = permit; work() })
        .await.map_err(|_| WorkerError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn one_worker_at_a_time_even_if_the_waiter_is_cancelled() {
        static GATE: AtomicBool = AtomicBool::new(false);
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let waiter = tauri::async_runtime::spawn(run(&GATE, move || {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            7
        }));
        started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        waiter.abort();
        assert_eq!(tauri::async_runtime::block_on(run(&GATE, || 8)), Err(WorkerError::Busy));
        release_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while GATE.load(Ordering::Acquire) && Instant::now() < deadline { std::thread::yield_now(); }
        assert_eq!(tauri::async_runtime::block_on(run(&GATE, || 9)), Ok(9));
        assert_eq!(tauri::async_runtime::block_on(run(&GATE, || -> () { panic!("synthetic worker failure") })), Err(WorkerError::Failed));
        assert_eq!(tauri::async_runtime::block_on(run(&GATE, || 10)), Ok(10));
    }
}
