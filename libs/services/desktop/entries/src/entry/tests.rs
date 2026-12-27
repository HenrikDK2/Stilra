use super::*;

#[test]
fn menu_visibility_respects_desktop_order_and_exact_names() {
    assert!(shown_on("wm:Other", Some("wm;"), None));
    assert!(!shown_on("wm:Other", Some("WM;"), None));
    assert!(!shown_on("wm:Other", None, Some("Other;")));
    assert!(!shown_on("", Some("wm;"), None));
    assert!(shown_on("", None, Some("wm;")));
}

#[test]
fn parses_localized_generic_name_and_bounded_keywords() {
    let text = "\
[Desktop Entry]
Type=Application
Name=Firefox
GenericName=Web Browser
GenericName[de]=Webbrowser
Keywords=Internet;WWW;Browser;a\\;b;text\\seditor;;
Keywords[de]=Netz;Browser;
Exec=firefox %u
";
    let en = DesktopEntry::parse("firefox", text, &Locale::default()).unwrap();
    assert_eq!(en.generic_name(), Some("Web Browser"));
    assert_eq!(
        en.keywords(),
        ["Internet", "WWW", "Browser", "a;b", "text editor"]
    );

    let de = DesktopEntry::parse("firefox", text, &Locale::parse("de_DE.UTF-8")).unwrap();
    assert_eq!(de.generic_name(), Some("Webbrowser"));
    assert_eq!(de.keywords(), ["Netz", "Browser"]);
}

#[test]
fn hostile_keyword_lists_are_bounded_in_count_and_length() {
    use std::fmt::Write;

    let mut raw = String::from("[Desktop Entry]\nType=Application\nName=Flood\nKeywords=");
    for index in 0..100 {
        write!(raw, "kw{index:03}-{};", "x".repeat(300)).unwrap();
    }

    let entry = DesktopEntry::parse("flood", &raw, &Locale::default()).unwrap();
    assert_eq!(entry.keywords().len(), MAX_KEYWORDS);
    assert!(
        entry
            .keywords()
            .iter()
            .all(|kw| kw.len() <= MAX_KEYWORD_BYTES)
    );
}
