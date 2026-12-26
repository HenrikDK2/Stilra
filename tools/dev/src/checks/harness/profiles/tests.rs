use super::*;

#[test]
fn jsonc_comments_cannot_join_tokens_or_hide_unterminated_input() {
    for text in ["[1/* c */2]", "{} /*", "tr/* c */ue"] {
        assert!(
            strip_jsonc_comments(text).is_err()
                || Json::parse(&strip_jsonc_comments(text).unwrap()).is_err(),
            "{text}"
        );
    }
}

#[test]
fn provider_tables_require_unique_bands_and_every_model() {
    use crate::common::testing::TempDir;
    let fixture = TempDir::new("provider-bands");
    fixture.write("provider.md", "| Band | Plan | API |\n| --- | --- | --- |\n| 1 | plan | api |\n| 1 | plan | api |\n| 2 | plan |\n| 3 | ` ` | api |\n");
    let expected = ["1", "2", "3"].map(String::from).into_iter().collect();
    let mut problems = Vec::new();
    check_table(
        fixture.path(),
        "provider.md",
        ("band", "bands"),
        &expected,
        &mut problems,
    );
    assert_eq!(problems.len(), 3, "{problems:?}");
}

#[test]
fn jsonc_comment_stripping_preserves_urls_inside_strings() {
    let input = r#"{
  // leading comment
  "$schema": "https://opencode.ai/config.json",
  /* block comment */
  "agents": { "lead": { "system": "{file:../docs/agents/rules/shared.md}" } }
}"#;
    let json = Json::parse(&strip_jsonc_comments(input).unwrap()).unwrap();
    assert_eq!(
        json.get("$schema").as_str(),
        Some("https://opencode.ai/config.json")
    );
    assert_eq!(json.get("agents").fields()[0].0, "lead");
}

#[test]
fn table_names_extract_links_and_plain_cells() {
    let readme = "# Guide\n| Role | Use for |\n| --- | --- |\n| [lead](roles/lead.md) | Plan |\n| `worker` | Code |\n";
    assert_eq!(
        provider_bands(readme, "readme.md", "role", &mut Vec::new()),
        BTreeSet::from(["lead".to_string(), "worker".to_string()])
    );
}
