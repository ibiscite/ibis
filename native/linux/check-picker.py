"""Drive the GTK picker and read its accessible state and clipboard."""
import argparse
from contextlib import closing, contextmanager, nullcontext
import ctypes
import json
import os
from pathlib import Path
import re
import signal
import socket
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time

import pyatspi
from gi.repository import GLib


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from native_check import Try, library, say, say_one, say_variant, until


def plain(name):
    # Interface text isolates names in U+2068 and U+2069.
    return name.replace("\u2068", "").replace("\u2069", "")


def output(*command, **kwargs):
    return subprocess.check_output(command, text=True, timeout=10, **kwargs).rstrip("\n")


def wait(check, description, seconds=10):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if result := check():
                return result
        except (GLib.Error, subprocess.SubprocessError, IndexError):
            pass
        time.sleep(0.05)
    raise AssertionError(description)


def walk(node):
    yield node
    for child in node:
        if child is not None:
            yield from walk(child)


def named(root, name, role=None):
    return next((node for node in walk(root) if plain(node.name) == name and (role is None or node.getRole() == role)), None)


def showing(root, text, unlike=None):
    """A label whose text holds `text` (and not `unlike`), as a format preview sets it in a sentence."""
    return next((node for node in walk(root) if node.getRole() == pyatspi.ROLE_LABEL
                 and text in plain(node.name) and (unlike is None or unlike not in plain(node.name))), None)


def selected(root, title):
    return any(row.getState().contains(pyatspi.STATE_SELECTED) for _, row in result_rows(root, (title,)))


def result_rows(root, titles):
    for row in walk(root):
        if row.getRole() == pyatspi.ROLE_LIST_ITEM:
            for title in titles:
                if plain(row.name) == title or plain(row.name).startswith(f"{title} "):
                    yield title, row


def key(*keys):
    output("xdotool", "key", "--clearmodifiers", "--delay", "0", *keys)


def type_text(text):
    output("xdotool", "type", "--clearmodifiers", "--delay", "0", text)


def clipboard(target=None):
    command = ["xclip", "-selection", "clipboard", "-out"]
    if target:
        command += ["-target", target]
    return subprocess.check_output(command, timeout=10)


def engine_child(app):
    # The kernel lists a child under the thread that started it, and GTK starts some from worker threads.
    def children(task):
        try:
            return (task / "children").read_text().split()
        except FileNotFoundError:  # The thread ended while the list was read.
            return []
    def picker_relay(pid):
        try:
            return Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[1:] == [b"__picker_daemon", b"--app", b""]
        except (FileNotFoundError, ProcessLookupError):
            return False

    return sorted(pid for task in Path(f"/proc/{app.pid}/task").iterdir() for pid in children(task) if picker_relay(pid))


def stop_app(app, environment):
    if daemon := daemon_pid(environment["XDG_RUNTIME_DIR"]):
        os.kill(daemon, signal.SIGTERM)
    if app.poll() is None:
        app.terminate()
        app.wait(timeout=5)


def daemon_pid(runtime):
    for endpoint in (Path(runtime) / "ibis").glob("*.sock"):
        with socket.socket(socket.AF_UNIX) as client:
            try:
                client.connect(str(endpoint))
            except (FileNotFoundError, ConnectionRefusedError):
                continue
            pid, _, _ = struct.unpack("3i", client.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
            return pid
    return None


def recover(binary, app, window, frame, environment, citation, reopen):
    frame = reopen()
    expected = citation("Example2026")
    search = named(frame, say("picker-search-label"))
    wait(lambda: search.queryText().getText(0, -1) == "", "the first copy did not clear Search")
    type_text("Synthetic signals")
    wait(lambda: selected(frame, "Synthetic signals") and named(frame, expected),
         "the picker did not show its first preview")
    # Leaving the picker hides it, as clicking another app does on every system; the draft waits.
    output("xdotool", "windowminimize", "--sync", window)
    runtime = environment["XDG_RUNTIME_DIR"]
    daemon = wait(lambda: daemon_pid(runtime), "the picker did not start a warm daemon")
    os.kill(daemon, signal.SIGTERM)
    # The app's shared relay can start the next one at once and stay, or restart with it.
    wait(lambda: daemon_pid(runtime) != daemon, "the warm daemon did not exit")
    subprocess.run([binary], env=environment, check=True, timeout=5)
    wait(lambda: (pid := daemon_pid(runtime)) and pid != daemon, "summoning did not restart the daemon")
    wait(lambda: len(engine_child(app)) == 1,
         "the picker did not restart with a single relay")
    output("xdotool", "windowactivate", "--sync", window)
    # Shown again, the window has a new accessible frame.
    desktop = pyatspi.Registry.getDesktop(0)
    wait(lambda: (frame := named(desktop, "Ibis", pyatspi.ROLE_FRAME))
         and (entry := named(frame, say("picker-search-label")))
         and entry.getState().contains(pyatspi.STATE_FOCUSED)
         and named(frame, expected), "the reopened picker did not restore Search and its preview")
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"before recovery copy",
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
    key("Return")
    wait(lambda: clipboard() == expected.encode(), "the reopened picker did not copy")
    print(f"Minimize, terminate daemon, summon and Return copied: {expected}")


def isolated_environment(profile, backend="x11"):
    (Path(profile) / ".ibis-test-profile").touch(exist_ok=False)
    environment = dict(
        os.environ,
        IBIS_CONFIG_DIR=profile,
        HOME=profile,
        XDG_CONFIG_HOME=profile,
        XDG_CACHE_HOME=profile,
        XDG_DATA_HOME=profile,
        GDK_BACKEND=backend,
        GSK_RENDERER="cairo",
        LANGUAGE="en",
        # Checks never look anything up online unless asked to.
        IBIS_TEST_PROFILE=os.environ.get("IBIS_TEST_PROFILE", "1"),
    )
    if backend == "x11":
        runtime = Path(profile) / "run"
        runtime.mkdir(mode=0o700)
        # The desktop's own file dialog would read the person's folders and save its size in their settings.
        environment.update(XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin",
                           GDK_DEBUG="no-portals", GSETTINGS_BACKEND="memory")
    return environment


def picker_window(app):
    def visible():
        if (status := app.poll()) is not None:
            raise AssertionError(f"Ibis (pid {app.pid}) exited with status {status} before opening its window")
        return output("xdotool", "search", "--all", "--onlyvisible", "--pid", str(app.pid), "--name", "^Ibis$")

    # Allow a cold GTK launch more time than an interaction with an open window.
    return wait(visible, f"Ibis (pid {app.pid}) did not show its window within 30 seconds", seconds=30).splitlines()[0]


def picture_screen(path):
    # An app tells assistive technology of a change a moment before it draws it.
    time.sleep(0.3)
    output("import", "-window", "root", "-trim", str(path))


# What this run did so far, for the page that puts the systems side by side.
ATTEMPT = Try("linux", "x11", screen=picture_screen)


def exercise(binary, fixture, drive, close_key, restart=False, text_scale=None, chosen=False, step=None):
    """Drive one app process. `chosen` picks the library in the settings: Ibis then searches its own references
    too, while a library named at launch is searched alone."""
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-check-") as profile:
        environment = isolated_environment(profile)
        if text_scale:
            # As the desktop's Large Text does. GTK reads it when it starts.
            output("xprop", "-root", "-f", "RESOURCE_MANAGER", "8s", "-set", "RESOURCE_MANAGER",
                   f"Xft.dpi:\t{96 * text_scale}\n")
        fixture = ROOT / "fixtures" / fixture
        if chosen:
            settings = Path(environment["IBIS_CONFIG_DIR"]) / "com.ibiscite.ibis.nightly/settings.json"
            settings.parent.mkdir(parents=True)
            settings.write_text(json.dumps({"schema_version": 2, "library": {"bibtex": str(fixture)}}))
        with subprocess.Popen([binary] if chosen else [binary, fixture], env=environment) as app:
            try:
                window = picker_window(app)
                output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "Ibis was absent from AT-SPI")
                wait(
                    lambda: (entry := named(frame, say("picker-search-label")))
                    and entry.getState().contains(pyatspi.STATE_FOCUSED),
                    "the search field did not receive initial keyboard focus",
                )
                if text_scale:
                    height = named(frame, say("picker-search-label")).queryComponent().getExtents(pyatspi.WINDOW_COORDS).height
                    assert height > 70, f"the large-text run drew Search {height} pixels tall, and it is 49 without"
                relays = wait(lambda: len(found := engine_child(app)) == 1 and found,
                              "the app did not start one adjacent picker relay")
                subprocess.run([binary], env=environment, check=True, timeout=5)
                windows = output("xdotool", "search", "--onlyvisible", "--name", "^Ibis$").splitlines()
                assert windows == [window], "a second launch opened another Ibis window"
                assert engine_child(app) == relays, "a second launch started another picker engine"

                def citation(citekey, *format_args):
                    return output(binary.with_name("ibis"), "cite", citekey, "--file", str(fixture),
                                  *(format_args or ("--style", "apa")), env=environment)

                def reopen():
                    subprocess.run([binary], env=environment, check=True, timeout=5)
                    output("xdotool", "windowactivate", "--sync", window)
                    def focused_frame():
                        for candidate in walk(desktop):
                            if plain(candidate.name) == "Ibis" and candidate.getRole() == pyatspi.ROLE_FRAME:
                                entry = named(candidate, say("picker-search-label"))
                                if entry and entry.getState().contains(pyatspi.STATE_FOCUSED):
                                    return candidate
                        return None
                    return wait(focused_frame, "reopening did not focus Search")

                with ATTEMPT.step(step) if step else nullcontext():
                    drive(frame, citation, reopen, app)
                if restart:
                    recover(binary, app, window, frame, environment, citation, reopen)
                    external_paste_setting(desktop, binary, environment)
                reopen()
                relays = wait(lambda: len(found := engine_child(app)) == 1 and found,
                              "the reopened picker did not have one relay")
                if close_key == "app.quit":
                    output("gapplication", "action", output(binary, "--application-id"), "quit", env=environment)
                else:
                    key(close_key)
                assert app.wait(timeout=5) == 0
                wait(lambda: not any(Path(f"/proc/{relay}").exists() for relay in relays),
                     "quitting left a picker relay running", seconds=5)
                if restart:
                    assert daemon_pid(environment["XDG_RUNTIME_DIR"]), "closing the window stopped the warm engine"
            finally:
                if text_scale:
                    output("xprop", "-root", "-remove", "RESOURCE_MANAGER")
                stop_app(app, environment)


def preview_attachment(frame, _citation, _reopen, _app):
    type_text("tidal")
    wait(lambda: selected(frame, "The Tidal Notebook"), "the notebook was not selected")
    # By its key code: by name, xdotool holds Alt for a function key on this display.
    key("75")  # F9
    click(frame, say("preview-open"))
    desktop = pyatspi.Registry.getDesktop(0)
    wait(lambda: named(desktop, say("preview-page-text")),
         "Preview did not read the attachment from the launch library")
    # The key that opens the Reader does nothing in it. Shift+Return adds the page to the citation.
    page = "(Lee, 2026, p. 41)"
    chosen = lambda: named(frame, page, pyatspi.ROLE_PUSH_BUTTON)
    search = lambda: named(frame, say("picker-search-label"))
    key("ctrl+Return")
    time.sleep(1)
    assert not chosen(), "the key that opens the Reader cited in it"
    key("shift+Return")
    wait(chosen, "Shift+Return in the Reader did not add the page")
    wait(lambda: search().getState().contains(pyatspi.STATE_FOCUSED) and search().queryText().getText(0, -1) == "",
         "adding in the Reader did not go back to an empty Search")
    # Return cites the page for good: the Reader closes and the picker delivers.
    type_text("tidal")
    wait(lambda: selected(frame, "The Tidal Notebook"), "the notebook was not selected again")
    click(frame, say("preview-open"))
    wait(lambda: named(desktop, say("preview-page-text")), "the Reader did not come back")
    time.sleep(1)
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"before the page",
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
    key("Return")
    wait(lambda: clipboard() != b"before the page", "Return in the Reader did not deliver the citation")
    wait(lambda: not named(desktop, say("preview-page-text")), "Return in the Reader left it open")


