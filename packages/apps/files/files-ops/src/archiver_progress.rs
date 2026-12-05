use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use crate::{archiver::Listing, fileops::Progress};

pub(crate) struct Tally<'a> {
    progress: &'a Progress,
    entries: HashMap<PathBuf, VecDeque<u64>>,
    samples: VecDeque<(Instant, u64)>,
    previous: Option<u64>,
    bytes: u64,
    files: usize,
}

impl<'a> Tally<'a> {
    pub fn new(listing: Listing, progress: &'a Progress) -> Self {
        progress
            .archive_total
            .store(listing.bytes, Ordering::Relaxed);
        progress
            .archive_files
            .store(listing.entries.len(), Ordering::Relaxed);
        let mut entries: HashMap<PathBuf, VecDeque<u64>> = HashMap::new();

        for (path, size) in listing.entries {
            entries.entry(path).or_default().push_back(size);
        }

        Self {
            progress,
            entries,
            samples: VecDeque::from([(Instant::now(), 0)]),
            previous: None,
            bytes: 0,
            files: 0,
        }
    }

    pub fn entry(&mut self, path: &Path) {
        self.finish();
        let normalized = path.strip_prefix(".").unwrap_or(path);
        self.previous = Some(
            self.entries
                .get_mut(normalized)
                .and_then(VecDeque::pop_front)
                .unwrap_or(0),
        );
    }

    pub fn finish(&mut self) {
        let Some(size) = self.previous.take() else {
            return;
        };

        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        self.progress.bytes.store(self.bytes, Ordering::Relaxed);
        self.progress
            .archive_done
            .store(self.files, Ordering::Relaxed);

        let now = Instant::now();

        if self
            .samples
            .back()
            .is_some_and(|(then, _)| now.duration_since(*then) < Duration::from_millis(100))
        {
            return;
        }

        self.samples.push_back((now, self.bytes));

        while self.samples.len() > 1
            && now.duration_since(self.samples[0].0) > Duration::from_secs(2)
        {
            self.samples.pop_front();
        }

        let (then, bytes) = self.samples[0];
        let rate = ((self.bytes - bytes) as f64 / now.duration_since(then).as_secs_f64()) as u64;
        let left = self
            .progress
            .archive_total
            .load(Ordering::Relaxed)
            .saturating_sub(self.bytes);
        self.progress
            .archive_eta
            .store(left.checked_div(rate).unwrap_or(0), Ordering::Relaxed);
    }
}
