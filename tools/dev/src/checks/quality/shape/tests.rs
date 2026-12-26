use super::*;

fn rules(source: &str) -> Vec<&'static str> {
    let edited = Written::from([("app.rs".into(), (1..=source.lines().count()).collect())]);
    inspect("app.rs", source, &edited)
        .into_iter()
        .map(|(rule, _)| rule)
        .collect()
}

#[test]
fn literals_macros_and_generated_sources_are_opaque() {
    for text in [
        r##"let raw = r#"mod helpers;"#;"##,
        "sample! {mod util;}",
        "/* mod util; */",
        "// @generated\nmod utils;",
        "macro_rules! example { () => {mod misc;} }",
    ] {
        assert!(rules(text).is_empty(), "{text}");
    }

    assert_eq!(rules("mod helpers;"), ["vague-module"]);
    assert_eq!(
        rules("fn wait() { std::thread::yield_now(); }"),
        ["busy-wait"]
    );
}

#[test]
fn tuple_order_and_chains_distinguish_binding_from_borrowing() {
    assert_eq!(
        rules("fn size() -> (u32,u32,bool) {todo!()}"),
        ["unnamed-tuple"]
    );
    assert_eq!(
        rules("struct Size { coords: Option<(u32,u32,bool)> }"),
        ["unnamed-tuple"]
    );
    assert!(rules("fn size() -> (u32,i32,bool) {todo!()}").is_empty());
    assert!(rules("impl Trait for T {fn size() -> (u32,u32,bool) {todo!()}}").is_empty());
    assert_eq!(
        rules("fn create(owner:u32,(left,top,width):(i32,i32,u32)) {}"),
        ["packed-arguments"]
    );
    assert_eq!(
        rules("fn create(){let (red,green,blue)=(1,2,\n3);}"),
        ["packed-binding"]
    );
    assert_eq!(
        rules("fn create(){let name=read(); let name=name.trim(); let name=name.to_owned();}"),
        ["split-chain"]
    );
    assert!(
        rules("fn create(){let name=read(); let name=name.as_ref(); let name=name.to_owned();}")
            .is_empty()
    );
}

#[test]
fn control_flow_and_statement_runs_have_distinct_boundaries() {
    let guard = "if done {\nreturn;\n}\n";
    assert_eq!(
        rules(&format!("fn count(){{{guard}next();}}")),
        ["block-gap"]
    );
    assert!(rules(&format!("fn count(){{{guard}{guard}true}}")).is_empty());
    let steps = "let value = read();\n";
    for count in [12, 13] {
        let source = format!("fn count(){{\n{}}}", steps.repeat(count));
        assert_eq!(rules(&source).contains(&"long-run"), count > 12);
        let edits = Written::from([("app.rs".into(), BTreeSet::from([3]))]);
        assert!(inspect("app.rs", &source, &edits).is_empty());
    }
}
