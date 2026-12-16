"""Isolated file mutations for the Nix component source identity check."""

import os
import shutil


def replace(path, contents):
    temporary = path.with_name(path.name + ".source-check-tmp")
    with temporary.open("xb") as output:
        output.write(contents)
    temporary.replace(path)  # Break fixture hardlinks before a mutation.


def append(root, relative, text):
    path = root / relative
    replace(path, path.read_bytes() + text.encode())


def source_entries(base, parent=""):
    # The snapshot is immutable. Visit parents before children and propagate scan errors.
    with os.scandir(base) as entries:
        for entry in entries:
            relative = os.path.join(parent, entry.name)
            if entry.is_symlink():
                yield relative, None, os.readlink(entry.path)
            elif entry.is_dir():
                yield relative, None, None
                yield from source_entries(entry.path, relative)
            else:
                yield relative, entry.path, None


def clone_tree(entries, target, *, writable):
    target.mkdir()
    if writable:
        target.chmod(0o755)
    for relative, source, link in entries:
        path = os.path.join(target, relative)
        if link is not None:
            os.symlink(link, path)
        elif source is None:
            os.mkdir(path)
            if writable:
                os.chmod(path, 0o755)
        elif writable:
            # Cargo graph checks patch private copies. Never chmod through a shared inode.
            shutil.copyfile(source, path)
            os.chmod(path, os.stat(source).st_mode | 0o600)
        else:
            os.link(source, path)


def unlisted_dependency(target):
    crate = target / "nix/unlisted-crate"
    crate.mkdir()
    (crate / "src").mkdir()
    (crate / "Cargo.toml").write_text("[package]\nname = 'source-fixture'\nversion = '0.1.0'\n")
    (crate / "src/lib.rs").write_text("pub fn fixture() {}\n")
    append(
        target,
        "packages/stilra-files/files/Cargo.toml",
        "\n[build-dependencies]\nsource-fixture = { path = '../../../nix/unlisted-crate' }\n",
    )


