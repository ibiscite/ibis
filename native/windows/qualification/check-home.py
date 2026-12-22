"""Check the offline WinUI Library and an invented Quarto document in Home."""
import argparse
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

from shots import DOCUMENT_TITLE, capture_window, check, review_document, show_window, wait


LIBRARY_TITLE = "Invented Orchard Lantern Register"
LIBRARY_NOTES = "An invented note about lantern light on orchard rows."


def exercise(app, environment, document, unreadable, module, driver, pictures, *, reopen=False):
    with review_document() as foreground:
        show_window(driver, foreground, DOCUMENT_TITLE)
        with check.open_picker(app, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            def owns_foreground(window):
                return window and driver.foreground() == window and driver.owner(window) == process.pid

            def require_foreground(window):
                if not owns_foreground(window):
                    raise check.Refused("The check stopped before acting on a window outside Ibis")

            def press(window, *keys):
                require_foreground(window)
                driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])

            def act(window, action):
                require_foreground(window)
                return read(window, action=action).get("ready")

            def file_dialog():
                candidate = driver.foreground()
                return candidate if owns_foreground(candidate) and driver.kind(candidate) == "#32770" else None

            def checked(home, page=14):
                result = read(home, action="HomeReport")
                actions = result.get("actions", [])
                citations = result.get("citations", [])
                return (result.get("document") == document.name and result.get("finding")
                        and [a["id"] for a in actions] == ["home-check-document", "home-open-document",
                                                          "home-reveal-file", "home-fix-rename"]
                        and all(a["enabled"] and a["name"] and a["help"] for a in actions)
                        and [row.splitlines()[0] for row in citations] == ["atlas2026, 12", "clouds2025, 12", f"clouds2052, {page}"])

            def refused(home):
                result = read(home, action="HomeReport")
                return result.get("document") == unreadable.name and result.get("problem") and not result.get("finding")

            def open_document(home, path, picture=None):
                wait(process, lambda: act(home, "HomeChooseDocument"), "the Choose Document control")
                if picture is not None:
                    capture_window(home, process.pid, picture)
                press(home, check.ENTER)
                dialog = wait(process, file_dialog, "the native document picker")
                press(dialog, 0x12, 0x4E)  # Alt+N focuses File name in the English Windows dialog.
                wait(process, lambda: act(dialog, "HomeDocumentDialog"), "the file-name field")
                press(dialog, check.CTRL, 0x41)
                require_foreground(dialog)
                driver.text(str(path))
                press(dialog, check.ENTER)

            def library_focus(home, control):
                wait(process, lambda: read(home, action="HomeLibraryFocus", reviewQuery={"id": control}).get("ready"),
                     f"keyboard focus on {control}")

            def exercise_library(home):
                title = LIBRARY_TITLE

                def row(select=False):
                    return read(home, action="HomeLibraryRow", reviewQuery={"title": title, "select": select})

                def search(query):
                    library_focus(home, "LibrarySearch")
                    press(home, check.CTRL, 0x41)
                    require_foreground(home)
                    driver.text(query)
                    press(home, check.ENTER)

                library_focus(home, "LibraryAdd")
                press(home, check.ENTER)
                library_focus(home, "LibraryEditTitle")
                require_foreground(home)
                driver.text(title)
                press(home, check.ENTER)
                wait(process, lambda: row().get("found"), "the added offline reference")

                notes = LIBRARY_NOTES
                library_focus(home, "LibraryEdit")
                press(home, check.ENTER)
                library_focus(home, "LibraryEditNotes")
                require_foreground(home)
                driver.text(notes)
                library_focus(home, "LibraryEditTitle")
                press(home, check.ENTER)
                wait(process, lambda: read(home, action="HomeLibraryNotes", reviewQuery={"text": notes}).get("found"),
                     "the saved prose in the reference details")

                library_focus(home, "LibraryCite")
                press(home, check.ENTER)
                wait(process, lambda: read(home, action="HomeCitedClipboard", reviewQuery={"title": title}).get("text"),
                     "the copied citation for the offline reference")

                search("no invented orchards match this phrase")
                library_focus(home, "LibraryRefresh")
                wait(process, lambda: not row().get("found"), "the reference hidden by search")
                search("Orchard Lantern")
                wait(process, lambda: row(select=True).get("selected"), "the selected search result")
                library_focus(home, "LibraryRefresh")
                press(home, check.ENTER)
                wait(process, lambda: row().get("selected"), "the selection after Library refresh")

                for action, description in (("LibraryMoveToTrash", "the reference moved to Trash"),
                                            ("LibraryRestore", "the reference restored from Trash")):
                    library_focus(home, action)
                    press(home, check.ENTER)
                    library_focus(home, "LibraryTrash")
                    wait(process, lambda: not row().get("found"), description)
                    press(home, 0x20)  # Space toggles a WinUI checkbox.
                    wait(process, lambda: row(select=True).get("selected"), "the selected reference after switching Trash")

                library_focus(home, "LibrarySaveSearch")
                press(home, check.ENTER)
                library_focus(home, "LibraryFilterName")
                require_foreground(home)
                driver.text("Invented orchard records")
                press(home, check.ENTER)
                library_focus(home, "LibrarySearch")
                search("no invented orchards match this phrase")
                library_focus(home, "LibraryRefresh")
                wait(process, lambda: not row().get("found"), "the reference hidden before reopening the named search")
                wait(process, lambda: read(home, action="HomeSavedSearch",
                                           reviewQuery={"name": "Invented orchard records", "select": True}).get("found"),
                     "the named offline search")
                wait(process, lambda: row().get("selected"), "the retained selection when reopening the named search")

                require_foreground(home)
                driver.resize(home, 750)
                if not read(home, action="HomeLibraryFocus", reviewQuery={"id": "LibraryBack"}).get("ready"):
                    wait(process, lambda: read(home, action="HomeLibraryRow",
                                               reviewQuery={"title": title, "focus": True}).get("focused"),
                         "the focused row at narrow width")
                    press(home, check.ENTER)
                library_focus(home, "LibraryBack")
                press(home, check.ENTER)
                wait(process, lambda: row().get("selected"), "the selected row after narrow Back")
                require_foreground(home)
                driver.resize(home, 930)

            picker = show_window(driver, process, "Ibis Picker")
            wait(process, lambda: read(picker).get("focus") == "Search", "the picker's search focus")
            press(picker, check.CTRL, check.SHIFT, 0x4C)  # Ctrl+Shift+L
            home = show_window(driver, process, "Ibis")
            if reopen:
                wait(process, lambda: read(home, action="HomeLibraryRow",
                                           reviewQuery={"title": LIBRARY_TITLE, "select": True}).get("selected"),
                     "the restored reference after restarting Ibis")
                wait(process, lambda: read(home, action="HomeLibraryNotes",
                                           reviewQuery={"text": LIBRARY_NOTES}).get("found"),
                     "the saved reference notes after restart")
                wait(process, lambda: read(home, action="HomeSavedSearch",
                                           reviewQuery={"name": "Invented orchard records"}).get("found"),
                     "the named offline search after restart")
                return
            exercise_library(home)
            open_document(home, document, pictures / "home.png" if pictures is not None else None)
            wait(process, lambda: checked(home), "the selected document and its missing citation finding")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-document.png")
            original = document.read_bytes()
            for control in ("home-fix-rename", "UndoChange"):
                wait(process, lambda: read(home, action="HomeReport", reviewQuery={"focus": control}).get("focused"),
                     f"keyboard focus on {control}")
                press(home, check.ENTER)
                expected = original.replace(b"clouds2052", b"clouds2025") if control == "home-fix-rename" else original
                wait(process, lambda: document.read_bytes() == expected, f"the manuscript after {control}")
            wait(process, lambda: checked(home), "the original finding after Undo")

            open_document(home, unreadable)
            wait(process, lambda: refused(home), "the selected Word document and its check error")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-document-check-error.png")
            print("WinUI kept the selected Word document after its check failed and cleared the previous finding.",
                  flush=True)

            wait(process, lambda: read(home, action="HomeSelectDocuments").get("selected"), "the Documents item")
            wait(process, lambda: read(home, action="HomeRecentDocument", reviewQuery={"name": document.name}).get("focused"),
                 "the recent manuscript")
            press(home, check.ENTER)
            wait(process, lambda: checked(home), "the reopened manuscript and its finding")
            prose = b"An invented observation shifts the citation line.\n\n"
            document.write_bytes(original.replace(b"Its final map", prose + b"Its final map", 1)
                                 .replace(b"[@clouds2052, p. 14]", b"[@clouds2052, p. 17]", 1))
            assert document.read_bytes() != original
            wait(process, lambda: read(home, action="HomeReport", reviewQuery={"focus": "home-check-document"}).get("focused"),
                 "the check action after an external prose edit")
            press(home, check.ENTER)
            wait(process, lambda: checked(home, page=17), "the report after the prose edit")
            wait(process, lambda: read(home, action="HomeSelectLibrary").get("selected"), "My Library after document work")
            wait(process, lambda: read(home, action="HomeLibraryRow",
                                       reviewQuery={"title": LIBRARY_TITLE}).get("selected"),
                 "the restored Library selection after returning from This Document")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="save the start and checked views in light and dark")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI journey runs in an interactive Windows session")
    app = args.app.resolve()
    cli = app.with_name("ibis.exe")
    if app.name != "IbisPicker.exe" or not app.is_file() or not cli.is_file():
        parser.error("pass the staged IbisPicker.exe with its engine beside it")

    check.require_picker_closed()
    module = check.load_driver()
    driver = module.Windows()
    for theme in ("light", "dark") if args.shots else (None,):
        with tempfile.TemporaryDirectory(prefix="ibis-winui-home-") as profile:
            environment = check.profile_environment(profile)
            settings = [("interface_language", "en-US")]
            if theme:
                settings.append(("appearance", theme))
            for key, value in settings:
                subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                               check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            fixtures = check.ROOT / "fixtures/manuscripts"
            document = Path(profile) / "lanterns.qmd"
            bibliography = document.with_name("References.bib")
            shutil.copyfile(fixtures / document.name, document)
            shutil.copyfile(fixtures / "lanterns.bib", bibliography)
            check.save_fixture(cli, bibliography, environment)
            unreadable = Path(profile) / "Invented unreadable.docx"
            unreadable.write_text("This invented file is not a Word package.", encoding="utf-8")
            pictures = args.shots.resolve() / theme if theme else None
            exercise(app, environment, document, unreadable, module, driver, pictures)
            exercise(app, environment, document, unreadable, module, driver, None, reopen=True)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Home check failed: {error}")
