use std::{
    io::Read,
    path::{Path, PathBuf},
};

use stilra_sys::fs::open_regular;

/// Read Steam's configured libraries and return their distinct game directories.
pub(super) fn common_dirs(home: Option<&Path>, data: Option<&Path>) -> Vec<PathBuf> {
    let candidates =
        data.map(|data| data.join("Steam"))
            .into_iter()
            .chain(home.into_iter().flat_map(|home| {
                [
                    ".local/share/Steam",
                    ".steam/steam",
                    ".steam/root",
                    ".var/app/com.valvesoftware.Steam/data/Steam",
                ]
                .map(|relative| home.join(relative))
            }));
    let mut installations = Vec::new();
    let mut common = Vec::new();

    for steam in candidates.filter_map(|root| root.canonicalize().ok()) {
        // perf-ok: bounded by the four Steam install locations.
        if installations.contains(&steam) {
            continue;
        }

        let config = steam.join("steamapps/libraryfolders.vdf");
        let mut text = String::new();
        let libraries = open_regular(&config)
            .and_then(|file| file.take(1024 * 1024).read_to_string(&mut text))
            .ok()
            .and_then(|_| library_paths(&text))
            .unwrap_or_default();

        for root in std::iter::once(steam.clone()).chain(libraries) {
            let Ok(path) = root.join("steamapps/common").canonicalize() else {
                continue;
            };

            // perf-ok: bounded by the few Steam library folders.
            if !common.contains(&path) {
                common.push(path);
            }
        }

        installations.push(steam);
    }

    common
}

#[derive(PartialEq, Eq)]
enum Token {
    Text(String),
    Open,
    Close,
}

fn token(input: &mut &str) -> Option<Token> {
    loop {
        *input = input.trim_start();

        if !input.starts_with("//") {
            break;
        }

        *input = input.split_once('\n')?.1;
    }

    let first = input.chars().next()?;
    *input = &input[first.len_utf8()..];

    match first {
        '{' => Some(Token::Open),
        '}' => Some(Token::Close),
        '"' => {
            let mut value = String::new();
            let mut chars = input.chars();

            while let Some(ch) = chars.next() {
                match ch {
                    '"' => {
                        *input = chars.as_str();
                        return Some(Token::Text(value));
                    }
                    '\\' => match chars.next()? {
                        escaped @ ('"' | '\\') => value.push(escaped),
                        literal => {
                            value.push('\\');
                            value.push(literal);
                        }
                    },
                    _ => value.push(ch),
                }
            }

            None
        }
        _ => None,
    }
}

fn library_paths(mut input: &str) -> Option<Vec<PathBuf>> {
    let Token::Text(root) = token(&mut input)? else {
        return None;
    };

    if !root.eq_ignore_ascii_case("libraryfolders") || token(&mut input)? != Token::Open {
        return None;
    }

    let mut libraries = Vec::new();
    let mut depth = 1;
    let mut library = false;

    loop {
        match token(&mut input)? {
            Token::Close => {
                depth -= 1;

                if depth == 0 {
                    return Some(libraries);
                }
            }
            Token::Text(key) => {
                let numbered = depth == 1 && key.parse::<u32>().is_ok();

                match token(&mut input)? {
                    Token::Open => {
                        if depth == 1 {
                            library = numbered;
                        }

                        depth += 1;
                    }
                    Token::Text(value) => {
                        if (numbered || (depth == 2 && library && key == "path"))
                            && Path::new(&value).is_absolute()
                        {
                            libraries.push(PathBuf::from(value));
                        }
                    }
                    Token::Close => return None,
                }
            }
            Token::Open => return None,
        }
    }
}
