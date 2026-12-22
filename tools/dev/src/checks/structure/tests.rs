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
        found("state/a.rs", source),
        ["backend", "handlers", "render"]
    );
    assert_eq!(found("render/a.rs", source), ["backend", "handlers"]);
    assert!(found("handlers/a.rs", source).is_empty());
    assert!(found("input/a.rs", source).is_empty(), "no layer");
}

#[test]
fn names_the_crate_root_imports_count_as_their_module() {
    assert_eq!(
        found("state/a.rs", "use crate::{animation, gpu};"),
        ["render"]
    );
    assert!(found("render/a.rs", "use crate::State;").is_empty());
}

#[test]
fn super_counts_only_when_it_reaches_the_crate_root() {
    let source = "use super::super::render::Damage;";

    assert_eq!(found("state/a.rs", source), ["render"]);
    assert_eq!(found("state/a/mod.rs", source), ["render"]);
    assert!(found("state/a/b.rs", source).is_empty());

    let inline = "mod inner { use super::super::super::render; }\nuse super::render;";
    assert_eq!(found("state/a.rs", inline), ["render"]);
    assert!(found("state/a.rs", "mod inner { use super::super::render; }").is_empty());
}

#[test]
fn comments_strings_and_test_items_do_not_count() {
    let source = "// crate::handlers\nconst A: &str = \"crate::handlers\";\n\
                  #[cfg(feature = \"unit-tests\")]\nmod tests { use crate::handlers; }\n\
                  #[cfg(test)]\nuse crate::handlers;\n\
                  struct S { #[cfg(test)] a: crate::handlers::A, b: crate::backend::B }";

    assert_eq!(found("render/a.rs", source), ["backend"]);
}

#[test]
fn path_attributes_of_product_modules_are_found() {
    let source = "#[path = \"a.rs\"]\npub mod a;\n#[cfg_attr(unix, path = \"b.rs\")]\nmod b;\n\
                  #[cfg(test)]\n#[path = \"t.rs\"]\nmod tests;\n#[path = \"u.rs\"]\n\
                  #[cfg(feature = \"unit-tests\")]\nmod unit;\nfn f() { let path = \"c.rs\"; }";

    assert_eq!(Source::parse(source).paths, ["a.rs", "b.rs"]);
}
