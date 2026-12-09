//! Frame-callback counting behind the `progress` and `gated` reports.
use super::Surface;

impl Surface {
    /// Count a callback toward the `progress_frames` report.
    pub(super) fn count_progress(&mut self) {
        let Some(left) = self.callbacks_until_progress.as_mut() else {
            return;
        };

        *left -= 1;

        if *left == 0 {
            println!("{} frames", self.progress_frames);
            self.callbacks_until_progress = None;
        }
    }
}
