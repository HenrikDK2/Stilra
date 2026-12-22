//! Task Manager paint scratch shared by window, tooltip and graph repaints.
use super::{Rect, SAMPLE_NS, Size};

#[derive(Default)]
pub(super) struct Canvas {
    pixels: Vec<u32>,
    smaller: Option<(usize, u64)>,
}

impl Canvas {
    /// PERF: observe the largest strip of a whole frame, never a graph's damage band.
    /// Release excess only after one sampling interval at the same smaller size.
    pub(super) fn observe(&mut self, size: Size, now: u64) {
        const MIB_PIXELS: usize = (1 << 20) / size_of::<u32>();
        let count = size.width as usize * size.height as usize;
        let capacity = self.pixels.capacity();
        if count > capacity / 2 || capacity - count < MIB_PIXELS {
            self.smaller = None;
        } else if let Some((previous, since)) = self.smaller
            && count == previous
        {
            if now.saturating_sub(since) >= SAMPLE_NS {
                self.pixels.truncate(count);
                self.pixels.shrink_to_fit();
                self.smaller = None;
            }
        } else {
            self.smaller = Some((count, now));
        }
    }

    /// The painter fills the entire slice. Keep its tail initialized rather
    /// than zeroing it again each time a full frame follows a graph repaint.
    pub(super) fn band(&mut self, physical: Rect) -> &mut [u32] {
        let count = physical.width as usize * physical.height as usize;
        if count > self.pixels.len() {
            self.pixels.resize(count, 0);
        }
        &mut self.pixels[..count]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hit, paint};
    use stilra_ui::{Scale, Shapes, Text, Theme, Widgets};

    #[test]
    fn stable_smaller_window_releases_full_canvas_but_graph_bands_do_not() {
        let mut canvas = Canvas::default();
        let large = Size::new(1260, 1440);
        let small = Size::new(1260, 480);
        let band = Rect::new(0, 32, 1260, 22);
        canvas.observe(large, 0);
        canvas.band(Rect::new(0, 0, 1260, 1440)).fill(1);
        let peak = canvas.pixels.capacity();
        for step in 1..=90 {
            canvas.observe(large, step * SAMPLE_NS / 30);
            assert_eq!(canvas.band(band).len(), 1260 * 22);
        }
        assert_eq!(canvas.pixels.capacity(), peak);
        canvas.observe(small, 4 * SAMPLE_NS);
        canvas.observe(small, 5 * SAMPLE_NS - 1);
        assert_eq!(canvas.pixels.capacity(), peak);
        canvas.observe(small, 5 * SAMPLE_NS);
        assert_eq!(canvas.pixels.capacity(), 1260 * 480);
        let address = canvas.pixels.as_ptr();
        for step in 6..30 {
            canvas.observe(small, step * SAMPLE_NS);
            canvas.band(band).fill(2);
            let full = canvas.band(Rect::new(0, 0, 1260, 480));
            assert_eq!(full.as_ptr(), address);
            // Expanding back from a small band did not zero the untouched tail.
            assert_eq!(full.last(), Some(&1));
        }
    }

    #[test]
    fn dragging_or_returning_to_the_large_window_resets_the_trim_delay() {
        let mut canvas = Canvas::default();
        canvas.band(Rect::new(0, 0, 1024, 1024)).fill(1);
        let peak = canvas.pixels.capacity();
        for (now, height) in [512, 460, 1024, 512, 460].into_iter().enumerate() {
            canvas.observe(Size::new(1024, height), now as u64 * SAMPLE_NS);
            assert_eq!(canvas.pixels.capacity(), peak);
        }
    }

    #[test]
    fn reused_bands_replace_stale_pixels_under_translucent_tooltips() {
        let mut canvas = Canvas::default();
        let mut app = crate::tests::fixture();
        app.filter = 1;
        app.snapshot.processes[0].name = "Long application name ".repeat(9);
        app.rebuild(true);
        app.resize(Size::new(481, 401));
        app.hover = Hit::Row(0);
        let mut shapes = Shapes::default();
        let mut text = Text::hermetic();
        let mut theme = Theme::default();
        theme.popover.alpha = 146;
        for units in [240, 138, 120] {
            let scale = Scale::from_units(units);
            let layout = app.layout;
            for area in [layout.bounds, layout.list, layout.bounds] {
                let physical = area.scaled(scale);
                let actual = canvas.band(physical);
                actual.fill(0x1234_5678);
                let mut expected = vec![0; (physical.width * physical.height) as usize];
                shapes.begin_frost(true);
                let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
                let tip = paint::frame(&mut widgets, &mut expected, area, scale, &mut app);
                assert_eq!(
                    paint::frame(&mut widgets, actual, area, scale, &mut app),
                    tip
                );
                assert!(actual == expected, "{units} {area:?}");
            }
        }
    }
}
