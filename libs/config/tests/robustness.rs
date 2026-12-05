//! Damaged configuration text never panics the lexer, editor or value parsers.

use stilra_config::{
    Alpha, Color, Units, block_header, block_settings, first_word, parse_nanos, set_block_settings,
    uncomment, uncomment_color_value,
};

use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const SAMPLE: &str = r##"# comment
output "DP-1" {
    peak = 800 # nits
    color = #336699cc
    interval = 1.5s
}
bind = Mod+Return exec "foot --title 'a b'"
"##;

#[test]
fn lexer_and_editor_survive_damaged_text() {
    robustness("config", &[SAMPLE.as_bytes()], |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let _ = set_block_settings(&text, "output", &[("peak", "950"), ("min", "0.1")]);

        for line in text.lines() {
            let _ = (
                uncomment(line),
                uncomment_color_value(line),
                first_word(line),
            );
            let _ = block_header(line);
            let _ = Color::parse(line, Alpha::Optional);
            let _ = parse_nanos(line, Units::LONG);
        }

        for _ in block_settings(&text, "output") {}
    });
}