def single_result(frame, citation, _reopen, _app):
    expected = citation("Example2026")
    search_label = say("picker-search-label")

    def focused(label):
        return any(plain(node.name) == label and node.getState().contains(pyatspi.STATE_FOCUSED)
                   for node in walk(frame))

    wait(lambda: named(frame, "Format, APA") and focused(search_label), "the picker footer was absent")
    library = say("picker-choose-library-menu")
    wait(lambda: named(frame, library, pyatspi.ROLE_PUSH_BUTTON), "empty Search did not offer Choose Library")
    check = say("home-check-document")
    key("Tab")
    wait(lambda: focused(check), "Tab from blank Search did not focus Check Document")
    key("shift+Tab")
    wait(lambda: focused(search_label), "Shift+Tab from Check Document did not return to Search")
    key("Tab")
    wait(lambda: focused(check), "Check Document did not regain focus")
    key("Return")
    dialog = wait(lambda: output("xdotool", "search", "--onlyvisible", "--name", f"^{check}$"),
                  "Check Document without a known file did not open the chooser")
    output("xdotool", "windowactivate", "--sync", dialog)
    key("Escape")
    wait(lambda: focused(check), "dismissing the chooser did not restore Check Document")
    key("Tab")
    wait(lambda: focused("Format, APA"), "Tab from Check Document did not focus Format")
    key("Escape")
    wait(lambda: focused(search_label), "Escape did not return from Format to Search")
    key("shift+Tab")
    wait(lambda: focused(say("picker-commands")), "Shift+Tab from blank Search did not focus Commands")
    key("Escape")
    wait(lambda: focused(search_label), "Escape did not return from Commands to Search")
    type_text("Synthetic signals")
    wait(lambda: selected(frame, "Synthetic signals"), "Synthetic signals was not selected")
    assert not named(frame, library, pyatspi.ROLE_PUSH_BUTTON), "typing left the library tool in Search"
    assert not named(frame, check, pyatspi.ROLE_PUSH_BUTTON), "typing left Check Document in Search"
    _, row = next(result_rows(frame, ("Synthetic signals",)))
    assert not any(node.getRole() == pyatspi.ROLE_LABEL for node in walk(row)), \
        "the list item repeats its name in child labels"
    wait(lambda: named(row, say("picker-add-named", name="Synthetic signals"), pyatspi.ROLE_PUSH_BUTTON)
         and named(row, say("picker-peek-named", name="Synthetic signals"), pyatspi.ROLE_PUSH_BUTTON),
         "the selected row did not expose Add and Peek")
    wait(lambda: named(frame, expected), "the engine citation preview was not visible")
    # The first results arrive after typing; they must not select the query, or the next key replaces it.
    search = named(frame, say("picker-search-label"))
    assert search.queryText().getNSelections() == 0, "the first results selected what was typed"
    key("shift+Tab")
    wait(lambda: focused("Copy Citation"), "Shift+Tab did not reach the delivery button")
    key("Escape")
    wait(lambda: focused(search_label), "Escape did not return from delivery to Search")
    assert search.queryText().getText(0, -1) == "Synthetic signals", "footer navigation changed Search"
    assert search.queryText().getNSelections() == 0, "returning from the footer selected the query"

    key("ctrl+a")
    type_text("signals zzqxv")
    wait(lambda: any(result_rows(frame, ("Synthetic signals",)))
         and selected(frame, say("picker-look-for", query="signals zzqxv"))
         and named(frame, say("picker-look-online"), pyatspi.ROLE_PUSH_BUTTON)
         and showing(frame, say("picker-look-sends", query="signals zzqxv", to="OpenAlex")),
         "the online row, button and disclosure did not agree")
    key("Up")
    wait(lambda: selected(frame, "Synthetic signals") and named(frame, expected),
         "moving to a near paper did not restore the citation")
    key("ctrl+a")
    type_text("zz-no-such-reference")
    key("Return")
    wait(lambda: showing(frame, "zz-no-such-reference"), "the lookup or its consent was not visible")
    assert clipboard() == b"clipboard sentinel", "Return copied the preceding query's citation"

    key("ctrl+a")
    type_text("Synthetic signals")
    copy = wait(
        lambda: (button := named(frame, "Copy Citation", pyatspi.ROLE_PUSH_BUTTON))
        and button.getState().contains(pyatspi.STATE_SENSITIVE)
        and button,
        "Copy Citation did not become available",
    )
    click(frame, say("picker-peek-named", name="Synthetic signals"))
    wait(lambda: named(frame, say("picker-peek-entry")), "Peek did not render inside the picker")
    assert focused(search_label), "Peek took focus from Search"
    assert copy.getState().contains(pyatspi.STATE_SENSITIVE), "Peek disabled Copy Citation"
    assert copy.queryAction().doAction(0)
    wait(lambda: clipboard() == expected.encode(), "the Copy Citation button did not copy with Peek open")
    print(f"Copy button and preview matched the engine: {expected}")


def row_menu_copy(frame, _citation, _reopen, _app):
    """A secondary click can change the highlight. Use that first menu, before reopening it."""
    keys = {
        "Lantern gardens and the rhythm of imaginary cities": "vale2024lanterns",
        "Maps of islands that drift": "reed2025maps",
    }
    type_text("Vale")
    wait(lambda: len(list(result_rows(frame, keys))) == 2, "both Vale references did not appear")
    first = wait(lambda: next((name for name in keys if selected(frame, name)), None), "no Vale result selected")
    other, = keys.keys() - {first}
    search = named(frame, say("picker-search-label"))
    window = output("xdotool", "getactivewindow")

    def menu(title):
        row = next(row for name, row in result_rows(frame, keys) if name == title)
        box = row.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
        output("xdotool", "mousemove", "--window", window, str(box.x + box.width // 2), str(box.y + box.height // 2),
               "click", "3")
        wait(lambda: selected(frame, title) and named(frame, say("key-add-to-citation"), pyatspi.ROLE_MENU_ITEM),
             f"the menu did not open on {title}")

    def copy(title, command):
        menu(title)
        click(frame, say("picker-native-copy"))
        click(frame, say(command), item=True)
        wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED), "the menu did not return to Search")

    copy(other, "picker-row-copy-ai-question")
    question = wait(lambda: text if other in (text := clipboard().decode()) and '?' in text else None,
                    "the first menu did not copy the question for the clicked reference")
    assert keys[first] not in question
    record, = (json.loads(line) for line in question.splitlines() if line.startswith("{"))
    assert record["title"] == other and record["citekey"] == keys[other]
    assert selected(frame, other)
    copy(first, "picker-native-copy-key")
    wait(lambda: clipboard() == keys[first].encode(), "the first menu copied the wrong citation key")
    menu(other)
    key("Escape")
    wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED), "Escape did not cancel the menu")
    assert clipboard() == keys[first].encode() and selected(frame, other)
    copy(other, "picker-native-copy-key")
    wait(lambda: clipboard() == keys[other].encode(), "copying from the selected row failed")


MENU_TITLES = {f"Synthetic signals {n:02}": f"Example{n:02}" for n in range(12)}


def row_menu_keys(frame, _citation, _reopen, process):
    # At twice the normal text size, the list must scroll without moving the footer.
    def placement():
        commands = named(frame, say("picker-commands"), pyatspi.ROLE_PUSH_BUTTON)
        if commands:
            window = frame.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
            button = commands.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
            if button.height > 0:
                return window.width, window.height, button.y

    empty = wait(placement, "the empty picker did not show Commands")
    type_text("Example03")

    def single_selected():
        rows = list(result_rows(frame, MENU_TITLES))
        return (len(rows) == 1 and rows[0][0] == "Synthetic signals 03"
                and rows[0][1].getState().contains(pyatspi.STATE_SELECTED))

    wait(single_selected, "the single result did not load")
    assert placement() == empty, "one result moved the window or footer"
    key("ctrl+a")
    type_text("Synthetic signals")

    def ordered_titles():
        # An AT-SPI walk can start with the old single row and finish
        # with eleven new ones. Require every title exactly once.
        titles = [title for title, _ in result_rows(frame, MENU_TITLES)]
        if len(titles) == len(MENU_TITLES) and set(titles) == MENU_TITLES.keys():
            return titles

    titles = wait(ordered_titles, "the long results list did not load")
    wait(lambda: selected(frame, titles[0]), "the first result was not selected")
    key(*(["Down"] * (len(titles) - 1)))
    wait(lambda: selected(frame, titles[-1]), "the last row did not become selected")
    assert placement() == empty, "scrolling a long list moved the window or footer"
    # The Menu key opens the highlighted row's menu with the keyboard in it, as GNOME menus do.
    expected_key = MENU_TITLES[titles[-1]].encode()
    app = frame.getApplication()
    search = named(frame, say("picker-search-label"))

    def focused_item():
        return next((plain(node.name) for node in walk(app) if node.getRole() in (pyatspi.ROLE_MENU, pyatspi.ROLE_MENU_ITEM)
                     and node.getState().contains(pyatspi.STATE_FOCUSED)), None)

    def geometry(*command):
        return dict(line.split("=") for line in output("xdotool", *command).splitlines())

    def first_item_area():
        # GTK reports no desktop coordinates for popovers. Find the mapped X11 menu.
        windows = output("xdotool", "search", "--onlyvisible", "--pid", str(process.pid)).split()
        menu = next((w for w in windows if output("xprop", "-id", w, "_NET_WM_WINDOW_TYPE").endswith("_MENU")), None)
        first = named(app, say("key-add-to-citation"), pyatspi.ROLE_MENU_ITEM)
        if menu and first:
            bounds = geometry("getwindowgeometry", "--shell", menu)
            box = first.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
            # The menu can map before GTK allocates its items. The item is
            # centred horizontally and its AT-SPI origin is window-relative.
            width, height = int(bounds["WIDTH"]), int(bounds["HEIGHT"])
            if 0 < box.width <= width and 0 < box.height <= height:
                return int(bounds["X"]) + (width - box.width) // 2, int(bounds["Y"]), box.width, box.height

    # Keep the pointer outside for the single-step checks.
    output("xdotool", "mousemove", "10", "10")
    # Xwayland maps function keys on multiple levels. xdotool can silently add
    # Alt by name, so use the X11 evdev keycodes (KEY_F9 and KEY_F10 plus 8).
    f9, f10 = 67 + 8, 68 + 8
    # Release F10 in the popover, then open it again with the very same key.
    for _ in range(2):
        output("xdotool", "keydown", f"shift+{f10}")
        try:
            wait(lambda: focused_item() == say("key-add-to-citation"), "Shift+F10 did not focus Add to Citation")
        finally:
            output("xdotool", "keyup", f"shift+{f10}")
        key("Escape")
        wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED), "Escape did not return to Search")

    def copy_key(stationary=None):
        # The first copy can already be on the clipboard when we try the second.
        subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"before row copy", check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
        wait(lambda: clipboard() == b"before row copy", "the clipboard marker was not set")
        key("Menu")
        current = wait(focused_item, "Menu did not focus a named action")
        over_menu = stationary is not None
        if over_menu:
            # Test a stationary pointer over the reopened menu. Rounding or
            # scrolling can change the centre without moving the pointer.
            def reopened():
                area = first_item_area()
                if area:
                    x, y, width, height = area
                    px, py = stationary
                    return x <= px < x + width and y <= py < y + height

            wait(reopened, f"the row menu did not reopen under {stationary}")
            pointer = geometry("getmouselocation", "--shell")
            assert (int(pointer["X"]), int(pointer["Y"])) == stationary, "the pointer moved during reopen"
        else:
            x, y, width, height = wait(first_item_area, "the row menu did not map")
            stationary = x + width // 2, y + height // 2
        for destination in ("picker-native-copy", "picker-native-copy-key"):
            visited = set()
            for _ in range(10):
                if current == say(destination):
                    break
                visited.add(current)
                key("Down")
                if over_menu:
                    # GTK can keep focus on the item under the pointer for the first presses.
                    until(lambda: (name := focused_item()) and name != current, seconds=0.5)
                    current = wait(focused_item, "Down left the row menu")
                else:
                    current = wait(lambda: (name := focused_item()) and name not in visited and name,
                                   "Down did not focus another named row action")
            assert current == say(destination), f"Down did not reach {say(destination)} from {current}"
            if destination == "picker-native-copy":
                key("Right")
                # A GNOME submenu opens on its title row, which leads back.
                wait(lambda: any(node.getRole() == pyatspi.ROLE_MENU_ITEM and plain(node.name) == say("picker-native-copy-key")
                                 and node.getState().contains(pyatspi.STATE_SHOWING) for node in walk(app)),
                     "Right did not open the Copy submenu")
        key("Return")
        wait(lambda: clipboard() == expected_key, "Return did not copy the bottom row's citation key")
        wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED), "the row action did not return to Search")
        return stationary

    position = copy_key()
    output("xdotool", "mousemove", *map(str, position))
    copy_key(position)
    print("The row menu copied the key and returned focus to Search with the pointer outside and over the menu.")
    key("shift+Return")
    search = named(frame, say("picker-search-label"))
    wait(lambda: search.queryText().getText(0, -1) == "", "Shift+Enter did not add the work to the shelf")
    key(str(f9))
    wait(lambda: named(frame, say("picker-peek-entry")), "Peek did not follow the added work")
    click(frame, say("picker-commands"))
    wait(lambda: named(frame, say("palette-search-actions")), "Commands did not open")
    type_text(say("picker-row-menu"))
    wait(lambda: selected(frame, say("picker-row-menu")) and named(frame, say("picker-peek-entry")),
         "Peek lost the shelf target in Commands")
    key("Return")
    wait(lambda: any(node.getRole() == pyatspi.ROLE_MENU_ITEM and node.getState().contains(pyatspi.STATE_FOCUSED)
                     for node in walk(app)), "Reference Actions did not open the shelf menu")
    key("Escape")
    print("The row menu copied a citation key, and Peek and Reference Actions followed the shelf.")


def delayed_adds(frame, _citation, _reopen, app):
    # Down points at a row nobody has seen, so that one is named. The other has one clear match.
    first = "Lantern gardens and the rhythm of imaginary cities"
    second = "Maps of islands that drift"
    search = named(frame, say("picker-search-label"))
    type_text("Vale")
    wait(lambda: selected(frame, first) or selected(frame, second), "the Vale results did not open")
    key("ctrl+a", "BackSpace")
    wait(lambda: not selected(frame, first) and not selected(frame, second), "Search did not reset")
    # Hold only the picker relay so neither Add has a reply while typing.
    relay, = wait(lambda: len(found := engine_child(app)) == 1 and found,
                  "expected one picker relay to pause")
    os.kill(int(relay), signal.SIGSTOP)
    try:
        type_text("Vale")
        key("Down", "shift+Return")
        type_text("Clockwork clouds")
        wait(lambda: search.queryText().getText(0, -1) == "Clockwork clouds",
             "typing before the first Add reply did not replace the query", seconds=1)
        key("shift+Return")
    finally:
        os.kill(int(relay), signal.SIGCONT)
    wait(lambda: search.queryText().getText(0, -1) == "" and any(
        node.getRole() == pyatspi.ROLE_PUSH_BUTTON and "2023" in plain(node.name) for node in walk(frame)),
        "delayed replies lost the second addition")
    wait(lambda: showing(frame, say("picker-not-added", words="Vale")), "the first press vanished without a word")


def move_then_copy(frame, citation, _reopen, _app):
    type_text("Vale")
    first = "Lantern gardens and the rhythm of imaginary cities"
    second = "Maps of islands that drift"
    def ranked():
        titles = [title for title, _ in result_rows(frame, (first, second))]
        return titles if first in titles and second in titles else None

    rank = wait(ranked, "both Vale results were not shown")
    assert len(rank) == 2, "both Vale results were not listed once each"
    wait(lambda: selected(frame, rank[0]), "the first ranked result was not selected")
    expected = citation("reed2025maps" if rank[1] == second else "vale2024lanterns")
    key("Down", "Return")
    wait(lambda: clipboard() == expected.encode(), "Down then Return did not copy the next result")
    print(f"Down then Return copied the next result: {expected}")


def open_format_control(control):
    # Shift+Tab reaches footer controls without Tab adding the typed result.
    for _ in range(60):
        if any(node.getState().contains(pyatspi.STATE_FOCUSED) for node in walk(control)):
            key("space")
            return
        key("shift+Tab")
        time.sleep(0.05)
    raise AssertionError(f"Tab did not reach {plain(control.name)}")


def format_choice(frame, name):
    return next((node for node in walk(frame)
                 if plain(node.name) == name and node.getRole() == pyatspi.ROLE_LIST_ITEM), None)


