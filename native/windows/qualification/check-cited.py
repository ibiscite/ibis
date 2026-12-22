"""Verify WinUI Cited history, group exports and formatted copy."""
import argparse
import csv
import json
from pathlib import Path
import platform
from queue import Empty, Queue
import re
import subprocess
import sys
from threading import Thread
from uuid import uuid4
import zipfile

from shots import DOCUMENT_TITLE, capture_window, check, review_document, show_window, wait


def seed_history(cli, environment, app, query, key):
    """Record an invented delivery through the engine, with no clipboard access."""
    with subprocess.Popen([str(cli), "__picker_stdio"], cwd=cli.parent, env=environment,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          creationflags=subprocess.CREATE_NO_WINDOW) as engine:
        replies = Queue()

        def read_replies():
            try:
                for header in engine.stdout:
                    name, _, length = header.partition(b": ")
                    if name != b"Content-Length" or engine.stdout.readline() != b"\r\n":
                        break
                    replies.put(json.loads(engine.stdout.read(int(length))))
            finally:
                replies.put(None)

        Thread(target=read_replies, daemon=True).start()

        def write(value):
            data = json.dumps(value).encode("utf-8")
            engine.stdin.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii") + data)
            engine.stdin.flush()

        def call(turn, method, **params):
            write(dict(jsonrpc="2.0", id=turn, method=method, params=params))
            try:
                reply = replies.get(timeout=20)
            except Empty:
                raise AssertionError(f"The history fixture timed out in {method}") from None
            if not reply or reply.get("id") != turn or "result" not in reply:
                raise AssertionError(f"The engine refused the history fixture in {method}")
            result = reply["result"]
            if method == "library/open" and result["libraries"][0]["condition"] == "loading":
                change = replies.get(timeout=20)
                assert change["method"] == "ibis/libraryChanged" and change["params"]["revision"] == result["revision"]
                return change["params"]
            return result

        try:
            call(1, "library/open", language="en-US", app=app)
            state = call(2, "picker/act", intent="type", query=query)
            if (state["screen"].get("peek_target") or {}).get("citation_key") != key:
                raise AssertionError("The engine did not select the invented history reference")
            # Give Notepad its own format so copy fails the check if Home loses the group's app.
            state = call(3, "picker/change-format", action="remember", format="apa", expected=state["format_scope"])
            preview = state["screen"]["preview"]
            grant = call(4, "picker/deliver", ticket=preview["ticket"], content_hash=preview["content_hash"],
                         intent={"action": "copy"}, delivery=uuid4().hex)
            if not grant["text"]:
                raise AssertionError(f"The engine did not prepare the invented citation {key}")
            # Acknowledge the grant only on the private test connection.
            write("written")
            call(5, "settings/read", operation="read")
            engine.stdin.close()
            if engine.wait(timeout=20):
                raise AssertionError("The engine did not finish saving the invented citation")
            return preview
        finally:
            if engine.poll() is None:
                engine.kill()


