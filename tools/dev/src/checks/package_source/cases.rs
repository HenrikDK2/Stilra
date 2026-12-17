//! The fixture trees and option variants of the Nix component source identity check.

use super::fixtures::{
    Case, DATA, Entry, FILES_MANIFEST, MAIN, Opt, append, clone_tree, replace, source_entries,
    unlisted_dependency,
};
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;

struct Builder<'a> {
    entries: Vec<Entry>,
    temporary: &'a Path,
    cases: Vec<Case>,
}

impl Builder<'_> {
    fn fixture(
        &mut self,
        name: &str,
        edit: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let dir = self.temporary.join(name);
        clone_tree(&self.entries, &dir, false)?;
        edit(&dir)?;
        self.cases.push(Case {
            name: name.into(),
            dir,
            options: Vec::new(),
        });

        Ok(())
    }

    fn appended(&mut self, name: &str, relative: &str, text: &str) -> io::Result<()> {
        self.fixture(name, |target| append(target, relative, text))
    }
}

fn data(target: &Path, relative: &str, contents: &[u8]) -> io::Result<()> {
    let path = target.join(relative);
    fs::create_dir_all(path.parent().unwrap_or(target))?;
    replace(&path, contents)
}

fn lexical_fixture(target: &Path, code: &str, content: &str) -> io::Result<()> {
    data(target, DATA, content.as_bytes())?;
    append(target, MAIN, &format!("\n{code}\n"))
}

fn lock_dependency(target: &Path, contents: &str) -> io::Result<()> {
    // This synthetic dependency is evaluated, never fetched or compiled.
    let package = format!(
        "\n[[package]]\nname = \"source-fixture-reader\"\nversion = \"0.1.0\"\n\
         source = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{}\"\n",
        "0".repeat(64)
    );
    append(target, "Cargo.lock", &package)?;
    data(target, DATA, contents.as_bytes())
}

fn simple_changes(builder: &mut Builder) -> io::Result<()> {
    let desktop = "\n# data fixture\n";
    let changes: [(&str, &str, &str); 12] = [
        ("leaf", MAIN, "\n// source identity fixture\n"),
        (
            "shared",
            "libs/platform/sys/src/lib.rs",
            "\n// source identity fixture\n",
        ),
        ("profile", "Cargo.toml", "\n# profile identity fixture\n"),
        ("lockfile", "Cargo.lock", "\n# locked identity fixture\n"),
        (
            "development-config",
            ".cargo/config.toml",
            "\n# development-only fixture\n",
        ),
        (
            "resource",
            "packages/stilra-wm/main/protocols/wm-share-launcher-v1.xml",
            "\n<!-- resource fixture -->\n",
        ),
        (
            "install-data",
            "packages/stilra-files/main/data/files.desktop",
            desktop,
        ),
        (
            "build-script",
            "libs/support/log/build.rs",
            "\n// removes audited exemption\n",
        ),
        (
            "shader-macro",
            "libs/platform/sys-vulkan/shaders/mod.rs",
            "\n// removes audited exemption\n",
        ),
        (
            "dependency",
            FILES_MANIFEST,
            "\n[target.'cfg(unix)'.build-dependencies]\nsource-fixture = { package = 'stilra-tool-common', path = '../../../tools/common' }\n",
        ),
        (
            "dynamic-include",
            MAIN,
            "\nconst _: &[u8] = include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/data/files.desktop\"));\n",
        ),
        (
            "external-target",
            FILES_MANIFEST,
            "\n[[bin]]\nname = 'source-fixture'\npath = '../../stilra-wm/main/src/main.rs'\n",
        ),
    ];

    for (name, relative, text) in changes {
        builder.appended(name, relative, text)?;
    }

    Ok(())
}

