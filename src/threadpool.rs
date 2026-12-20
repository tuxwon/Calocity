use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
    Urgent = 3,
}

struct Task {
    work: Box<dyn FnOnce() + Send + 'static>,
    done: Arc<AtomicBool>,
}

struct Queues {
    pending: [VecDeque<Task>; 4],
    shutdown: bool,
}

struct Pool {
    shared: Arc<(Mutex<Queues>, Condvar)>,
    workers: usize,
}

static POOL: OnceLock<Pool> = OnceLock::new();

pub fn initialize() -> bool {
    if POOL.get().is_some() {
        return true;
    }
    let workers = std::thread::available_parallelism()
        .map(|count| count.get().saturating_sub(1))
        .unwrap_or(1)
        .max(1);
    crate::log!(crate::diag::Level::Info, "thread pool: workers {workers}");
    let shared = Arc::new((
        Mutex::new(Queues {
            pending: [
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
            ],
            shutdown: false,
        }),
        Condvar::new(),
    ));
    for index in 0..workers {
        let shared = Arc::clone(&shared);
        crate::log!(
            crate::diag::Level::Info,
            "thread pool: spawning worker {index}"
        );
        std::thread::Builder::new()
            .name(format!("calocity-worker-{index}"))
            .spawn(move || loop {
                crate::log!(
                    crate::diag::Level::Info,
                    "thread pool: worker {index} entered"
                );
                let task = {
                    let (lock, signal) = &*shared;
                    let mut queues = lock.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if queues.shutdown {
                            return;
                        }
                        let mut taken = None;
                        for level in (Priority::Low as usize..=Priority::Urgent as usize).rev() {
                            if let Some(task) = queues.pending[level].pop_front() {
                                taken = Some(task);
                                break;
                            }
                        }
                        if let Some(task) = taken {
                            break task;
                        }
                        queues = signal.wait(queues).unwrap_or_else(|e| e.into_inner());
                    }
                };
                // A panicking task must still mark itself done, otherwise a
                // waiter on the game thread would spin forever.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task.work));
                task.done.store(true, Ordering::Release);
            })
            .expect("calocity worker thread");
    }
    let _ = POOL.set(Pool { shared, workers });
    crate::log!(crate::diag::Level::Info, "thread pool: pool ready");
    true
}

pub fn shutdown() {
    if let Some(pool) = POOL.get() {
        let (lock, signal) = &*pool.shared;
        let mut queues = lock.lock().unwrap_or_else(|e| e.into_inner());
        queues.shutdown = true;
        drop(queues);
        signal.notify_all();
    }
}

pub fn worker_count() -> usize {
    POOL.get().map(|pool| pool.workers).unwrap_or(0)
}

/// Handle to a queued task. Dropping it does not cancel the work.
pub struct Job {
    done: Arc<AtomicBool>,
    queued: bool,
}

impl Job {
    pub fn complete(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    pub fn wait(&self) {
        if !self.queued {
            return;
        }
        while !self.complete() {
            std::hint::spin_loop();
            std::thread::yield_now();
        }
    }
}

pub fn run<F>(work: F, priority: Priority) -> Job
where
    F: FnOnce() + Send + 'static,
{
    let done = Arc::new(AtomicBool::new(false));
    if POOL.get().is_none() {
        work();
        done.store(true, Ordering::Release);
        return Job { done, queued: false };
    }
    let pool = POOL.get().expect("pool initialized");
    let (lock, signal) = &*pool.shared;
    {
        let mut queues = lock.lock().unwrap_or_else(|e| e.into_inner());
        queues.pending[priority as usize].push_back(Task {
            work: Box::new(work),
            done: Arc::clone(&done),
        });
    }
    signal.notify_one();
    Job { done, queued: true }
}

pub fn run_sync<F>(work: F, priority: Priority)
where
    F: FnOnce() + Send + 'static,
{
    run(work, priority).wait();
}

pub fn parallel_for<F>(begin: i32, end: i32, body: F, min_chunk_size: i32, priority: Priority)
where
    F: Fn(i32, i32) + Send + Sync + 'static,
{
    if begin >= end {
        return;
    }
    let total = end - begin;
    let chunks_available = worker_count().max(1) as i32;
    let mut chunk_size = (total + chunks_available - 1) / chunks_available;
    if chunk_size < min_chunk_size {
        chunk_size = min_chunk_size;
    }
    let num_chunks = (total + chunk_size - 1) / chunk_size;
    if num_chunks <= 1 {
        body(begin, end);
        return;
    }
    let body = Arc::new(body);
    let mut jobs = Vec::with_capacity(num_chunks as usize - 1);
    for index in 0..num_chunks - 1 {
        let chunk_begin = begin + index * chunk_size;
        let chunk_end = (chunk_begin + chunk_size).min(end);
        let body = Arc::clone(&body);
        jobs.push(run(move || body(chunk_begin, chunk_end), priority));
    }
    body(begin + (num_chunks - 1) * chunk_size, end);
    for job in jobs {
        job.wait();
    }
}

pub fn run_batch<F>(tasks: Vec<F>, priority: Priority)
where
    F: FnOnce() + Send + 'static,
{
    let mut jobs = Vec::with_capacity(tasks.len());
    for task in tasks {
        jobs.push(run(task, priority));
    }
    for job in jobs {
        job.wait();
    }
}