def focus_format_search(frame):
    label = say("palette-search-formats")
    entry = wait(lambda: named(frame, label), "the format search field is absent")
    for _ in range(60):
        if any(node.getState().contains(pyatspi.STATE_FOCUSED) for node in walk(entry)):
            return entry
        key("shift+Tab")
        time.sleep(0.05)
    raise AssertionError("the format search field did not take focus")


def select_maps(frame):
    title = "Maps of islands that drift"
    alternatives = (title, "Lantern gardens and the rhythm of imaginary cities")
    def ranked_selection():
        order = [label for label, _ in result_rows(frame, alternatives)]
        return order if len(order) == 2 and any(selected(frame, label) for label in order) else None

    order = wait(ranked_selection, "the Vale results were not shown")
    if not selected(frame, title):
        key("Down" if order[-1] == title else "Up")
    wait(lambda: selected(frame, title), "keyboard did not select Maps")


def format_once(frame, citation, reopen, search_label, key_formats, unbracketed):
    title = "Maps of islands that drift"
    apa = citation("reed2025maps")
    pandoc = citation("reed2025maps", "--format", "pandoc")
    search = named(frame, search_label)
    focused = lambda: search.getState().contains(pyatspi.STATE_FOCUSED)

    type_text("vale")
    select_maps(frame)
    wait(lambda: selected(frame, title) and named(frame, apa), "Maps was not selected with its APA preview")
    format_button = wait(lambda: named(frame, "Format, APA"), "the native format button is absent")
    open_format_control(format_button)
    wait(lambda: named(frame, key_formats) and named(frame, unbracketed), "format menu labels are missing")
    entry = focus_format_search(frame)
    assert entry == search, "Format added a second search entry"
    wait(lambda: (current := format_choice(frame, "APA"))
         and plain(current.description) == say("picker-format-current")
         and current.getState().contains(pyatspi.STATE_SELECTED) and showing(frame, apa),
         "the chooser did not identify and preview the current format")
    type_text("pandoc")
    wait(lambda: (choice := format_choice(frame, "Pandoc")) and choice.getState().contains(pyatspi.STATE_SELECTED), "format search did not find Pandoc")
    wait(lambda: showing(frame, pandoc), "the first Pandoc choice had no preview")
    key("Down")
    wait(lambda: focused() and showing(frame, "@reed2025maps", unlike=pandoc),
         "Down did not preview unbracketed Pandoc with focus in Search")
    key("BackSpace")
    wait(lambda: focused() and showing(frame, "@reed2025maps", unlike=pandoc),
         "broadening the filter did not retain the highlighted unbracketed Pandoc")
    key("Up")
    wait(lambda: focused() and showing(frame, pandoc), "Up did not return to Pandoc with focus in Search")
    key("ctrl+a")
    type_text("zzqxvnoformat")
    wait(lambda: named(frame, say("palette-no-formats"))
         and named(frame, say("picker-native-format-preview-unavailable")),
         "a zero-match format filter left the old preview in place")
    assert not showing(frame, "@reed2025maps")
    key("Escape")
    wait(focused, "Escape did not return focus to Search")
    assert selected(frame, title) and named(frame, apa), "Escape changed the citation"

    open_format_control(format_button)
    focus_format_search(frame)
    type_text("pandoc")
    wait(lambda: showing(frame, pandoc), "Pandoc is absent from the engine's format menu")
    key("Return")
    wait(lambda: named(frame, "Format, Pandoc") and named(frame, pandoc) and focused(),
         "the picker did not confirm the Pandoc preview and return focus to Search")
    assert selected(frame, title), "the format choice changed the reference"
    ATTEMPT.look()
    key("Return")
    wait(lambda: clipboard() == pandoc.encode(), "Return did not copy exact Pandoc bytes")
    # A copy puts the picker away, as on the Mac; the next summon starts empty.
    wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "a copy left the picker open")
    frame = reopen()
    search = named(frame, say("picker-search-label"))
    wait(lambda: search.queryText().getText(0, -1) == "", "delivery did not clear Search")
    type_text("maps of islands")
    wait(lambda: selected(frame, title) and named(frame, "Format, APA") and named(frame, apa),
         "the next citation did not return to APA")
    # Escape clears a query before it hides the picker. The app stays warm for the next summon.
    key("Escape")
    wait(lambda: search.queryText().characterCount == 0 and search.getState().contains(pyatspi.STATE_FOCUSED),
         "Escape did not clear the query and keep Search focused")
    key("Escape")
    wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "Escape did not hide the empty picker")
    print(f"Format focus updated the preview. Escape restored Search, {apa} became {pandoc}, and exact copy returned to APA.")


def bundled_format(frame, _citation, reopen, query, format_query):
    title = "Shorelines in motion: sediment, memory and the invented coast"
    edition = "Chicago Manual of Style 17th edition (author-date)"
    expected = "(Okafor and Lin 2019)"
    search = named(frame, say("picker-search-label"))

    type_text(query)
    wait(lambda: selected(frame, title) and named(frame, "(Okafor & Lin, 2019)"), "the shore citation was absent")
    button = wait(lambda: named(frame, "Format, APA"), "the format button is absent")
    open_format_control(button)
    focus_format_search(frame)
    type_text(format_query)
    wait(lambda: format_choice(frame, edition) and named(frame, say("picker-formats-more"), pyatspi.ROLE_HEADING),
         "the bundled Chicago edition was absent from More")
    key("ctrl+a")
    type_text("chicago 17th author-date")
    wait(lambda: format_choice(frame, edition) and not format_choice(frame, "Chicago (author-date)"),
         "the engine's multi-term search did not narrow the Chicago choices")
    # The English edition is the first match. Down moves to the next edition, Up returns to it.
    key("Down", "Up")
    wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED) and showing(frame, expected) and any(
         node.getRole() == pyatspi.ROLE_LABEL and plain(node.name).startswith("Okafor")
         and title.casefold() in plain(node.name).casefold() for node in walk(frame)),
         "Arrow keys did not preview the bundled edition while Search kept focus")
    ATTEMPT.look()
    key("Return")
    wait(lambda: named(frame, f"Format, {edition}") and named(frame, expected)
         and search.getState().contains(pyatspi.STATE_FOCUSED), "Return did not apply the bundled edition once")
    assert selected(frame, title) and search.queryText().getText(0, len(query)) == query
    key("Return")
    wait(lambda: clipboard() == expected.encode(), "the bundled edition did not copy the expected citation")
    wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "copying left the picker open")
    frame = reopen()
    search = named(frame, say("picker-search-label"))
    wait(lambda: search.queryText().characterCount == 0, "copying did not clear Search")
    type_text(query)
    wait(lambda: named(frame, "Format, APA") and named(frame, "(Okafor & Lin, 2019)"),
         "the next citation did not return to APA")
    print(f"{edition} appeared under More, previewed and copied {expected}, and the next citation returned to APA.")


