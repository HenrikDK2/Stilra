use super::*;

#[test]
fn nested_comments_and_literal_markers_have_golden_tokens() {
    let text = r##"/*! outer /* nested */ still doc */ fn café() { let s = r#"/* string */"#; }"##;
    let tokens: Vec<_> = lex(text)
        .into_iter()
        .map(|token| (token.kind, token.value))
        .collect();
    let expected = [
        (Kind::Doc, "/*! outer /* nested */ still doc */"),
        (Kind::Id, "fn"),
        (Kind::Id, "café"),
        (Kind::Punct, "("),
        (Kind::Punct, ")"),
        (Kind::Punct, "{"),
        (Kind::Id, "let"),
        (Kind::Id, "s"),
        (Kind::Punct, "="),
        (Kind::Str, "r#\"/* string */\"#"),
        (Kind::Punct, ";"),
        (Kind::Punct, "}"),
    ];
    assert_eq!(
        tokens,
        expected.map(|(kind, value)| (kind, value.to_owned()))
    );
}

#[test]
fn braces_inside_strings_and_chars_are_not_tokens() {
    let text = "let s = r#\"{ not\"#; let c = '{'; let t = '\\u{41}'; x<'a>";
    let braces = lex(text).iter().filter(|t| t.value == "{").count();
    let life = lex(text).iter().filter(|t| t.kind == Kind::Life).count();

    assert_eq!((braces, life), (0, 1));
}

fn reference(text: &str) -> Vec<(Kind, usize, usize)> {
    let (mut tokens, mut at) = (Vec::new(), 0);
    while at < text.len() {
        let first = text[at..].chars().next().unwrap_or(' ');
        if first.is_whitespace() {
            at += first.len_utf8();
            continue;
        }

        let (kind, end) = token_at(text, at);
        tokens.push((kind, at, end));
        at = end;
    }
    tokens
}

fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !path.ends_with("target") && !path.ends_with(".target") {
                sources(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn ascii_fast_path_matches_token_at() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut texts = vec![
        "r#type b'x' br#\"s\"# c\"z\" 1.5e3 a\u{e9}b \u{a0}x ::-> => 'a 'b' /* c */".to_string(),
    ];
    texts.extend(files.iter().filter_map(|f| std::fs::read_to_string(f).ok()));
    for text in texts {
        let mut fast = Vec::new();
        lex_each(&text, |kind, start, end| fast.push((kind, start, end)));
        assert!(
            fast == reference(&text),
            "{}",
            text.chars().take(60).collect::<String>()
        );
    }
}
