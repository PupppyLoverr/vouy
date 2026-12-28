//! Threads for calls. They start when needed and end when idle.

use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;

const IDLE: Duration = Duration::from_secs(10);

pub struct Pool {
    shared: Arc<Shared>,
}

struct Shared {
    name: &'static str,
    max_threads: usize,
    max_waiting: usize,
    state: Mutex<State>,
    wake: Condvar,
    quiet: Condvar,
}

#[derive(Default)]
struct State {
    jobs: VecDeque<Job>,
    threads: usize,
    idle: usize,
    closed: bool,
}

impl Pool {
    pub fn new(name: &'static str, max_threads: usize, max_waiting: usize) -> Self {
        let shared = Shared { name, max_threads, max_waiting, state: Mutex::default(), wake: Condvar::new(), quiet: Condvar::new() };
        Pool { shared: Arc::new(shared) }
    }

    /// False when too much is waiting already or the pool is closed.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) -> bool {
        let mut state = self.shared.state.lock();
        if state.closed || state.jobs.len() >= self.shared.max_waiting {
            return false;
        }
        state.jobs.push_back(Box::new(job));
        if state.idle < state.jobs.len() && state.threads < self.shared.max_threads {
            let shared = self.shared.clone();
            let started = std::thread::Builder::new().name(self.shared.name.into()).stack_size(4 << 20).spawn(move || shared.work());
            match started {
                Ok(_) => state.threads += 1,
                Err(_) if state.threads == 0 => {
                    state.jobs.pop_back();
                    return false;
                }
                Err(_) => {}
            }
        }
        self.shared.wake.notify_one();
        true
    }

    /// Drops waiting jobs and lets the threads end after the job they have.
    pub fn close(&self) {
        let dropped = {
            let mut state = self.shared.state.lock();
            state.closed = true;
            std::mem::take(&mut state.jobs)
        };
        drop(dropped);
        self.shared.wake.notify_all();
    }

    /// Waits until no job is left. False when `limit` ran out first.
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let mut state = self.shared.state.lock();
        while state.threads > state.idle || !state.jobs.is_empty() {
            if self.shared.quiet.wait_until(&mut state, end).timed_out() {
                return state.threads == state.idle && state.jobs.is_empty();
            }
        }
        true
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.close();
    }
}

impl Shared {
    fn work(&self) {
        let mut state = self.state.lock();
        loop {
            if let Some(job) = state.jobs.pop_front() {
                drop(state);
                // Jobs report their own panics. This only keeps the count of threads right.
                let _ = catch_unwind(AssertUnwindSafe(job));
                state = self.state.lock();
                continue;
            }
            if state.closed {
                break;
            }
            state.idle += 1;
            self.quiet.notify_all();
            let timed_out = self.wake.wait_for(&mut state, IDLE).timed_out();
            state.idle -= 1;
            if timed_out && state.jobs.is_empty() {
                break;
            }
        }
        state.threads -= 1;
        self.quiet.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;

    #[test]
    fn runs_in_parallel_and_survives_panics() {
        let pool = Pool::new("test", 8, 1000);
        let (barrier, count) = (Arc::new(std::sync::Barrier::new(8)), Arc::new(AtomicUsize::new(0)));
        for _ in 0..8 {
            let (barrier, count) = (barrier.clone(), count.clone());
            assert!(pool.run(move || {
                barrier.wait();
                count.fetch_add(1, Ordering::SeqCst);
            }));
        }
        assert!(pool.wait_idle(Duration::from_secs(5)));
        assert_eq!(count.load(Ordering::SeqCst), 8);
        (0..20).for_each(|_| assert!(pool.run(|| std::panic::resume_unwind(Box::new(())))));
        let (tx, rx) = channel();
        pool.run(move || tx.send(1).unwrap());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(1));
    }

    #[test]
    fn refuses_when_full_or_closed() {
        let pool = Pool::new("test", 1, 2);
        let (release, wait) = channel::<()>();
        let (started, running) = channel();
        pool.run(move || {
            started.send(()).unwrap();
            let _ = wait.recv();
        });
        running.recv().unwrap();
        assert!(pool.run(|| {}) && pool.run(|| {}));
        assert!(!pool.run(|| {}));
        assert!(!pool.wait_idle(Duration::from_millis(20)));
        drop(release);
        assert!(pool.wait_idle(Duration::from_secs(5)));
        pool.close();
        assert!(!pool.run(|| {}));
    }
}