def tab_to(node, label, window=None):
    """Moves keyboard focus to `node` with Tab, as a keyboard user would: GTK gives
    list and switch rows no accessible action, and window coordinates differ by display."""
    window = window or say("onboarding-title")
    found = output("xdotool", "search", "--onlyvisible", "--name", f"^{window}$").split()
    if found:
        subprocess.run(["xdotool", "windowfocus", "--sync", found[0]], check=False,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
    tab_until(node, label)


def press(root, id):
    """Tabs to a row in Welcome and presses it."""
    label = say(id)
    tab_to(wait(lambda: next((node for node in walk(root) if plain(node.name) == label
                              and node.getState().contains(pyatspi.STATE_FOCUSABLE)), None),
                f"{label} was absent"), label)
    key("space")


def tab_until(node, label):
    for _ in range(60):
        if node.getState().contains(pyatspi.STATE_FOCUSED):
            return
        key("Tab")
        time.sleep(0.05)
    raise AssertionError(f"Tab never reached {label}")


def click(root, label, *, item=False):
    """`item` is one in an open menu. Another button in the window can have the same name."""
    items = (pyatspi.ROLE_MENU_ITEM, pyatspi.ROLE_CHECK_MENU_ITEM, pyatspi.ROLE_RADIO_MENU_ITEM)

    def action():
        for node in walk(root):
            if (plain(node.name) == label and (not item or node.getRole() in items)
                    and node.getState().contains(pyatspi.STATE_SHOWING)
                    and node.getState().contains(pyatspi.STATE_SENSITIVE)):
                try:
                    actions = node.queryAction()
                    for index in range(actions.nActions):
                        if actions.getName(index) in ("click", "activate", "toggle", "expand", "select"):
                            return actions, index
                except NotImplementedError:
                    pass
        return None

    actions, index = wait(action, f"{label} did not become available")
    assert actions.doAction(index), f"{label} could not be activated"


def take_way(root, label):
    """Presses one of the ways to a library. It is a list row, which GTK gives no accessible action."""
    row = wait(lambda: next((node for node in walk(root) if plain(node.name) == label
                             and node.getRole() == pyatspi.ROLE_LIST_ITEM
                             and node.getState().contains(pyatspi.STATE_SHOWING)), None), f"{label} was not offered")
    tab_until(row, label)
    key("Return")


def citing_settings(desktop, app_id, environment):
    return settings_page(desktop, app_id, environment, "settings-citing")


def settings_page(desktop, app_id, environment, page):
    output("gapplication", "action", app_id, "settings", env=environment)
    settings = wait(lambda: named(desktop, say("shortcuts-command-settings"), pyatspi.ROLE_FRAME),
                    "Settings did not open")
    sidebar = wait(lambda: named(settings, say("shortcuts-command-settings"), pyatspi.ROLE_LIST),
                   "the Settings sidebar was missing")
    rows = [index for index in range(sidebar.childCount)
            if plain(sidebar.getChildAtIndex(index).name) == say(page)]
    assert rows and sidebar.querySelection().selectChild(rows[0]), f"{say(page)} could not be selected"
    return settings


def external_paste_setting(desktop, binary, environment):
    settings = citing_settings(desktop, output(binary, "--application-id"), environment)
    label = say("general-paste-label")
    switch = wait(lambda: next((node for node in walk(settings)
                               if plain(node.name) == label
                               and node.getRoleName() in ("switch", "toggle button")), None),
                  "the Paste switch was missing")
    for value in (True, False):
        output(binary.with_name("ibis"), "settings", "set", "paste", str(value).lower(), env=environment)
        wait(lambda: switch.getState().contains(pyatspi.STATE_CHECKED) == value,
             "an external settings change did not reach the open Paste switch")
    key("Escape")


def enable_paste(desktop, app_id, environment):
    settings = citing_settings(desktop, app_id, environment)
    click(settings, say("general-paste-label"))
    wait(lambda: any('"paste": true' in config.read_text()
                     for config in Path(environment["IBIS_CONFIG_DIR"]).rglob("settings.json")),
         "the Paste setting was not saved")
    return settings


def verify_citations(frame, _citation, _reopen, _app):
    original = "Café [@vale2024lanterns].\nFen, O. (2020). Clockwork clouds."

    def put(text):
        subprocess.run(["xclip", "-selection", "clipboard", "-target", "UTF8_STRING", "-in"], input=text.encode(),
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)

    def run_check(action):
        key("ctrl+k")
        type_text(action.lower())
        wait(lambda: selected(frame, action), f"{action} was not selected in Commands")
        key("Return")

    desktop = pyatspi.Registry.getDesktop(0)
    selection = "[@vale2024lanterns]"
    put(selection)
    run_check(say("verify-copied-citation"))
    found = say("verify-in-library")

    def local_finding():
        return any(found in plain(node.name or "") or found in plain(node.description or "") for node in walk(desktop))

    wait(local_finding, "the copied citation had no library finding")
    assert not named(desktop, say("verify-copy-original")), "a read-only check offered to replace the clipboard"
    key("Escape")
    wait(lambda: not local_finding(), "the local citation check did not close")
    assert clipboard("UTF8_STRING") == selection.encode(), "checking the selection changed the clipboard"

    put(original)
    run_check(say("verify-command"))
    wait(lambda: named(desktop, say("verify-copy-original")), "the clipboard review did not open")
    assert frame.getState().contains(pyatspi.STATE_SHOWING), "opening Check Citations hid the picker"
    put("Clipboard changed during review")
    click(desktop, say("verify-copy-original"))
    wait(lambda: clipboard("UTF8_STRING") == original.encode(), "Copy Original lost the snapshot")
    click(desktop, say("verify-fix"))
    corrected = say("verify-copy-corrected", count="1")
    wait(lambda: named(desktop, corrected), "Fix did not update the correction count")
    assert clipboard("UTF8_STRING") == original.encode(), "Fix wrote to the clipboard before Copy"
    click(desktop, corrected)
    wait(lambda: clipboard("UTF8_STRING") == original.replace("2020", "2023").encode(),
         "Copy Corrected changed more than the year")
    key("Escape")
    print("Check Citations kept its clipboard snapshot and copied the selected correction.")


def commands_in_search(frame, _citation, _reopen, _app):
    title = "Maps of islands that drift"
    query = lambda: named(frame, say("picker-search-label")).queryText().getText(0, -1)
    draft = lambda: any("Reed" in plain(node.name) and node.getRole() == pyatspi.ROLE_PUSH_BUTTON for node in walk(frame))
    type_text("maps of islands")
    wait(lambda: selected(frame, title), "Maps was not selected")
    key("shift+Return")
    wait(lambda: query() == "" and draft(), "Shift+Enter did not add the reference")
    # No reference fits this word, so the command is selected and Return runs it.
    type_text("undo")
    wait(lambda: selected(frame, say("picker-undo")), "Search did not answer with Undo")
    key("Return")
    wait(lambda: query() == "" and not draft(), "Return did not run Undo")
    print("Search answered with a command and Return ran it.")


def bibliography_delivery(frame, citation, reopen, _app):
    title = "A Gazetteer of Invented Harbours"
    action = say("picker-deliver-entry")
    expected = citation("muller2019", "--style", "apa", "--bibliography")
    sentinel = b"before bibliography"
    for source in ("Commands button", "Commands key"):
        subprocess.run(["xclip", "-selection", "clipboard", "-target", "UTF8_STRING", "-in"], input=sentinel,
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
        type_text("harbour")
        preview = wait(lambda: selected(frame, title) and named(frame, "(Müller & Nuñez, 2019)"),
                       "the APA citation did not appear").name
        if source == "Commands button":
            click(frame, say("picker-commands"))
            wait(lambda: named(frame, say("palette-search-actions")), "Commands did not open its search")
            type_text(action)
        else:
            key("ctrl+k")
            type_text(action.lower())
        wait(lambda: selected(frame, action), "the bibliography command was not selected")
        ATTEMPT.look()
        key("Return")
        try:
            copied = wait(lambda: (data := clipboard("UTF8_STRING")) != sentinel and data,
                          f"the {source} did not replace the clipboard")
            assert copied.rstrip(b"\r\n") == expected.encode(), f"the {source} copied different text"
        except AssertionError as error:
            observed = {}
            for target in ("TARGETS", "UTF8_STRING"):
                try:
                    observed[target] = clipboard(target)
                except subprocess.CalledProcessError:
                    observed[target] = None
            raise AssertionError(f"{error}. Citation preview {preview!r}, expected entry {expected!r}, "
                                 f"clipboard {observed!r}") from error
        for target in ("text/html", "text/rtf"):
            assert title.encode() in clipboard(target), f"the {source} did not copy the entry as {target}"
        wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "copying the bibliography left the picker open")
        frame = reopen()
        wait(lambda: (search := named(frame, say("picker-search-label")))
             and search.getState().contains(pyatspi.STATE_FOCUSED) and search.queryText().getText(0, -1) == "",
             "the next summon did not start with an empty, focused Search")
        print(f"Verified the {source} copied the bibliography in plain text, HTML and RTF.")


def repeated_page(frame, _citation, _reopen, _app):
    search = named(frame, say("picker-search-label"))
    title = "Lantern gardens and the rhythm of imaginary cities"
    type_text("lantern 12")
    wait(lambda: selected(frame, title), "Lantern was not selected")
    key("shift+Return")

    def shelf():
        return next((node for node in walk(frame) if node.getRole() == pyatspi.ROLE_PUSH_BUTTON
                     and "Vale" in plain(node.name) and "12" in plain(node.name)), None)

    def locator():
        return next((node for node in walk(frame) if plain(node.name) == say("locator-page")
                     and node.getState().contains(pyatspi.STATE_FOCUSED)), None)

    wait(lambda: search.queryText().getText(0, -1) == "" and shelf(), "Lantern was not added")
    key("ctrl+l")
    wait(locator, "the shortcut did not open the original")
    click(frame, say("picker-native-repeat-reference"))
    wait(lambda: not locator() and shelf(), "Repeat did not close the editor")
    # Return edits the second occurrence in place. Escape must discard its draft and leave the list open.
    assert shelf().queryAction().doAction(0)
    wait(lambda: selected(frame, title), "the shelf did not open")
    key("Down", "Return")
    field = wait(locator, "Return did not edit the repeated reference")
    assert field.queryText().getText(0, -1) == ""
    type_text("93")
    key("Escape")
    wait(lambda: not locator() and selected(frame, title), "Escape did not return to the repeated reference")
    key("Return")
    field = wait(locator, "Return did not reopen the repeated reference")
    assert field.queryText().getText(0, -1) == "", "Escape kept the cancelled page"
    type_text("35")
    key("alt+Return")
    wait(lambda: shelf() and "35" in plain(shelf().name), "the draft changed the original occurrence")
    for route, expected, value in [("ctrl+l", "35", "47"), ("Menu", "47", "51"), ("ctrl+k", "51", "63"),
                                   ("Russian ctrl+k", "63", "71")]:
        if route != "ctrl+l":
            assert shelf().queryAction().doAction(0)
            wait(lambda: selected(frame, title), "the shelf did not open")
            key("Down")
        if route.startswith("Russian"):
            # The same physical key, pressed by its number, as this layout types no k.
            output("setxkbmap", "-layout", "ru,us")
            key("ctrl+45")
            wait(lambda: named(frame, say("palette-search-actions")), "Commands did not open on a Russian keyboard")
            output("setxkbmap", "-layout", "us")
        else:
            key(route)
        if route == "Menu":
            click(frame, say("picker-native-edit-page"))
        elif route.endswith("ctrl+k"):
            type_text("edit page")
            wait(lambda: selected(frame, say("picker-native-edit-page")), "Page missing in Commands")
            key("Return")
        field = wait(locator, route + " did not focus the locator")
        assert field.queryText().getText(0, -1) == expected, (route, field.queryText().getText(0, -1), expected)
        key("ctrl+a")
        type_text(value)
        key("alt+Return")
        wait(lambda: shelf() and value in plain(shelf().name), route + " lost a page")
        print(route, plain(shelf().name), flush=True)


def enter_keys(frame, citation, reopen, app):
    """Enter cites, Shift+Enter adds and goes on, Ctrl+Enter opens the paper, Alt+Enter opens the details."""
    title = "Lantern gardens and the rhythm of imaginary cities"
    second = "Maps of islands that drift"
    search = named(frame, say("picker-search-label"))
    query = lambda: search.queryText().getText(0, -1)

    def locator():
        return next((node for node in walk(frame) if plain(node.name) == say("locator-page")
                     and node.getState().contains(pyatspi.STATE_FOCUSED)), None)

    def shelf(*parts):
        return next((node for node in walk(frame) if node.getRole() == pyatspi.ROLE_PUSH_BUTTON
                     and all(part in plain(node.name) for part in parts)), None)

    # Tab only moves, whatever is typed.
    type_text("lantern")
    wait(lambda: selected(frame, title), "Lantern was not selected")
    key("Tab")
    wait(lambda: not search.getState().contains(pyatspi.STATE_FOCUSED), "Tab did not leave Search")
    assert query() == "lantern", "Tab changed the search"
    key("Escape")
    wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED), "Escape did not return to Search")

    # Ctrl+C copies the person's own selection, else the citation.
    key("ctrl+a", "ctrl+c")
    wait(lambda: clipboard() == b"lantern", "Ctrl+C did not copy the selected words")
    assert frame.getState().contains(pyatspi.STATE_SHOWING), "copying words left the picker"

    # Alt+Enter opens the page; Alt+Enter again goes back; Enter there cites.
    key("alt+Return")
    wait(locator, "Alt+Enter did not open the page field")
    key("alt+Return")
    wait(lambda: not locator() and search.getState().contains(pyatspi.STATE_FOCUSED), "Alt+Enter did not go back")
    key("alt+Return")
    wait(locator, "Alt+Enter did not open the page field again")
    type_text("12")
    wait(lambda: shelf("Vale", "12"), "the page did not reach the citation")

    # Shift+Enter in the details keeps the page and goes on searching.
    key("shift+Return")
    wait(lambda: not locator() and search.getState().contains(pyatspi.STATE_FOCUSED) and query() == "",
         "Shift+Enter in the details did not go on searching")
    assert shelf("Vale", "12"), "Shift+Enter lost the page"

    # Shift+Enter adds, and never takes a reference out.
    for _ in range(2):
        type_text("maps of islands")
        wait(lambda: selected(frame, second), "Maps was not selected")
        key("shift+Return")
        wait(lambda: query() == "" and shelf("Vale", "12", "Reed"), "Shift+Enter did not keep both references")

    # Ctrl+Enter opens the reference: this one has neither a PDF nor a link, and it says so.
    type_text("maps of islands")
    wait(lambda: selected(frame, second), "Maps was not selected")
    key("ctrl+Return")
    wait(lambda: named(frame, say("home-no-reference-link")), "Ctrl+Enter did not say there is nothing to open")
    assert query() == "maps of islands" and shelf("Vale", "12", "Reed"), "Ctrl+Enter changed the citation"

    # Enter in the details cites, page and all, and the picker leaves.
    key("ctrl+a")
    type_text("lantern")
    wait(lambda: selected(frame, title), "Lantern was not selected")
    key("alt+Return")
    wait(locator, "Alt+Enter did not open the page field")
    type_text("47")
    wait(lambda: shelf("47"), "the second page did not reach the citation")
    key("Return")
    wait(lambda: b"Vale" in clipboard() and b"47" in clipboard() and b"Reed" in clipboard(),
         "Enter in the details did not cite")
    frame = reopen()
    wait(lambda: named(frame, say("picker-search-label")).queryText().getText(0, -1) == "" and not shelf("Vale"),
         "the citation was still open after Enter")
    print("The Enter keys, Tab and Ctrl+C did their own jobs.")


def details_and_headings(frame, _citation, _reopen, _app):
    search = named(frame, say("picker-search-label"))
    title = "Lantern gardens and the rhythm of imaginary cities"
    type_text("lantern")
    wait(lambda: selected(frame, title), "the lantern gardens result was not selected")
    # Matches stand under a heading too, so typing never moves the first row.
    assert named(frame, say("picker-best-matches")), "the list of matches had no heading"
    key("shift+Return")
    wait(lambda: search.queryText().getText(0, -1) == "", "Shift+Enter did not clear the search for the next one")
    shelf_button = wait(lambda: next((node for node in walk(frame)
                                    if node.getRole() == pyatspi.ROLE_PUSH_BUTTON and "Vale" in plain(node.name)), None),
                        "the single-reference shelf did not appear")
    assert shelf_button.queryAction().doAction(0)
    wait(lambda: any(plain(node.name) == say("locator-page") and node.getState().contains(pyatspi.STATE_FOCUSED)
                     for node in walk(frame)),
         "Edit Page or Locator did not focus the locator")
    type_text("417")
    key("Tab")
    type_text("see")
    key("Tab")
    type_text("emphasis added")
    key("alt+Return")
    wait(lambda: search.getState().contains(pyatspi.STATE_FOCUSED), "Alt+Enter in details did not return to Search")
    wait(lambda: any("417" in plain(node.name) and "emphasis added" in plain(node.name) and "see" in plain(node.name) for node in walk(frame)),
         "the citation preview did not incorporate locator, before and after")
    key("ctrl+a")
    type_text("maps of islands")
    wait(lambda: selected(frame, "Maps of islands that drift"), "the second reference was not selected")
    key("shift+Return")
    wait(lambda: search.queryText().getText(0, -1) == "", "Shift+Enter did not add the second reference")
    def shelf():
        return next((node for node in walk(frame)
                     if node.getRole() == pyatspi.ROLE_PUSH_BUTTON and "417" in plain(node.name)), None)

    details = say("picker-details-add")
    assert wait(shelf, "the reference group preview was not shown").queryAction().doAction(0)
    # APA sorts by author, so Reed stands before the Vale that was added first.
    wait(lambda: named(frame, details) and selected(frame, "Maps of islands that drift"),
         "the details did not select the first reference")
    key("Down")
    wait(lambda: selected(frame, title), "Down did not select the lantern gardens in the details")
    key("alt+Up")
    wait(lambda: (preview := shelf()) and "Reed" in plain(preview.name)
         and plain(preview.name).index("417") < plain(preview.name).index("Reed"),
         "the reference could not be moved earlier")
    assert named(frame, details), "reordering closed the details"
    assert selected(frame, title), "selection did not follow the moved occurrence"
    key("Down")
    wait(lambda: selected(frame, "Maps of islands that drift"), "Down did not select Maps in the details")
    key("Delete")
    wait(lambda: any(node.getRole() == pyatspi.ROLE_PUSH_BUTTON and "417" in plain(node.name)
                     and "Reed" not in plain(node.name) for node in walk(frame)),
         "removing the reference did not update the preview")
    assert shelf().queryAction().doAction(0)
    wait(lambda: not named(frame, details), "clicking the open shelf did not fold it")
    print("GTK applied page, before, after, Alt+Enter, Shift+Enter, reordering and Delete without reopening details.")


def resume_draft(binary):
    library = ROOT / "fixtures/formatted/citation-review.bib"
    app_id = output(binary, "--application-id")
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-resume-") as profile:
        environment = isolated_environment(profile)
        desktop = pyatspi.Registry.getDesktop(0)

        def frame_for(app):
            window = picker_window(app)
            output("xdotool", "windowactivate", "--sync", window)
            return wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker frame was missing")

        def app_action(action):
            output("gapplication", "action", app_id, action, env=environment)

        try:
            with subprocess.Popen([binary, library], env=environment) as app:
                try:
                    frame = frame_for(app)
                    type_text("Synthetic signals 417")
                    wait(lambda: selected(frame, "Synthetic signals"), "the invented reference was not selected")
                    key("shift+Return")
                    search = named(frame, say("picker-search-label"))
                    draft = lambda: named(frame, "(Taylor, 2026, p. 417)", pyatspi.ROLE_PUSH_BUTTON)
                    wait(lambda: search.queryText().getText(0, -1) == "" and draft(), "the draft was not added")
                    key("ctrl+z")
                    wait(lambda: not draft(), "Undo did not remove the draft")
                    key("ctrl+shift+z")
                    wait(draft, "Ctrl+Shift+Z did not restore the draft")
                    key("ctrl+z")
                    wait(lambda: not draft(), "Undo did not remove the draft for the palette check")
                    key("ctrl+k")
                    type_text("redo")
                    wait(lambda: selected(frame, say("picker-native-redo")), "Redo was not selected in the palette")
                    key("Return")
                    # The engine runs the command, closes the palette and says what it did.
                    wait(lambda: draft() and named(frame, say("palette-redone")),
                         "the palette did not restore the draft and say so")
                    print("Ctrl+Shift+Z and palette Redo both restored the draft and locator.")
                    key("BackSpace")
                    wait(lambda: not draft(), "Backspace in an empty search did not remove the last reference")
                    key("ctrl+z")
                    wait(draft, "Undo did not bring back the reference that Backspace removed")
                finally:
                    app_action("quit")
                    app.wait(timeout=5)
            with subprocess.Popen([binary, library], env=environment) as app:
                try:
                    frame = frame_for(app)
                    # The engine shows a resumed draft by its tokens, with no notice of its own.
                    wait(lambda: any("417" in plain(node.name) for node in walk(frame)),
                         "opening a new picker did not restore the draft and locator")
                    key("ctrl+k")
                    type_text("start over")
                    wait(lambda: selected(frame, say("picker-native-start-over")), "Start Over was not selected in the palette")
                    key("Return")
                    wait(lambda: not any("417" in plain(node.name) for node in walk(frame)),
                         "Start Over did not clear the draft")
                finally:
                    app_action("quit")
                    app.wait(timeout=5)
        finally:
            if daemon := daemon_pid(environment["XDG_RUNTIME_DIR"]):
                os.kill(daemon, signal.SIGTERM)
    print("A new picker resumed the saved draft with its locator. Start Over cleared it.")


