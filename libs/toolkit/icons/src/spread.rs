//! Runs one function over many items on a few threads, keeping their order.

/// Threads one batch uses at most.
const MAX_THREADS: usize = 4;

/// Items one thread takes at least, so short batches stay on the caller's thread.
const MIN_PER_THREAD: usize = 4;

/// `items.iter().map(work).collect()`, spread over up to [`MAX_THREADS`] threads.
pub fn map<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_THREADS)
        .min(items.len() / MIN_PER_THREAD);

    if threads <= 1 {
        return items.iter().map(work).collect();
    }

    let chunk = items.len().div_ceil(threads);
    let work = &work;

    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(work).collect::<Vec<_>>()))
            .collect();
        let mut done = Vec::with_capacity(items.len());

        for worker in workers {
            let part = worker.join();
            done.extend(part.unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }

        done
    })
}
