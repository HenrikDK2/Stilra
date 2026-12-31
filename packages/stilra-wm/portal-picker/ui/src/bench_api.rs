//! Fixtures for `benches/hot_paths.rs` and `tests/hot_path_alloc.rs`; not an API.
use crate::{
    data::{Catalog, Toplevel, Visibility},
    hit::{Hit, hit_test, pointer_hit},
    images::Images,
    layout::Layout,
    model::{Context, Model, Purpose, Tab},
    paint::{self, View},
    source::{SOURCE_MONITOR, SOURCE_WINDOW},
};

use stilra_share_protocol::picker::{Output, OutputMode};
use stilra_ui::{Scale, Shapes, Text, Widgets, interact::PointerFeedback};

const WIDTH: i32 = 1920;
const HEIGHT: i32 = 1080;

/// A windows tab with 24 cards over two outputs.
pub struct PickerBench {
    model: Model,
    empty: Model,
    catalog: Catalog,
    /// The empty state has its own: the card order is cached per catalog.
    empty_catalog: Catalog,
    look: stilra_config::Look,
    text: Text,
    shapes: Shapes,
    pixels: Vec<u32>,
}

impl Default for PickerBench {
    fn default() -> Self {
        Self::new()
    }
}

fn model() -> Model {
    let mut model = Model::new(Context {
        purpose: Purpose::ScreenCast,
        app_id: "org.example.Meet".into(),
        types: SOURCE_MONITOR | SOURCE_WINDOW,
        remember: true,
    });
    model.tab = Tab::Windows;
    model
}

impl PickerBench {
    pub fn new() -> Self {
        let mut empty = model();
        let empty_catalog = catalog();
        empty.filter = stilra_ui::TextEdit::new("no such window".into(), 0);
        let look = stilra_config::Look::default();
        let text = Text::new(&look.font, &look.mono).without_fallback_discovery();

        Self {
            model: model(),
            empty,
            catalog: catalog(),
            empty_catalog,
            look,
            text,
            shapes: Shapes::default(),
            pixels: vec![0; (WIDTH * HEIGHT) as usize],
        }
    }

    fn sweep(model: &Model, catalog: &Catalog) -> usize {
        let layout = Layout::new(WIDTH, HEIGHT, model, catalog);
        let mut hits = 0;
        for y in (0..HEIGHT).step_by(90) {
            for x in (0..WIDTH).step_by(160) {
                let hit = hit_test(&layout, model, catalog, x, y);
                hits += usize::from(hit.is_some());
                std::hint::black_box(pointer_hit(model, catalog, hit));
            }
        }
        hits
    }

    /// Layout plus a 12 x 12 pointer sweep over the card grid.
    pub fn layout_and_hit(&mut self) -> usize {
        Self::sweep(&self.model, &self.catalog)
    }

    /// The same sweep over the empty-filter state.
    pub fn empty_hit(&mut self) -> usize {
        Self::sweep(&self.empty, &self.empty_catalog)
    }

    /// What thumbnail sync and tooltips read from the card list.
    pub fn visible_cards(&mut self) -> usize {
        let cards = self.model.cards(&self.catalog);
        cards.iter().filter(|top| !top.excluded()).count()
    }

    /// One full repaint of the Windows grid.
    pub fn paint_windows(&mut self) -> u32 {
        let layout = Layout::new(WIDTH, HEIGHT, &self.model, &self.catalog);
        let feedback = PointerFeedback::<Hit>::default();
        let images = Images::default();
        let view = View {
            model: &self.model,
            catalog: &self.catalog,
            layout: &layout,
            images: &images,
            hover: None,
            feedback: &feedback,
            now: 0,
            keyboard: false,
        };
        Widgets::new(&mut self.text, &self.look.theme, &mut self.shapes).draw(
            &mut self.pixels,
            layout.card,
            Scale::ONE,
            |brush| paint::paint(brush, &view),
        );
        self.pixels[(HEIGHT / 2 * WIDTH + WIDTH / 2) as usize]
    }
}

fn catalog() -> Catalog {
    let mut catalog = Catalog::default();
    for name in ["DP-1", "HDMI-A-1"] {
        let mode = OutputMode {
            width: 1920,
            height: 1080,
            ..OutputMode::default()
        };
        catalog.outputs.set(Output::new(name, mode));
    }

    for handle in 1..=24 {
        catalog.set_toplevel(Toplevel {
            handle,
            focus_serial: handle,
            app_id: "org.example.Editor".into(),
            title: format!("Document {handle}"),
            workspace: 1,
            state: Visibility::Visible,
            output: "DP-1".into(),
            x: 0,
            y: 0,
            width: 800,
            height: 600,
            excluded_by: String::new(),
        });
    }
    catalog
}
