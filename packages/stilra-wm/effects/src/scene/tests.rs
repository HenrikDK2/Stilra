use super::*;
use std::cell::Cell;
use wm_core::focus::Desktop;

#[derive(Clone, Copy)]
struct Item(u32, i8, Option<u32>, u8);

impl Stacked for Item {
    fn stack(&self) -> i8 {
        self.1
    }
    fn stack_root(&self) -> Option<u32> {
        self.2
    }
    fn lift(&self) -> u8 {
        self.3
    }
}

fn ref_stage(scene: Scene<'_, Item, Desktop>, layer: i8, split: bool) -> Vec<u32> {
    let take = if split && layer == 1 {
        0
    } else {
        scene.surfaces.len()
    };
    let want = if split && layer > 1 { layer - 1 } else { layer };
    let windows = scene
        .surfaces
        .iter()
        .take(take)
        .filter(|s| s.1 == want && s.2.is_none() && s.3 == 0);
    let stack = (layer == i8::from(split)).then_some(scene);
    let floats = stack
        .into_iter()
        .flat_map(|sc| sc.model.stack())
        .flat_map(|id| {
            scene
                .surfaces
                .iter()
                .filter(move |s| s.2 == Some(id) && s.3 == 0)
        });
    let high = scene.surfaces.iter().map(|s| s.3).max().unwrap_or(0);
    let lifted = stack
        .into_iter()
        .flat_map(|_| 1..=high.min(LIFT_MAX))
        .flat_map(|rank| scene.surfaces.iter().filter(move |s| s.3 == rank));
    windows.chain(floats).chain(lifted).map(|s| s.0).collect()
}

#[test]
fn ordered_and_paint_stage_match_reference_order() {
    let config = wm_settings::config::Config::parse("", wm_core_api::keymap::Mods::SUPER).unwrap();
    let mut model = Desktop::new(config.layouts, 1920, 1080);
    for id in [10, 20] {
        model.insert_with_geometry(id, None, None);
        model.float_from_hint(id, Rect::new(0, 0, 100, 100));
    }
    let surfaces = [
        Item(1, 2, None, 0),
        Item(2, 0, None, 2),
        Item(3, 0, Some(20), 0),
        Item(4, -2, None, 0),
        Item(5, 0, Some(10), 0),
        Item(6, 0, Some(10), 1),
        Item(7, 0, None, 0),
        Item(8, 1, None, 0),
        Item(9, 0, None, 9),
        Item(10, 3, None, 0),
    ];
    let scene = Scene {
        surfaces: &surfaces,
        model: &model,
        bounds: Rect::new(0, 0, 1920, 1080),
        background: [0; 4],
    };
    let expected: Vec<_> = (-2..=3)
        .flat_map(|layer| ref_stage(scene, layer, false))
        .collect();
    assert_eq!(scene.ordered().map(|s| s.0).collect::<Vec<_>>(), expected);
    assert_eq!(
        scene
            .ordered_indices()
            .map(|idx| surfaces[idx].0)
            .collect::<Vec<_>>(),
        expected
    );

    for split in [false, true] {
        for layer in -2..=3 {
            let got: Vec<_> = scene.paint_stage(layer, split).map(|s| s.0).collect();
            assert_eq!(got, ref_stage(scene, layer, split));
        }
    }
}

struct Counted<'a> {
    item: Item,
    probes: &'a Cell<usize>,
}

impl Stacked for Counted<'_> {
    fn stack(&self) -> i8 {
        self.probes.set(self.probes.get() + 1);
        self.item.1
    }
    fn stack_root(&self) -> Option<u32> {
        self.probes.set(self.probes.get() + 1);
        self.item.2
    }
    fn lift(&self) -> u8 {
        self.probes.set(self.probes.get() + 1);
        self.item.3
    }
}

#[test]
fn ordered_uses_tight_layer_and_float_bounds() {
    let config = wm_settings::config::Config::parse("", wm_core_api::keymap::Mods::SUPER).unwrap();
    let mut model = Desktop::new(config.layouts, 1920, 1080);
    for id in [10, 20, 30] {
        model.insert_with_geometry(id, None, None);
        model.float_from_hint(id, Rect::new(0, 0, 100, 100));
    }

    // 100 surfaces: 1 wallpaper (-2), 1 panel (1), 1 overlay (2), 2 floats clustered
    // at indices 3..=4, and 95 normal tiled windows (0) at indices 5..100.
    let probes = Cell::new(0);
    let mut surfaces = Vec::with_capacity(100);
    surfaces.push(Counted {
        item: Item(1, -2, None, 0),
        probes: &probes,
    });
    surfaces.push(Counted {
        item: Item(2, 1, None, 0),
        probes: &probes,
    });
    surfaces.push(Counted {
        item: Item(3, 2, None, 0),
        probes: &probes,
    });
    surfaces.push(Counted {
        item: Item(4, 0, Some(10), 0),
        probes: &probes,
    });
    surfaces.push(Counted {
        item: Item(5, 0, Some(20), 0),
        probes: &probes,
    });
    for i in 6..=100u32 {
        surfaces.push(Counted {
            item: Item(i, 0, None, 0),
            probes: &probes,
        });
    }

    let scene = Scene {
        surfaces: &surfaces,
        model: &model,
        bounds: Rect::new(0, 0, 1920, 1080),
        background: [0; 4],
    };
    let ids: Vec<u32> = scene.ordered().map(|s| s.item.0).collect();
    assert_eq!(ids.len(), 100);
    assert_eq!(ids[0], 1);
    assert_eq!(ids[96..], [4, 5, 2, 3]);

    // Without tight bounds, 4 layers (400 items) + 3 floats (300 items) would touch
    // 700 items (>1400 probes). With tight bounds, layers 1 & 2 touch 1 item each and
    // each float touches only indices 3..=4 (2 items).
    assert!(
        probes.get() < 700,
        "expected tight span scanning, got {} probes",
        probes.get()
    );
}
