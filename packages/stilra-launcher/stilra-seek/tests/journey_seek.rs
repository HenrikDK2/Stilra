//! One Seek boot, two steps: Seek finds folders by name and never offers one under an
//! unrelated hidden tree; it corrects a typo to the app it meant, draws its absolute
//! icon, paints an image result with its aspect ratio and opens it with the default app.

use stilra_journey::{Journey, Meta, Options};

#[path = "seek/folders.rs"]
mod folders;
#[path = "seek/launch_paths.rs"]
mod launch_paths;

const SEEK_OPEN: Meta = Meta {
    name: "seek_open",
    risk: "Seek opens the wrong folder or none for a name typed from home, a Steam game or \
           an extra Steam library, lists a folder inside an unrelated hidden tree, does not \
           correct a typed typo to the app, draws the entry's absolute icon wrong, opens \
           an app folder in an editor, stretches an image result, or opens it with \
           something but the default app",
    doc: "docs/usage/capture.md#seek",
    paths: &[
        "packages/stilra-launcher/stilra-seek",
        "libs/services/desktop",
    ],
    replaces: "python journey seek_folders.py open_result and hidden-tree \
               steps; seek.py launch_paths (typo + icon, artwork + default app)",
    ..Meta::DEFAULT
};

#[test]
fn seek_open() {
    stilra_journey::run(&SEEK_OPEN, Options::default(), |journey: &mut Journey| {
        journey.step("folders");
        folders::folders(journey);
        journey.step("launch paths");
        launch_paths::launch_paths(journey);
    });
}

stilra_journey::catalog!(SEEK_OPEN);
