//! Single-line text layout as the panel and Files lay out labels: shaping, measuring,
//! ellipsizing and wrapping. Run side by side with `just bench stilra-font`.

use stilra_font::{Face, Font, Layout};
use stilra_microbench::{Bench, black_box};

const FONT: &[u8] = include_bytes!("../tests/fixtures/NotoSans.ttf");
const LABEL: &str = "Files  Downloads/ report-final (2).pdf";
const PARAGRAPH: &str = "Stilra keeps every window on a private workspace until you move it, \
                         so a notification, a file copy or a screenshot never steals focus \
                         from the window you are typing in.";

fn main() {
    let mut bench = Bench::from_args();
    let font = Font::parse(FONT).expect("fixture font");
    let layout = Layout::new(vec![Face::new(&font, 14., 400, false).unwrap()]).unwrap();

    bench.run_switch("shape/label-plan-cache", "font-shape-plan-cache", || {
        layout.line(black_box(LABEL))
    });
    bench.run("line/label-new-layout", || {
        Layout::new(vec![Face::new(&font, 14., 400, true).unwrap()])
            .unwrap()
            .line(black_box(LABEL))
    });
    bench.run("face/new", || Face::new(&font, 14., 400, true).unwrap());
    bench.run("measure/label", || layout.measure(black_box(LABEL)));
    bench.run("line/label", || layout.line(black_box(LABEL)));
    bench.run("ellipsize/label-120px", || {
        layout.ellipsize(black_box(LABEL), 120.)
    });
    bench.run("wrap/paragraph-240px", || {
        layout.wrap(black_box(PARAGRAPH), 240., 8)
    });
}