@contextmanager
def clipboard_writes():
    """Observe a fresh X11 clipboard claim, even for two identical citations in a row."""
    x11 = ctypes.CDLL("libX11.so.6")
    fixes = ctypes.CDLL("libXfixes.so.3")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XDefaultRootWindow.restype = x11.XInternAtom.restype = ctypes.c_ulong
    display = ctypes.c_void_p(x11.XOpenDisplay(None))
    assert display, "could not watch the X11 clipboard"
    try:
        event, error = ctypes.c_int(), ctypes.c_int()
        if not fixes.XFixesQueryExtension(display, ctypes.byref(event), ctypes.byref(error)):
            raise AssertionError("XFixes unavailable")
        root = ctypes.c_ulong(x11.XDefaultRootWindow(display))
        selection = ctypes.c_ulong(x11.XInternAtom(display, b"CLIPBOARD", 0))
        fixes.XFixesSelectSelectionInput(display, root, selection, ctypes.c_ulong(1))  # SetSelectionOwner
        # The first XFixes event is SelectionNotify. Xlib reserves 24 longs for an XEvent.
        packet = (ctypes.c_long * 24)()

        def watch():
            x11.XSync(display, True)  # Discard earlier claims on this dedicated connection.
            return lambda: x11.XCheckTypedEvent(display, event, packet)

        yield watch
    finally:
        x11.XCloseDisplay(display)


class LibraryPage:
    """The Ibis window's hands for the Library steps every system shares: native_check.library."""

    def __init__(self, folder, app, reopen, watch_clipboard):
        self.watch_clipboard = watch_clipboard
        self.folder, self.app, self.reopen = Path(folder), app, reopen
        self.desktop = pyatspi.Registry.getDesktop(0)
        key("ctrl+shift+l")
        self.window = wait(self.page, "Ctrl+Shift+L did not open the Library")
        self.xid = output("xdotool", "getactivewindow")

    def picture(self, path):
        ATTEMPT.screen(path)

    def page(self):
        # The picker has the same title. Only this window has the Add menu.
        return next((frame for frame in walk(self.desktop) if frame.getRole() == pyatspi.ROLE_FRAME
                     and named(frame, say("verify-add"))), None)

    def shown(self, name, *roles):
        """Controls on screen by name, in reading order. The form, review and menus are inside the window."""
        return [node for node in walk(self.window) if plain(node.name) == name
                and node.getState().contains(pyatspi.STATE_SHOWING) and (not roles or node.getRole() in roles)]

    def rows(self):
        """The references listed, each named by its title and a line of details."""
        return {plain(node.name): node for node in walk(self.window) if node.getRole() == pyatspi.ROLE_LIST_ITEM
                and "\n" in node.name and node.getState().contains(pyatspi.STATE_SHOWING)}

    def click_row(self, title, times=1):
        # GTK gives a list row no accessible click, so use the pointer. The screen is this check's own.
        row = next(row for name, row in self.rows().items() if name.startswith(f"{title}\n"))
        box = row.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
        output("xdotool", "mousemove", "--window", self.xid, str(box.x + box.width // 2), str(box.y + box.height // 2),
               "click", "--repeat", str(times), "--delay", "80", "1")
        return row

    def press(self, name):
        if name == say("home-attach-pdf"):
            key("Return")  # The chosen reference's details have its commands.
        if name == say("picker-undo"):
            # The toast goes away after a refusal. The menu still names the file to undo.
            click(self.window, say("picker-native-main-menu"))
            prefix = say("home-local-undo-file", file="")
            label = wait(lambda: next((plain(node.name) for node in walk(self.window)
                                       if node.getRole() == pyatspi.ROLE_MENU_ITEM and plain(node.name).startswith(prefix)
                                       and node.getState().contains(pyatspi.STATE_SHOWING)), None),
                         "the menu did not offer to undo the file change")
            return click(self.window, label, item=True)
        click(self.window, name)

    def menu(self, button, *entries):
        click(self.window, button)
        for name in entries:
            click(self.window, name, item=True)

    def save(self, button=None):
        if button:
            self.press(button)
        else:
            key("Return")
        # The message that says what was done is an alert too, but one without a name.
        wait(lambda: not any((node.getRole() == pyatspi.ROLE_DIALOG or node.getRole() == pyatspi.ROLE_ALERT and node.name)
                             and node.getState().contains(pyatspi.STATE_SHOWING) for node in walk(self.window)),
             "the form did not close after saving")

    def field(self, name, nth=0):
        return self.shown(name, pyatspi.ROLE_TEXT, pyatspi.ROLE_ENTRY)[nth]

    def typing(self, name):
        wait(lambda: self.field(name).getState().contains(pyatspi.STATE_FOCUSED), f"the keyboard did not start in {name}")

    def type(self, text):
        type_text(text)

    def fill(self, name, text, nth=0):
        field = wait(lambda: self.field(name, nth), f"{name} was missing")
        tab_until(field, name)
        key("ctrl+a")
        type_text(text) if text else key("BackSpace")
        try:
            wait(lambda: field.queryText().getText(0, -1) == text, "")
        except AssertionError:
            raise AssertionError(f"{name} did not take the typed text: it holds {field.queryText().getText(0, -1)!r}") from None

    def pick(self, file, title=say("home-local-import")):
        if title == say("home-attach-pdf"):
            title = title.rstrip("…")  # Its button has the same words.
        dialog = wait(lambda: output("xdotool", "search", "--onlyvisible", "--name", f"^{title}$"),
                      "the file dialog did not open")
        output("xdotool", "windowactivate", "--sync", dialog)

        def location():
            # A slash opens the dialog's location field, but only once the dialog takes the keyboard.
            type_text("/")
            time.sleep(0.3)
            return next((node for frame in walk(self.desktop) if frame.name == title
                         for node in walk(frame) if node.getRole() in (pyatspi.ROLE_TEXT, pyatspi.ROLE_ENTRY)
                         and node.getState().contains(pyatspi.STATE_FOCUSED)), None)

        field = wait(location, "the file dialog did not take a path")

        def typed():
            # The dialog completes names while they are typed, which can leave some of an older one behind.
            key("ctrl+a")
            type_text(str(file))
            time.sleep(0.3)
            return field.queryText().getText(0, -1) == str(file)

        wait(typed, "the file dialog did not take the whole path")
        key("Return")
        wait(lambda: subprocess.run(["xdotool", "search", "--onlyvisible", "--name", f"^{title}$"], capture_output=True).returncode,
             "the file dialog did not close")

    def reviewed(self, title):
        wait(lambda: any(node.getState().contains(pyatspi.STATE_CHECKED)
                         for node in self.shown(title, pyatspi.ROLE_CHECK_BOX)), f"the review did not offer {title}")

    def noted(self, message):
        wait(lambda: self.shown(message), f"the review did not say {message}")

    def search(self, words):
        # Clearing a field of a saved search leaves that search.
        self.fill(say("picker-search-label"), words)

    def sort(self, by):
        self.menu(say("home-local-filter"), say("home-local-sort"), by)

    def order(self, *titles):
        wait(lambda: [title for row in self.rows() for title in titles if row.startswith(f"{title}\n")] == [*titles],
             f"the list was not in the order {', '.join(titles)}")

    def row(self, title, *details):
        try:
            wait(lambda: any(row.startswith(f"{title}\n") and all(word in row for word in details) for row in self.rows()), "")
        except AssertionError:
            # A search that was lost, another library and a list that never came each have another cause.
            shown = [row.splitlines()[0] for row in [*self.rows()][:5]]
            searched = [field.queryText().getText(0, -1) for field in self.shown(say("picker-search-label"))
                        if "Text" in pyatspi.listInterfaces(field)]
            raise AssertionError(f"the list did not show {' '.join((title, *details))}, but {shown}, with {searched} in Search") from None

    def gone(self, title):
        # A list with no rows has loaded once its page says that nothing matches.
        wait(lambda: ((rows := self.rows()) or self.shown(say("home-local-no-matches")))
             and not any(row.startswith(f"{title}\n") for row in rows),
             f"the list had not loaded or still showed {title}")

    def choose(self, *titles):
        for title in titles:
            if title != titles[0]:
                output("xdotool", "keydown", "ctrl")
            try:
                row = self.click_row(title)
            finally:
                output("xdotool", "keyup", "ctrl")
            wait(lambda: row.getState().contains(pyatspi.STATE_SELECTED), f"{title} was not selected")

    def select_all(self):
        # By key, which GTK would otherwise answer with only the rows it has loaded.
        self.click_row(next(iter(self.rows())).split("\n")[0])
        output("xdotool", "key", "ctrl+a")

    def running(self, name):
        """What the running app was started with."""
        return re.search(rf"\0{name}=([^\0]+)", Path(f"/proc/{self.app.pid}/environ").read_text())[1]

    @contextmanager
    def engine_held(self):
        """Nothing the Library asks for is answered until this ends."""
        engine = daemon_pid(self.running("XDG_RUNTIME_DIR"))
        os.kill(engine, signal.SIGSTOP)
        try:
            yield
        finally:
            os.kill(engine, signal.SIGCONT)

    def counted(self, number):
        wait(lambda: any(plain(node.name).startswith(f"{number} of ") for node in walk(self.window) if node.name),
             f"the commands were not for {number} references")

    def undo(self, button):
        self.tool(button)
        # Both PDF notices stay until dismissed and otherwise hide later save confirmations.
        notices = (say("picker-online-undone"), say("home-pdf-detached", file="tide.pdf"))
        alert = wait(lambda: next((node for node in walk(self.window) if node.getRole() == pyatspi.ROLE_ALERT
                                   and any(plain(child.name).startswith(notices) for child in walk(node))), None),
                     "the Library did not report what happened to the PDF after Undo")
        click(alert, "Dismiss")

    def said(self, message):
        wait(lambda: self.shown(message), f"the Library did not say {message}")

    def found(self, words, title):
        frame = self.reopen()
        type_text(words)
        wait(lambda: selected(frame, title), f"the picker did not find {title}")

    def picker(self):
        self.frame = self.reopen()
        key("ctrl+a", "BackSpace")
        wait(lambda: named(self.frame, say("picker-search-label")).queryText().getText(0, -1) == "", "Search was not empty")
        # Writing a sentinel here races Return. GTK can learn its formats only after
        # the press, when the picker must refuse to overwrite a newer clipboard.
        self.clipboard_written = self.watch_clipboard()

    def reader(self):
        # The page's own text has the same name as the command.
        return next((frame for frame in walk(self.desktop) if frame.getRole() == pyatspi.ROLE_FRAME
                     and named(frame, say("preview-page-text"))), None)

    def page_text(self, title, words):
        self.choose(title)
        key("Return")
        self.press(say("home-open-reference"))
        frame = wait(self.reader, "the Reader did not show the PDF")
        output("xdotool", "windowactivate", "--sync", output("xdotool", "search", "--onlyvisible", "--name", f"^{frame.name}$"))
        click(frame, say("preview-window"))
        # Each page has a part by this name too.
        click(frame, say("preview-page-text"), item=True)

        def shown():
            dialogs = (node for node in walk(self.reader()) if node.getRole() in (pyatspi.ROLE_DIALOG, pyatspi.ROLE_ALERT))
            return any(words in node.queryText().getText(0, -1) for part in dialogs for node in walk(part)
                       if node.getRole() == pyatspi.ROLE_TEXT)

        wait(shown, f"Page Text did not say {words}")

    def leave_reader(self):
        key("Escape")
        key("alt+F4")
        wait(lambda: not self.reader(), "the Reader did not close")

    def tool(self, name):
        self.menu(say("picker-native-main-menu"), name)

    def to_library(self):
        self.reopen()
        key("ctrl+shift+l")
        wait(lambda: output("xdotool", "getactivewindow") == self.xid, "the picker did not open the Library")

    def leave_library(self):
        pass  # The steps after it read the clipboard.

    def library_again(self):
        output("xdotool", "windowactivate", "--sync", self.xid)
        # The old library stays, with its search, until the engine has opened the new one. That
        # clears Search, and words typed before then with it.
        wait(lambda: self.field(say("picker-search-label")).queryText().getText(0, -1) == "",
             "the Library did not follow the picker to its new library")

    def command(self, words):
        key("ctrl+k")
        type_text(words.lower())
        wait(lambda: selected(self.frame, words), f"{words} was not selected in Commands")
        key("Return")

    def choose_library(self, file):
        self.pick(file, say("picker-open-library"))

    def offered(self, *names):
        try:
            return any(plain(node.name) in names and node.getRole() == pyatspi.ROLE_PUSH_BUTTON
                       and node.getState().contains(pyatspi.STATE_SHOWING) for node in walk(self.frame))
        except GLib.Error:
            return False

    def take(self, name):
        if name == say("choice-library-file"):
            return take_way(self.frame, name)
        click(self.frame, name)
        if name == say("picker-commands"):  # GTK holds a button pressed this way down for a moment first.
            wait(lambda: named(self.frame, say("palette-search-actions")), "Commands did not open")

    def drop(self, file):
        picker = wait(lambda: output("xdotool", "getactivewindow"), "the picker was not in front")
        with subprocess.Popen([sys.executable, "-W", "ignore", ROOT / "native/linux/drag-file.py", file], stdout=subprocess.PIPE, text=True) as source:
            try:
                assert source.stdout.readline() == "ready\n", "there was nothing to drag"
                output("xdotool", "mousemove", "20", "20", "mousedown", "1")
                for step in ("200", "240", "280"):  # A few moves, because one jump is not a drag.
                    output("xdotool", "mousemove", "--window", picker, step, step, "sleep", "0.2")
                assert source.stdout.readline() == "over\n", "the picker did not offer to take the file"
                output("xdotool", "mouseup", "1")
                assert source.stdout.readline() == "taken\n", "the picker did not take the file"
            finally:
                source.terminate()

    def dismiss(self):
        picker = output("xdotool", "getactivewindow")
        key("Escape")
        wait(lambda: subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Ibis$"], capture_output=True,
                                    text=True).stdout.split().count(picker) == 0, "Escape did not hide the picker")

    def typed(self, text):
        type_text(text)

    def rub_out(self):
        key("BackSpace")

    def press_down(self):
        key("Down")

    def press_return(self):
        key("Return")

    def listed(self, *titles):
        try:
            return [title for title, _ in result_rows(self.frame, titles)]
        except GLib.Error:
            return []  # The list changed while it was read. The caller asks again.

    def chosen(self, citation):
        wait(lambda: named(self.frame, citation), f"the preview did not show {citation}")

    def told(self, message):
        wait(lambda: named(self.frame, plain(message)), f"the picker did not say {message}")

    def cited(self, seconds=15):
        if until(self.clipboard_written, seconds=seconds):
            text = clipboard().decode()
            assert text, "Return left the clipboard empty"
            return text

    def picker_says(self):
        """Every text on the picker, which holds invented references only."""
        try:
            return " | ".join(plain(node.name) for node in walk(self.frame) if node.getRole() == pyatspi.ROLE_LABEL
                              and node.name and node.getState().contains(pyatspi.STATE_SHOWING)) or "nothing"
        except GLib.Error:
            return "a list that is changing"