def create_cases(base, temporary):
    entries = list(source_entries(base))
    cases = {"baseline": (base, {"details": True})}

    def fixture(name, edit):
        target = temporary / name
        clone_tree(entries, target, writable=False)
        edit(target)
        cases[name] = (target, {})

    fixture("worktree", lambda _: None)
    changes = {
        "leaf": ("packages/stilra-files/files/src/main.rs", "\n// source identity fixture\n"),
        "shared": ("libs/platform/sys/src/lib.rs", "\n// source identity fixture\n"),
        "profile": ("Cargo.toml", "\n# profile identity fixture\n"),
        "lockfile": ("Cargo.lock", "\n# locked identity fixture\n"),
        "development-config": (".cargo/config.toml", "\n# development-only fixture\n"),
        "resource": (
            "packages/stilra-wm/wm/protocols/wm-share-launcher-v1.xml",
            "\n<!-- resource fixture -->\n",
        ),
        "install-data": ("packages/stilra-files/files/data/files.desktop", "\n# data fixture\n"),
        "build-script": ("libs/support/log/build.rs", "\n// removes audited exemption\n"),
        "shader-macro": (
            "libs/platform/sys-vulkan/shaders/mod.rs",
            "\n// removes audited exemption\n",
        ),
        "dependency": (
            "packages/stilra-files/files/Cargo.toml",
            "\n[target.'cfg(unix)'.build-dependencies]\n"
            "source-fixture = { package = 'stilra-tool-common', path = '../../../tools/common' }\n",
        ),
        "dynamic-include": (
            "packages/stilra-files/files/src/main.rs",
            '\nconst _: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), '
            '"/data/files.desktop"));\n',
        ),
        "external-target": (
            "packages/stilra-files/files/Cargo.toml",
            "\n[[bin]]\nname = 'source-fixture'\npath = '../../stilra-wm/wm/src/main.rs'\n",
        ),
    }
    for name, (relative, text) in changes.items():
        fixture(name, lambda target, path=relative, text=text: append(target, path, text))

    def lock_dependency(target, contents):
        # This synthetic dependency is evaluated, never fetched or compiled.
        append(
            target,
            "Cargo.lock",
            '\n[[package]]\nname = "source-fixture-reader"\nversion = "0.1.0"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            f'checksum = "{"0" * 64}"\n',
        )
        resource = target / "packages/stilra-panel/panel/data/source-fixture.txt"
        resource.parent.mkdir(parents=True, exist_ok=True)
        replace(resource, contents.encode())

    for name, contents in [
        ("lock-dependency", "first reader input\n"),
        ("lock-dependency-resource", "changed reader input\n"),
    ]:
        fixture(name, lambda target, contents=contents: lock_dependency(target, contents))

    lexical = {
        "commented-include": "const _: &str = include_str /* comment */ ! "
        '("../../../stilra-panel/panel/data/source-fixture.txt");',
        "braced-include": "const _: &str = include_str!"
        '{"../../../stilra-panel/panel/data/source-fixture.txt"};',
        "bracketed-include": "const _: &[u8] = include_bytes!"
        '["../../../stilra-panel/panel/data/source-fixture.txt"];',
        "aliased-include": "use std::include_str as source_text; const _: &str = source_text!"
        '("../../../stilra-panel/panel/data/source-fixture.txt");',
        "commented-generic-alias": "use std::{/* comment */ include as source_code}; source_code!"
        '("../../../stilra-panel/panel/data/source-fixture.txt");',
        "commented-path": "#[path /* comment */ = "
        '"../../../stilra-panel/panel/data/source-fixture.txt"] mod source_fixture;',
        "conditional-path": "#[cfg_attr(all(), path = "
        '"../../../stilra-panel/panel/data/source-fixture.txt")] mod source_fixture;',
    }

    def lexical_fixture(target, code, content="pub const VALUE: u8 = 1;\n"):
        data = target / "packages/stilra-panel/panel/data/source-fixture.txt"
        data.parent.mkdir(parents=True, exist_ok=True)
        replace(data, content.encode())
        append(target, "packages/stilra-files/files/src/main.rs", "\n" + code + "\n")

    for name, code in lexical.items():
        fixture(name, lambda target, code=code: lexical_fixture(target, code))

    def inner_path(target):
        data = target / "packages/stilra-panel/panel/data/source_fixture.rs"
        data.parent.mkdir(parents=True, exist_ok=True)
        replace(data, b"pub const VALUE: u8 = 1;\n")
        append(
            target,
            "packages/stilra-files/files/src/main.rs",
            "\nmod source_fixture { "
            '#![path = "../../../stilra-panel/panel/data"] mod source_fixture; }\n',
        )

    fixture("inner-path", inner_path)
    fixture(
        "lexical-resource-edit",
        lambda target: lexical_fixture(
            target, lexical["commented-include"], "pub const VALUE: u8 = 2;\n"
        ),
    )
    fixture(
        "symlink",
        lambda target: (target / "packages/stilra-files/files/src/source-link.rs").symlink_to(
            "main.rs"
        ),
    )
    fixture(
        "unsupported-glob",
        lambda target: replace(
            target / "Cargo.toml",
            (target / "Cargo.toml").read_bytes().replace(b'"tools/*"', b'"tools/**"'),
        ),
    )

    fixture("unresolved-dependency", unlisted_dependency)

    def missing_manifest(target):
        directory = target / "packages/stilra-files/unlisted-data"
        directory.mkdir()
        (directory / "data.txt").write_text("A Cargo member glob finds this directory.\n")

    fixture("missing-member-manifest", missing_manifest)
    fixture(
        "missing-target-source",
        lambda target: append(
            target,
            "packages/stilra-files/files/Cargo.toml",
            "\n[[bin]]\nname = 'source-fixture'\npath = 'src/missing-target.rs'\n",
        ),
    )
    for name, options in {
        "compiler": {"compilerVariant": True},
        "flags": {"flagsVariant": True},
        "revision": {"revision": "new-revision"},
        "release-a": {"buildType": "release", "revision": "shipping-a"},
        "release-b": {"buildType": "release", "revision": "shipping-b"},
    }.items():
        cases[name] = (base, options)
    return cases
