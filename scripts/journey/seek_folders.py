"""Verify folder lookup and ranking using Seek and Files."""

import os
import time
from pathlib import Path

from directory_events import MOVED_TO, DirectoryEvents
from files_drag_trash import open_path
from files_launch import file_window
from seek import event_value, fixture, mark, open_seek, pixel
from visuals import BLUE, deadline, first_map


def open_folders(desktop, path, handler, opened, viewer, associations):
    steam = Path(desktop.env["XDG_DATA_HOME"]) / "Steam" / "steamapps"
    documents = desktop.home / "Documents" / "Stilra"
    game = steam / "common" / "FFXIPAL"
    library = desktop.home / ".extra Steam"
    extra = library / "steamapps" / "common" / "Crystal Archive"

    for folder in (documents, game, extra, desktop.home / ".private" / "Seek Secret"):
        folder.mkdir(parents=True)

    fixture(steam, "libraryfolders.vdf", f'"libraryfolders" {{ "1" {{ "path" "{library}" }} }}')
    fixture(path, "ffxi notes.txt", "")
    associations.write_text(f"[Default Applications]\ninode/directory={viewer.name};\n")
    viewer.write_text(
        "[Desktop Entry]\nType=Application\nName=Seek Journey Folder\nNoDisplay=true\n"
        f'Exec=foot -a seek-journey-folder sh "{handler}" %f "{opened}"\n'
        "MimeType=inode/directory;\n"
    )

    for query, folder in (
        ("Documents/Stilra", documents),
        ("ffxi", game),
        ("crystal archive", extra),
    ):
        open_result(desktop, opened, query, folder)

    activity_ranking(desktop, opened)
    desktop.step("show no results for a folder under an unrelated hidden tree")

    with deadline("Seek exposed a folder from an unrelated hidden tree"):
        open_seek(desktop)
        desktop.text("seek secret")
        frame = desktop.until_frame(lambda frame: pixel(frame, 280, 99) != BLUE)
        assert not mark(frame)
        desktop.key("Escape")


def open_result(desktop, opened, query, folder):
    desktop.step(f"show and open {folder.name} by keyboard")

    with deadline(f"Seek did not open {folder.name}"):
        open_seek(desktop)
        desktop.text(query)
        desktop.until_frame(mark)

        with DirectoryEvents(opened.parent, MOVED_TO) as events:
            started = time.monotonic_ns()
            desktop.key("Return")
            first_map(desktop, rb'app_id=Some\("seek-journey-folder"\)', started)
            assert event_value(opened, events) == str(folder)

        desktop.key("Alt+F4")


def activity_ranking(desktop, opened):
    base = desktop.home / "Documents"
    first = base / "Orbit Alpha"
    used = base / "Orbit Zeta"
    first.mkdir()
    used.mkdir()
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra"
    state.mkdir(exist_ok=True)

    desktop.step("visit a search candidate repeatedly in Files")

    with deadline("Files visits did not reach Seek usage state"):
        with DirectoryEvents(state, MOVED_TO) as events:
            with file_window(desktop, used, desktop.env | {"WM_FILES_TRACE": "1"}) as (
                _,
                _,
                listed,
            ):
                next(name for name in events.names() if name == os.fsencode("search-usage"))

                for folder in (first, used, base, used, first):
                    with DirectoryEvents(state, MOVED_TO) as visits:
                        open_path(desktop, folder, listed)
                        next(name for name in visits.names() if name == os.fsencode("search-usage"))

    open_result(desktop, opened, "orbit", used)