def library_page(_frame, _citation, reopen, app):
    with tempfile.TemporaryDirectory() as folder, clipboard_writes() as watch:
        library(LibraryPage(folder, app, reopen, watch), ATTEMPT.step)


def showing_picker(desktop):
    # The Library behind Welcome has the same title and search label.
    return next((node for node in walk(desktop)
                 if node.getRole() == pyatspi.ROLE_FRAME
                 and node.getState().contains(pyatspi.STATE_SHOWING)
                 and named(node, say("picker-results"), pyatspi.ROLE_LIST)), None)


def welcome_question(welcome, *, replay=False):
    """Only replay can show the story before asking where to write."""
    question = say("settings-welcome-writing-title")
    wait(lambda: named(welcome, question) or named(welcome, say("welcome-skip")), "Welcome did not begin")
    if not named(welcome, question):
        assert replay, "first launch waited for the opening story"
        click(welcome, say("welcome-skip"))
    wait(lambda: named(welcome, question), "Welcome did not ask where to write")


def welcome_grid(welcome, word):
    """Resizing keeps focus on the same app. Down moves within its column."""
    window = output("xdotool", "getactivewindow")
    geometry = dict(line.split("=") for line in output("xdotool", "getwindowgeometry", "--shell", window).splitlines())
    choices = [named(welcome, say(label), pyatspi.ROLE_PUSH_BUTTON) for label in (
        "settings-welcome-writing-google-docs", "settings-welcome-writing-word", "welcome-place-latex",
        "welcome-place-markdown", "welcome-place-anywhere", "settings-libreoffice")]
    assert plain(word.parent.name) == say("settings-welcome-writing-title"), "writing choices lack their question"

    def positions():
        return [button.queryComponent().getExtents(pyatspi.WINDOW_COORDS) for button in choices]

    def balanced():
        boxes = positions()
        return (boxes[0].y < boxes[3].y and all(a.y == boxes[0].y and b.y == boxes[3].y and a.x == b.x
                                               for a, b in zip(boxes[:3], boxes[3:])))

    output("xdotool", "windowsize", "--sync", window, "420", geometry["HEIGHT"])
    wait(balanced, "the six writing choices did not form two rows of three")
    wait(lambda: word.getState().contains(pyatspi.STATE_FOCUSED), "resize moved keyboard focus")
    key("Down")
    wait(lambda: choices[4].getState().contains(pyatspi.STATE_FOCUSED), "Down missed the app below Word")
    key("Up")
    wait(lambda: word.getState().contains(pyatspi.STATE_FOCUSED), "Up did not return to Word")
    output("xdotool", "windowsize", "--sync", window, geometry["WIDTH"], geometry["HEIGHT"])
    wait(lambda: len({box.y for box in positions()}) == 1, "the writing choices did not return to one row")
    wait(lambda: word.getState().contains(pyatspi.STATE_FOCUSED), "restoring the window moved keyboard focus")


def welcome_library(welcome, place="settings-welcome-writing-word", *, replay=False):
    welcome_question(welcome, replay=replay)
    click(welcome, say(place))
    wait(lambda: named(welcome, say("app-tray-open")), "Welcome did not offer practice")
    click(welcome, say("welcome-skip"))
    wait(lambda: named(welcome, say("welcome-not-now")), "Skip did not reach the library")


def try_practice(desktop, welcome, query="Shannon"):
    """Open the real picker and wait for the sample preview before submitting."""
    click(welcome, say("app-tray-open"))
    frame = wait(lambda: showing_picker(desktop), "Welcome did not open the picker")
    wait(lambda: named(frame, say("picker-sample-card-line", words=query)), "the picker did not show sample help")
    wait(lambda: (search := named(frame, say("picker-search-label")))
         and search.getState().contains(pyatspi.STATE_FOCUSED), "practice Search did not take focus")
    type_text(query)
    wait(lambda: named(frame, say("picker-native-practice-confirm")), "practice did not offer completion")
    return frame


def welcome_style(welcome):
    wait(lambda: named(welcome, say("picker-references")), "the bibliography did not appear")
    styles = wait(lambda: next((node for node in walk(welcome) if node.getRole() == pyatspi.ROLE_COMBO_BOX
                                and node.getState().contains(pyatspi.STATE_SENSITIVE)), None),
                  "no practice styles")
    tab_to(next(node for node in walk(styles) if node.getRole() == pyatspi.ROLE_TOGGLE_BUTTON),
           say("welcome-style-title"))
    key("space")
    wait(lambda: named(welcome, say("welcome-style-ieee")), "the style menu did not open")
    key("Down", "Return")
    wait(lambda: showing(welcome, "[1]"), "the page did not change to IEEE")


