//! The library's unit tests (`#[stilra_unit::test]` under the `unit-tests` feature), run with
//! libtest's command line: `cargo nextest run -p stilra-wm --test unit` or
//! `cargo test -p stilra-wm --test unit -- FILTER`.

mod occlusion_subsurface;
mod user_data;

fn main() {
    wm::testing::link_unit_tests();
    stilra_unit::main()
}
