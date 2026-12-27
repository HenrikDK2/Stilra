use super::*;

#[test]
fn app_cutoff_keeps_the_full_sort_order_including_folded_ties() {
    for count in [0, 1, 8, 9, 17, 400, 4000] {
        for tied in [false, true] {
            let apps = searchable(
                (0..count)
                    .rev()
                    .map(|i| DesktopEntry {
                        id: if tied && i < 12 {
                            if i % 2 == 0 { "Aa".into() } else { "AA".into() }
                        } else {
                            format!("app{i}")
                        },
                        name: if tied && i < 12 {
                            "app".into()
                        } else {
                            format!("app{i}")
                        },
                        icon: Some(i.to_string()),
                        ..DesktopEntry::default()
                    })
                    .collect(),
            );
            let scores = Scores::default();
            let query = Query::new("app");
            let all = app_matches(&apps, &query, &scores, usize::MAX);
            for limit in [0, 1, 8, 9, 19] {
                assert_eq!(
                    &*app_matches(&apps, &query, &scores, limit),
                    &all[..count.min(limit)]
                );
            }
        }
    }
}

#[test]
fn shared_app_matcher_ranks_name_acronyms_accents_generic_name_and_keywords() {
    let apps = vec![
        DesktopEntry {
            id: "org.mozilla.firefox".into(),
            name: "Firefox".into(),
            ..DesktopEntry::default()
        }
        .with_search_terms(
            Some("Web Browser".into()),
            vec!["Internet".into(), "WWW".into()],
        ),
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
            id: "org.example.cafe".into(),
            name: "Café Reader".into(),
            ..DesktopEntry::default()
        }
        .with_search_terms(Some("Document Viewer".into()), vec!["Résumé".into()]),
        DesktopEntry {
            id: "org.example.precode".into(),
            name: "Precode Tool".into(),
            ..DesktopEntry::default()
        },
    ];

    assert_eq!(rank_apps(&apps, ""), vec![0, 1, 2, 3]);
    assert_eq!(rank_apps(&apps, "vsc"), vec![1]);
    assert_eq!(rank_apps(&apps, "browser"), vec![0]);
    assert_eq!(rank_apps(&apps, "internet"), vec![0]);
    assert_eq!(rank_apps(&apps, "cafe"), vec![2]);
    assert_eq!(rank_apps(&apps, "resume"), vec![2]);
    // "code" is WordPrefix on "Visual Studio Code" vs Substring on "Precode Tool".
    assert_eq!(rank_apps(&apps, "code"), vec![1, 3]);
}
