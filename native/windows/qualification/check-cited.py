"""Verify WinUI Cited history and formatted copy."""
import argparse
import json
import os
from pathlib import Path
import platform
from queue import Empty, Queue
import subprocess
import sys
import tempfile
from threading import Thread

from shots import DOCUMENT_TITLE, capture_window, check, review_document, show_window, wait


def seed_history(cli, environment):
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
            return reply["result"]

        try:
            call(1, "picker/open", language="en-US", app="notepad.exe")
            state = call(2, "picker/act", intent="type", query="anonymous almanac")
            if (state.get("highlight") or {}).get("key") != "record:almanac2020":
                raise AssertionError("The engine did not select the invented history reference")
            # Give Notepad its own format so copy fails the check if Home loses the group's app.
            state = call(3, "picker/change-format", action="remember", format="apa", expected=state["format_scope"])
            preview = state["screen"]["preview"]
            grant = call(4, "picker/deliver", ticket=preview["ticket"], content_hash=preview["content_hash"],
                         intent={"action": "copy"}, delivery="0123456789abcdef0123456789abcdef")
            if grant["text"] != "(An Anonymous Almanac, 2020)" or not preview.get("html") or not preview.get("rtf"):
                raise AssertionError("The engine did not prepare the invented APA citation with rich formats")
            # Acknowledge the grant only on the private test connection.
            write(True)
            call(5, "settings/read", operation="read")
            engine.stdin.close()
            if engine.wait(timeout=20):
                raise AssertionError("The engine did not finish saving the invented citation")
            return preview
        finally:
            if engine.poll() is None:
                engine.kill()


def exercise(app, environment, module, driver, pictures, expected):
    with review_document() as foreground:
        show_window(driver, foreground, DOCUMENT_TITLE)
        with check.open_picker(app, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            def require_foreground(window):
                if driver.foreground() != window or driver.owner(window) != process.pid:
                    raise check.Refused("The check stopped before acting on a window outside Ibis")

            def act(window, action):
                require_foreground(window)
                return read(window, action=action)

            picker = show_window(driver, process, "Ibis Picker")
            wait(process, lambda: read(picker).get("focus") == "Search", "the picker's search focus")
            require_foreground(picker)
            keys = (check.CTRL, check.SHIFT, 0x4C)  # Ctrl+Shift+L
            driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])
            home = show_window(driver, process, "Ibis")
            wait(process, lambda: act(home, "HomeSelectCited").get("selected"), "the native Cited item")

            def full_history():
                state = read(home, action="HomeCitedState")
                return state.get("historical") and state.get("bibliography")

            wait(process, full_history, "the saved citation and styled bibliography in All History")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-cited.png")

            wait(process, lambda: act(home, "HomeCitedFocusRefresh").get("focused"), "keyboard focus on Refresh")
            for _ in range(4):
                require_foreground(home)
                driver.send([(check.TAB, False), (check.TAB, True)])
                if read(home, action="HomeCitedState").get("copyFocused"):
                    break
            else:
                raise AssertionError("Tab did not reach the named Copy Citation button for the reference")
            require_foreground(home)
            driver.send([(check.ENTER, False), (check.ENTER, True)])

            def copied():
                state = read(home, action="HomeCitedState")
                return state.get("copied") and state.get("copyFocused") and state.get("bibliography")

            wait(process, copied, "copy confirmation with the row button still focused and bibliography visible")
            require_foreground(home)
            formats = read(home, action="HomeCitedClipboard", reviewQuery={
                "text": expected["text"], "html": expected["html"], "rtf": expected["rtf"],
            })
            if not all(formats.get(name) for name in ("text", "html", "rtf")):
                raise AssertionError(f"The Windows clipboard did not contain all three engine representations: {formats}")

            wait(process, lambda: act(home, "HomeCitedSinceOpening").get("selected"), "keyboard focus on the history filter")
            require_foreground(home)
            driver.send([(0x28, False), (0x28, True)])  # Down moves from All History to Since Opening.

            def empty():
                state = read(home, action="HomeCitedState")
                return state.get("empty") and not any(state.get(name) for name in ("historical", "bibliography", "copy"))

            wait(process, empty, "the empty history for this session")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-cited-since-opening.png")
            print("WinUI Cited copied the originating app's APA text, HTML and RTF by keyboard, "
                  "kept focus and the bibliography, and cleared the list in Since Opening.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="save both history views in light and dark")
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
            environment = dict(os.environ, IBIS_CONFIG_DIR=profile)
            environment.pop("IBIS_PSEUDO_LANGUAGE", None)
            settings = [("interface_language", "en-US"), ("recent_citations", "true"), ("output", "chicago-author-date")]
            if theme:
                settings.append(("appearance", theme))
            for key, value in settings:
                subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                               check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            check.save_fixture(cli, check.ROOT / "fixtures/matrix/bibtex.bib", environment)
            expected = seed_history(cli, environment)
            pictures = args.shots.resolve() / theme if theme else None
            exercise(app, environment, module, driver, pictures, expected)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Cited check failed: {error}")
