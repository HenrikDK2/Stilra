use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use crate::archiver::Listing;
use files_transfer::Progress;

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
        self.finish_at(Instant::now());
    }

    fn finish_at(&mut self, now: Instant) {
        let Some(size) = self.previous.take() else {
            return;
        };

        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        self.progress.bytes.store(self.bytes, Ordering::Relaxed);
        self.progress
            .archive_done
            .store(self.files, Ordering::Relaxed);

        if self
            .samples
            .back()
            .is_some_and(|(then, _)| now.duration_since(*then) < Duration::from_millis(100))
        {
            return;
        }

        self.samples.push_back((now, self.bytes));

        // Two samples at least: without an earlier one there is no rate.
        while self.samples.len() > 2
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_slower_than_the_sample_window_still_show_the_time_left() {
        let progress = Progress::default();
        let names = ["a", "b", "c", "d"];
        let listing = Listing {
            entries: names.map(|name| (name.into(), 300)).into(),
            bytes: 1200,
            sizes_unknown: false,
        };
        let mut tally = Tally::new(listing, &progress);
        let start = tally.samples[0].0;

        // Three seconds for each 300-byte file: 100 bytes a second.
        for (done, name) in (1..).zip(names) {
            tally.previous = None;
            tally.entry(Path::new(name));
            tally.finish_at(start + Duration::from_secs(3 * done));
            assert_eq!(
                progress.archive_eta.load(Ordering::Relaxed),
                12 - 3 * done,
                "after {name}"
            );
        }
    }
}
