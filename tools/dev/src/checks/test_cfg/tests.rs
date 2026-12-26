use super::*;

fn assert_visible(source: &str, expected: &[&str]) {
    let masked = without_test_items(source, source.into());
    assert_eq!(masked.len(), source.len());
    assert!(
        source
            .bytes()
            .zip(masked.bytes())
            .all(|(original, rendered)| {
                rendered == original || (original != b'\n' && rendered == b' ')
            })
    );
    let visible: Vec<_> = masked
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(visible, expected, "{source}");
}

#[test]
fn production_features_in_any_branch_keep_the_item_visible() {
    let test_only = |text| {
        let tokens = lex(text);
        let tokens: Vec<_> = tokens.iter().map(|token| token.value.as_str()).collect();
        only_for_tests(&tokens)
    };
    assert!(!test_only(r#"#[cfg(any(test, feature = "shipped"))]"#));
    assert!(test_only(r#"#[cfg(all(test, not(feature = "shipped")))]"#));
    assert!(test_only(
        r#"#[cfg(any(test, all(feature = "unit-tests", unix)))]"#
    ));
    assert!(!test_only("#[cfg(not(test))]"));
}

#[test]
fn enum_and_literal_entries_preserve_sibling_fields_and_closing_delimiters() {
    let source = r#"
        enum Choice {
            #[cfg(test)] Probe { extra: Vec<(u8, u16)> },
            Live {
                kept: u32,
                #[cfg(test)] détail: Result<u8, [u16; 2]>
            },
            #[cfg(test)] Last(Box<[u8; 3]>)
        }

        fn create(a: u32, b: u32, c: u32, d: u32) -> Example {
            Example {
                #[cfg(test)] scratch: a < b,
                route: c > d,
                #[cfg(test)] discarded: Item::<u8, u16> { contents: [1, 2] },
                ready: true,
                #[cfg(test)] last: (1, [2, 3])
            }
        }
    "#;
    assert_visible(
        source,
        &[
            "enum Choice {",
            "Live {",
            "kept: u32,",
            "},",
            "}",
            "fn create(a: u32, b: u32, c: u32, d: u32) -> Example {",
            "Example {",
            "route: c > d,",
            "ready: true,",
            "}",
            "}",
        ],
    );
}

#[test]
fn block_arms_can_omit_the_comma_without_consuming_the_next_arm() {
    let source = r#"
        match input {
            #[cfg(test)] Entry { pair: (0, 1) } if { ready() } => {
                probe();
            }
            Entry { pair: (2, 3) } => {
                production();
            }
            _ => {}
        }
    "#;
    assert_visible(
        source,
        &[
            "match input {",
            "Entry { pair: (2, 3) } => {",
            "production();",
            "}",
            "_ => {}",
            "}",
        ],
    );
}

#[test]
fn declarations_with_commas_end_at_their_own_bodies_or_semicolons() {
    let items = [
        "pub(crate) async unsafe fn fixture<T, U>() where T: Bound<{ 1 < 2 }, U>, U: Copy {}",
        "pub struct Fixture<T, U>(T, U) where T: Bound<1, U>, U: Copy;",
        "pub enum Fixture<T, U> { Probe(T, U), Other }",
        "pub unsafe trait Fixture<T, U>: Bound<1, U> where T: Copy, U: Copy {}",
        "unsafe impl<T, U> Bound<1, U> for Fixture<T, U> where T: Copy, U: Copy {}",
        "pub type Fixture<T> = Result<T, u32>;",
        "const FIXTURE: (u8, u16) = { (1, 2) };",
        "static FIXTURE: [u8; 2] = [1, 2];",
        "pub mod fixture { use super::{A, B}; }",
        "use super::{A, B};",
        "unsafe extern \"C\" { fn fixture(a: u8, b: u16); }",
        "extern crate std;",
        "macro_rules! fixture { ($first:expr, $second:expr) => { ($first, $second) }; }",
        "crate::fixture! { (1, 2) }",
    ];
    for item in items {
        let source = format!("#[cfg(test)]\n{item}\nfn production() {{}}\n");
        assert_visible(&source, &["fn production() {}"]);
    }
}

#[test]
fn test_marker_must_be_the_last_component_of_an_attribute_path() {
    assert!(is_test_attribute(&lex("test")));
    assert!(is_test_attribute(&lex("stilra_unit::test")));
    assert!(is_test_attribute(&lex(
        "tokio::test(worker_threads = 2, flavor = \"multi_thread\")"
    )));
    assert!(!is_test_attribute(&lex("options, test")));
    assert!(!is_test_attribute(&lex("options = test")));
    assert!(!is_test_attribute(&lex("tests::setup")));
}