def first_run(binary, look):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-welcome-") as profile:
        environment = isolated_environment(profile)
        app_id = output(binary, "--application-id", env=environment).strip()
        with subprocess.Popen([binary], env=environment) as app:
            try:
                desktop = pyatspi.Registry.getDesktop(0)

                def welcome_frame():
                    return wait(lambda: next((node for node in walk(desktop)
                                              if node.getRole() == pyatspi.ROLE_FRAME
                                              and plain(node.name) == say("onboarding-title")
                                              and node.getState().contains(pyatspi.STATE_SHOWING)), None),
                                "the Welcome window did not open")

                def reopen():
                    output("gapplication", "action", app_id, "welcome", env=environment)
                    return welcome_frame()

                def close():
                    key("Escape")
                    wait(lambda: not welcome.getState().contains(pyatspi.STATE_SHOWING), "Welcome did not close")

                welcome = welcome_frame()
                welcome_question(welcome)
                wait(lambda: showing(welcome, "Shannon, 1948"), "no opening example citation")
                assert not showing_picker(desktop), "the example started practice"
                look()
                # Word is between the shared draft and LaTeX. Arrow keys change the
                # sample, and Return chooses exactly the page on display.
                word = named(welcome, say("settings-welcome-writing-word"), pyatspi.ROLE_PUSH_BUTTON)
                tab_to(word, "Word")
                welcome_grid(welcome, word)
                key("Right")
                wait(lambda: showing(welcome, r"\cite{shannon1948}"), "the LaTeX page did not appear")
                latex = named(welcome, say("welcome-place-latex"), pyatspi.ROLE_PUSH_BUTTON)
                docs = named(welcome, say("settings-welcome-writing-google-docs"), pyatspi.ROLE_PUSH_BUTTON)
                box = docs.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
                xid = output("xdotool", "getactivewindow")
                output("xdotool", "mousemove", "--window", xid, str(box.x + box.width // 2), str(box.y + box.height // 2))
                # The next keyboard move must still be from LaTeX to Word.
                assert latex.getState().contains(pyatspi.STATE_FOCUSED), "hover moved keyboard focus"
                key("Left")
                wait(lambda: named(welcome, say("welcome-document-word")), "hover redirected the keyboard")
                key("Return")
                practice = wait(lambda: named(welcome, say("app-tray-open"), pyatspi.ROLE_PUSH_BUTTON),
                                "Welcome did not reach practice")
                assert plain(practice.description) == say("welcome-idea"), "practice action lacks its heading"
                assert not named(welcome, say("welcome-cite-next")), "the example counted as practice"
                click(welcome, say("welcome-skip"))
                wait(lambda: named(welcome, say("welcome-not-now")), "Skip did not reach references")
                take_way(welcome, say("choice-library-file"))
                dialog = wait(lambda: output("xdotool", "search", "--onlyvisible", "--name", f"^{say('picker-open-library')}$"),
                              "Return on a way to a library did not open the file dialog")
                output("xdotool", "windowactivate", "--sync", dialog)
                key("Escape")
                wait(lambda: subprocess.run(["xdotool", "search", "--onlyvisible", "--name", f"^{say('picker-open-library')}$"],
                                            stdout=subprocess.DEVNULL).returncode, "the file dialog did not close")
                close()
                wait(lambda: named(desktop, say("picker-native-app"), pyatspi.ROLE_FRAME),
                     "the Library was unavailable after dismissing Welcome")
                welcome = reopen()
                wait(lambda: named(welcome, say("welcome-not-now")), "closing Welcome lost the step")
                click(welcome, say("onboarding-back"))
                wait(lambda: named(welcome, say("welcome-idea")), "Back did not undo Skip")
                before = b"practice clipboard sentinel"
                subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=before,
                               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
                try_practice(desktop, welcome)
                key("Escape")
                wait(lambda: not showing_picker(desktop), "Escape did not cancel practice")
                frame = try_practice(desktop, welcome)
                key("shift+Return")
                wait(lambda: not named(frame, say("picker-search-label")).queryText().getText(0, -1),
                     "Shift+Enter did not stage the first practice reference")
                wait(lambda: named(frame, say("picker-sample-card-more")), "practice did not say what comes after the first paper")
                type_text("darwin")

                def grouped(root):
                    return any("Darwin" in plain(node.name) and "Shannon" in plain(node.name)
                               and node.getState().contains(pyatspi.STATE_SHOWING) for node in walk(root))

                wait(lambda: grouped(frame), "the practice preview did not include both references")
                key("Return")
                wait(lambda: grouped(welcome), "Welcome did not show the practice citation")
                wait(lambda: not showing_picker(desktop), "the completed practice picker stayed open")
                click(welcome, say("welcome-cite-next"))
                wait(lambda: named(welcome, say("welcome-page-title")), "the page exercise did not open")
                click(welcome, say("welcome-skip"))
                click(welcome, say("onboarding-back"))
                wait(lambda: grouped(welcome), "Back lost the first citation")
                try_practice(desktop, welcome, "Turing 433")
                key("Return")
                wait(lambda: showing(welcome, "433"), "the exact page did not land")
                assert clipboard() == before, "practice changed the clipboard"
                click(welcome, say("onboarding-next"))
                welcome_style(welcome)
                click(welcome, say("welcome-set-up"))
                click(welcome, say("welcome-not-now"))
                wait(lambda: named(welcome, say_variant("general-login-label", "linux")), "Ready did not offer Open at Login")
                copying = say("picker-native-paste-copy-mode").replace(
                    "{ general-paste-key }", say_variant("general-paste-key", "other"))
                wait(lambda: showing(welcome, copying), "Ready did not explain how to paste a copied citation")
                close()
                welcome = reopen()
                wait(lambda: named(welcome, say("welcome-ready-title")), "closing Welcome lost Ready")
                click(welcome, say("settings-welcome-finish"))
                wait(lambda: not welcome.getState().contains(pyatspi.STATE_SHOWING), "Done did not close Welcome")
                settings = wait(lambda: next((file for file in Path(profile).rglob("settings.json")
                                             if '"welcome_practiced": true' in file.read_text()), None),
                                "Done did not save completed practice")
                saved = settings.read_bytes()
                welcome = reopen()
                welcome_library(welcome, "welcome-place-latex", replay=True)
                click(welcome, say("welcome-not-now"))
                click(welcome, say("settings-welcome-finish"))
                wait(lambda: not welcome.getState().contains(pyatspi.STATE_SHOWING), "replay did not close")
                assert settings.read_bytes() == saved, "replay changed settings"
                print("Welcome kept its place, practiced in isolation, changed style and saved only on first use.")
            finally:
                stop_app(app, environment)


def invented_zotero(home):
    """A closed Zotero with an invented library, and a library JabRef has open, in a disposable home."""
    folder, data = Path(home) / ".zotero/zotero/invented", Path(home) / "Zotero"
    folder.mkdir(parents=True)
    data.mkdir()
    (folder.parent / "profiles.ini").write_text("[Profile0]\nName=Invented\nIsRelative=1\nPath=invented\n")
    (folder / "prefs.js").write_text(
        f'user_pref("extensions.zotero.dataDir", {json.dumps(str(data))});\n'
        'user_pref("extensions.zotero.useDataDir", true);\n')
    fixtures = ROOT / "crates/ibis-sources/fixtures/zotero/closed"
    with closing(sqlite3.connect(data / "zotero.sqlite")) as database:
        for script in ("schema.sql", "zotero10.sql"):
            database.executescript((fixtures / script).read_text())
    opened = Path(home) / "Lanterns.bib"
    opened.write_text("@book{lantern2026, title = {Lanterns}, author = {Taylor, Avery}, year = {2026}}\n")
    jabref = Path(home) / ".java/.userPrefs/org/jabref/prefs.xml"
    jabref.parent.mkdir(parents=True)
    jabref.write_text(f'<map MAP_XML_VERSION="1.0"><entry key="lastEdited" value="{opened}"/></map>\n')
    return data / "zotero.sqlite", opened


def zotero_first(binary, look):
    """Someone with Zotero is offered it first in Welcome, and in Settings through the same choices."""
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-zotero-") as profile:
        environment = isolated_environment(profile)
        database, opened = invented_zotero(profile)
        before = database.read_bytes()
        app_id = output(binary, "--application-id", env=environment).strip()

        with subprocess.Popen([binary], env=environment) as app:
            try:
                desktop = pyatspi.Registry.getDesktop(0)
                welcome = wait(lambda: named(desktop, say("onboarding-title"), pyatspi.ROLE_FRAME),
                               "the Welcome window did not open")
                welcome_library(welcome)
                use = say("choice-use-zotero")
                wait(lambda: named(welcome, use), "Welcome did not offer Zotero")
                wait(lambda: named(welcome, say("choice-zotero-found-line")), "Welcome did not say Zotero was found")
                offered = [plain(node.name) for node in walk(welcome) if node.getRole() == pyatspi.ROLE_LIST_ITEM]
                choices = [name for name in offered if name in (use, opened.name, opened.stem, say("choice-library-file"))]
                assert len(choices) == 3 and choices[0] == use, f"Zotero did not come first: {offered}"
                assert named(welcome, say("welcome-not-now")), "a library was chosen without asking"
                look()
                click(welcome, say("onboarding-card-close"))
                wait(lambda: not welcome.getState().contains(pyatspi.STATE_SHOWING), "Welcome did not close")

                settings = settings_page(desktop, app_id, environment, "settings-libraries")
                click(settings, say("picker-choose-library-menu"))
                wait(lambda: named(desktop, say("picker-native-choose-title")), "Settings did not offer the choices")
                take_way(settings, use)
                wait(lambda: any(plain(node.name).startswith("Zotero ·") and node.getState().contains(pyatspi.STATE_SHOWING)
                                 for node in walk(settings)), "Settings did not show Zotero as the library in use")
                assert database.read_bytes() == before, "choosing Zotero changed its library"
                print("Zotero was offered first in Welcome, and used from Settings without changing it.")
            finally:
                stop_app(app, environment)


# The editor opens with its caret inside this.
SENTENCE = ("An invented claim ", ".")


NOTICES = """<node><interface name="org.freedesktop.Notifications">
<method name="Notify"><arg type="s"/><arg type="u"/><arg type="s"/><arg type="s"/><arg type="s"/><arg type="as"/>
<arg type="a{sv}"/><arg type="i"/><arg type="u" direction="out"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/>
<arg type="s" direction="out"/><arg type="s" direction="out"/></method></interface></node>"""


def keep_notices(kept):
    """Stand in for the desktop's notices, which a bare X server does not show."""
    from gi.repository import Gio

    def called(_bus, _sender, _path, _interface, method, given, reply):
        if method == "Notify":
            with kept.open("a") as file:
                file.write(plain(given.unpack()[4]) + "\n")
            reply.return_value(GLib.Variant("(u)", (1,)))
        else:
            reply.return_value(GLib.Variant("(ssss)", ("check", "check", "1", "1.2")))

    interface = Gio.DBusNodeInfo.new_for_xml(NOTICES).interfaces[0]
    Gio.bus_own_name(
        Gio.BusType.SESSION, interface.name, Gio.BusNameOwnerFlags.NONE,
        lambda bus, _name: bus.register_object("/org/freedesktop/Notifications", interface, called, None, None),
        None, None,
    )


def editor():
    import gi
    gi.require_version("Gtk", "4.0")
    from gi.repository import Gtk

    if kept := os.environ.get("IBIS_CHECK_NOTICES"):
        keep_notices(Path(kept))
    app = Gtk.Application()
    def open_window(app):
        window = Gtk.ApplicationWindow(application=app, title="Invented editor", default_width=520)
        before, after = SENTENCE
        entry = Gtk.Entry(text=before + after)
        # GTK 4.14 (Ubuntu 24.04) leaves an entry's text out of AT-SPI, so the editor reports it.
        written = Path(os.environ["IBIS_CHECK_EDITOR_TEXT"])
        entry.connect("changed", lambda entry: written.write_text(entry.get_text()))
        if os.environ.get("GDK_BACKEND") == "x11":
            from gi.repository import Gdk

            def paste(_controller, keyval, _code, state):
                abandon = written.with_suffix(".abandon")
                if keyval == Gdk.KEY_v and state & Gdk.ModifierType.CONTROL_MASK and abandon.exists():
                    gi.require_version("GdkX11", "4.0")
                    from gi.repository import GdkX11
                    leader = GdkX11.X11Display.get_default_group(window.get_display())
                    abandon_clipboard_request(GdkX11.X11Surface.get_xid(leader) if abandon.read_bytes() else None)
                    abandon.unlink()
                    return True
                return False

            keys = Gtk.EventControllerKey()
            keys.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
            keys.connect("key-pressed", paste)
            window.add_controller(keys)
        window.set_child(entry)
        window.present()
        entry.grab_focus_without_selecting()
        entry.set_position(len(before))
    app.connect("activate", open_window)
    return app.run([])


def after_editor(writer, command, environment):
    wait(lambda: output("xdotool", "search", "--onlyvisible", "--pid", str(writer.pid), "--name", "^Invented editor$"),
         "the editor did not open")
    return subprocess.Popen(command, env=environment)


def abandon_clipboard_request(leader):
    """Ask for actual bytes, then destroy the requestor before the owner can reply."""
    x = ctypes.CDLL("libX11.so.6")
    x.XOpenDisplay.restype = ctypes.c_void_p
    x.XDefaultRootWindow.restype = x.XCreateSimpleWindow.restype = x.XInternAtom.restype = ctypes.c_ulong
    display = ctypes.c_void_p(x.XOpenDisplay(None))
    assert display, "could not open the test display"
    try:
        root = ctypes.c_ulong(x.XDefaultRootWindow(display))
        window = ctypes.c_ulong(x.XCreateSimpleWindow(display, root, 0, 0, 1, 1, 0, 0, 0))
        selection, target = (ctypes.c_ulong(x.XInternAtom(display, atom, 0)) for atom in (b"CLIPBOARD", b"UTF8_STRING"))
        x.XGrabServer(display)
        x.XConvertSelection(display, selection, target, target, window, 0)
        x.XDestroyWindow(display, window)
        x.XUngrabServer(display)
        x.XSync(display, False)
        if leader:
            # During the failed write the destination also asks about formats.
            # Reading this property says nothing about reading the citation.
            time.sleep(0.006)
            targets = ctypes.c_ulong(x.XInternAtom(display, b"TARGETS", 0))
            prop = ctypes.c_ulong(x.XInternAtom(display, b"GDK_SELECTION_test_formats", 0))
            leader = ctypes.c_ulong(leader)
            x.XConvertSelection(display, selection, targets, prop, leader, 0)
            x.XFlush(display)

            def read_formats():
                kind, size, count = ctypes.c_ulong(), ctypes.c_int(), ctypes.c_ulong()
                rest, data = ctypes.c_ulong(), ctypes.c_void_p()
                status = x.XGetWindowProperty(display, leader, prop, 0, 256, True, 0,
                                             ctypes.byref(kind), ctypes.byref(size), ctypes.byref(count),
                                             ctypes.byref(rest), ctypes.byref(data))
                if data:
                    x.XFree(data)
                return status == 0 and count.value and not rest.value

            wait(read_formats, "the test editor did not receive the formats")
    finally:
        x.XCloseDisplay(display)


def x11_paste(binary, wm):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-paste-") as profile:
        environment = isolated_environment(profile)
        written = Path(profile) / "editor.txt"
        environment["IBIS_CHECK_EDITOR_TEXT"] = str(written)
        editor_text = lambda: written.read_text() if written.exists() else ""
        kept = Path(profile) / "notices.txt"
        environment["IBIS_CHECK_NOTICES"] = str(kept)
        notices = lambda: kept.read_text().splitlines() if kept.exists() else []
        too_late = lambda before: any("The target app or window changed." in notice for notice in notices()[before:])
        library = ROOT / "fixtures/formatted/citation-review.bib"
        expected = "(Taylor, 2026)"
        cited = expected.join(SENTENCE)
        # Open Settings against a disposable engine profile to opt in.
        with (
            subprocess.Popen([sys.executable, __file__, "--editor"], env=environment) as writer,
            # The editor opens first: a window that takes focus after the picker shows is a click away.
            after_editor(writer, [binary, library], environment) as app,
        ):
            try:
                desktop = pyatspi.Registry.getDesktop(0)
                window = picker_window(app)
                output("xdotool", "windowactivate", "--sync", window)
                with ATTEMPT.step("settings") as look:
                    settings = enable_paste(desktop, output(binary, "--application-id"), environment)
                    look()
                    key("Escape")
                    wait(lambda: not settings.getState().contains(pyatspi.STATE_SHOWING), "Settings did not close")
                output("xdotool", "windowminimize", "--sync", window)
                editor_window = wait(lambda: output("xdotool", "search", "--onlyvisible", "--pid", str(writer.pid),
                                                    "--name", "^Invented editor$"), "the editor did not open")

                def copy_text(data):
                    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=data,
                                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
                    wait(lambda: clipboard() == data and set(clipboard("TARGETS").splitlines()) == {b"TARGETS", b"UTF8_STRING"},
                         "the new plain-text owner did not take the clipboard")

                def open_for_paste():
                    output("xdotool", "windowactivate", "--sync", editor_window)
                    subprocess.run([binary], env=environment, check=True, timeout=5)
                    output("xdotool", "windowactivate", "--sync", window)
                    frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker did not reopen")
                    type_text("Synthetic signals")
                    wait(lambda: named(frame, "Paste into the previous app", pyatspi.ROLE_PUSH_BUTTON),
                         "the picker did not offer automatic paste into the captured X11 window")
                    return frame

                # Delay focus, not the engine. Another app takes the clipboard
                # between the real write and the editor regaining the keyboard.
                open_for_paste()
                output("xdotool", "windowminimize", "--sync", editor_window)
                key("Return")
                wait(lambda: clipboard() == expected.encode(), "missing handoff citation")
                replacement = b"replacement during handoff"
                copy_text(replacement)
                output("xdotool", "windowactivate", "--sync", editor_window)
                time.sleep(1.6)  # Beyond the 1.5 s paste deadline.
                assert clipboard() == replacement, "Ibis overwrote a newer copy"
                assert not editor_text(), "Ctrl+V pasted the replacement instead of refusing"
                wait(lambda: notices() == [say("picker-delivery-clipboard-changed")],
                     "Ibis did not say that the clipboard changed")
                print("A different clipboard owner during handoff left the editor empty.")

                with ATTEMPT.step("search") as look:
                    frame = open_for_paste()
                    before = clipboard()
                    key("ctrl+a")
                    type_text("zznosuchwork")
                    key("Return")
                    wait(lambda: showing(frame, "zznosuchwork"),
                         "Return on a miss did not leave the picker open")
                    assert not editor_text() and clipboard() == before, "Return pasted the previous match"
                    key("ctrl+a")
                    type_text("Synthetic signals")
                    wait(lambda: named(frame, "Paste into the previous app", pyatspi.ROLE_PUSH_BUTTON),
                         "missing paste after correcting the query")
                    look()
                with ATTEMPT.step("cite") as look:
                    # Held long enough to repeat, which must not cite again.
                    output("xdotool", "keydown", "Return")
                    try:
                        wait(editor_text, "XTest did not paste into the previous window")
                        time.sleep(1.5)
                    finally:
                        output("xdotool", "keyup", "Return")
                    assert editor_text() == cited, f"One held Return left {editor_text()!r}"
                    assert clipboard() == before == replacement, "automatic paste did not restore the original text"
                    assert not frame.getState().contains(pyatspi.STATE_SHOWING)
                    look()
                    # Somebody who knows the name types it and presses Return before the match shows.
                    # Ibis shows it first and cites it at the next Return, unless it was already there.
                    def cite_at_once(missed, before_return=lambda: None):
                        output("xdotool", "windowactivate", "--sync", editor_window)
                        subprocess.run([binary], env=environment, check=True, timeout=5)
                        output("xdotool", "windowactivate", "--sync", window)
                        frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker did not reopen")
                        wait(lambda: (search := named(frame, say("picker-search-label"))) and
                             search.getState().contains(pyatspi.STATE_FOCUSED), "Search was not ready")
                        if missed:
                            type_text("zznosuchwork")
                            wait(lambda: showing(frame, "zznosuchwork"),
                                 "the picker did not say that nothing matched")
                            key("ctrl+a")
                        type_text("Synthetic signals")
                        before_return()
                        said, there = len(notices()), editor_text()
                        key("Return")
                        closed = time.monotonic() + 1.5
                        while time.monotonic() < closed and frame.getState().contains(pyatspi.STATE_SHOWING):
                            time.sleep(0.05)
                        if frame.getState().contains(pyatspi.STATE_SHOWING):
                            wait(lambda: named(frame, "Paste into the previous app", pyatspi.ROLE_PUSH_BUTTON),
                                 "Return before the match did not show it")
                            assert editor_text() == there, "Return cited a match that was not on screen"
                            key("Return")
                        return frame, said

                    # A desktop that is too late in giving the editor its keyboard back: Ibis only copies, and says so.
                    try:
                        _, said = cite_at_once(False, lambda: wm.send_signal(signal.SIGSTOP))
                        wait(lambda: too_late(said), "Ibis did not say that the citation was only copied")
                    finally:
                        wm.send_signal(signal.SIGCONT)
                    assert editor_text() == cited, f"A citation that came too late left {editor_text()!r}"
                    assert clipboard() == expected.encode(), "fallback lost the citation for manual paste"
                    for count, missed in ((2, False), (3, True)):
                        copy_text(b"earlier invented copy")
                        cited = (expected * count).join(SENTENCE)
                        for _ in range(3):
                            frame, said = cite_at_once(missed)
                            try:
                                wait(lambda: editor_text() == cited or too_late(said), "")
                            except AssertionError:
                                # Copied only, cited twice and still open each have another cause.
                                shown = frame.getState().contains(pyatspi.STATE_SHOWING)
                                words = {node.name for node in walk(frame)
                                         if node.name and node.getState().contains(pyatspi.STATE_SHOWING)} if shown else ()
                                raise AssertionError(
                                    f"Return right after typing{' over a miss' if missed else ''} did not paste: "
                                    f"the editor has {editor_text()!r}, the clipboard {clipboard()!r}, "
                                    f"the picker shows {sorted(words)}, Ibis said {notices()[said:]}"
                                ) from None
                            # A busy computer can be this late by itself, so try again. It must still paste once.
                            if not too_late(said):
                                break
                        assert editor_text() == cited, f"Ibis came too late three times and left {editor_text()!r}"
                        # A copy after insertion must win even if its bytes equal the citation.
                        newer = expected.encode() if missed else b"newer invented copy"
                        copy_text(newer)
                        time.sleep(1.3)  # Beyond the one-second restoration delay.
                        assert clipboard() == newer, "the earlier text replaced a newer copy"
                    # The editor receives Ctrl+V but its requestor exits before
                    # GDK writes the reply. Keep the citation for a later paste.
                    for traffic in (b"", b"formats"):
                        copy_text(b"earlier invented copy")
                        open_for_paste()
                        abandon = written.with_suffix(".abandon")
                        abandon.write_bytes(traffic)
                        key("Return")
                        wait(lambda: not abandon.exists(), "the test editor did not request the paste")
                        time.sleep(1.3)
                        assert editor_text() == cited
                        assert clipboard() == expected.encode(), f"vanished requestor restored after {traffic!r}"
                    key("ctrl+v")
                    cited = (expected * 4).join(SENTENCE)
                    wait(lambda: editor_text() == cited, "the delayed reader lost the citation")
                print(f"X11 Return hid the picker and pasted into the invented editor: {expected}")
                copy_text(b"before Alt+Enter")
                subprocess.run([binary], env=environment, check=True, timeout=5)
                output("xdotool", "windowactivate", "--sync", window)
                frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker did not reopen for copy")
                wait(lambda: (search := named(frame, say("picker-search-label"))) and
                     search.getState().contains(pyatspi.STATE_FOCUSED) and search.queryText().getText(0, -1) == "",
                     "the next citation did not start with an empty, focused Search")
                type_text("Synthetic signals")
                wait(lambda: named(frame, "Paste into the previous app", pyatspi.ROLE_PUSH_BUTTON),
                     "automatic paste was missing before Ctrl+C")
                key("ctrl+c")
                wait(lambda: clipboard() == expected.encode(), "Ctrl+C did not copy the citation")
                assert editor_text() == cited, "Ctrl+C also pasted into the editor"
                print("Ctrl+C copied while the writing field stayed as it was.")
                # A copy puts the picker away, as on the Mac.
                wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "Ctrl+C's copy left the picker open")
                output("xdotool", "windowactivate", "--sync", editor_window)
                subprocess.run([binary], env=environment, check=True, timeout=5)
                time.sleep(1)
                output("xdotool", "windowactivate", "--sync", window)
                frame = wait(lambda: (candidate := named(desktop, "Ibis", pyatspi.ROLE_FRAME)) and
                             (search := named(candidate, say("picker-search-label"))) and
                             search.getState().contains(pyatspi.STATE_FOCUSED) and candidate,
                             "Search did not regain focus before choosing a share preset")
                key("ctrl+a")
                type_text("Synthetic signals")
                wait(lambda: named(frame, "Paste into the previous app", pyatspi.ROLE_PUSH_BUTTON),
                     "automatic paste was missing before choosing a share preset")
                open_format_control(wait(lambda: named(frame, "Format, APA"), "the format button is absent"))
                styles, share = say("picker-formatted-styles"), say("picker-share-formats")

                def format_labels():
                    # The chooser can redraw during an AT-SPI walk. Check the order
                    # in the same complete snapshot that supplied all three labels.
                    labels = [plain(node.name) for node in walk(frame)]
                    if all(label in labels for label in (styles, share, "BibTeX")):
                        return labels

                labels = wait(format_labels, "the citation styles, share group and BibTeX did not appear together")
                assert labels.index(styles) < labels.index(share) < labels.index("BibTeX")
                focus_format_search(frame)
                type_text("BibTeX")
                wait(lambda: format_choice(frame, "BibTeX"), "BibTeX is absent")
                key("Return")
                wait(lambda: named(frame, say("picker-native-copy-references"), pyatspi.ROLE_PUSH_BUTTON),
                     "the engine did not replace Paste with Copy References")
                key("Return")
                wait(lambda: clipboard().startswith(b"@book{Example2026,"), "Return did not copy the BibTeX export")
                assert editor_text() == cited, "the share preset pasted into the editor"
                print("Share references followed citation formats. Return copied BibTeX with automatic paste enabled.")
            finally:
                if daemon := daemon_pid(environment["XDG_RUNTIME_DIR"]):
                    os.kill(daemon, signal.SIGTERM)
                for process in (app, writer):
                    if process.poll() is None:
                        process.terminate()
                        process.wait(timeout=5)


class WaylandDriver:
    def __init__(self, desktop, app_id):
        self.hyprland = desktop == "hyprland"
        self.title = "Ibis Nightly" if app_id.endswith(".nightly") else "Ibis"

    def key(self, chord):
        *modifiers, key_name = chord.lower().split("+")
        key_name = {"escape": "Escape", "return": "Return"}.get(key_name, key_name)
        if self.hyprland:
            names = {"ctrl": "ctrl", "alt": "alt", "shift": "shift", "meta": "logo", "super": "logo"}
            held = [names[modifier] for modifier in modifiers]
            output("wtype", *(part for mod in held for part in ("-M", mod)), "-k", key_name,
                   *(part for mod in reversed(held) for part in ("-m", mod)))
        else:
            # Linux input keycodes as accepted by ydotool key.
            codes = {"ctrl": 29, "alt": 56, "shift": 42, "meta": 125, "super": 125,
                     "Escape": 1, "Return": 28}
            codes.update(dict(zip("qwertyuiopasdfghjklzxcvbnm", (*range(16, 26), *range(30, 39), *range(44, 51)))))
            down = [codes[name] for name in (*modifiers, key_name)]
            output("ydotool", "key", *(f"{code}:1" for code in down), *(f"{code}:0" for code in reversed(down)))

    def type(self, text):
        if self.hyprland:
            output("wtype", "--", text)
        else:
            output("ydotool", "type", text)

    def search_focused(self, desktop, pid):
        frame = named(desktop, self.title, pyatspi.ROLE_FRAME)
        if not frame or not frame.getState().contains(pyatspi.STATE_ACTIVE):
            return None
        search = named(frame, say("picker-search-label"))
        if not search or not search.getState().contains(pyatspi.STATE_FOCUSED):
            return None
        if self.hyprland:
            front = json.loads(output("hyprctl", "-j", "activewindow"))
            if front.get("pid") != pid or front.get("xwayland"):
                return None
            assert front["floating"], "Hyprland tiled the picker"
        return frame


def wayland_check(binary, desktop_name, shortcut, paste):
    app_id = output(binary, "--application-id")
    driver = WaylandDriver(desktop_name, app_id)
    owned = output("gdbus", "call", "--session", "--dest", "org.freedesktop.DBus", "--object-path",
                   "/org/freedesktop/DBus", "--method", "org.freedesktop.DBus.NameHasOwner", app_id)
    assert owned == "(false,)", "Quit Ibis in this disposable desktop session before running the check."
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-wayland-") as profile:
        environment = isolated_environment(profile, "wayland")
        written = Path(profile) / "editor.txt"
        environment.update(GTK_A11Y="atspi", IBIS_CHECK_EDITOR_TEXT=str(written), IBIS_TEST_PROFILE="1")
        desktop = pyatspi.Registry.getDesktop(0)

        def editor_active():
            frame = named(desktop, "Invented editor", pyatspi.ROLE_FRAME)
            return frame and frame.getState().contains(pyatspi.STATE_ACTIVE)

        with subprocess.Popen([sys.executable, __file__, "--editor"], env=environment) as writer:
            app = None
            daemon = None
            try:
                wait(editor_active, "the invented editor did not receive focus")
                library = ROOT / "fixtures/formatted/citation-review.bib"
                app = subprocess.Popen([binary, library], env=environment)
                print("Approve the shortcut if prompted, then reopen Ibis if the picker hid.", flush=True)
                focused = lambda: driver.search_focused(desktop, app.pid)
                wait(focused, "the initial launch did not focus Search", seconds=120)
                daemon = json.loads(output(binary.with_name("ibis"), "__daemon_status", env=environment))["pid"]
                driver.key("Escape")
                wait(editor_active, "Escape did not restore focus to the invented editor")
                driver.key(shortcut)
                frame = wait(focused, "the first shortcut press did not focus Search")
                driver.type("Synthetic signals")
                wait(lambda: selected(frame, "Synthetic signals"), "the query did not reach Search")
                expected = b"(Taylor, 2026)"
                wait(lambda: named(frame, expected.decode()), "the citation preview was absent")
                driver.key("ctrl+c")
                wait(editor_active, "copying did not return focus to the editor")
                for mime in ("text/plain", "text/html"):
                    wait(lambda: expected in subprocess.check_output(
                        ["wl-paste", "--no-newline", "--type", mime], stderr=subprocess.DEVNULL, timeout=3),
                        f"the hidden picker did not retain {mime} on the clipboard")
                assert not written.exists(), "the copy shortcut pasted into the editor"
                print("The shortcut focused Search, Escape restored the editor, and text and HTML survived hiding.")

                if paste:
                    driver.key(shortcut)
                    wait(focused, "the shortcut did not reopen Ibis for Paste setup")
                    settings = enable_paste(desktop, app_id, environment)
                    print("Grant keyboard access if the desktop asks, then return to the picker.", flush=True)
                    if desktop_name == "kde":
                        allowed = say("picker-native-settings-paste-ready")
                        wait(lambda: named(settings, allowed) or showing(settings, allowed),
                             "the desktop did not grant keyboard access", seconds=120)
                    wait(lambda: settings.getState().contains(pyatspi.STATE_ACTIVE),
                         "Settings did not regain focus after the keyboard prompt", seconds=120)
                    driver.key("Escape")
                    returned = wait(lambda: "editor" if editor_active() else "picker" if focused() else None,
                                    "closing Settings did not return to the picker or editor")
                    if returned == "picker":
                        driver.key("Escape")
                    wait(editor_active, "the invented editor did not regain focus after Paste setup")
                    driver.key(shortcut)
                    frame = wait(focused, "the shortcut did not reopen Ibis from the editor")
                    driver.type("Synthetic signals")
                    wait(lambda: selected(frame, "Synthetic signals")
                         and named(frame, "Paste into the previous app", pyatspi.ROLE_PUSH_BUTTON),
                         "Ibis did not offer to paste into the captured Wayland window", seconds=30)
                    driver.key("Return")
                    wait(lambda: written.exists() and written.read_text() == expected.decode().join(SENTENCE),
                         "Return did not paste into the invented editor")
                    print("Return pasted the citation into the previous Wayland window.")
            finally:
                try:
                    if app is not None and app.poll() is None:
                        # Let the GTK shutdown handler unload the KWin script.
                        subprocess.run(["gapplication", "action", app_id, "quit"], env=environment, timeout=5)
                        app.wait(timeout=5)
                finally:
                    for process in (app, writer):
                        if process is not None and process.poll() is None:
                            process.terminate()
                            process.wait(timeout=5)
                    if daemon is not None and Path(f"/proc/{daemon}").exists():
                        os.kill(daemon, signal.SIGTERM)


def x11_check(build, paste):
    with subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm:
        try:
            wait(lambda: "window id #" in output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"), "Openbox did not start")
            subprocess.run(
                ["xclip", "-selection", "clipboard", "-in"], input="clipboard sentinel", text=True, check=True,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5,
            )
            if paste:
                x11_paste(build, wm)
                return
            exercise(build, "formatted/citation-review.bib", single_result, "Alt+F4", restart=True)
            exercise(build, "website/sample.bib", move_then_copy, "ctrl+q")
            exercise(build, "website/sample.bib", verify_citations, "app.quit")
            exercise(build, "website/sample.bib", row_menu_copy, "app.quit")
            exercise(build, "website/sample.bib", delayed_adds, "app.quit")
            exercise(build, "website/sample.bib", enter_keys, "app.quit")
            exercise(build, "website/sample.bib", details_and_headings, "app.quit")
            exercise(build, "website/sample.bib", repeated_page, "app.quit")
            exercise(build, "native-macos/Tidal Notebook.bib", preview_attachment, "app.quit")
            resume_draft(build)
            with tempfile.TemporaryDirectory() as folder:
                library = Path(folder) / "menu.bib"
                library.write_text("".join(
                    f"@book{{{citekey}, title = {{{title}}}, author = {{Taylor, Avery}}, year = {{2026}}}}\n"
                    for title, citekey in MENU_TITLES.items()
                ))
                exercise(build, library, row_menu_keys, "app.quit", text_scale=2, step="large-text")
            with ATTEMPT.step("welcome") as look:
                first_run(build, look)
            with ATTEMPT.step("zotero-first") as look:
                zotero_first(build, look)
            x11_paste(build, wm)
            exercise(
                build, "website/sample.bib",
                lambda frame, citation, reopen, _app: format_once(
                    frame, citation, reopen, say("picker-search-label"), say("picker-key-formats"), say("output-name-pandoc-bare"),
                ),
                "app.quit", step="format",
            )
            exercise(build, "website/sample.bib", commands_in_search, "app.quit", step="commands-in-search")
            exercise(build, "matrix/bibtex.bib", bibliography_delivery, "app.quit", step="bibliography")
            exercise(build, "website/sample.bib", library_page, "app.quit", chosen=True)
            review = json.loads((ROOT / "fixtures/review-scenarios.json").read_text())
            scenario = next(scenario for scenario in review["scenarios"] if scenario["id"] == "format-popover")
            exercise(build, ROOT / review["fixture"],
                     lambda frame, citation, reopen, _app: bundled_format(
                         frame, citation, reopen, scenario["query"], scenario["formatQuery"]),
                     "app.quit", step="every-style")
            print("No stale clipboard write. A second launch reused each window and engine. The picker relays exited.")
        finally:
            wm.terminate()
            wm.wait(timeout=5)


if __name__ == "__main__":
    if sys.argv[1:] == ["--editor"]:
        raise SystemExit(editor())
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", choices=("x11", "kde", "hyprland"), default="x11")
    parser.add_argument("--shortcut", help="the assigned Wayland shortcut, such as Meta+Shift+Y")
    parser.add_argument("--paste", action="store_true", help="test only X11 paste or also grant and exercise Wayland paste")
    args = parser.parse_args()
    build = args.binary.resolve()
    if args.desktop != "x11":
        if not os.environ.get("WAYLAND_DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
            parser.error("Run inside a dedicated Wayland desktop session.")
        if args.desktop == "kde" and not args.shortcut:
            parser.error("Plasma needs --shortcut.")
        wayland_check(build, args.desktop, args.shortcut or "Super+i", args.paste)
        raise SystemExit(0)
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("Run under xvfb-run and dbus-run-session.")
    ATTEMPT.begin()
    try:
        if not (args.paste or os.environ.get("IBIS_PDFIUM") or build.with_name("libpdfium.so").is_file()):
            raise FileNotFoundError("PDFium is missing, so Ibis can read no PDF. Run scripts/pdfium.py and set IBIS_PDFIUM.")
        x11_check(build, args.paste)
    except (Exception, KeyboardInterrupt) as error:
        ATTEMPT.end(error)
        raise
    raise SystemExit(ATTEMPT.end())
