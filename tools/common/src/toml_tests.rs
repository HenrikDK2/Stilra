//! Unit tests for the TOML subset parser.

use super::parse;

#[test]
fn reads_tables_arrays_of_tables_and_inline_values() {
    let text = concat!(
        "# c\nname = \"x\" # tail\n[[package]]\nname = \"a\"\nn = 3\n",
        "[[package]]\nname = \"b\"\nsource = 's'\n",
        "list = [\n  { k = \"v\", by = [\"p\", \"q\"] },\n]\n[meta]\nok = true\n"
    );
    let doc = parse(text).unwrap();
    let packages = doc.list("package");

    assert_eq!(doc.str_of("name"), Some("x"));
    assert_eq!(packages.len(), 2);
    assert_eq!(packages[0].get("n").unwrap().as_int(), Some(3));
    assert_eq!(packages[1].str_of("source"), Some("s"));
    assert_eq!(packages[1].list("list")[0].list("by").len(), 2);
    assert!(parse("a = [1,").is_err());
}
