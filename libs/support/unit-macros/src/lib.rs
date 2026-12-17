//! `#[stilra_unit::test]`: a unit test compiled into its library under a feature and registered
//! for the `stilra-unit` harness, so a large crate is not compiled a second time as a libtest
//! target. `#[ignore]` and `#[should_panic]` keep their libtest meaning.

use proc_macro::{Delimiter, TokenStream, TokenTree};

/// Keeps the function and registers it under `module_path!()::name`.
#[proc_macro_attribute]
pub fn test(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut kept = Vec::new();
    let mut ignore = "::core::option::Option::None".to_owned();
    let mut should_panic = "::stilra_unit::ShouldPanic::No".to_owned();
    let mut tokens = item.into_iter().peekable();
    // Outer attributes: `#` then a bracket group.
    while let Some(TokenTree::Punct(hash)) = tokens.peek() {
        if hash.as_char() != '#' {
            break;
        }
        let hash = tokens.next().expect("peeked");
        let Some(TokenTree::Group(group)) = tokens.next() else {
            return error("stilra_unit::test: malformed attribute");
        };
        let body = group.stream().to_string();
        let name = body
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or("");
        match name {
            "ignore" => {
                let reason = literal(&body).unwrap_or("\"\"");
                ignore = format!("::core::option::Option::Some({reason})");
            }
            "should_panic" => should_panic = panic_spec(&body),
            _ => kept.extend([hash, TokenTree::Group(group)]),
        }
    }
    let rest: Vec<TokenTree> = tokens.collect();
    let Some(name) = function_name(&rest) else {
        return error("stilra_unit::test applies to a function");
    };
    let registration = format!(
        "#[doc(hidden)]
        #[expect(unsafe_code, reason = \"the test registers itself before main, as a libtest \
            harness lists it\")]
        const _: () = {{
            #[used]
            #[unsafe(link_section = \".init_array\")]
            static REGISTER: extern \"C\" fn() = {{
                extern \"C\" fn register() {{
                    ::stilra_unit::register(::stilra_unit::Test {{
                        module: ::core::module_path!(),
                        name: {name:?},
                        run: || ::stilra_unit::Report::report({name}()),
                        ignore: {ignore},
                        should_panic: {should_panic},
                    }});
                }}
                register
            }};
        }};"
    );
    let mut out: TokenStream = kept.into_iter().chain(rest).collect();
    out.extend(
        registration
            .parse::<TokenStream>()
            .expect("registration parses"),
    );
    out
}

/// The identifier after `fn`.
fn function_name(tokens: &[TokenTree]) -> Option<String> {
    let at = tokens
        .iter()
        .position(|token| matches!(token, TokenTree::Ident(ident) if ident.to_string() == "fn"))?;
    match tokens.get(at + 1)? {
        TokenTree::Ident(ident) => Some(ident.to_string()),
        _ => None,
    }
}

/// `should_panic`, `should_panic = "x"` or `should_panic(expected = "x")`.
fn panic_spec(body: &str) -> String {
    match literal(body) {
        None => "::stilra_unit::ShouldPanic::Yes".to_owned(),
        Some(expected) => format!("::stilra_unit::ShouldPanic::With({expected})"),
    }
}

/// The attribute's string literal, quotes and escapes kept, to paste into the registration.
fn literal(body: &str) -> Option<&str> {
    let start = body.find('"')?;
    let end = body.rfind('"')?;
    (end > start).then(|| &body[start..=end])
}

fn error(message: &str) -> TokenStream {
    let tree = TokenTree::Group(proc_macro::Group::new(
        Delimiter::Parenthesis,
        format!("{message:?}").parse().expect("literal"),
    ));
    let mut out: TokenStream = "::core::compile_error!".parse().expect("path");
    out.extend([tree]);
    out.extend(";".parse::<TokenStream>().expect("semicolon"));
    out
}
