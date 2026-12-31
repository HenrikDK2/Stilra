use std::sync::Arc;

use files_ops::apps::Choices;
use stilra_app::ui::TextEdit;
use stilra_desktop_entries::DesktopEntry;

use super::OpenWith;

fn sample_choices() -> Arc<Choices> {
    Arc::new(Choices {
        mime: "text/plain".into(),
        default: None,
        fallback: None,
        handlers: Vec::new(),
        editors: Vec::new(),
        all: vec![
            DesktopEntry {
                id: "org.example.precode".into(),
                name: "Precode Utility".into(),
                ..DesktopEntry::default()
            },
            DesktopEntry {
                id: "com.visualstudio.code".into(),
                name: "Visual Studio Code".into(),
                ..DesktopEntry::default()
            }
            .with_search_terms(
                Some("Text Editor".into()),
                vec!["IDE".into(), "Programming".into()],
            ),
            DesktopEntry {
                id: "org.mozilla.firefox".into(),
                name: "Firefox".into(),
                ..DesktopEntry::default()
            }
            .with_search_terms(
                Some("Web Browser".into()),
                vec!["Internet".into(), "Café".into()],
            ),
        ],
    })
}

#[test]
fn open_with_uses_shared_app_ranking_for_acronyms_accents_and_metadata() {
    let mut chooser = OpenWith {
        choices: Some(sample_choices()),
        ..OpenWith::default()
    };

    chooser.filter();
    assert_eq!(chooser.matches, vec![0, 1, 2]);

    chooser.query = TextEdit::new("vsc".into(), 3);
    chooser.filter();
    assert_eq!(chooser.matches, vec![1]);

    chooser.query = TextEdit::new("browser".into(), 7);
    chooser.filter();
    assert_eq!(chooser.matches, vec![2]);

    chooser.query = TextEdit::new("cafe".into(), 4);
    chooser.filter();
    assert_eq!(chooser.matches, vec![2]);

    // WordPrefix ("Visual Studio Code") ranks above Substring ("Precode Utility").
    chooser.query = TextEdit::new("code".into(), 4);
    chooser.filter();
    assert_eq!(chooser.matches, vec![1, 0]);
}
