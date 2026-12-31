//! Entry points for the `hot_paths` microbenchmark and `CountingAlloc` tests.

use std::{collections::BTreeMap, sync::Arc};

use screenshot_annotations::{Selection, Tool, annotations::effect, damage, raster};
use stilra_config::Look;
use stilra_ui::{Rect, Scale, Shapes, Text};
use stilra_wlclient::{Size, SurfaceDamage, still::Still};

use crate::{
    Mode, Topology,
    input::Hit,
    paint::{self, Model, Shown},
    toolbar::{Controls, Stage, Toolbar},
};

pub fn copy_shaded(pixels: &mut [u32], source: &[u32], size: Size, visible: Rect) {
    raster::copy_shaded(pixels, source, size, visible, None::<fn(&mut [u32])>);
}

pub fn shaded_row(dest: &mut [u32], source: &[u32], origin: (i32, i32), visible: Rect) {
    raster::shaded_row(dest, source, origin, visible);
}

pub fn damage_between(previous: &[u32], next: &[u32], size: Size) -> SurfaceDamage {
    damage::between(previous, next, size)
}

pub fn blur_rect(
    pixels: &mut [u32],
    bounds: Rect,
    region: Rect,
    width: i32,
    scratch: &mut Vec<u32>,
) {
    effect::apply_with_scratch(pixels, bounds, region, width, Tool::Blur, scratch);
}

pub fn pixelate_rect(
    pixels: &mut [u32],
    bounds: Rect,
    region: Rect,
    width: i32,
    scratch: &mut Vec<u32>,
) {
    effect::apply_with_scratch(pixels, bounds, region, width, Tool::Pixelate, scratch);
}

pub fn toolbar_layout_and_hit(bounds: Rect, point: (i32, i32)) -> bool {
    let controls = Controls {
        stage: Stage::Annotation,
        ..Default::default()
    };
    let toolbar = Toolbar::new(bounds, controls, Tool::Arrow, [90, 96, 92]);
    toolbar.hit(point).is_some() || toolbar.covers(point)
}

pub struct PartialBench {
    frames: BTreeMap<String, Arc<Still>>,
    topology: Topology,
    feedback: stilra_ui::interact::PointerFeedback<(u32, Hit)>,
    text: Text,
    shapes: Shapes,
    blur_scratch: Vec<u32>,
    look: Look,
    bounds: Rect,
    size: Size,
    pixels: Vec<u32>,
    saved: Vec<u32>,
    shown: Option<Shown>,
    crop_w: i32,
}

impl PartialBench {
    pub fn new(width: u32, height: u32, font: &str) -> Self {
        let size = Size::new(width, height);
        let bounds = Rect::new(0, 0, width as i32, height as i32);
        let src_pixels: Vec<u32> = (0..size.area() as u32)
            .map(|i| 0xff00_0000 | i.wrapping_mul(2_654_435_761) >> 8)
            .collect();
        let frame = Arc::new(Still {
            size,
            pixels: src_pixels,
        });
        let mut frames = BTreeMap::new();
        frames.insert("DP-1".to_owned(), frame);
        let mut bench = Self {
            frames,
            topology: Topology::default(),
            feedback: Default::default(),
            text: Text::new(font, font).without_fallback_discovery(),
            shapes: Shapes::default(),
            blur_scratch: Vec::new(),
            look: Look::default(),
            bounds,
            size,
            pixels: vec![0; size.area()],
            saved: Vec::new(),
            shown: None,
            crop_w: 800,
        };
        bench.step();
        bench
    }

    pub fn step(&mut self) -> bool {
        self.crop_w = if self.crop_w >= 880 {
            800
        } else {
            self.crop_w + 4
        };
        let mut sel = Selection::new(1, self.bounds);
        sel.crop.set(Rect::new(200, 160, self.crop_w, 500));
        let model = Model {
            frames: &self.frames,
            topology: &self.topology,
            mode: Mode::Region,
            tool: Tool::Select,
            color: crate::toolbar::COLORS[0],
            width: 3,
            selection: Some(&sel),
            pointer: Some((1, (200 + self.crop_w, 660))),
            feedback: &self.feedback,
            now: 0,
            target: None,
            controls: Controls::default(),
            mode_widths: [90, 96, 92],
            folder: "Pictures",
            focus: None,
            focused_output: None,
            context: None,
            typing: None,
            typing_focused: false,
            notice: None,
        };
        let next = model.shown(1, "DP-1", self.bounds, self.size, Scale::ONE);
        if let (Some(last), Some(next_shown)) = (&self.shown, &next) {
            let damage = paint::repaint(
                (last, next_shown),
                &mut self.pixels,
                &mut self.saved,
                |pixels| {
                    model.draw_overlays(
                        (1, "DP-1"),
                        (self.bounds, Scale::ONE),
                        pixels,
                        (&mut self.shapes, &mut self.text, &self.look),
                    );
                },
            );
            self.shown = next;
            return damage.is_some();
        }

        model.draw(
            1,
            "DP-1",
            self.bounds,
            &mut self.pixels,
            &mut self.saved,
            &mut self.blur_scratch,
            self.size,
            Scale::ONE,
            &mut self.shapes,
            &mut self.text,
            &self.look,
        );
        self.shown = next;
        false
    }
}
