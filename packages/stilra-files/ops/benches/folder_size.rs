//! Folder-size measurement benchmarks: single large tree walk and multi-folder
//! workload (1 large folder + 20 small folders) comparing serial vs concurrent pool.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool, mpsc},
    time::Instant,
};

use files_ops::folder_size::{
    FolderSizePool, FolderSizePriority, FolderSizeReply, FolderSizeRequest, measure,
};
use stilra_microbench::{Bench, black_box};

struct Fixture {
    root: PathBuf,
    large: PathBuf,
    small: Vec<PathBuf>,
}

struct WorkloadTimings {
    first_small_ns: u64,
    all_small_ns: u64,
    total_ns: u64,
}

impl Fixture {
    fn create() -> Self {
        let root = std::env::temp_dir().join(format!("files-ops-fsize-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let large = root.join("00-large");

        for dir_index in 0..100 {
            let sub = large.join(format!("d{dir_index:03}/nested"));
            fs::create_dir_all(&sub).expect("large subdir");

            for file_index in 0..50 {
                fs::write(sub.join(format!("f{file_index:02}.bin")), b"12345678")
                    .expect("large file");
            }
        }

        let mut small = Vec::with_capacity(20);

        for index in 0..20 {
            let dir = root.join(format!("small-{index:02}"));
            let sub = dir.join("sub");
            fs::create_dir_all(&sub).expect("small subdir");

            for file_index in 0..20 {
                fs::write(sub.join(format!("item-{file_index:02}.txt")), b"abcd")
                    .expect("small file");
            }

            small.push(dir);
        }

        Self { root, large, small }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn measure_serial_workload(large: &Path, small: &[PathBuf]) -> WorkloadTimings {
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let _ = black_box(measure(large, &stop));
    let mut first_small_ns = 0u64;

    for (index, dir) in small.iter().enumerate() {
        let _ = black_box(measure(dir, &stop));
        if index == 0 {
            first_small_ns = start.elapsed().as_nanos() as u64;
        }
    }

    let all_small_ns = start.elapsed().as_nanos() as u64;

    WorkloadTimings {
        first_small_ns,
        all_small_ns,
        total_ns: all_small_ns,
    }
}

fn measure_pool_workload(
    pool: &FolderSizePool,
    rx: &mpsc::Receiver<FolderSizeReply>,
    generation: u64,
    large: &Path,
    small: &[PathBuf],
) -> WorkloadTimings {
    let start = Instant::now();
    // Submit the large folder first (slot 0), then all 20 small folders (slots 1..=20).
    pool.submit(FolderSizeRequest {
        generation,
        id: 0,
        path: large.to_owned(),
        stop: Arc::new(AtomicBool::new(false)),
        priority: FolderSizePriority::Foreground,
    });

    for (index, dir) in small.iter().enumerate() {
        pool.submit(FolderSizeRequest {
            generation,
            id: (index + 1) as u32,
            path: dir.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            priority: FolderSizePriority::Foreground,
        });
    }

    let mut first_small_ns = 0u64;
    let mut all_small_ns = 0u64;
    let mut small_done = 0usize;
    let mut final_done = 0usize;
    let total_expected = 1 + small.len();

    while final_done < total_expected {
        let reply = rx.recv().expect("pool reply");
        black_box(&reply);

        if !reply.is_final {
            continue;
        }

        final_done += 1;

        if reply.id > 0 {
            small_done += 1;
            if small_done == 1 {
                first_small_ns = start.elapsed().as_nanos() as u64;
            }
            if small_done == small.len() {
                all_small_ns = start.elapsed().as_nanos() as u64;
            }
        }
    }

    let total_ns = start.elapsed().as_nanos() as u64;

    WorkloadTimings {
        first_small_ns,
        all_small_ns,
        total_ns,
    }
}

fn summarize(label: &str, mut samples: Vec<u64>) {
    samples.sort_unstable();
    let n = samples.len();
    let median = samples[n / 2];
    let p95 = samples[(n * 95 / 100).min(n - 1)];
    let worst = samples[n - 1];
    eprintln!(
        "{label:<36} median={:>8.2} ms  p95={:>8.2} ms  worst={:>8.2} ms",
        median as f64 / 1e6,
        p95 as f64 / 1e6,
        worst as f64 / 1e6,
    );
}

fn main() {
    let mut bench = Bench::from_args();
    let fixture = Fixture::create();
    let stop = AtomicBool::new(false);

    bench.run("folder-size/large-5000", || {
        measure(black_box(&fixture.large), &stop)
    });

    let mut first_small = Vec::new();
    let mut all_small = Vec::new();
    let mut total = Vec::new();

    for _ in 0..15 {
        let sample = measure_serial_workload(&fixture.large, &fixture.small);
        first_small.push(sample.first_small_ns);
        all_small.push(sample.all_small_ns);
        total.push(sample.total_ns);
    }

    summarize("workload/serial/first-small", first_small);
    summarize("workload/serial/all-20-small", all_small);
    summarize("workload/serial/total", total);

    let (tx, rx) = mpsc::channel();
    let pool = FolderSizePool::start(move |reply| {
        let _ = tx.send(reply);
    })
    .expect("folder size pool");

    // Warm up persistent worker threads once.
    let _ = measure_pool_workload(&pool, &rx, 1, &fixture.large, &fixture.small);

    let mut first_small = Vec::new();
    let mut all_small = Vec::new();
    let mut total = Vec::new();

    for iter in 0..15u64 {
        let sample = measure_pool_workload(&pool, &rx, iter + 2, &fixture.large, &fixture.small);
        first_small.push(sample.first_small_ns);
        all_small.push(sample.all_small_ns);
        total.push(sample.total_ns);
    }

    summarize("workload/pool/first-small", first_small);
    summarize("workload/pool/all-20-small", all_small);
    summarize("workload/pool/total", total);
}
