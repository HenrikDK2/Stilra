//! Build the fixture workspace: real launcher scripts and Cargo config around tiny generated tools.

use super::support::{Fixture, copy_tree, exec, read};
use std::fs;
use std::path::Path;

const MEMBERS: &str = "\"libs/platform/file-uri\", \"libs/support/fixtures\", \"libs/support/score\", \"tools/bench\", \
    \"tools/common\", \"tools/dev\", \"tools/launch\", \"tools/unrelated\"";

fn tool_source(tool: &str) -> String {
    let mut code = String::from("#![allow(unexpected_cfgs)]\nmod piece;\nfn main() {\n");
    code += "let args: Vec<String> = std::env::args().skip(1).collect();\n";
    code += "println!(\"args={args:?}\");\n";
    code += "println!(\"cwd={}\", std::env::current_dir().unwrap().display());\n";
    code += "println!(\"exe={}\", std::env::current_exe().unwrap().display());\n";
    code += "println!(\"manifest={}\", env!(\"CARGO_MANIFEST_DIR\"));\n";
    code += "println!(\"piece={}\", piece::VALUE);\n";
    code += "println!(\"common={}\", stilra_tool_common::VALUE);\n";
    code += "println!(\"flag={}\", cfg!(launcher_fixture));\n";
    code += "println!(\"compile_env={}\", option_env!(\"LAUNCHER_COMPILE_VALUE\").unwrap_or(\"unset\"));\n";
    if tool == "bench" {
        code += "println!(\"asset={}\", include_str!(\"../../../libs/platform/keymap/src/us-de.xkb\"));\n";
    }
    code + "if args.first().is_some_and(|arg| arg == \"fail\") { std::process::exit(23); }\n}\n"
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

impl Fixture {
    pub fn workspace(&self) {
        let (source, path) = (&self.source, &self.root);
        for directory in ["tools/scripts/dev/lib", ".cargo", "nix"] {
            fs::create_dir_all(path.join(directory)).unwrap();
        }
        for name in [
            "stilra-dev",
            "stilra-bench",
            "stilra-launch",
            "lib/launcher",
            // Without lib/tool-fetch the wrapper skips the prebuilt download and builds offline.
            "lib/tool-run",
            "mold-linker",
        ] {
            fs::copy(
                source.join("tools/scripts/dev").join(name),
                path.join("tools/scripts/dev").join(name),
            )
            .unwrap();
        }
        copy_tree(&source.join("tools/launcher"), &path.join("tools/launcher"));
        fs::copy(
            source.join(".cargo/config.toml"),
            path.join(".cargo/config.toml"),
        )
        .unwrap();
        fs::copy(
            source.join("nix/rust-toolchain.toml"),
            path.join("nix/rust-toolchain.toml"),
        )
        .unwrap();
        write(
            &path.join("Cargo.toml"),
            &format!(
                "[workspace]\nmembers = [{MEMBERS}]\nresolver = \"3\"\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n[profile.dev]\ndebug = false\n[profile.stilra-host]\ninherits = \"dev\"\n"
            ),
        );
        write(
            &path.join("libs/platform/keymap/src/us-de.xkb"),
            "keymap-one",
        );
        copy_tree(
            &source.join("libs/support/score"),
            &path.join("libs/support/score"),
        );
        copy_tree(
            &source.join("libs/support/fixtures"),
            &path.join("libs/support/fixtures"),
        );
        copy_tree(
            &source.join("libs/platform/file-uri"),
            &path.join("libs/platform/file-uri"),
        );
        for tool in ["dev", "bench", "launch", "common"] {
            let package = path.join("tools").join(tool);
            fs::create_dir_all(package.join("src")).unwrap();
            let manifest = read(&source.join("tools").join(tool).join("Cargo.toml"));
            if tool == "common" {
                fs::write(package.join("Cargo.toml"), manifest).unwrap();
                write(
                    &package.join("src/lib.rs"),
                    "pub const VALUE: &str = \"common-one\";\n",
                );
                // The launcher itself includes these two by path.
                for shared in ["src/inflate.rs", "src/sha256.rs"] {
                    fs::copy(
                        source.join("tools/common").join(shared),
                        package.join(shared),
                    )
                    .unwrap();
                }
                continue;
            }
            let mut tables = manifest.split("\n[[bin]]");
            let mut kept = tables.next().unwrap().to_owned();
            for table in tables {
                if table.contains("\"src/main.rs\"") {
                    kept.push_str("\n[[bin]]");
                    kept.push_str(table);
                }
            }
            fs::write(package.join("Cargo.toml"), kept).unwrap();
            write(&package.join("src/main.rs"), &tool_source(tool));
            write(
                &package.join("src/piece.rs"),
                "pub const VALUE: &str = \"piece-one\";\n",
            );
        }
        let unrelated = path.join("tools/unrelated");
        write(
            &unrelated.join("Cargo.toml"),
            "[package]\nname=\"fixture-unrelated\"\nversion=\"0.1.0\"\nedition=\"2024\"\n[lints]\nworkspace=true\n",
        );
        write(&unrelated.join("src/main.rs"), "fn main() {}\n");
        let lock = exec(
            &self.real_cargo,
            &["generate-lockfile", "--offline"],
            path,
            &self.env,
        );
        assert_eq!(lock.code, 0, "generate-lockfile: {}", lock.stderr);
    }
}
