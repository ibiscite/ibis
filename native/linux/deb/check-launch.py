"""Check the dpkg-installed GTK picker through its desktop entry on X11."""
from contextlib import suppress
import importlib.util
import json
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
from gi.repository import Gio, GLib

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
    try: window, pid = check.wait(lambda: window_for_installed_app(title), f"the installed app did not show {title!r}")
    except AssertionError:
        check.output("import", "-window", "root", "/work/target/shot.png"); print("NAMES", [f.name for a in desktop for f in a], flush=True); raise
    check.output("xdotool", "windowactivate", "--sync", window)
    frame = check.wait(lambda: shown(desktop, title, pyatspi.ROLE_FRAME), f"{title!r} was absent from AT-SPI")
    return window, pid, frame


def launch(desktop, title):
    files = [] if nightly else [fixture]
    subprocess.run(["gtk-launch", entry, *files], check=True, timeout=10)
    return frame_for_installed_app(desktop, title)


def engine_child(pid):
    children = set()
    for task in Path(f"/proc/{pid}/task").iterdir():
        with suppress(FileNotFoundError, ProcessLookupError):
            children.update((task / "children").read_text().split())
    relays = [int(child) for child in children if executable(child) == engine]
    assert len(relays) <= 1, "the installed app started more than one relay"
    return next(iter(relays), None)


def quit_picker(pid):
    child = check.wait(lambda: engine_child(pid), "the installed picker did not start its adjacent engine")
    args = Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")
    assert args == [os.fsencode(engine), b"__picker_daemon", b"--app", b""], "the adjacent engine was not a picker relay"
    check.key("ctrl+q")
    check.wait(lambda: executable(pid) != app and executable(child) != engine,
               "quitting left the installed picker or relay running")


def choose_library(desktop, frame, press, button_id, path):
    press(frame, check.say(button_id))
    title = check.say("picker-open-library")
    windows = check.wait(lambda: windows_named(title), "the native library dialog did not map")
    check.output("xdotool", "windowactivate", "--sync", windows[0])
    dialog = check.wait(lambda: shown(desktop, title), "the library dialog was absent from AT-SPI")
    check.key("ctrl+l")
    check.wait(lambda: any(node.getState().contains(pyatspi.STATE_EDITABLE)
                           and node.getState().contains(pyatspi.STATE_FOCUSED) for node in check.walk(dialog)),
               "the library location field did not receive focus")

    def typed():
        # The dialog completes names while they are typed, which can leave some of an older one behind.
        check.key("ctrl+a")
        check.type_text(str(path))
        time.sleep(0.3)
        for node in check.walk(dialog):
            state = node.getState()
            if state.contains(pyatspi.STATE_EDITABLE) and state.contains(pyatspi.STATE_FOCUSED):
                try:
                    return node.queryText().getText(0, -1) == str(path)
                except NotImplementedError:
                    return False
        return False

    # Click Open only once the whole path is in the field.
    check.wait(typed, "the library path did not reach the location field")
    check.click(dialog, "Open")  # The stock GTK file chooser button.
    check.wait(lambda: not windows_named(title), "the library dialog did not close")


def shows_text(frame, text):
    return any(node.getState().contains(pyatspi.STATE_SHOWING)
               and (text in (node.name or "") or text in (node.description or ""))
               for node in check.walk(frame))


def first_run(desktop, title, selection):
    invalid = selection.with_name("invalid-library.csv")
    invalid.write_text("title\nInvented reference\n", encoding="utf-8")
    window, _, welcome = launch(desktop, check.say("onboarding-title"))
    choose = "choice-library-file"
    choose_library(desktop, welcome, check.take_way, choose, invalid)
    # The engine appends repair advice to the catalogue sentence.
    check.wait(lambda: shows_text(welcome, check.say("reason-csv-template")),
               "Welcome did not report the invalid library")
    choose_library(desktop, welcome, check.take_way, choose, selection)
    check.wait(lambda: shown(welcome, selection.stem), "Welcome did not accept the valid library")
    check.output("import", "-window", window, str(Path(evidence) / "installed-welcome.png"))
    check.click(welcome, check.say("onboarding-card-close"))
    check.wait(lambda: not welcome.getState().contains(pyatspi.STATE_SHOWING), "Welcome did not close")
    _, pid, _ = launch(desktop, title)
    quit_picker(pid)
    print("Welcome refused the invalid library and saved the valid one.", flush=True)


def wait_for_search_focus(frame):
    check.wait(lambda: (search := shown(frame, check.say("picker-search-label")))
               and search.getState().contains(pyatspi.STATE_FOCUSED), "search did not receive focus")