fn lexical_cases(builder: &mut Builder) -> io::Result<()> {
    let path = "(\"../../../stilra-panel/main/data/source-fixture.txt\")";
    let lexical = [
        ("commented-include", format!("const _: &str = include_str /* comment */ ! {path};")),
        ("braced-include", "const _: &str = include_str!{\"../../../stilra-panel/main/data/source-fixture.txt\"};".into()),
        ("bracketed-include", "const _: &[u8] = include_bytes![\"../../../stilra-panel/main/data/source-fixture.txt\"];".into()),
        ("aliased-include", format!("use std::include_str as source_text; const _: &str = source_text!{path};")),
        ("commented-generic-alias", format!("use std::{{/* comment */ include as source_code}}; source_code!{path};")),
        ("commented-path", "#[path /* comment */ = \"../../../stilra-panel/main/data/source-fixture.txt\"] mod source_fixture;".into()),
        ("conditional-path", "#[cfg_attr(all(), path = \"../../../stilra-panel/main/data/source-fixture.txt\")] mod source_fixture;".into()),
    ];

    for (name, code) in &lexical {
        builder.fixture(name, |target| {
            lexical_fixture(target, code, "pub const VALUE: u8 = 1;\n")
        })?;
    }

    builder.fixture("inner-path", |target| {
        data(target, "packages/stilra-panel/main/data/source_fixture.rs", b"pub const VALUE: u8 = 1;\n")?;
        let code = "\nmod source_fixture { #![path = \"../../../stilra-panel/main/data\"] mod source_fixture; }\n";
        append(target, MAIN, code)
    })?;

    builder.fixture("lexical-resource-edit", |target| {
        lexical_fixture(target, &lexical[0].1, "pub const VALUE: u8 = 2;\n")
    })
}

fn failure_cases(builder: &mut Builder) -> io::Result<()> {
    builder.fixture("symlink", |target| {
        symlink(
            "main.rs",
            target.join("packages/stilra-files/main/src/source-link.rs"),
        )
    })?;
    builder.fixture("unsupported-glob", |target| {
        let manifest = target.join("Cargo.toml");
        let text = fs::read_to_string(&manifest)?.replace("\"libs/*/*\"", "\"libs/**\"");
        replace(&manifest, text.as_bytes())
    })?;
    builder.fixture("unresolved-dependency", unlisted_dependency)?;
    builder.fixture("missing-member-manifest", |target| {
        let directory = target.join("packages/stilra-files/unlisted-data");
        fs::create_dir(&directory)?;
        fs::write(
            directory.join("data.txt"),
            "A Cargo member glob finds this directory.\n",
        )
    })?;
    let target_text = "\n[[bin]]\nname = 'source-fixture'\npath = 'src/missing-target.rs'\n";

    builder.appended("missing-target-source", FILES_MANIFEST, target_text)
}

/// The baseline plus every fixture tree and option variant, in evaluation order.
pub fn create_cases(base: &Path, temporary: &Path) -> io::Result<Vec<Case>> {
    let baseline = Case {
        name: "baseline".into(),
        dir: base.into(),
        options: vec![("details", Opt::Bool(true))],
    };
    let mut builder = Builder {
        entries: source_entries(base)?,
        temporary,
        cases: vec![baseline],
    };

    builder.fixture("worktree", |_| Ok(()))?;
    simple_changes(&mut builder)?;

    for (name, contents) in [
        ("lock-dependency", "first reader input\n"),
        ("lock-dependency-resource", "changed reader input\n"),
    ] {
        builder.fixture(name, |target| lock_dependency(target, contents))?;
    }

    lexical_cases(&mut builder)?;
    failure_cases(&mut builder)?;
    let variants: [(&str, Vec<(&'static str, Opt)>); 5] = [
        ("compiler", vec![("compilerVariant", Opt::Bool(true))]),
        ("flags", vec![("flagsVariant", Opt::Bool(true))]),
        ("revision", vec![("revision", Opt::Str("new-revision"))]),
        (
            "release-a",
            vec![
                ("buildType", Opt::Str("release")),
                ("revision", Opt::Str("shipping-a")),
            ],
        ),
        (
            "release-b",
            vec![
                ("buildType", Opt::Str("release")),
                ("revision", Opt::Str("shipping-b")),
            ],
        ),
    ];
    let mut cases = builder.cases;

    for (name, options) in variants {
        cases.push(Case {
            name: name.into(),
            dir: base.into(),
            options,
        });
    }

    Ok(cases)
}