def exercise(app, environment, module, driver, pictures, expected, destination, *, copy):
    with review_document() as foreground:
        show_window(driver, foreground, DOCUMENT_TITLE)
        with check.open_picker(app, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            def require_foreground(window):
                if driver.foreground() != window or driver.owner(window) != process.pid:
                    raise check.Refused("The check stopped before acting on a window outside Ibis")

            def act(window, action, **options):
                require_foreground(window)
                return read(window, action=action, **options)

            def press(window, *keys):
                require_foreground(window)
                driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])

            def focus_from_refresh(home, name):
                wait(process, lambda: act(home, "HomeCitedFocusRefresh").get("focused"), "keyboard focus on Refresh")
                seen = []
                for _ in range(20):
                    press(home, check.TAB)
                    state = act(home, "HomeCitedState")
                    if state.get(name):
                        return
                    seen.append((state.get("focusName"), state.get("focusHelp")))
                raise AssertionError(f"Tab did not reach {name} in the Visual Studio Code group: {seen}")

            def control(name, *, focus=False, by_id=False):
                if driver.foreground() != home:
                    return {}
                return act(home, "HomeReviewControl", reviewQuery={"id" if by_id else "name": name, "focus": focus})

            def click(name, *, by_id=False):
                wait(process, lambda: control(name, focus=True, by_id=by_id).get("focused"), name)
                press(home, check.ENTER)

            def file_dialog():
                def owned_dialog():
                    window = driver.foreground()
                    return window if driver.owner(window) == process.pid and driver.kind(window) == "#32770" else None

                dialog = wait(process, owned_dialog, "the native file dialog")
                press(dialog, 0x12, 0x4E)
                wait(process, lambda: act(dialog, "HomeDocumentDialog").get("ready"), "the focused file-name field")
                return dialog

            formats = {".bib": "Export BibTeX", ".ris": "Export RIS", ".json": "Export CSL-JSON",
                       ".csv": "Export CSV", ".cff": "Export CITATION.cff", ".html": "HTML",
                       ".md": "Markdown", ".txt": "Plain Text"}

            def review_share(expected_name, *, omitted=False):
                click("Share\u2026")
                wait(process, lambda: control("Include attached files").get("checked") == "Off", "attachments off")
                click("Review Pack")
                wait(process, lambda: control(expected_name), expected_name)
                if omitted:
                    assert not control("Share Pack") and not control("Save Pack\u2026")
                    click("Continue Without Files")
                wait(process, lambda: control("Share Pack"), "the reviewed handoff")
                click("Upload accounts")
                wait(process, lambda: control("Online actions are off. Turn on Online actions in Settings \u2192 Permissions."),
                     "the offline account explanation")
                click("Save Pack\u2026")
                target = destination / expected_name
                save_destination(file_dialog(), target)
                wait(process, lambda: target.is_file() and driver.foreground() == home, "saved pack")
                with zipfile.ZipFile(target) as pack:
                    assert sorted(pack.namelist()) == ["Reading list.html", "Reading list.md", "Reading list.txt"]
                    return pack.read("Reading list.txt")

            def choose_export(extension):
                focus_from_refresh(home, "exportFocused")
                press(home, check.ENTER)
                click(formats[extension] + "\u2026")
                return file_dialog()

            def save_destination(dialog, path, *, confirm=True):
                press(dialog, check.CTRL, 0x41)
                require_foreground(dialog)
                driver.text(str(path))
                press(dialog, check.ENTER if confirm else 0x1B)

            picker = show_window(driver, process, "Ibis Picker")
            wait(process, lambda: read(picker).get("focus") == "Search", "the picker's search focus")
            press(picker, check.CTRL, check.SHIFT, 0x4C)  # Ctrl+Shift+L
            home = show_window(driver, process, "Ibis")
            wait(process, lambda: act(home, "HomeSelectCited").get("selected"), "the native Cited item")

            def full_history():
                state = read(home, action="HomeCitedState")
                return state.get("historical") and state.get("bibliography")

            wait(process, full_history, "the saved citation and styled bibliography in All History")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-cited.png")

            dialog = choose_export(".bib")
            save_destination(dialog, destination / "Cancelled export.bib", confirm=False)
            wait(process, lambda: driver.foreground() == home and full_history(), "unchanged Cited list after cancelling")
            if list(destination.iterdir()) or act(home, "HomeCitedState").get("exported"):
                raise AssertionError("Cancelling Save created an export or reported success")

            for extension in formats:
                path = destination / "Cited references"
                save_destination(choose_export(extension), path)
                file = path.with_suffix(extension)
                wait(process, lambda: file.is_file() and driver.foreground() == home and control("CitedRefresh", by_id=True),
                     f"the saved {extension} file and engine confirmation")

            file = destination / "Cited references.json"
            data = file.with_suffix(".csv").read_bytes()
            assert b"\r\n" in data and b"\n" not in data.replace(b"\r\n", b"")
            rows = list(csv.reader(data.decode("utf-8-sig").splitlines(keepends=True)))
            assert len(rows) == 3 and all(len(row) == 19 for row in rows)
            bib = file.with_suffix(".bib").read_text(encoding="utf-8")
            if sorted(re.findall(r"(?m)^@\w+\{([^,]+),", bib)) != ["muller2019", "vale2024"]:
                raise AssertionError("BibTeX did not contain exactly the Visual Studio Code group's citation keys")
            records = json.loads(file.read_text(encoding="utf-8"))
            if sorted(record["title"] for record in records) != ["A Gazetteer of Invented Harbours", "Lanterns at the Edge of Maps"]:
                raise AssertionError("CSL-JSON did not contain exactly the Visual Studio Code group's references")

            before = file.read_bytes()
            save_destination(choose_export(".json"), file)
            wait(process, lambda: driver.foreground() == home and act(home, "HomeCitedState").get("existing"),
                 "the engine's existing-destination error")
            if file.read_bytes() != before:
                raise AssertionError("The engine replaced the existing test export")
            print("WinUI cancelled Save and exported the selected group in all eight formats. "
                  "The engine refused to replace the existing test export.", flush=True)

            focus_from_refresh(home, "copyFocused")
            if copy:
                press(home, check.ENTER)

                def copied():
                    state = act(home, "HomeCitedState")
                    return state.get("copied") and state.get("copyFocused") and state.get("bibliography")

                wait(process, copied, "copy confirmation with the row button still focused and bibliography visible")
                sequence = driver.user32.GetClipboardSequenceNumber()
                press(home, check.ENTER)
                wait(process, lambda: driver.user32.GetClipboardSequenceNumber() != sequence and copied(),
                     "a second delivery of the same Cited reference")
                clipboard = act(home, "HomeCitedClipboard", reviewQuery={
                    "text": expected["text"], "html": expected["html"], "rtf": expected["rtf"],
                })
                if not all(clipboard.get(name) for name in ("text", "html", "rtf")):
                    raise AssertionError(f"The Windows clipboard did not contain all three engine representations: {clipboard}")

            wait(process, lambda: control("CitedScope", by_id=True, focus=True).get("focused"), "the bibliography selector")
            press(home, 0x23)  # End selects the last writing destination.
            wait(process, lambda: act(home, "HomeCitedState").get("groupList"), "only the chosen group's bibliography")
            focus_from_refresh(home, "exportFocused")
            press(home, check.ENTER)
            selected_list = review_share("References.zip")
            wait(process, lambda: act(home, "HomeCitedSinceOpening").get("selected"), "keyboard focus on the history filter")
            press(home, 0x28)  # Down moves from All History to Since Opening.

            def empty():
                state = read(home, action="HomeCitedState")
                return state.get("empty") and not any(state.get(name) for name in ("historical", "bibliography", "copy", "export"))

            wait(process, empty, "the empty history for this session")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-cited-since-opening.png")
            document = destination / "Gazetteer.md"
            document.write_text("[@muller2019] [@vale2024] [@muller2019] [@missing] [@unresolved]", encoding="utf-8")
            wait(process, lambda: act(home, "HomeChooseDocument").get("ready"), "Choose Document")
            press(home, check.ENTER)
            save_destination(file_dialog(), document)
            wait(process, lambda: driver.foreground() == home and
                 read(home, action="HomeReport").get("document") == document.name, "selected manuscript")
            click("Review Next")
            click("Next Evidence")
            click("Previous Evidence")
            click("More options")
            assert review_share("Gazetteer.zip", omitted=True) == selected_list
            for extension, label in formats.items():
                click("More options")
                click("Export References")
                click(label + "\u2026")
                target = destination / ("Manuscript" + extension)
                save_destination(file_dialog(), target)
                wait(process, lambda: target.is_file() and driver.foreground() == home, f"saved {extension}")
                assert target.read_bytes() == file.with_suffix(extension).read_bytes(), extension
            print("WinUI kept both reviewed packs and all eight manuscript exports in sync with Cited.", flush=True)
            print("WinUI Cited kept keyboard access to Copy Citation and cleared the list in Since Opening.", flush=True)
            if copy:
                print("Copy Citation kept focus and the bibliography and copied the originating app's APA text, HTML and RTF.",
                      flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="save both history views in light and dark")
    parser.add_argument("--without-copy", action="store_true", help="check Copy Citation focus without changing the clipboard")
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
    system = sys.getwindowsversion()
    print(f"Windows {system.major}.{system.minor} build {system.build}, {platform.machine()}", flush=True)
    for theme in ("light", "dark") if args.shots else (None,):
        with check.TestProfile(prefix="ibis-winui-cited-") as profile:
            environment = check.profile_environment(profile)
            settings = [("interface_language", "en-US"), ("recent_citations", "true"), ("output", "chicago-author-date")]
            if theme:
                settings.append(("appearance", theme))
            for key, value in settings:
                subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                               check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            check.save_fixture(cli, check.ROOT / "fixtures/matrix/bibtex.bib", environment)
            # The separate group of authored works can also be exported as CITATION.cff.
            seed_history(cli, environment, "code.exe", "lanterns at the edge of maps", "vale2024")
            seed_history(cli, environment, "code.exe", "invented harbours", "muller2019")
            seed_history(cli, environment, "notepad.exe", "lanterns at the edge of maps", "vale2024")
            expected = seed_history(cli, environment, "notepad.exe", "anonymous almanac", "almanac2020")
            if expected["text"] != "(An Anonymous Almanac, 2020)" or not expected.get("html") or not expected.get("rtf"):
                raise AssertionError("The history fixture did not produce the invented APA citation with rich formats")
            destination = Path(profile) / "exports"
            destination.mkdir()
            pictures = args.shots.resolve() / theme if theme else None
            exercise(app, environment, module, driver, pictures, expected, destination, copy=not args.without_copy)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Cited check failed: {error}")
