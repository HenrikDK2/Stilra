use super::source::{Source, imports};
use super::upward;

const ROOT: &str = "mod state;\nuse render::{animation, gpu};\nuse state::State;\nfn main() {}";

fn found(inside: &str, text: &str) -> Vec<String> {
    upward(inside, text, &imports(ROOT)).into_iter().collect()
}

#[test]
fn a_lower_layer_may_not_name_a_higher_one() {
    let source = "use crate::{render::x, state::{backend, State}, handlers};\nfn f() { crate::backend::g(); }";

    assert_eq!(
        found("render/a.rs", source),
        ["backend", "handlers", "state"]
    );
    assert_eq!(found("state/a.rs", source), ["backend", "handlers"]);
    assert!(found("handlers/a.rs", source).is_empty());
    assert!(found("input/a.rs", source).is_empty(), "no layer");
}

#[test]
fn names_the_crate_root_imports_count_as_their_module() {
    assert_eq!(found("render/a.rs", "use crate::State;"), ["state"]);
    assert!(found("state/a.rs", "use crate::{animation, gpu};").is_empty());
}

#[test]
fn super_counts_only_when_it_reaches_the_crate_root() {
    let source = "use super::super::state::State;";

    assert_eq!(found("render/a.rs", source), ["state"]);
    assert_eq!(found("render/a/mod.rs", source), ["state"]);
    assert!(found("render/a/b.rs", source).is_empty());

    let inline = "mod inner { use super::super::super::state; }\nuse super::state;";
    assert_eq!(found("render/a.rs", inline), ["state"]);
    assert!(found("render/a.rs", "mod inner { use super::super::state; }").is_empty());
}

#[test]
fn comments_strings_and_test_items_do_not_count() {
    let source = "// crate::state\nconst A: &str = \"crate::state\";\n\
                  #[cfg(feature = \"unit-tests\")]\nmod tests { use crate::state; }\n\
                  #[cfg(test)]\nuse crate::handlers;\n\
                  struct S { #[cfg(test)] a: crate::state::A, b: crate::backend::B }";

    assert_eq!(found("render/a.rs", source), ["backend"]);
}

#[test]
fn path_attributes_of_product_modules_are_found() {
    let source = "#[path = \"a.rs\"]\npub mod a;\n#[cfg_attr(unix, path = \"b.rs\")]\nmod b;\n\
                  #[cfg(test)]\n#[path = \"t.rs\"]\nmod tests;\n#[path = \"u.rs\"]\n\
                  #[cfg(feature = \"unit-tests\")]\nmod unit;\nfn f() { let path = \"c.rs\"; }";

    assert_eq!(Source::parse(source).paths, ["a.rs", "b.rs"]);
}
