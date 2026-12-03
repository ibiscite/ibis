"""Check the dpkg-installed GTK picker through its desktop entry on X11."""
import importlib.util
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile

import pyatspi
from gi.repository import Gio

spec = importlib.util.spec_from_file_location("ibis_picker_check", Path(__file__).resolve().parents[1] / "check-picker.py")
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)

installed, package, entry, fixture, evidence, *scenario = sys.argv[1:]
assert scenario in ([], ["--saved-preferences"])
saved_preferences = bool(scenario)
prefix = Path(installed)
nightly = package == "ibis-nightly"
assert not saved_preferences or nightly
title = "Ibis Nightly" if nightly else "Ibis"
app = prefix / "usr/lib" / package / "ibis-gtk"
engine = app.with_name("ibis")
expected = b"(Taylor 2026)" if saved_preferences else b"(Taylor, 2026)"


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


def choose_library(frame, desktop, path):
    check.wait(lambda: (button := check.named(frame, "Choose Library…", pyatspi.ROLE_PUSH_BUTTON))
               and button.getState().contains(pyatspi.STATE_FOCUSED)
               and button.getState().contains(pyatspi.STATE_SENSITIVE), "no focused library choice")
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
    check.type_text(path)
    open_file = check.wait(lambda: (button := check.named(dialog, "Open", pyatspi.ROLE_PUSH_BUTTON))
                           and button.getState().contains(pyatspi.STATE_SENSITIVE) and button,
                           "the chooser did not offer to open the fixture")
    assert open_file.queryAction().doAction(0)
    check.wait(lambda: not dialog.getState().contains(pyatspi.STATE_SHOWING),
               "the library dialog did not close")


def missing_library(frame):
    return any(node.name and node.name.endswith(" can’t be found")
               and node.getState().contains(pyatspi.STATE_SHOWING) for node in check.walk(frame))


def prove():
    assert shutil.which("ibis") is None, "a CLI is available on PATH"
    desktop = Gio.DesktopAppInfo.new(entry)
    assert desktop and Path(desktop.get_filename()) == prefix / "usr/share/applications" / entry

    if nightly:
        old_login = subprocess.run([app, "--at-login"], capture_output=True, timeout=5)
        assert old_login.returncode != 0 and b"Usage:" in old_login.stderr, "the old login flag opened GTK"

    pid = None
    with (tempfile.TemporaryDirectory(prefix="ibis-nightly-library-") as library,
          subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm):
        selection = Path(library) / "nightly-selection.bib"
        invalid = Path(library) / "invalid-library.bib"
        if nightly:
            shutil.copyfile(fixture, selection)
            invalid.write_bytes(b"\xff")
        try:
            check.wait(lambda: "window id #" in check.output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"),
                       "Openbox did not start")
            for launch in range(3 if nightly and not saved_preferences else 1):
                if nightly and launch == 2:
                    selection.unlink()
                files = [] if nightly else [fixture]
                subprocess.run(["gtk-launch", entry, *files], check=True, timeout=10)
                window, pid = check.wait(window_for_installed_app, "desktop entry did not open the installed picker")
                child = check.wait(lambda: engine_child(pid), "installed picker did not start its adjacent engine")
                args = Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")
                invocation = [os.fsencode(engine), b"__picker_gtk"]
                if nightly:
                    invocation.append(b"--nightly")
                assert args == [*invocation, b""]

                check.output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                frame = check.wait(lambda: check.named(desktop, title, pyatspi.ROLE_FRAME), "no accessible Ibis window")
                if nightly and launch == 2:
                    check.wait(lambda: missing_library(frame), "the missing saved library was not reported")
                if nightly and not saved_preferences and launch in (0, 2):
                    if launch == 0:
                        choose_library(frame, desktop, invalid)
                    choose_library(frame, desktop, selection if launch == 0 else fixture)
                    if launch == 2:
                        check.wait(lambda: not missing_library(frame), "the old library warning stayed visible")

                check.wait(lambda: (search := check.named(frame, check.say("picker-search-label")))
                           and search.getState().contains(pyatspi.STATE_FOCUSED), "search did not open focused")
                check.type_text("Synthetic signals")
                check.wait(lambda: check.selected(frame, "Synthetic signals"), "the invented entry was not selected")
                check.wait(lambda: check.named(frame, expected.decode()), "the engine preview was absent")
                if saved_preferences:
                    assert check.named(frame, "Format, Chicago (author-date)"), "the saved format was not selected"
                    assert not any(node.name == "Choose Library…" and node.getState().contains(pyatspi.STATE_SHOWING)
                                   for node in check.walk(frame)), "the saved library triggered setup"
                copy_text = expected
                if nightly and launch == 2:
                    format_control = check.wait(lambda: check.named(frame, "Format, APA"), "Format was not ready after recovery")
                    check.open_format_control(format_control)
                    pandoc = check.wait(
                        lambda: next((item for item in check.walk(frame) if item.name == "Pandoc"
                                      and item.getState().contains(pyatspi.STATE_FOCUSABLE)), None),
                        "Pandoc was absent",
                    )
                    check.open_format_control(pandoc)
                    copy_text = b"[@Example2026]"
                    check.wait(lambda: check.named(frame, copy_text.decode()), "Pandoc preview is missing after recovery")
                check.output("import", "-window", window, str(Path(evidence) / "installed-picker.png"))
                subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"installed clipboard sentinel",
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=5)
                check.key("Return")
                check.wait(lambda: clipboard() == copy_text, "clipboard did not match the expected UTF-8 bytes")
                check.key("Alt+F4")
                check.wait(lambda: executable(pid) != app and executable(child) != engine,
                           "closing the window left the picker or its relay running")
            if saved_preferences:
                print("The installed picker opened the saved Nightly library and Chicago author-date format without setup.")
            elif nightly:
                print("An invalid first choice could be retried. The valid choice survived a fresh desktop launch.")
                print("A missing library recovered without a stale warning. The former login flag exited before GTK startup.")
                print("After recovery, Format switched to Pandoc and copied [@Example2026] byte for byte.")
            print(f"{entry} launched the installed picker and its adjacent ibis.")
            print(f"Return copied {expected.decode()} byte for byte. The picker and its relay exited.")
        finally:
            if pid and executable(pid) == app:
                os.kill(pid, signal.SIGTERM)
            runtime = os.environ["XDG_RUNTIME_DIR"]
            if (daemon := check.daemon_pid(runtime)) and executable(daemon) == engine:
                os.kill(daemon, signal.SIGTERM)
                check.wait(lambda: executable(daemon) != engine, "the warm daemon did not exit")
            wm.terminate()
            wm.wait(timeout=5)


prove()