def paste_in_editor(expected):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-installed-editor-") as directory:
        written = Path(directory) / "text"
        environment = os.environ | {"IBIS_CHECK_EDITOR_TEXT": str(written)}
        with subprocess.Popen([sys.executable, check.__file__, "--editor"], env=environment) as editor:
            try:
                windows = check.wait(lambda: windows_named("Invented editor"), "the blank editor did not open")
                check.output("xdotool", "windowactivate", "--sync", windows[0])
                check.key("ctrl+v")
                check.wait(lambda: written.exists() and written.read_text() == expected.decode().join(check.SENTENCE),
                           "manual paste did not deliver the citation to the editor")
            finally:
                editor.terminate()
                editor.wait(timeout=5)


def cite_from_picker(desktop, title):
    window, pid, frame = launch(desktop, title)
    wait_for_search_focus(frame)
    reference = "Lantern gardens and the rhythm of imaginary cities"
    check.type_text("vale2024lanterns")
    check.wait(lambda: check.selected(frame, reference), "the invented entry was not selected")
    expected = b"(Vale 2024)" if saved_preferences else b"(Vale, 2024)"
    check.wait(lambda: shown(frame, expected.decode()), "the engine preview was absent")
    if saved_preferences:
        format_label = check.say("picker-native-format-value", format=check.say("output-name-chicago-author-date"))
        assert shown(frame, format_label), "the saved format was not selected"
    check.output("import", "-window", window, str(Path(evidence) / "installed-picker.png"))
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"installed clipboard sentinel",
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=5)
    check.key("Return")
    check.wait(lambda: check.clipboard() == expected, "clipboard did not match the expected UTF-8 bytes")
    # A copy puts the picker away, as on the Mac and in check-picker.py.
    check.wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "the copy left the picker open")
    paste_in_editor(expected)
    print(f"Return copied {expected.decode()} and Ctrl+V delivered it into the sentence.", flush=True)
    # Opening it again shows the same picker with an empty search.
    _, again, frame = launch(desktop, title)
    assert again == pid, "opening again started a second picker"
    check.wait(lambda: (search := shown(frame, check.say("picker-search-label")))
               and search.queryText().getText(0, -1) == "", "the picker reopened with the old search")
    quit_picker(pid)


def recover_missing_library(desktop, title, selection):
    selection.unlink()
    _, pid, frame = launch(desktop, title)
    warning = check.say("picker-native-library-missing", name=selection.stem)
    check.wait(lambda: shown(frame, warning), "the missing saved library was not reported")
    choose_library(desktop, frame, check.click, "picker-native-locate-file", fixture)
    check.wait(lambda: not shown(frame, warning), "the old library warning stayed visible")
    wait_for_search_focus(frame)
    quit_picker(pid)
    print("The picker recovered from the missing saved library.", flush=True)


def desktop_search(desktop, title):
    # The provider and picker must agree on the saved file even on a cold open.
    config = Path(os.environ["IBIS_CONFIG_DIR"]) / "com.ibiscite.ibis.nightly/settings.json"
    config.parent.mkdir(mode=0o700, exist_ok=True)
    result = json.loads(check.output(engine, "search", "--file", fixture, "--json", "--", "vale2024lanterns"))
    library = result["data"]["hits"][0]["item"]["object"]["data"]["id"]["library"]
    config.write_text(json.dumps({"library": {"bibtex": fixture}, "spotlight_libraries": [library]}))
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    name = entry.removesuffix(".desktop")
    path = "/" + name.replace(".", "/") + "/search"

    def call(interface, method, signature, *args):
        return bus.call_sync(name, path, interface, method, GLib.Variant(signature, args), None,
                             Gio.DBusCallFlags.NONE, 15000).unpack()

    gnome = "org.gnome.Shell.SearchProvider2"
    kde = "org.kde.krunner1"
    ids, = call(gnome, "GetInitialResultSet", "(as)", ["vale2024lanterns"])
    assert len(ids) == 1 and not windows_named(title)
    check.output("gapplication", "action", name, "quit")
    check.wait(lambda: not installed_processes(), "search service did not quit", 65)
    call(gnome, "ActivateResult", "(sasu)", ids[0], [], 0)
    _, pid, frame = frame_for_installed_app(desktop, title)
    check.wait(lambda: check.selected(frame, "Lantern gardens and the rhythm of imaginary cities"),
               "cold GNOME activation lost the selection")
    matches, = call(kde, "Match", "(s)", "fen2023clouds")
    call(kde, "Run", "(ss)", matches[0][0], "")
    check.wait(lambda: check.selected(frame, "Clockwork clouds"), "warm KRunner activation lost the selection")
    quit_picker(pid)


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

            if not saved_preferences:
                desktop_search(desktop, title)

            # Allow five seconds beyond the daemon’s 60-second idle timeout.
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
