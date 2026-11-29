"""Check the dpkg-installed GTK picker through its desktop entry on X11."""
import importlib.util
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys

import pyatspi
from gi.repository import Gio

spec = importlib.util.spec_from_file_location("ibis_picker_check", Path(__file__).resolve().parents[1] / "check-picker.py")
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)

installed, package, entry, fixture, evidence = sys.argv[1:]
prefix = Path(installed)
nightly = package == "ibis-nightly"
title = "Ibis Nightly" if nightly else "Ibis"
app = prefix / "usr/lib" / package / "ibis-gtk"
engine = app.with_name("ibis")
expected = b"(Taylor, 2026)"


def executable(pid):
    try:
        return Path(f"/proc/{pid}/exe").readlink()
    except (FileNotFoundError, PermissionError):
        return None


def window_for_installed_app():
    managed = check.output("xprop", "-root", "_NET_CLIENT_LIST").split()
    for window in check.output("xdotool", "search", "--onlyvisible", "--name", f"^{title}$").splitlines():
        pid = int(check.output("xdotool", "getwindowpid", window))
        if executable(pid) == app and hex(int(window)) in managed:
            return window, pid
    return None


def engine_child(pid):
    children = Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    return next((int(child) for child in children if executable(child) == engine), None)


def clipboard():
    return subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], timeout=5)


def prove():
    assert shutil.which("ibis") is None, "a CLI is available on PATH"
    desktop = Gio.DesktopAppInfo.new(entry)
    assert desktop and Path(desktop.get_filename()) == prefix / "usr/share/applications" / entry

    pid = None
    with subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm:
        try:
            check.wait(lambda: "window id #" in check.output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"),
                       "Openbox did not start")
            for launch in range(2 if nightly else 1):
                files = [] if nightly else [fixture]
                subprocess.run(["gtk-launch", entry, *files], check=True, timeout=10)
                window, pid = check.wait(window_for_installed_app, "desktop entry did not open the installed picker")
                child = check.wait(lambda: engine_child(pid), "installed picker did not start its adjacent engine")
                args = Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")
                assert args[:2] == [os.fsencode(engine), b"__picker_stdio"]

                check.output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                frame = check.wait(lambda: check.named(desktop, title, pyatspi.ROLE_FRAME), "no accessible Ibis window")
                if nightly and launch == 0:
                    check.wait(lambda: (button := check.named(frame, "Choose Library…", pyatspi.ROLE_PUSH_BUTTON))
                               and button.getState().contains(pyatspi.STATE_FOCUSED), "no focused first-run library choice")
                    check.key("Return")
                    dialog = check.wait(lambda: check.named(desktop, "Open library"), "the library dialog did not open")
                    dialog_window = check.wait(lambda: check.output(
                        "xdotool", "search", "--onlyvisible", "--name", "^Open library$"),
                        "the native library dialog did not map")
                    check.output("xdotool", "windowactivate", "--sync", dialog_window.splitlines()[0])
                    check.key("ctrl+l")
                    check.wait(lambda: next(
                        (entry for entry in check.walk(dialog) if
                         entry.getState().contains(pyatspi.STATE_EDITABLE) and
                         entry.getState().contains(pyatspi.STATE_FOCUSED)), None),
                        "the library location field did not receive focus")
                    check.type_text(fixture)
                    open_file = check.wait(lambda: (button := check.named(dialog, "Open", pyatspi.ROLE_PUSH_BUTTON))
                                           and button.getState().contains(pyatspi.STATE_SENSITIVE) and button,
                                           "the chooser did not offer to open the fixture")
                    assert open_file.queryAction().doAction(0)
                    check.wait(lambda: not dialog.getState().contains(pyatspi.STATE_SHOWING),
                               "the library dialog did not close")

                check.wait(lambda: (search := check.named(frame, "Search references"))
                           and search.getState().contains(pyatspi.STATE_FOCUSED), "search did not open focused")
                check.type_text("Synthetic signals")
                check.wait(lambda: check.selected(frame, "Synthetic signals"), "the invented entry was not selected")
                check.wait(lambda: check.named(frame, expected.decode()), "the engine preview was absent")
                check.output("import", "-window", window, str(Path(evidence) / "installed-picker.png"))
                subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"installed clipboard sentinel",
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=5)
                check.key("Return")
                check.wait(lambda: clipboard() == expected, "clipboard did not match the expected UTF-8 bytes")
                check.key("Alt+F4")
                check.wait(lambda: executable(pid) != app and executable(child) != engine,
                           "closing the window left an installed process running")
            if nightly:
                print("First-run library choice survived a fresh desktop launch.")
            print(f"{entry} launched the installed picker and its adjacent ibis.")
            print(f"Return copied {expected.decode()} byte for byte. Both processes exited.")
        finally:
            if pid and executable(pid) == app:
                os.kill(pid, signal.SIGTERM)
            wm.terminate()
            wm.wait(timeout=5)


prove()
