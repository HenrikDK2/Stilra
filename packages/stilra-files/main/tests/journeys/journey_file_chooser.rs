//! The Files FileChooser backend behind the frontend. The test owns the frontend
//! name and makes the `org.freedesktop.impl.portal.FileChooser` calls
//! `xdg-desktop-portal` makes for Steam, Firefox and other callers. Files runs the
//! picker as a child that inherits the backend's compositor socket. Its trace rows
//! (`files-listed`, `files-presented`) show when a folder is on screen. That socket
//! serves one client, so each request gets a fresh backend.

use stilra_journey::portalshare::{self, Desk, Message, Type, Value, options, response};
use stilra_journey::{Journey, Meta, Options};

use std::path::{Path, PathBuf};

const PATHS: &[&str] = &[
    "libs/services/desktop/picker/src/file_picker",
    "packages/stilra-files/main/src/app",
];
const DOC: &str = "docs/usage/files.md#launch-and-picker";

const FILE_CHOOSER_MODES: Meta = Meta {
    name: "file_chooser_modes",
    risk: "a Steam library directory request does not open Files at \
           current_folder, Return does not enter the folder, or Select Folder \
           answers another path, the chooser lists files the current filter \
           excludes, answers other files than the selection, or drops \
           current_filter from the response, a multiple directory request \
           lists files or answers other than the selected directories, \
           SaveFile answers another path than current_name in the folder, \
           overwrites an existing file without the replace confirmation, or \
           reports success after the confirmation is dismissed",
    doc: DOC,
    paths: PATHS,
    replaces: "python journey file_chooser.py steam_directory (case \
              file-chooser, step 'activate Files through the public Steam \
              library directory request'); python journey file_chooser.py \
              filtered_open (case file-chooser, step 'return all eligible \
              files through the public chooser'); python journey \
              file_chooser.py multiple_directories (case file-chooser, step \
              'return multiple selected directories through the public \
              chooser'); python journey file_chooser.py download (case \
              file-chooser, step 'save a real Firefox document through native \
              Files'); the test makes the frontend call Firefox would cause, \
              real Firefox stays in the full suite",
    ..Meta::DEFAULT
};

#[test]
fn file_chooser_modes() {
    stilra_journey::run(
        &FILE_CHOOSER_MODES,
        options_default(),
        |journey: &mut Journey| {
            journey.step("file chooser directory");
            file_chooser_directory(journey);
            journey.close_apps("Ctrl+w");
            journey.step("file chooser filters");
            file_chooser_filters(journey);
            journey.close_apps("Ctrl+w");
            journey.step("file chooser directories");
            file_chooser_directories(journey);
            journey.close_apps("Ctrl+w");
            journey.step("file chooser save");
            file_chooser_save(journey);
        },
    );
}

stilra_journey::catalog!(FILE_CHOOSER_MODES);

const CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
/// The output, sized like the Python suite's logical desktop (1920x1080 at 1.15).
const SIZE: (i32, i32) = (1670, 939);

fn options_default() -> Options {
    Options {
        size: SIZE,
        ..Options::default()
    }
}

fn ty(signature: &str) -> Type {
    Type::parse(signature).expect("signature").remove(0)
}

/// `ay` with the trailing NUL the portal spec gives paths.
fn path_bytes(path: &Path) -> Value {
    let mut bytes: Vec<Value> = path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .map(|&b| Value::Byte(b))
        .collect();
    bytes.push(Value::Byte(0));

    Value::Array(ty("y"), bytes)
}

/// One request: a fresh Files backend, the call, and the picker's trace so far.
struct Chooser {
    desk: Desk,
    serial: u32,
    cursor: usize,
}

impl Chooser {
    fn open(journey: &mut Journey, method: &str, title: &str, items: Vec<(&str, Value)>) -> Self {
        let mut desk = Desk::start(journey);
        let files = env!("CARGO_BIN_EXE_stilra-files");
        let trace = [("WM_FILES_TRACE", "1")];
        desk.spawn(journey, files, &["--file-chooser-portal"], &trace, None);
        desk.until_owner(journey, portalshare::FILES_PORTAL);
        let call = Message::call(
            portalshare::FILES_PORTAL,
            portalshare::OBJECT,
            CHOOSER,
            method,
            vec![
                Value::Path("/org/freedesktop/portal/desktop/request/1_1/chooser".into()),
                Value::String("com.example.Caller".into()),
                Value::String(String::new()),
                Value::String(title.into()),
                options(items),
            ],
        );
        let serial = desk.send(call);

        Self {
            desk,
            serial,
            cursor: 0,
        }
    }

    /// Waits for the picker to list `folder` (with `count` entries) and present it.
    fn listed(&mut self, journey: &mut Journey, folder: &Path, count: Option<usize>) {
        let row = format!("path={folder:?}");
        let what = format!("Files to list {}", folder.display());
        let cursor = &mut self.cursor;
        self.desk.until(journey, &what, |_, desk| {
            let log = desk.log(0);
            let fresh = &log[*cursor..];
            let Some(at) = fresh.lines().position(|line| {
                line.contains("files-listed ")
                    && line.contains(&row)
                    && count.is_none_or(|n| line.contains(&format!("n={n} ")))
            }) else {
                return false;
            };
            let mut offset = 0;

            for (index, line) in fresh.lines().enumerate() {
                offset += line.len() + 1;

                if index > at && line.contains("files-presented") {
                    *cursor += offset;
                    return true;
                }
            }

            false
        });
    }

    /// Serves until the backend answers; returns the response code and results.
    fn answer(mut self, journey: &mut Journey) -> (u32, std::collections::BTreeMap<String, Value>) {
        let reply = self.desk.reply(journey, self.serial);

        response(&reply)
    }
}

