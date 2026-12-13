"""Verify WinUI Cited history, group exports and formatted copy."""
import argparse
import json
import os
from pathlib import Path
import platform
from queue import Empty, Queue
import re
import subprocess
import sys
import tempfile
from threading import Thread
from uuid import uuid4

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
            if (state.get("highlight") or {}).get("key") != f"record:{key}":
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
                for _ in range(8):
                    press(home, check.TAB)
                    state = act(home, "HomeCitedState")
                    if state.get(name):
                        return
                    seen.append((state.get("focusName"), state.get("focusHelp")))
                raise AssertionError(f"Tab did not reach {name} in the Notepad group: {seen}")

            def choose_export(home, extension):
                focus_from_refresh(home, "exportFocused")
                press(home, check.ENTER)

                def menu_state():
                    state = act(home, "HomeCitedExportMenu")
                    return state if state.get("ready") else None

                menu = wait(process, menu_state, "the accessible BibTeX and CSL-JSON menu items")
                focused = "bibFocused" if extension == ".bib" else "jsonFocused"
                if not menu.get(focused):
                    press(home, 0x28)  # Down moves from BibTeX to CSL-JSON, or into the menu.
                    if not act(home, "HomeCitedExportMenu").get(focused):
                        press(home, 0x28)
                wait(process, lambda: act(home, "HomeCitedExportMenu").get(focused), "keyboard focus on the export format")
                press(home, check.ENTER)

                def save_dialog():
                    candidate = driver.foreground()
                    return candidate if (driver.owner(candidate) == process.pid and driver.kind(candidate) == "#32770"
                                         and driver.title(candidate) == "Export References") else None

                dialog = wait(process, save_dialog, "the owned native Export References Save dialog")
                press(dialog, 0x12, 0x4E)  # Alt+N focuses File name.
                wait(process, lambda: act(dialog, "HomeDocumentDialog").get("ready"), "the focused file-name field")
                return dialog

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

            dialog = choose_export(home, ".bib")
            save_destination(dialog, destination / "Cancelled export.bib", confirm=False)
            wait(process, lambda: driver.foreground() == home and full_history(), "unchanged Cited list after cancelling")
            if list(destination.iterdir()) or act(home, "HomeCitedState").get("exported"):
                raise AssertionError("Cancelling Save created an export or reported success")

            for extension in (".bib", ".json"):
                path = destination / "Cited references"
                save_destination(choose_export(home, extension), path)
                file = path.with_suffix(extension)
                wait(process, lambda: file.is_file() and act(home, "HomeCitedState").get("exported"),
                     f"the saved {extension} file and engine confirmation")

            bib = file.with_suffix(".bib").read_text(encoding="utf-8")
            if sorted(re.findall(r"(?m)^@\w+\{([^,]+),", bib)) != ["almanac2020", "vale2024"]:
                raise AssertionError("BibTeX did not contain exactly the Notepad group's citation keys")
            records = json.loads(file.read_text(encoding="utf-8"))
            if sorted(record["title"] for record in records) != ["An Anonymous Almanac", "Lanterns at the Edge of Maps"]:
                raise AssertionError("CSL-JSON did not contain exactly the Notepad group's references")

            before = file.read_bytes()
            save_destination(choose_export(home, ".json"), file)
            wait(process, lambda: driver.foreground() == home and act(home, "HomeCitedState").get("existing"),
                 "the engine's existing-destination error")
            if file.read_bytes() != before:
                raise AssertionError("The engine replaced the existing test export")
            print("WinUI cancelled Save and exported only the selected group's two references as BibTeX and CSL-JSON. "
                  "The engine refused to replace the existing test export.", flush=True)

            focus_from_refresh(home, "copyFocused")
            if copy:
                press(home, check.ENTER)

                def copied():
                    state = act(home, "HomeCitedState")
                    return state.get("copied") and state.get("copyFocused") and state.get("bibliography")

                wait(process, copied, "copy confirmation with the row button still focused and bibliography visible")
                formats = act(home, "HomeCitedClipboard", reviewQuery={
                    "text": expected["text"], "html": expected["html"], "rtf": expected["rtf"],
                })
                if not all(formats.get(name) for name in ("text", "html", "rtf")):
                    raise AssertionError(f"The Windows clipboard did not contain all three engine representations: {formats}")

            wait(process, lambda: act(home, "HomeCitedSinceOpening").get("selected"), "keyboard focus on the history filter")
            press(home, 0x28)  # Down moves from All History to Since Opening.

            def empty():
                state = read(home, action="HomeCitedState")
                return state.get("empty") and not any(state.get(name) for name in ("historical", "bibliography", "copy", "export"))

            wait(process, empty, "the empty history for this session")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-cited-since-opening.png")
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
        with tempfile.TemporaryDirectory(prefix="ibis-winui-cited-") as profile:
            environment = dict(os.environ, IBIS_CONFIG_DIR=profile, IBIS_TEST_PROFILE=os.environ.get("IBIS_TEST_PROFILE", "1"))
            environment.pop("IBIS_PSEUDO_LANGUAGE", None)
            settings = [("interface_language", "en-US"), ("recent_citations", "true"), ("output", "chicago-author-date")]
            if theme:
                settings.append(("appearance", theme))
            for key, value in settings:
                subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                               check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            check.save_fixture(cli, check.ROOT / "fixtures/matrix/bibtex.bib", environment)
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
