use super::Screen;

impl Screen {
    /// Measure mode: dirty bit count, paint time in ns and pixel storage in bytes.
    pub(super) fn report_paint(dirty: &[bool], start: std::time::Instant, backing_bytes: usize) {
        let message = if dirty[0] {
            "full-redraw"
        } else {
            "widget-redraw"
        };

        eprintln!(
            "{message} {} {} {backing_bytes}",
            dirty.iter().filter(|d| **d).count(),
            start.elapsed().as_nanos()
        );
    }

    pub(super) fn report_reflow(&self, full: bool) {
        let moved = self
            .reflow
            .moved()
            .rects()
            .iter()
            .map(|rect| rect.height)
            .max();

        if moved.is_some() || !full && self.reflow.clips().next().is_some() {
            eprintln!("rail-reflow {}", moved.unwrap_or(0));
        }
    }
}
