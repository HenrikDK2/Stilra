"""Open Files folders from the keyboard and the sidebar."""

from files_drag_trash import click


def open_row(desktop, directory, listed, *, row=0):
    desktop.key("Home", *(["Down"] * row), "Return")
    listed(directory)


def open_home_folder(desktop, directory, listed, *, row=0):
    desktop.key("Alt+Home")
    listed(desktop.home)
    open_row(desktop, directory, listed, row=row)


def open_screenshots(desktop, folder, listed):
    click(desktop, 170, 160)
    listed(folder.parent)
    desktop.key("F6")
    open_row(desktop, folder, listed)
