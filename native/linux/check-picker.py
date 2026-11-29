"""Drive the GTK picker over X11 and read its accessible state and clipboard."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import pyatspi
from gi.repository import GLib


ROOT = Path(__file__).resolve().parents[2]


def output(*command, **kwargs):
    return subprocess.check_output(command, text=True, timeout=10, **kwargs).rstrip("\n")


def wait(check, description):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        try:
            if result := check():
                return result
        except (GLib.Error, subprocess.CalledProcessError, IndexError):
            pass
        time.sleep(0.05)
    raise AssertionError(description)


def walk(node):
    yield node
    for child in node:
        if child is not None:
            yield from walk(child)


def named(root, name, role=None):
    return next((node for node in walk(root) if node.name == name and (role is None or node.getRole() == role)), None)


def selected(root, title):
    return any(
        row.getState().contains(pyatspi.STATE_SELECTED) and named(row, title) is not None
        for row in walk(root)
    )


def key(*keys):
    output("xdotool", "key", "--clearmodifiers", "--delay", "0", *keys)


def type_text(text):
    output("xdotool", "type", "--clearmodifiers", "--delay", "0", text)


def clipboard():
    return subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], timeout=10)


def engine_child(app):
    return Path(f"/proc/{app.pid}/task/{app.pid}/children").read_text().split()


def exercise(binary, fixture, drive, close_key):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-check-") as profile:
        runtime = Path(profile) / "run"
        runtime.mkdir(mode=0o700)
        environment = dict(
            os.environ,
            IBIS_CONFIG_DIR=profile,
            XDG_RUNTIME_DIR=str(runtime),
            GDK_BACKEND="x11",
            GSK_RENDERER="cairo",
            PATH="/usr/bin:/bin",
        )
        fixture = ROOT / "fixtures" / fixture
        with subprocess.Popen([binary, fixture], env=environment) as app:
            try:
                window = wait(
                    lambda: output("xdotool", "search", "--all", "--onlyvisible", "--pid", str(app.pid), "--name", "^Ibis$"),
                    "the Ibis window did not open",
                ).splitlines()[0]
                output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "Ibis was absent from AT-SPI")
                wait(
                    lambda: (entry := named(frame, "Search references"))
                    and entry.getState().contains(pyatspi.STATE_FOCUSED),
                    "the search field did not receive initial keyboard focus",
                )
                child, = wait(lambda: engine_child(app), "the adjacent picker engine did not start")
                subprocess.run([binary], env=environment, check=True, timeout=5)
                windows = output("xdotool", "search", "--onlyvisible", "--name", "^Ibis$").splitlines()
                assert windows == [window], "a second launch opened another Ibis window"
                assert engine_child(app) == [child], "a second launch started another picker engine"

                def citation(citekey):
                    return output(binary.with_name("ibis"), "cite", citekey, "--file", str(fixture), "--style", "apa", env=environment)

                drive(frame, citation)
                key(close_key)
                assert app.wait(timeout=5) == 0
                wait(lambda: not Path(f"/proc/{child}").exists(), "closing the window left the picker engine running")
            finally:
                if app.poll() is None:
                    app.terminate()
                    app.wait(timeout=5)


def single_result(frame, citation):
    expected = citation("Example2026")
    type_text("Synthetic signals")
    wait(lambda: selected(frame, "Synthetic signals"), "Synthetic signals was not selected")
    wait(lambda: named(frame, expected), "the engine citation preview was not visible")

    key("ctrl+a")
    type_text("zz-no-such-reference")
    key("Return")
    wait(lambda: named(frame, "No matching references"), "the empty result state was not visible")
    assert clipboard() == b"clipboard sentinel", "Return copied the preceding query's citation"

    key("ctrl+a")
    type_text("Synthetic signals")
    copy = wait(
        lambda: (button := named(frame, "Copy Citation", pyatspi.ROLE_PUSH_BUTTON))
        and button.getState().contains(pyatspi.STATE_SENSITIVE)
        and button,
        "Copy Citation did not become available",
    )
    assert copy.queryAction().doAction(0)
    wait(lambda: clipboard() == expected.encode(), "the Copy Citation button did not copy the engine citation")
    print(f"Copy button and preview matched the engine: {expected}")


def move_then_copy(frame, citation):
    type_text("Vale")
    first = "Lantern gardens and the rhythm of imaginary cities"
    second = "Maps of islands that drift"
    wait(lambda: named(frame, first) is not None and named(frame, second) is not None, "both Vale results were not shown")
    rank = [node.name for node in walk(frame) if node.name in (first, second)]
    assert len(rank) == 2 and selected(frame, rank[0]), "the first ranked result was not selected"
    expected = citation("reed2025maps" if rank[1] == second else "vale2024lanterns")
    key("Down", "Return")
    wait(lambda: clipboard() == expected.encode(), "Down then Return did not copy the next result")
    print(f"Down then Return copied the next result: {expected}")


if __name__ == "__main__":
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        raise SystemExit("Run under xvfb-run and dbus-run-session.")
    build = Path(sys.argv[1]).resolve()
    with subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm:
        try:
            wait(lambda: "window id #" in output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"), "Openbox did not start")
            subprocess.run(
                ["xclip", "-selection", "clipboard", "-in"], input="clipboard sentinel", text=True, check=True,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5,
            )
            exercise(build, "formatted/citation-review.bib", single_result, "Alt+F4")
            exercise(build, "website/sample.bib", move_then_copy, "ctrl+q")
            print("No stale clipboard write. A second launch reused each window and engine. Both engines exited.")
        finally:
            wm.terminate()
            wm.wait(timeout=5)
