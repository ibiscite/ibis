"""Check the dpkg-installed GTK picker through its desktop entry on X11."""
from contextlib import suppress
import importlib.util
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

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
app = prefix / "usr/lib" / package / "ibis-gtk"
engine = app.with_name("ibis")


def executable(pid):
    try:
        return Path(f"/proc/{pid}/exe").readlink()
    except (FileNotFoundError, PermissionError, ProcessLookupError):
        return None


def installed_processes():
    return [int(process.name) for process in Path("/proc").iterdir()
            if process.name.isdecimal() and executable(process.name) in (app, engine)]


def windows_named(title):
    with suppress(subprocess.CalledProcessError):
        return check.output("xdotool", "search", "--onlyvisible", "--name", f"^{re.escape(title)}$").splitlines()
    return []


def window_for_installed_app(title):
    managed = check.output("xprop", "-root", "_NET_CLIENT_LIST").replace(",", "").split()
    for window in windows_named(title):
        if hex(int(window)) in managed:
            pid = int(check.output("xdotool", "getwindowpid", window))
            if executable(pid) == app:
                return window, pid
    return None


def shown(root, label, role=None):
    node = check.named(root, label, role)
    return node if node and node.getState().contains(pyatspi.STATE_SHOWING) else None


def frame_for_installed_app(desktop, title):
    window, pid = check.wait(lambda: window_for_installed_app(title), f"the installed app did not show {title!r}")
    check.output("xdotool", "windowactivate", "--sync", window)
    frame = check.wait(lambda: shown(desktop, title, pyatspi.ROLE_FRAME), f"{title!r} was absent from AT-SPI")
    return window, pid, frame


def launch(desktop, title):
    files = [] if nightly else [fixture]
    subprocess.run(["gtk-launch", entry, *files], check=True, timeout=10)
    return frame_for_installed_app(desktop, title)


def engine_child(pid):
    children = Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    return next((int(child) for child in children if executable(child) == engine), None)


def close_picker(pid):
    child = check.wait(lambda: engine_child(pid), "the installed picker did not start its adjacent engine")
    args = Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")
    assert args == [os.fsencode(engine), b"__picker_daemon", b""], "the adjacent engine was not a picker relay"
    check.key("Alt+F4")
    check.wait(lambda: executable(pid) != app and executable(child) != engine,
               "closing the window left the installed picker or relay running")


def choose_library(desktop, frame, button_id, path):
    check.click(frame, check.say(button_id))
    title = check.say("picker-open-library")
    windows = check.wait(lambda: windows_named(title), "the native library dialog did not map")
    check.output("xdotool", "windowactivate", "--sync", windows[0])
    dialog = check.wait(lambda: shown(desktop, title), "the library dialog was absent from AT-SPI")
    check.key("ctrl+l")
    check.wait(lambda: any(node.getState().contains(pyatspi.STATE_EDITABLE)
                           and node.getState().contains(pyatspi.STATE_FOCUSED) for node in check.walk(dialog)),
               "the library location field did not receive focus")
    check.type_text(str(path))
    check.click(dialog, "Open")  # The stock GTK file chooser button.
    check.wait(lambda: not windows_named(title), "the library dialog did not close")


def shows_text(frame, text):
    return any(node.getState().contains(pyatspi.STATE_SHOWING)
               and (text in (node.name or "") or text in (node.description or ""))
               for node in check.walk(frame))


def first_run(desktop, title, selection):
    invalid = selection.with_name("invalid-library.csv")
    invalid.write_text("title\nInvented reference\n", encoding="utf-8")
    _, _, welcome = launch(desktop, check.say("onboarding-title"))
    choose = "picker-choose-library-menu"
    choose_library(desktop, welcome, choose, invalid)
    # The engine appends repair advice to the catalogue sentence.
    check.wait(lambda: shows_text(welcome, check.say("reason-csv-template")),
               "Welcome did not report the invalid library")
    choose_library(desktop, welcome, choose, selection)
    check.wait(lambda: shows_text(welcome, f"{selection.name} · "), "Welcome did not accept the valid library")
    for step in range(2, 5):
        check.click(welcome, check.say("onboarding-next"))
        progress = check.say("onboarding-progress", value=str(step), count="4")
        check.wait(lambda: shown(welcome, progress), f"Welcome did not reach step {step}")
    check.click(welcome, check.say("picker-native-open"))
    _, pid, _ = frame_for_installed_app(desktop, title)
    close_picker(pid)
    print("Welcome refused the invalid library and saved the valid one.", flush=True)


