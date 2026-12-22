//! The text of one window from cold caches, as an app draws its first frame: column texts that
//! are only measured, names that fit, and names that need an ellipsis. `peak` holds what the
//! caches keep. Run with `just bench stilra-app text --counters`.

use stilra_app::ui::{Rect, Text, text::Style};
use stilra_app::wl::Scale;
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const NAME: Style = Style::new(13, 400);
const DETAIL: Style = Style::new(12, 450);

fn columns() -> Vec<String> {
    let sizes = ["KB", "MB", "GB", "TB", "PB", "EB"].map(|unit| format!("1000.0 {unit}"));
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let dates = months.map(|month| format!("28 {month} 8888"));

    sizes.into_iter().chain(dates).collect()
}

fn names() -> Vec<String> {
    let words = ["Report", "photo", "Invoice", "notes", "build", "Archive"];
    let row = |index: usize| {
        let word = words[index % words.len()];
        format!(
            "{word} {index:02}-{}.pdf",
            words[(index * 5 + 1) % words.len()]
        )
    };

    (0..40).map(row).collect()
}

fn main() {
    let mut bench = Bench::from_args();
    let (columns, names) = (columns(), names());

    bench.run("text/measure-columns", || {
        let mut text = Text::hermetic();
        let widest = columns.iter().map(|value| text.measure(value, DETAIL));
        black_box(widest.max());
        text
    });

    for (case, width) in [("fit", 400), ("cut", 90)] {
        bench.run(&format!("text/names-that-{case}"), || {
            let mut text = Text::hermetic();
            for name in &names {
                let label = text.ellipsized(name, NAME, Rect::new(0, 0, width, 20), Scale::ONE);
                black_box(label.map(|label| label.width()));
            }
            text
        });
    }
}
