//! Which instrumentation a canvas records with, and its cold pipeline setup.
use super::Canvas;

impl Canvas {
    /// Create and discard independent graphics pipelines for a cold setup measurement.
    #[inline]
    pub fn measure_pipeline_setup(&self) -> std::io::Result<()> {
        super::super::QuadPipelines::new(self.graphics.device().clone()).map(drop)
    }
}

#[cfg(test)]
mod instrumentation_tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    #[test]
    fn lavapipe_canvas_activates_sim_counters() {
        let Ok(device) = super::super::super::Device::open(0) else {
            return;
        };

        assert!(device.is_lavapipe());
        let pipelines = std::rc::Rc::new(
            super::super::super::QuadPipelines::new(std::rc::Rc::new(device)).unwrap(),
        );
        assert!(pipelines.instrumented());
        // SAFETY: the canvas is private to this function or test.
        let canvas = unsafe { super::Canvas::new(pipelines, 16, 16) }.unwrap();
        assert!(canvas.sim_counters_active());
    }
}