def wait_for_search_focus(frame):
    check.wait(lambda: (search := shown(frame, check.say("picker-search-label")))
               and search.getState().contains(pyatspi.STATE_FOCUSED), "search did not receive focus")


def cite_from_picker(desktop, title):
    window, _, frame = launch(desktop, title)
    wait_for_search_focus(frame)
    reference = "Synthetic signals"
    check.type_text(reference)
    check.wait(lambda: check.selected(frame, reference), "the invented entry was not selected")
    expected = b"(Taylor 2026)" if saved_preferences else b"(Taylor, 2026)"
    check.wait(lambda: shown(frame, expected.decode()), "the engine preview was absent")
    if saved_preferences:
        format_label = check.say("picker-native-format-value", format=check.say("output-name-chicago-author-date"))
        assert shown(frame, format_label), "the saved format was not selected"
    check.output("import", "-window", window, str(Path(evidence) / "installed-picker.png"))
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"installed clipboard sentinel",
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=5)
    check.key("Return")
    check.wait(lambda: check.clipboard() == expected, "clipboard did not match the expected UTF-8 bytes")
    print(f"Return copied {expected.decode()} byte for byte.", flush=True)

    # Copy hides the window. Summon it again so Alt+F4 closes the picker.
    check.wait(lambda: not windows_named(title), "Return did not hide the picker")
    _, pid, _ = launch(desktop, title)
    close_picker(pid)


def recover_missing_library(desktop, title, selection):
    selection.unlink()
    _, pid, frame = launch(desktop, title)
    warning = check.say("picker-native-library-missing", name=selection.name)
    check.wait(lambda: shown(frame, warning), "the missing saved library was not reported")
    choose_library(desktop, frame, "picker-native-locate-file", fixture)
    check.wait(lambda: not shown(frame, warning), "the old library warning stayed visible")
    wait_for_search_focus(frame)
    close_picker(pid)
    print("The picker recovered from the missing saved library.", flush=True)


def prove():
    assert shutil.which("ibis") is None, "a CLI is available on PATH"
    launcher = Gio.DesktopAppInfo.new(entry)
    assert launcher and Path(launcher.get_filename()) == prefix / "usr/share/applications" / entry
    title = launcher.get_name()

    if nightly:
        old_login = subprocess.run([app, "--at-login"], capture_output=True, timeout=5)
        assert old_login.returncode != 0 and b"Usage:" in old_login.stderr, "the old login flag opened GTK"

    fresh_nightly = nightly and not saved_preferences
    with (tempfile.TemporaryDirectory(prefix="ibis-nightly-library-") as library,
          subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm):
        try:
            check.wait(lambda: "window id #" in check.output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"),
                       "Openbox did not start")
            desktop = pyatspi.Registry.getDesktop(0)
            if fresh_nightly:
                selection = Path(library) / "nightly-selection.bib"
                shutil.copyfile(fixture, selection)
                first_run(desktop, title, selection)
            cite_from_picker(desktop, title)
            if fresh_nightly:
                recover_missing_library(desktop, title, selection)

            # The picker and relay exit on close. The detached daemon idles for 60 seconds.
            print(f"{entry} launched the installed picker and its adjacent ibis. Waiting for the warm engine to exit.",
                  flush=True)
            deadline = time.monotonic() + 65
            while (pids := installed_processes()) and time.monotonic() < deadline:
                time.sleep(0.25)
            assert not pids, f"installed processes still running after the engine idle timeout: {pids}"
            print("No installed processes remain.")
        finally:
            for pid in installed_processes():
                with suppress(ProcessLookupError):
                    os.kill(pid, signal.SIGTERM)
            wm.terminate()
            wm.wait(timeout=5)


prove()
