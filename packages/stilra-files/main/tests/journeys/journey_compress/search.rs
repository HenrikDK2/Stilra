use super::*;
use std::fs;

pub(super) const COMPRESS_SEARCH: Meta = Meta {
    name: "compress_search",
    risk: "Compress uses the wrong search result or misses existing archive names in the destination",
    doc: "docs/usage/files.md#archives",
    paths: &[
        "packages/stilra-files/dialogs/src/compress",
        "packages/stilra-files/app-ops/src/ops_ui/compress.rs",
        "packages/stilra-files/app-ops/src/ops_ui/compress",
    ],
    ..Meta::DEFAULT
};

#[test]
fn compress_search() {
    stilra_journey::run(
        &COMPRESS_SEARCH,
        Options::default(),
        |journey: &mut Journey| {
            let home = journey.home();
            let folder = home.join("Compress");
            fs::create_dir_all(folder.join("a")).unwrap();
            fs::create_dir_all(folder.join("z/report.txt")).unwrap();
            fs::write(folder.join("a/report.txt"), "file to archive").unwrap();
            for name in ["report.zip", "alternate.zip", "chosen.tar.gz"] {
                fs::write(folder.join(name), "existing archive").unwrap();
            }

            let archiver = home.join("archiver.sh");
            fs::write(&archiver, ARCHIVER).unwrap();
            fs::set_permissions(&archiver, fs::Permissions::from_mode(0o755)).unwrap();
            let config = home.join("files-journey.conf");
            fs::write(
                &config,
                format!(
                    "files {{\n archiver = {}\n}}\nanimations = off\n",
                    archiver.display()
                ),
            )
            .unwrap();

            let app = journey.launch_env(
                env!("CARGO_BIN_EXE_stilra-files"),
                &[
                    "--config",
                    config.to_str().unwrap(),
                    folder.to_str().unwrap(),
                ],
                &[("WM_FILES_TRACE", "1")],
            );
            journey.until_mapped("files");
            files_a::until_logged(journey, app, "files-idle");
            journey.key("Ctrl+1");
            journey.key("Ctrl+f");
            let query = "report.txt";
            journey.text(query);
            journey.until("both report.txt matches for the full query", |j| {
                let log = j.app(app).log();
                log.lines()
                    .filter_map(|line| line.strip_prefix("files-search-start token="))
                    .nth(query.len() - 1)
                    .is_some_and(|token| {
                        log.contains(&format!(
                            "files-search-results token={token} n=2 scanning=false"
                        ))
                    })
            });
            settled(journey);

            // The equally ranked directory appears before the file.
            compress_dialog(journey, ROW_Y[1], false);
            let [x, y, w, h] = journey.content("files");
            let (cx, cy) = (x + w / 2, y + h / 2);
            let note = [cx - 216, cy + 10, 308, 16];
            let collision = |frame: &Frame| frame.count(note, frame::rgb(0xf7b54a), 12) > 8;
            journey.until_frame("the default report.zip collision", collision);

            journey.key("Ctrl+a");
            journey.text("chosen");
            journey.until_frame("chosen.zip has no collision", |frame| !collision(frame));
            journey.key("Ctrl+a");
            journey.text("alternate");
            journey.until_frame("typing alternate shows its ZIP collision", collision);
            journey.key("Ctrl+a");
            journey.text("chosen");
            journey.until_frame("return to the free ZIP name", |frame| !collision(frame));

            // Pick tar.gz from the format list above the suffix field.
            files_a::click(journey, cx + 164, cy - 10);
            files_a::until_logged(journey, app, "files-compress-menu");
            files_a::click(journey, cx + 164, cy - 87);
            journey.until_frame("the pointer change shows the tar.gz collision", collision);
            journey.key("Return");

            let archive = created(journey, &folder, "chosen (2).tar.gz");
            assert_eq!(members(&archive), ["./a/report.txt"]);
            assert_eq!(
                fs::read_to_string(folder.join("chosen.tar.gz")).unwrap(),
                "existing archive"
            );
        },
    );
}