/// The `uris` of a successful response.
fn uris(answer: &(u32, std::collections::BTreeMap<String, Value>)) -> Vec<PathBuf> {
    let (code, results) = answer;
    assert_eq!(*code, 0, "the chooser did not succeed: {results:?}");
    let Some(Value::Array(_, uris)) = results.get("uris") else {
        panic!("no uris in {results:?}");
    };

    uris.iter()
        .map(|uri| match uri {
            Value::String(uri) => stilra_os::file_uri::decode(uri).expect("a file URI"),
            other => panic!("uri {other:?}"),
        })
        .collect()
}

fn keys(journey: &mut Journey, keys: &[&str]) {
    for key in keys {
        journey.key(key);
    }
}

fn file_chooser_directory(journey: &mut Journey) {
    let folder = journey.home().join("steam-destination");
    std::fs::create_dir_all(folder.join("Library")).expect("fixture folder");
    let items = vec![
        ("directory", Value::Bool(true)),
        ("multiple", Value::Bool(false)),
        ("modal", Value::Bool(false)),
        ("current_folder", path_bytes(&folder)),
    ];
    let title = "Create or select new Steam library folder";
    let mut chooser = Chooser::open(journey, "OpenFile", title, items);

    chooser.listed(journey, &folder, None);
    keys(journey, &["Home", "Return"]);
    let selected = folder.join("Library");
    chooser.listed(journey, &selected, None);
    // Select Folder, bottom right of the picker (file_chooser.py clicks it there).
    let [x, y, w, h] = journey.content("files");
    portalshare::click(journey, x + w - 70, y + h - 26);
    assert_eq!(uris(&chooser.answer(journey)), vec![selected]);
}

fn file_chooser_filters(journey: &mut Journey) {
    let folder = journey.home().join("filters");
    std::fs::create_dir(&folder).expect("fixture folder");

    for name in ["a.PNG", "b.txt", "c.bin"] {
        std::fs::write(folder.join(name), b"").expect("fixture file");
    }

    let rule =
        |kind, pattern: &str| Value::Struct(vec![Value::U32(kind), Value::String(pattern.into())]);

    let rules = vec![rule(0, "*.[pP][nN][gG]"), rule(1, "text/plain")];
    let allowed = Value::Struct(vec![
        Value::String("Images and text".into()),
        Value::Array(ty("(us)"), rules),
    ]);
    let items = vec![
        ("multiple", Value::Bool(true)),
        ("current_folder", path_bytes(&folder)),
        (
            "filters",
            Value::Array(ty("(sa(us))"), vec![allowed.clone()]),
        ),
        ("current_filter", allowed.clone()),
    ];
    let mut chooser = Chooser::open(journey, "OpenFile", "Select test files", items);

    chooser.listed(journey, &folder, Some(2));
    keys(journey, &["Ctrl+a", "Tab", "Tab", "Tab", "Return"]);
    let answer = chooser.answer(journey);
    let expected: Vec<_> = ["a.PNG", "b.txt"].map(|n| folder.join(n)).into();
    assert_eq!(uris(&answer), expected);
    assert_eq!(answer.1.get("current_filter"), Some(&allowed));
}

fn file_chooser_directories(journey: &mut Journey) {
    let folder = journey.home().join("workspaces");

    for name in ["Alpha", "Beta"] {
        std::fs::create_dir_all(folder.join(name)).expect("fixture folder");
    }

    std::fs::write(folder.join("ignored.txt"), b"").expect("fixture file");
    let items = vec![
        ("multiple", Value::Bool(true)),
        ("directory", Value::Bool(true)),
        ("current_folder", path_bytes(&folder)),
    ];
    let mut chooser = Chooser::open(journey, "OpenFile", "Select directories", items);

    chooser.listed(journey, &folder, Some(2));
    keys(journey, &["Ctrl+a", "Tab", "Tab", "Return"]);
    let expected: Vec<_> = ["Alpha", "Beta"].map(|n| folder.join(n)).into();
    assert_eq!(uris(&chooser.answer(journey)), expected);
}

fn file_chooser_save(journey: &mut Journey) {
    let home = journey.home();
    let name = "portal-proof.svg";
    let saved = home.join(name);
    let save = |journey: &mut Journey, keys_after: &[&str]| {
        let items = vec![
            ("current_name", Value::String(name.into())),
            ("current_folder", path_bytes(&home)),
        ];
        let mut chooser = Chooser::open(journey, "SaveFile", "Save As", items);
        chooser.listed(journey, &home, None);
        if saved.exists() {
            let [x, y, width, height] = journey.content("files");
            let area = [x + width / 2 - 210, y + height / 2 - 68, 420, 135];
            let before = journey.frame();
            assert_eq!(keys_after[0], "Return");
            journey.key(keys_after[0]);
            journey.until_frame("the replacement prompt before sending its keys", |frame| {
                stilra_journey::frame::max_difference(&before, frame, area) > 40
            });
            keys(journey, &keys_after[1..]);
        } else {
            keys(journey, keys_after);
        }
        chooser.answer(journey)
    };

    // A new name saves at once, to the folder and name asked for.
    assert_eq!(uris(&save(journey, &["Return"])), vec![saved.clone()]);

    // An existing name asks first; dismissing that and the picker cancels.
    std::fs::write(&saved, b"existing contents").expect("existing file");
    let (code, _) = save(journey, &["Return", "Escape", "Escape"]);
    assert_eq!(code, 1, "a dismissed replace still answered success");
    assert_eq!(std::fs::read(&saved).expect("kept"), b"existing contents");

    // Confirming the replace answers the existing path.
    let answer = save(journey, &["Return", "Tab", "Return"]);
    assert_eq!(uris(&answer), vec![saved]);
}
