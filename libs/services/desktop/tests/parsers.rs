use stilra_desktop::{DesktopEntry, Locale, MimeGlobs, ini};

#[test]
fn ini_handles_malformed_lines_crlf_and_trailing_escapes() {
    assert!(ini::parse("").is_empty());
    let sections = ini::parse("Orphan=1\r\n[Entry]\r\n[Broken\r\n blank \r\nName = café\r\n");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].get("Orphan"), None);
    assert_eq!(sections[0].get("Name"), Some("café"));
    assert_eq!(ini::semicolon_list(";;a\\;b;;c\\"), ["a;b", "c\\"]);
    assert_eq!(ini::unescape("é\\q\\"), "é\\q\\");
}

#[test]
fn desktop_entry_handles_wrong_type_and_locale_fallback() {
    let locale = Locale::parse("sr_RS.UTF-8@latin");
    let parse = |text| DesktopEntry::parse("fixture.desktop", text, &locale);
    assert!(parse("").is_none());
    assert!(parse("[Desktop Entry]\nType=Link\nName=Wrong type").is_none());
    let entry = parse(concat!(
        "[Desktop Entry]\r\nName=Default\r\nName[sr]=Other\r\n",
        "Name[sr@latin]=Čitač\\sPDF\r\nIcon=\r\nMimeType=;;application/pdf;;\r\n"
    ))
    .unwrap();
    assert_eq!(entry.name, "Čitač PDF");
    assert_eq!(entry.icon, None);
    assert_eq!(entry.mime_types, ["application/pdf"]);
}

#[test]
fn mime_globs_handle_bad_fields_weight_overflow_and_case() {
    let globs = MimeGlobs::parse(concat!(
        "# comment\nmissing fields\n100:ignored/empty:\n",
        "99999999999999999999:overflow/fallback:*.txt\n",
        "51:text/custom:?.TXT:cs\n",
        "90:__NOGLOBS__:*.txt\n",
    ));
    assert_eq!(MimeGlobs::parse("").lookup("x.txt"), None);
    assert_eq!(globs.lookup(""), None);
    assert_eq!(globs.lookup("é.txt"), Some("overflow/fallback"));
    assert_eq!(globs.lookup("é.TXT"), Some("text/custom"));
}
