use super::{fs, install_first, io, package_name, pinned_to_checkout};
use std::path::Path;
use stilra_tool_common::testing::TempDir;

#[test]
fn disappearing_donor_cannot_pollute_the_next_candidate() {
    let target = TempDir::new("seed-interrupted");
    let donors = [Path::new("sibling"), Path::new("primary")];
    let installed = install_first(&donors, target.path(), "debug", None, |donor, build| {
        assert!(!build.exists());
        fs::create_dir_all(build)?;
        fs::write(build.join(donor), b"unit")?;
        if donor == donors[0] {
            return Err(io::ErrorKind::NotFound.into());
        }

        Ok(true)
    })
    .unwrap();

    assert!(installed);
    let build = target.path().join("debug/build");
    assert!(!build.join("sibling").exists());
    assert_eq!(fs::read(build.join("primary")).unwrap(), b"unit");
}

#[test]
fn a_linker_path_in_the_checkout_ties_units_to_it() {
    for (config, pinned) in [
        ("[target.x]\nlinker = \"tools/link\"\n", true),
        ("[target.x]\nlinker = 'other/link' # local\n", true),
        ("[target.x]\nlinker = 'cc' # /usr/bin/cc\n", false),
        ("[target.x]\nlinker = \"mold-linker\"\n", false),
        ("[target.x]\nlinker = \"/usr/bin/cc\"\n", false),
        ("[build]\ntarget-dir = \".target\"\n", false),
    ] {
        assert_eq!(pinned_to_checkout(config), pinned, "{config}");
    }
}

#[test]
fn package_name_reads_only_the_package_table() {
    let text = concat!(
        "[workspace]\nname = \"no\"\n[package]\nversion.workspace = true\n",
        "name = \"yes\"\n[dependencies]\nname = \"no\"\n"
    );

    assert_eq!(package_name(text), Some("yes"));
    assert_eq!(package_name("[workspace]\nmembers = []\n"), None);
}
