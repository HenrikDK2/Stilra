//! The library's unit tests (`#[stilra_unit::test]` under the `unit-tests` feature), run with
//! libtest's command line: `cargo nextest run -p stilra-wm --test unit` or
//! `cargo test -p stilra-wm --test unit -- FILTER`.

pub(crate) mod backend;
pub(crate) mod capture;
pub(crate) mod commit;
pub(crate) mod ctl;
pub(crate) mod drag;
pub(crate) mod handlers;
pub(crate) mod input;
pub(crate) mod output;
pub(crate) mod profile;
pub(crate) mod render;
pub(crate) mod run;
pub(crate) mod scanout;
pub(crate) mod session;
pub(crate) mod state;
pub(crate) mod testing;
pub(crate) mod user_data;
pub(crate) mod window_management;
pub(crate) mod xwayland;

fn main() {
    wm::testing::link_unit_tests();
    stilra_unit::main()
}
