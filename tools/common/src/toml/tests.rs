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

#[test]
fn a_header_over_a_plain_value_is_an_error() {
    for text in [
        "a = 1\n[a]\nb = 2\n",
        "a = [1]\n[a.b]\n",
        "a = 1\n[a.b]\n",
        "a = []\n[a]\nb = 2\n",
    ] {
        let error = parse(text).unwrap_err();
        assert!(error.contains("`a` is not a table"), "{text}: {error}");
    }

    let error = parse("a = 1\n[[a]]\n").unwrap_err();
    assert!(error.contains("`a` is not an array of tables"), "{error}");
}
