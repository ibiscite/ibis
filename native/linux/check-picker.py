"""Drive the GTK picker and read its accessible state and clipboard."""
import argparse
from contextlib import closing, contextmanager, nullcontext, suppress
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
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
from native_check import Try, left_library, library_edits, refused_undo, saved_over, say, say_one, say_variant, until
import menus_try
import settings_try
import welcome_try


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


def focused_field(frame, label, **words):
    field = named(frame, say(label, **words), pyatspi.ROLE_TEXT)
    return field if field and field.getState().contains(pyatspi.STATE_FOCUSED) else None


def search_field(frame):
    # In practice Search names the words to type.
    return focused_field(frame, "picker-try-search") or next(
        filter(None, (focused_field(frame, "welcome-type", value=words) for words in ("Shannon", "Turing 433"))), None)


def paste_name():
    return say("picker-bar-paste", app=say("picker-native-linux-paste-destination"))


def query(frame):
    search = search_field(frame)
    return search.queryText().getText(0, -1) if search else None


def preview(frame, expected):
    # A page link inside the preview is not part of the delivered citation.
    link = ", " + say("picker-add-page")
    return next((node for node in walk(frame) if node.getRole() == pyatspi.ROLE_LABEL
                 and plain(node.name).replace(link, "") == expected), None)


def marked(frame, name):
    return any(node.getRole() == pyatspi.ROLE_PUSH_BUTTON and plain(node.name) == name
               and node.getState().contains(pyatspi.STATE_SELECTED) for node in walk(frame))


def filter_menu(frame, label, words):
    field = wait(lambda: focused_field(frame, label), f"{say(label)} did not take focus")
    type_text(words)
    wait(lambda: field.queryText().getText(0, -1) == words, f"{say(label)} did not search for {words}")


def command(frame, name):
    key("ctrl+k")
    wait(lambda: focused_field(frame, "picker-commands"), "Commands did not take focus")
    click(frame, name)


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
    def app_engine(pid):
        try:
            return Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[1:] == [b"__app_engine", b""]
        except (FileNotFoundError, ProcessLookupError):
            return False

    return sorted(pid for task in Path(f"/proc/{app.pid}/task").iterdir() for pid in children(task) if app_engine(pid))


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
    search = search_field(frame)
    wait(lambda: search.queryText().getText(0, -1) == "", "the first copy did not clear Search")
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"before recovery copy",
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
    type_text("Synthetic signals")
    wait(lambda: selected(frame, "Synthetic signals") and preview(frame, expected),
         "the picker did not show its first preview")
    # A draft contains the works the person added. A highlighted match is only a suggestion.
    key("shift+Return")
    wait(lambda: query(frame) == "" and preview(frame, expected), "Shift+Return did not stage the work")
    # Leave a second query and a panel open. The old drawing can still be
    # visible for a frame when the window comes back.
    type_text("signals")
    wait(lambda: selected(frame, "Synthetic signals"), "the second search did not find the work")
    key("ctrl+k")
    wait(lambda: focused_field(frame, "picker-commands"), "Commands did not open")
    output("xdotool", "windowminimize", "--sync", window)
    runtime = environment["XDG_RUNTIME_DIR"]
    daemon = wait(lambda: daemon_pid(runtime), "the picker did not start a warm daemon")
    os.kill(daemon, signal.SIGTERM)
    # The next summon opens a new session.
    wait(lambda: daemon_pid(runtime) != daemon, "the warm daemon did not exit")
    subprocess.run([binary], env=environment, check=True, timeout=5)
    wait(lambda: (pid := daemon_pid(runtime)) and pid != daemon, "summoning did not restart the daemon")
    wait(lambda: len(engine_child(app)) == 1,
         "the picker did not restart with a single engine")
    output("xdotool", "windowactivate", "--sync", window)
    # Shown again, the window has a new accessible frame.
    desktop = pyatspi.Registry.getDesktop(0)
    frame = wait(lambda: (shown := named(desktop, "Ibis", pyatspi.ROLE_FRAME))
                 and query(shown) == "signals" and selected(shown, "Synthetic signals") and shown,
                 "the restarted picker did not search for the words in the field")
    key("Escape")
    wait(lambda: query(frame) == "" and preview(frame, expected)
         and named(frame, say("picker-native-copy-citation")), "the chosen work did not survive the restart")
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
                search = wait(lambda: search_field(frame), "the search field did not receive initial keyboard focus")
                if text_scale:
                    height = search.queryComponent().getExtents(pyatspi.WINDOW_COORDS).height
                    assert height > 70, f"the large-text run drew Search {height} pixels tall, and it is 49 without"
                engines = wait(lambda: len(found := engine_child(app)) == 1 and found,
                              "the app did not start one adjacent app engine")
                subprocess.run([binary], env=environment, check=True, timeout=5)
                windows = output("xdotool", "search", "--onlyvisible", "--name", "^Ibis$").splitlines()
                assert windows == [window], "a second launch opened another Ibis window"
                assert engine_child(app) == engines, "a second launch started another picker engine"

                def citation(citekey, *format_args):
                    return output(binary.with_name("ibis"), "cite", citekey, "--file", str(fixture),
                                  *(format_args or ("--style", "apa")), env=environment)

                def reopen():
                    subprocess.run([binary], env=environment, check=True, timeout=5)
                    output("xdotool", "windowactivate", "--sync", window)
                    def focused_frame():
                        for candidate in walk(desktop):
                            if plain(candidate.name) == "Ibis" and candidate.getRole() == pyatspi.ROLE_FRAME:
                                if search_field(candidate):
                                    return candidate
                        return None
                    return wait(focused_frame, "reopening did not focus Search")

                with ATTEMPT.step(step) if step else nullcontext():
                    drive(frame, citation, reopen, app)
                if restart:
                    recover(binary, app, window, frame, environment, citation, reopen)
                    external_paste_setting(desktop, binary, environment)
                reopen()
                engines = wait(lambda: len(found := engine_child(app)) == 1 and found,
                              "the reopened picker did not have one engine")
                if close_key == "app.quit":
                    output("gapplication", "action", output(binary, "--application-id"), "quit", env=environment)
                else:
                    key(close_key)
                assert app.wait(timeout=5) == 0
                wait(lambda: not any(Path(f"/proc/{engine}").exists() for engine in engines),
                     "quitting left an app engine running", seconds=5)
            finally:
                if text_scale:
                    output("xprop", "-root", "-remove", "RESOURCE_MANAGER")
                stop_app(app, environment)


def preview_attachment(frame, _citation, _reopen, _app):
    type_text("tidal")
    wait(lambda: selected(frame, "The Tidal Notebook"), "the notebook was not selected")
    command(frame, say("preview-open"))
    desktop = pyatspi.Registry.getDesktop(0)
    wait(lambda: named(desktop, say("preview-page-text")),
         "Preview did not read the attachment from the launch library")
    # The key that opens the Reader does nothing in it. Shift+Return adds the page to the citation.
    page = "(Lee, 2026, p. 41)"
    chosen = lambda: preview(frame, page)
    key("ctrl+Return")
    time.sleep(1)
    assert not chosen(), "the key that opens the Reader cited in it"
    key("shift+Return")
    wait(chosen, "Shift+Return in the Reader did not add the page")
    wait(lambda: query(frame) == "",
         "adding in the Reader did not go back to an empty Search")
    # Cite This Page returns to the picker for review, including on a repeated visit.
    type_text("tidal")
    wait(lambda: selected(frame, "The Tidal Notebook"), "the notebook was not selected again")
    command(frame, say("preview-open"))
    wait(lambda: named(desktop, say("preview-page-text")), "the Reader did not come back")
    time.sleep(1)
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"before the page",
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
    key("Return")
    wait(lambda: not named(desktop, say("preview-page-text")), "Return in the Reader left it open")
    wait(lambda: query(frame) == "" and chosen(), "the Reader did not return the page to the picker")
    assert clipboard() == b"before the page", "the Reader skipped review"
    key("Return")
    wait(lambda: clipboard() == page.encode(), "the reviewed page was not copied exactly once")


def bibtex_key(key):
    return say("picker-key-origin", key=key, sources=say("key-source-bibtex"))


def single_result(frame, citation, _reopen, _app):
    title = "Synthetic signals"
    expected = citation("Example2026")
    type_text(title)
    wait(lambda: selected(frame, title) and preview(frame, expected), "the selected reference had no APA preview")
    assert query(frame) == title and search_field(frame).queryText().getNSelections() == 0, "results changed Search"
    _, row = next(result_rows(frame, (title,)))
    assert not any(node.getRole() == pyatspi.ROLE_LABEL for node in walk(row)), "the row repeats its name"
    for action in ("picker-add-named", "picker-peek-named"):
        wait(lambda: any(named(item, say(action, name=title), pyatspi.ROLE_PUSH_BUTTON)
                         for _, item in result_rows(frame, (title,))),
             f"the {action} button did not name {title}")

    key("ctrl+a")
    type_text("zznosuchwork")
    key("Return")
    wait(lambda: query(frame) == "zznosuchwork" and named(frame, "0 results"), "the miss did not stay visible")
    assert not preview(frame, expected) and clipboard() == b"clipboard sentinel", "Return used a stale citation"
    key("ctrl+a")
    type_text(title)
    wait(lambda: selected(frame, title) and preview(frame, expected), "the preview did not return")
    detail = bibtex_key("Example2026")
    peek(frame, title, detail)
    key("Escape")
    wait(lambda: query(frame) == title and not named(frame, detail), "closing Peek changed Search")
    click(frame, say("picker-native-copy-citation"))
    wait(lambda: clipboard() == expected.encode(), "Copy Citation did not copy the preview")
    wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "Copy left the picker open")


def peek(frame, title, detail):
    key("75")  # F9 by keycode. By name xdotool also holds Alt on this display.
    wait(lambda: named(frame, title, pyatspi.ROLE_HEADING)
         and any(detail in plain(node.name) for node in walk(frame) if node.getRole() == pyatspi.ROLE_LABEL),
         f"Peek did not show {title} and {detail}")
    assert search_field(frame), "Peek took focus from Search"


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
    citekey = "reed2025maps" if rank[1] == second else "vale2024lanterns"
    expected = citation(citekey)

    # Peek belongs to the row under the pointer, even when another row is selected.
    row = next(row for name, row in result_rows(frame, rank) if name == rank[1])
    box = row.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
    window = output("xdotool", "getactivewindow")
    output("xdotool", "mousemove", "--window", window, str(box.x + box.width // 2), str(box.y + box.height // 2),
           "click", "3")
    wait(lambda: named(frame, rank[1], pyatspi.ROLE_HEADING), "the menu did not name the clicked row")
    click(frame, say("palette-peek"))
    detail = bibtex_key(citekey)
    wait(lambda: named(frame, detail), "Peek opened the wrong reference")
    key("Escape")
    wait(lambda: query(frame) == "Vale" and not named(frame, detail), "closing Peek did not return focus to Search")
    assert selected(frame, rank[0]), "Peek changed the selection"

    key("Down")
    wait(lambda: selected(frame, rank[1]) and preview(frame, expected), "Down did not preview the next work")
    key("Return")
    wait(lambda: clipboard() == expected.encode(), "Down then Return did not copy the next result")
    print(f"Down then Return copied the next result: {expected}")


def choose_format(frame, query, name):
    click(frame, say("picker-change-format"))
    filter_menu(frame, "picker-format-label", query)
    wait(lambda: marked(frame, name), f"Format did not select {name}")


def format_once(frame, _citation, reopen, _app):
    title = "Maps of islands that drift"
    type_text("maps")
    wait(lambda: selected(frame, title), "Maps was not selected")
    choose_format(frame, "pandoc", "Pandoc")
    key("Down")
    wait(lambda: marked(frame, say("output-name-pandoc-bare")), "Down did not select Pandoc without brackets")
    ATTEMPT.look()
    key("Return")
    wait(lambda: query(frame) == "maps" and selected(frame, title) and named(frame, say("output-name-pandoc-bare"))
         and showing(frame, "@reed2025maps"),
         "choosing a key format lost the selected reference or the query")
    key("Return")
    wait(lambda: clipboard() == b"@reed2025maps", "Pandoc copied the wrong key")
    frame = reopen()
    type_text("maps")
    wait(lambda: named(frame, "APA") and preview(frame, "(Reed & Vale, 2025)"), "the next citation did not use APA")


def bundled_format(frame, _citation, reopen, query_text, format_query):
    title = "Shorelines in motion: sediment, memory and the invented coast"
    edition = "Chicago Manual of Style 17th edition (author-date)"
    expected = "(Okafor and Lin 2019)"
    type_text(query_text)
    wait(lambda: selected(frame, title) and preview(frame, "(Okafor & Lin, 2019)"), "the shore citation was absent")
    choose_format(frame, format_query, say("output-name-chicago-author-date"))
    wait(lambda: named(frame, edition, pyatspi.ROLE_PUSH_BUTTON), "the bundled Chicago edition was absent")
    key("ctrl+a")
    type_text("chicago 17th author-date")
    wait(lambda: marked(frame, edition) and not named(frame, say("output-name-chicago-author-date")),
         "multi-term search did not narrow the Chicago choices")
    ATTEMPT.look()
    key("Return")
    wait(lambda: query(frame) == query_text and selected(frame, title) and preview(frame, expected),
         "the selected edition did not format the chosen work")
    key("Return")
    wait(lambda: clipboard() == expected.encode(), "the bundled edition did not copy the preview")
    frame = reopen()
    type_text(query_text)
    wait(lambda: named(frame, "APA") and preview(frame, "(Okafor & Lin, 2019)"), "the next citation did not use APA")


def tab_to(node, label, window=None):
    """Moves keyboard focus to `node` with Tab, as a keyboard user would: GTK gives
    list and switch rows no accessible action, and window coordinates differ by display."""
    window = window or say("onboarding-title")
    found = output("xdotool", "search", "--onlyvisible", "--name", f"^{window}$").split()
    if found:
        subprocess.run(["xdotool", "windowfocus", "--sync", found[0]], check=False,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
    tab_until(node, label)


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
    rows = wait(lambda: [index for index in range(sidebar.childCount)
                         if plain(sidebar.getChildAtIndex(index).name) == say(page)],
                f"{say(page)} did not arrive from the engine")
    assert sidebar.querySelection().selectChild(rows[0]), f"{say(page)} could not be selected"
    return settings


def external_paste_setting(desktop, binary, environment):
    settings = citing_settings(desktop, output(binary, "--application-id"), environment)
    label = say("general-paste-label")
    def paste_switch(value):
        # A refresh can replace the AT-SPI object as well as its checked state.
        return next((node for node in walk(settings) if plain(node.name) == label
                     and node.getRoleName() in ("switch", "toggle button")
                     and node.getState().contains(pyatspi.STATE_SHOWING)
                     and node.getState().contains(pyatspi.STATE_CHECKED) == value), None)

    wait(lambda: paste_switch(False), "the Paste switch was missing")
    for value in (True, False):
        output(binary.with_name("ibis"), "settings", "set", "paste", str(value).lower(), env=environment)
        wait(lambda: paste_switch(value), "an external settings change did not reach the open Paste switch")
    key("Escape")


def enable_paste(desktop, app_id, environment):
    settings = citing_settings(desktop, app_id, environment)
    click(settings, say("general-paste-label"))
    wait(lambda: any('"paste": true' in config.read_text()
                     for config in Path(environment["IBIS_CONFIG_DIR"]).rglob("settings.json")),
         "the Paste setting was not saved")
    return settings


def bibliography_delivery(frame, citation, reopen, _app):
    title = "A Gazetteer of Invented Harbours"
    action = say("picker-deliver-entry")
    expected = citation("muller2019", "--style", "apa", "--bibliography")
    type_text("harbour")
    wait(lambda: selected(frame, title) and preview(frame, "(Müller & Nuñez, 2019)"),
         "the APA citation did not appear")
    click(frame, say("picker-commands"))
    filter_menu(frame, "picker-commands", action.lower())
    wait(lambda: marked(frame, action), "the bibliography command was not selected")
    ATTEMPT.look()
    key("Return")
    wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "copying the bibliography left the picker open")
    wait(lambda: clipboard("UTF8_STRING").rstrip(b"\r\n") == expected.encode(),
         "the bibliography did not reach the clipboard")
    for target in ("text/html", "text/rtf"):
        assert title.encode() in clipboard(target), f"the bibliography was missing from {target}"
    frame = reopen()
    wait(lambda: query(frame) == "", "the next summon did not start with an empty, focused Search")


def enter_keys(frame, _citation, reopen, _app):
    title = "Lantern gardens and the rhythm of imaginary cities"
    second = "Maps of islands that drift"
    type_text("lantern")
    wait(lambda: selected(frame, title), "Lantern was not selected")
    key("ctrl+a", "ctrl+c")
    wait(lambda: clipboard() == b"lantern", "Ctrl+C did not copy the selected words")
    assert query(frame) == "lantern", "copying words left Search"

    key("alt+Return")
    wait(lambda: focused_field(frame, "locator-page"), "Alt+Return did not focus Page")
    type_text("12")
    key("Tab")
    wait(lambda: focused_field(frame, "citation-details-prefix"), "Tab did not reach Text before")
    type_text("see")
    key("Tab")
    wait(lambda: focused_field(frame, "citation-details-suffix"), "Tab did not reach Text after")
    type_text("note")
    first = "(see Vale, 2024, p. 12 note)"
    wait(lambda: preview(frame, first), "the page did not reach the citation")
    key("Escape")
    wait(lambda: query(frame) == "lantern" and preview(frame, first), "leaving Details lost the page")
    key("shift+Return")
    wait(lambda: query(frame) == "" and preview(frame, first), "adding the reference lost its page")
    type_text("maps")
    wait(lambda: selected(frame, second), "Maps was not selected")
    key("shift+Return")
    both = "(Reed & Vale, 2025; see Vale, 2024, p. 12 note)"
    wait(lambda: query(frame) == "" and preview(frame, both), "Shift+Return did not keep both references")
    with ATTEMPT.step("undo") as look:
        key("ctrl+z")
        wait(lambda: preview(frame, first), "Undo did not restore the citation with its page")
        look()
        key("ctrl+shift+z")
        wait(lambda: preview(frame, both), "Redo did not restore both references")
    key("Return")
    wait(lambda: clipboard() == both.encode(), "Return did not cite both works with the page")
    frame = reopen()
    wait(lambda: query(frame) == "" and not preview(frame, both), "the citation was still open after Return")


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
        notices = (say("claim-addition-back"), say("claim-detached", file="tide.pdf"))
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
        wait(lambda: query(self.frame) == "", "Search was not empty")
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

    def library_again(self):
        output("xdotool", "windowactivate", "--sync", self.xid)
        # The old library stays, with its search, until the engine has opened the new one. That
        # clears Search, and words typed before then with it.
        wait(lambda: self.field(say("picker-search-label")).queryText().getText(0, -1) == "",
             "the Library did not follow the picker to its new library")

    def open_library_dialog(self):
        self.picker()
        command(self.frame, say("picker-choose-library-menu"))
        take_way(self.frame, say("choice-library-file"))

    def choose_library(self, file):
        self.pick(file, say("picker-open-library"))

    def switch(self, file):
        self.open_library_dialog()
        self.choose_library(file)
        wait(lambda: search_field(self.frame), "choosing a library did not return to Search")

    def listed(self, *titles):
        try:
            return [title for title, _ in result_rows(self.frame, titles)]
        except GLib.Error:
            return []  # The list changed while it was read. The caller asks again.

    def cited(self, seconds=15):
        if until(self.clipboard_written, seconds=seconds):
            text = clipboard().decode()
            assert text, "Return left the clipboard empty"
            return text


class PickerHands:
    """The picker as the steps every system shares use it. It needs `binary`, `environment` and `desktop`."""

    def reopened(self):
        """The picker, opened again as a person does. Gives the words in its search."""
        subprocess.run([self.binary], env=self.environment, check=True, timeout=5)

        def on_its_search():
            # The Library's window has the same name.
            for window in output("xdotool", "search", "--onlyvisible", "--name", "^Ibis$").split():
                subprocess.run(["xdotool", "windowactivate", window], stderr=subprocess.DEVNULL, timeout=5)
                # Without a library to search the picker has no results, so it is known by its search.
                if frame := until(lambda: next((frame for frame in walk(self.desktop)
                                                if frame.getRole() == pyatspi.ROLE_FRAME and plain(frame.name) == "Ibis"
                                                and search_field(frame)), None), seconds=1):
                    return frame
            return None
        self.frame = wait(on_its_search, "the picker did not open on its search")
        return query(self.frame)

    def picked(self, words):
        """What the picker shows for a search: the words of its first result, and of everything."""
        self.reopened()
        key("ctrl+a")
        type_text(words)

        def shown():
            try:
                nodes = [node for node in walk(self.frame) if node.name and node.getState().contains(pyatspi.STATE_SHOWING)]
                first = next((plain(node.name) for node in nodes if node.getRole() == pyatspi.ROLE_LIST_ITEM), "")
                return first, "\n".join(plain(node.name) for node in nodes)
            except GLib.Error:
                return None
        last = None

        def settled():
            nonlocal last
            before, last = last, shown() if query(self.frame) == words else None
            GLib.usleep(300_000)
            return last if last == before else None
        return wait(settled, f"the picker did not settle on {words}")

    def close_picker(self):
        key("Escape", "Escape")


class SettingsWindow(PickerHands):
    """The Settings window's hands for the steps every system shares: settings_try.run."""

    def __init__(self, binary, environment):
        self.binary, self.environment = binary, environment
        self.app_id = output(binary, "--application-id", env=environment).strip()
        self.desktop = pyatspi.Registry.getDesktop(0)
        self.app = None
        self.start()

    def start(self):
        self.app = subprocess.Popen([self.binary], env=self.environment)
        picker_window(self.app)
        self.open()

    def open(self):
        output("gapplication", "action", self.app_id, "settings", env=self.environment)
        self.window = wait(lambda: next((node for node in walk(self.desktop) if node.getRole() == pyatspi.ROLE_FRAME
                                         and plain(node.name) == say("shortcuts-command-settings")
                                         and node.getState().contains(pyatspi.STATE_SHOWING)), None), "Settings did not open")
        self.xid = output("xdotool", "search", "--onlyvisible", "--name", f"^{say('shortcuts-command-settings')}$").splitlines()[0]
        output("xdotool", "windowactivate", "--sync", self.xid)
        self.field, self.words = wait(lambda: named(self.window, say("settings-search"), pyatspi.ROLE_ENTRY),
                                      "Settings has no search"), ""

    def stop(self):
        if self.app.poll() is None:
            output("gapplication", "action", self.app_id, "quit", env=self.environment)
            self.app.wait(timeout=10)

    def restart(self):
        self.stop()
        self.start()

    def reopened(self):
        output("xdotool", "windowminimize", self.xid)
        return super().reopened()

    def sidebar(self, name):
        """A list beside the page. The one that isn't in use is not there. A page can have a thousand parts."""
        return next((node for node in walk(self.field.parent) if node.getRole() == pyatspi.ROLE_LIST
                     and plain(node.name) == name), ())

    def nodes(self):
        return (node for node in walk(self.window) if node.getState().contains(pyatspi.STATE_SHOWING))

    def search(self, words):
        # Curly quotes and such aren't on every keyboard, and search passes over them.
        self.words = " ".join(re.findall(r"[\w.-]+", words))
        key("ctrl+f", "ctrl+a")
        field = self.field
        wait(lambda: field.getState().contains(pyatspi.STATE_FOCUSED), "Ctrl+F did not reach the search")
        type_text(self.words)
        wait(lambda: field.queryText().getText(0, -1) == self.words, f"the search did not take {self.words}")

    def hits(self):
        """What the search offers now: a row's name and its page."""
        try:
            found = self.sidebar(say("settings-matching", value=self.words))
            labels = [[plain(node.name) for node in walk(row) if node.getRole() == pyatspi.ROLE_LABEL and node.name]
                      for row in found if row and row.getRole() == pyatspi.ROLE_LIST_ITEM]
            return [(label[0], label[1]) for label in labels if len(label) > 1]
        except GLib.Error:
            return []  # The list changed while it was read.

    def open_hit(self, label, page):
        nth = self.hits().index((label, page))
        key("Down", *["Down"] * nth, "Return")

    def focused(self):
        return next((node for node in self.nodes() if node.getState().contains(pyatspi.STATE_FOCUSED)), None)

    def landed(self):
        """The row that has the keyboard and the page that is open."""
        try:
            tabs = self.sidebar(say("shortcuts-command-settings"))
            page = next((plain(row.name) for row in tabs if row.getState().contains(pyatspi.STATE_SELECTED)), None)
            node = self.focused()
            # A row and the control in it carry the same name; an icon button in a row has its own.
            # A part without a row, such as the version, is known by its first words.
            while node and node.parent and node != self.window:
                if node.getRole() in (pyatspi.ROLE_LIST_ITEM, pyatspi.ROLE_COMBO_BOX) and node.name:
                    return plain(node.name), page
                words = [text for text in walk(node) if text.getRole() == pyatspi.ROLE_LABEL
                         and text.name and text.parent.getRole() != pyatspi.ROLE_PUSH_BUTTON]
                if words and node.getRole() == pyatspi.ROLE_GROUPING:
                    return plain(words[0].name), page
                node = node.parent
            return None, page
        except GLib.Error:
            return None

    def value(self, label):
        """What the row shows: a switch's state or the words of the choice."""
        for node in self.nodes():
            if plain(node.name) != label:
                continue
            role = node.getRoleName()
            if role in ("switch", "toggle button", "check box"):
                return node.getState().contains(pyatspi.STATE_CHECKED)
            if role == "combo box":
                chosen = next((item for item in walk(node) if item.getRole() == pyatspi.ROLE_LIST_ITEM), None)
                return next((plain(text.name) for text in walk(chosen) if text.name), None) if chosen else None
            if role in ("grouping", "radio group"):
                options = [item for item in walk(node) if item.getRole() == pyatspi.ROLE_RADIO_BUTTON]
                # A group of rows can have the name of its first one.
                if options and not any(item.getRole() == pyatspi.ROLE_LIST_ITEM for item in walk(node)):
                    return next((plain(item.name) for item in options
                                 if item.getState().contains(pyatspi.STATE_CHECKED)), None)
        return None

    def turn(self, label):
        key("space")

    def choose(self, label, options, wanted):
        """With the keyboard, from the row the search landed on."""
        def on():
            node = self.focused()
            return node and next((plain(text.name) for text in walk(node) if text.name), None)

        if self.focused().getRole() == pyatspi.ROLE_COMBO_BOX:
            key("space")
            move, back, done = "Down", "Up", "Return"
            wait(lambda: on() in options, f"{label} did not open its choices")
        else:
            key("Tab")
            move, back, done = "Right", "Left", "space"
            wait(lambda: on() in options, f"Tab did not reach the choices of {label}")
        # In a list that has just opened, the first press can stay on the row it is on.
        for _ in range(2 * len(options)):
            if (now := on()) == wanted:
                break
            key(move if options.index(now) < options.index(wanted) else back)
            until(lambda: on() in options and on() != now, seconds=.5)
        assert on() == wanted, f"the arrow keys did not reach {wanted} in {label}"
        key(done)

    def picture(self, path):
        ATTEMPT.screen(path)


class WelcomeWindow(PickerHands):
    """Welcome's hands for welcome_try.run: the keyboard, and never the mouse or a widget's own action."""

    def __init__(self, binary, environment, folder):
        self.binary, self.environment, self.folder = binary, environment, folder
        self.desktop = pyatspi.Registry.getDesktop(0)
        self.app = subprocess.Popen([binary], env=environment)
        self.window = wait(lambda: named(self.desktop, say("onboarding-title"), pyatspi.ROLE_FRAME), "Welcome did not open")

    def shows(self, words):
        return any(words in plain(node.name) and node.getState().contains(pyatspi.STATE_SHOWING) for node in walk(self.window))

    def press(self, label):
        button = wait(lambda: next((node for node in walk(self.window) if plain(node.name) == label
                                    and node.getRole() in (pyatspi.ROLE_PUSH_BUTTON, pyatspi.ROLE_LIST_ITEM)
                                    and node.getState().contains(pyatspi.STATE_SHOWING)), None), f"Welcome has no {label}")
        tab_to(button, label)
        key("Return")

    def practice(self, words):
        self.frame = wait(lambda: (frame := showing_picker(self.desktop)) and search_field(frame) and frame,
                          "Welcome did not open the picker")
        type_text(words)
        wait(lambda: showing(self.frame, words.split()[0]) and named(self.frame, "Return"), f"{words} had no preview")
        key("Return")
        wait(lambda: not showing_picker(self.desktop), "the practice picker stayed open")

    def style(self, name):
        styles = wait(lambda: next((node for node in walk(self.window) if node.getRole() == pyatspi.ROLE_COMBO_BOX
                                    and node.getState().contains(pyatspi.STATE_SENSITIVE)), None), "no practice styles")
        tab_to(next(node for node in walk(styles) if node.getRole() == pyatspi.ROLE_TOGGLE_BUTTON), say("welcome-style-title"))
        key("space")
        wait(lambda: named(self.window, name), "the style menu did not open")
        key("Down", "Return")

    def choose_library(self, file):
        self.press(say("choice-library-file"))
        LibraryPage.pick(self, file, say("picker-open-library"))

    def closed(self):
        return not self.window.getState().contains(pyatspi.STATE_SHOWING)


class MenuPicker(PickerHands):
    """The picker's hands for menus_try.run. Each command gets an Ibis that has just been installed."""
    OPENS = ("x-scheme-handler/https", "x-scheme-handler/http", "text/x-bibtex", "application/pdf", "text/plain",
             "inode/directory")

    def __init__(self, binary):
        self.binary, self.app, self.profile = binary, None, None
        self.desktop = pyatspi.Registry.getDesktop(0)

    def stop(self):
        if self.app:
            stop_app(self.app, self.environment)
            self.app = None
            self.profile.cleanup()

    def fresh(self):
        self.stop()
        self.profile = tempfile.TemporaryDirectory(prefix="ibis-gtk-menu-", ignore_cleanup_errors=True)
        folder = Path(self.profile.name)
        self.environment = isolated_environment(folder)
        shelf = folder / "Invented shelf.bib"
        shelf.write_text(menus_try.SHELF, encoding="utf-8")
        shutil.copy(ROOT / "fixtures/native-macos/tidal-notebook.pdf", folder / "Lantern tides.pdf")
        settings = folder / "com.ibiscite.ibis.nightly/settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text(json.dumps({"schema_version": 2, "library": {"bibtex": str(shelf)}}))
        # What Ibis hands to other apps is written down instead of opened.
        self.handed = folder / "handed"
        self.handed.touch()
        (folder / "applications").mkdir()
        (folder / "applications/invented.desktop").write_text(
            f'[Desktop Entry]\nType=Application\nName=Invented reader\nExec=/bin/sh -c "echo %u >> {self.handed}"\n'
            f"MimeType={';'.join(self.OPENS)};\n")
        (folder / "mimeapps.list").write_text(
            "[Default Applications]\n" + "".join(f"{kind}=invented.desktop\n" for kind in self.OPENS))
        subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"before the command", check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
        self.app = subprocess.Popen([self.binary], env=self.environment)
        self.reopen()

    def reopen(self):
        self.window = picker_window(self.app)
        output("xdotool", "windowactivate", "--sync", self.window)
        self.frame = wait(lambda: (frame := showing_picker(self.desktop)) and search_field(frame) and frame,
                          "the picker did not open on its search")

    def again(self):
        if self.closed():
            subprocess.run([self.binary], env=self.environment, check=True, timeout=5)
        self.reopen()

    def lose_library(self):
        """The library's file goes while Ibis isn't looking, as after moving it to another folder."""
        (Path(self.profile.name) / "Invented shelf.bib").rename(Path(self.profile.name) / "Moved shelf.bib")
        stop_app(self.app, self.environment)
        self.app = subprocess.Popen([self.binary], env=self.environment)
        self.reopen()

    def alive(self):
        return self.app.poll() is None

    def closed(self):
        return not showing_picker(self.desktop)

    def query(self):
        return query(self.frame)

    def press(self, chord):
        key(chord)

    def move(self):
        output("xdotool", "windowmove", "--sync", self.window, "40", "60")

    def find(self, name):
        title = {"tides": "Lantern tides", "ledger": "Lantern ledger"}[name]
        type_text(title)
        wait(lambda: query(self.frame) == title and selected(self.frame, title) and named(self.frame, "Return"),
             f"{title} was not found")

    def menu(self):
        wait(lambda: search_field(self.frame), "the picker was not back on its search")
        key("ctrl+k")
        wait(lambda: focused_field(self.frame, "picker-commands"), "Commands did not take focus")

    def offered(self):
        """Each command, with whether it is on and what a grey one says of itself."""
        def read():
            heading = next(node for node in walk(self.frame) if node.getRole() == pyatspi.ROLE_HEADING
                           and plain(node.name) == say("picker-commands"))
            return {plain(node.name): (node.getState().contains(pyatspi.STATE_CHECKED),
                                       "" if node.getState().contains(pyatspi.STATE_SENSITIVE) else plain(node.description))
                    for node in walk(heading.parent) if node.getRole() == pyatspi.ROLE_PUSH_BUTTON and node.name}
        self.menu()
        return wait(read, "the menu could not be read")

    def mark(self, label):
        """What the menu itself says of a command: whether it is on, and why it is grey."""
        self.again()
        said = self.offered().get(label)
        key("Escape")
        wait(lambda: search_field(self.frame), "Escape did not close the menu")
        return said

    def run(self, label):
        self.menu()
        type_text(" ".join(re.findall(r"[\w.-]+", label)))
        for _ in range(12):
            with suppress(AssertionError):
                wait(lambda: marked(self.frame, label), "", seconds=.4)
                key("Return")
                return
            key("Down")
        raise AssertionError(f"the menu did not find {label}")

    def seen(self):
        shown = {("handed over", self.handed.read_text()), ("clipboard", clipboard().decode("utf-8", "replace"))}
        def asked(*arguments):
            return subprocess.run(["xdotool", *arguments], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
                                  timeout=5).stdout.split()
        windows = asked("search", "--onlyvisible", "--pid", str(self.app.pid))
        for window in windows:  # The number of a window changes when it is made again, its place doesn't.
            place = asked("getwindowgeometry", window)
            shown.add(("windows", " ".join(place[2:4])))
        if field := not self.closed() and search_field(self.frame):  # Larger text makes it higher.
            box = field.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
            shown.add(("size", f"{box.width} by {box.height}"))
        for node in walk(self.desktop):
            try:
                if node.name and node.getState().contains(pyatspi.STATE_SHOWING):
                    shown.add((node.getRoleName(), plain(node.name)))
            except GLib.Error:
                pass  # It went away while it was read.
        return shown


class WindowMenus(MenuPicker):
    """The menus of the Library, Documents and PDF windows: every button that says it opens one, and the menu of a row."""
    ITEMS = (pyatspi.ROLE_MENU_ITEM, pyatspi.ROLE_CHECK_MENU_ITEM, pyatspi.ROLE_RADIO_MENU_ITEM)

    def again(self):
        """Back in the window, with its menus closed."""
        output("xdotool", "windowactivate", "--sync", self.xid)

    def library(self):
        self.page = LibraryPage(self.profile.name, self.app, None, None)
        self.window, self.xid = self.page.window, self.page.xid
        wait(self.page.rows, "the Library listed nothing")

    def choose(self):
        self.library()
        def chosen():
            self.page.click_row("Lantern tides")
            time.sleep(.3)
            return named(self.window, say("home-library-selection", selected="1", total="2"))
        wait(chosen, "the reference was not chosen")

    def document(self):
        path = Path(self.profile.name) / "Invented essay.md"
        path.write_text("Tides rise [@tides].\n", encoding="utf-8")
        self.library()
        subprocess.run([self.binary, str(path)], env=self.environment, check=True, timeout=5)
        wait(lambda: self.page.shown(path.name) or self.page.shown(path.stem), "the document did not open")

    def reader(self):
        self.find("tides")
        MenuPicker.run(self, say("preview-open"))
        self.window = wait(lambda: next((frame for frame in walk(self.desktop) if frame.getRole() == pyatspi.ROLE_FRAME
                                         and named(frame, say("preview-next-page"))), None), "the PDF did not open")
        self.xid = output("xdotool", "getactivewindow")

    def words(self):
        """The first line of the page, chosen with the mouse."""
        self.reader()
        output("xdotool", "mousemove", "--window", self.xid, "392", "292", "mousedown", "1", "mousemove", "--window",
               self.xid, "600", "292", "mousemove", "--window", self.xid, "812", "292", "mouseup", "1")
        copy = f"{say('preview-window')} › {say('preview-copy')}"
        wait(lambda: not self.mark(copy)[1], "no words were chosen")

    def nodes(self, *roles):
        """What the window shows of these roles. A page that is drawn again meanwhile is read once more."""
        for _ in range(20):
            with suppress(GLib.Error):
                return [node for node in walk(self.window) if node.getRole() in roles
                        and node.getState().contains(pyatspi.STATE_SHOWING)]
            time.sleep(.1)
        raise AssertionError("the window could not be read")

    def menus(self):
        """Each button that opens a menu, by name."""
        return {plain(node.name or node.parent.name): node for node in self.nodes(pyatspi.ROLE_TOGGLE_BUTTON)
                if node.getState().contains(pyatspi.STATE_HAS_POPUP) and node.getState().contains(pyatspi.STATE_SENSITIVE)}

    def items(self):
        return self.nodes(*self.ITEMS)

    def open(self, *path):
        """The items of the menu PATH leads to."""
        wait(lambda: not self.items(), "a menu stayed open")
        button = wait(lambda: self.menus().get(path[0]), f"{path[0]} is gone")
        button.queryAction().doAction(0)
        shown = wait(self.items, f"{path[0]} opened nothing")
        for name in path[1:]:
            click(self.window, name, item=True)
            before = {plain(node.name) for node in shown}
            shown = wait(lambda: (now := self.items()) and {plain(node.name) for node in now} != before and now,
                         f"{name} opened nothing")
        return shown

    def close(self):
        for _ in range(4):
            if not self.items():
                return
            key("Escape")
            time.sleep(.15)
        raise AssertionError("the menu did not close")

    def offered(self):
        found = {}

        def read(*path):
            inside = []
            for node in self.open(*path):
                state, name = node.getState(), plain(node.name)
                if name == path[-1]:
                    continue  # The way back to the menu above.
                if state.contains(pyatspi.STATE_HAS_POPUP):
                    inside.append(name)
                else:
                    found[" › ".join((*path, name))] = self.said(node)
            self.close()
            for name in inside:
                read(*path, name)
        for button in self.menus():
            read(button)
        return found

    def said(self, node):
        """Whether an item is on, and why it is grey."""
        return (node.getState().contains(pyatspi.STATE_CHECKED),
                "" if node.getState().contains(pyatspi.STATE_SENSITIVE) else "it stayed grey")

    def mark(self, label):
        self.again()
        *path, name = label.split(" › ")
        if path[0] not in self.menus():
            return None
        said = next((self.said(node) for node in self.open(*path) if plain(node.name) == name), None)
        self.close()
        return said

    def run(self, label):
        *path, name = label.split(" › ")
        self.open(*path)
        click(self.window, name, item=True)


def check_matches(app, look):
    citations = {"Quartzite atlas": "(Taylor, 2026)", "A quartz census": "(Vale, 2020)",
                 "Basalt notes, east": "(Okoro, 2021)", "Basalt notes, west": "(Fen, 2021)"}
    atlas, census, east, west = citations

    def pair(*titles):
        def found():
            rows = app.listed(*citations)
            return sorted(rows) == sorted(titles) and rows
        return wait(found, f"missing results for {titles}")

    def cite(expected, quick=False):
        if quick:
            key("Return")
            sent = app.cited(1.5)
            if sent:
                assert sent == expected, f"early Return copied {sent!r} instead of {expected!r}"
                return
        wait(lambda: preview(app.frame, expected), f"missing preview of {expected}")
        key("Return")
        actual = app.cited()
        assert actual == expected, f"Return copied {actual!r} instead of {expected!r}"

    # Exercise GTK's queued Return both during typing and after moving by keyboard.
    # The engine tests cover the different query, locator and separator spellings.
    app.picker()
    type_text("quar")
    pair(atlas, census)
    type_text("tz")
    cite(citations[census], quick=True)

    app.picker()
    type_text("quart, p. 23")
    _, second = pair(atlas, census)
    key("Down")
    page = citations[second][:-1] + ", p. 23)"
    wait(lambda: preview(app.frame, page), "Down did not select the second work with its page")
    look(app.picture)
    key("BackSpace")
    type_text("5; okoro")
    cite("(Okoro, 2021; " + page[1:].replace("23", "25"), quick=True)

    for order in ("picker-sort-by-year", "picker-sort-by-relevance"):
        app.picker()
        type_text("mineral")
        _, second = pair(atlas, census)
        key("Down")
        wait(lambda: selected(app.frame, second), "the second result was not selected")
        command(app.frame, say(order))
        wait(lambda: query(app.frame) == "mineral" and selected(app.frame, second), "sorting lost the selection")
        cite(citations[second])

    app.picker()
    type_text("@atlas; @nobody2020; okoro")
    wait(lambda: showing(app.frame, "nobody2020") and named(app.frame, atlas),
         "the missing key and the matched work were not identified together")
    key("Return")
    assert not app.cited(1.5), "Return cited with a key missing"

    app.picker()
    type_text("basalt")
    first, _ = pair(east, west)
    app.picker()
    type_text("basalt")
    cite(citations[first], quick=True)


def library_page(_frame, _citation, reopen, app):
    with tempfile.TemporaryDirectory() as folder, clipboard_writes() as watch:
        check_library(LibraryPage(folder, app, reopen, watch), ATTEMPT.step)


def check_library(app, step):
    """The shared Library journey with the current picker's switch and citation steps."""
    shelf = app.folder / "Invented empty shelf.bib"
    with step("library-switch") as look:
        shelf.write_text("", encoding="utf-8")
        app.switch(shelf)
        type_text("lantern")
        wait(lambda: query(app.frame) == "lantern" and named(app.frame, "0 results"),
             "the old library still answered after switching to the empty one")
        look(app.picture)
        key("Escape")
        wait(lambda: query(app.frame) == "", "Escape did not clear Search")
    library_edits(app, step, shelf)
    with step("matches", alone=True) as look:
        check_matches(app, look)
    with step("library-left", alone=True) as look:
        left_library(app, look, app.switch)
    with step("library-undo", alone=True) as look:
        refused_undo(app, look, app.switch)
    with step("library-outside", alone=True) as look:
        saved_over(app, look, app.switch)
    with step("library-share", alone=True) as look:
        share_by_tab(app, look)
    with step("picker-typed", alone=True) as look:
        # What is typed before the chosen library has opened is a search in that library.
        shelf = app.folder / "Invented slow shelf.bib"
        shelf.write_text("@book{slow, title = {Invented pebble ledger}, year = {2025}}\n", encoding="utf-8")
        for words in ("pebble", "ledger"):  # The second time there is a search from before, which must go.
            app.open_library_dialog()
            with app.engine_held():
                app.choose_library(shelf)
                type_text(words)
            until(lambda: app.listed("Invented pebble ledger"), f"{words}, typed while the library opened")
        look(app.picture)


def share_by_tab(app, look):
    """Tab alone reaches every control of a card with several of them."""
    app.choose("Paper coast and DNA")
    app.tool(say("home-share-action"))
    wait(lambda: app.shown(say("home-share-as")), "Share did not open")
    tab_until(app.shown(say("home-share-as"))[0], "As")
    key("space")
    wait(lambda: app.shown(say("home-share-bundle")), "As did not open from the keyboard")
    key("End", "Return")
    files = say("home-share-files")
    wait(lambda: app.shown(files), "Share did not offer a pack")
    look(app.picture)
    reached = set()
    for _ in range(25):
        reached |= {plain(node.name) for node in walk(app.window) if node.getState().contains(pyatspi.STATE_FOCUSED)}
        key("Tab")
    controls = {say("intent-style"), files, *map(say, ("home-share-as", "home-share-pdfs", "home-share-folder", "home-share-to",
                                                       "home-copy-pack", "preview-save-as"))}
    assert controls <= reached, f"Tab did not reach {', '.join(sorted(controls - reached))}"
    key("Escape")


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
    wait(lambda: search_field(frame), "practice Search did not take focus")
    type_text(query)
    wait(lambda: showing(frame, query.split()[0]) and named(frame, "Return"), "practice had no preview to confirm")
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
                wait(lambda: query(showing_picker(desktop)) == "", "Escape did not clear practice Search")
                key("Escape")
                wait(lambda: not showing_picker(desktop), "Escape did not cancel practice")
                frame = try_practice(desktop, welcome)
                key("shift+Return")
                wait(lambda: query(frame) == "",
                     "Shift+Enter did not stage the first practice reference")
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
        too_late = lambda before: say("picker-delivery-stopped") in notices()[before:]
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
                    # Find the Projects row, open it with the keyboard and keep an unsent name across a redraw.
                    key("ctrl+f")
                    type_text(say("settings-projects"))
                    wait(lambda: named(settings, say("settings-matching", value=say("settings-projects")),
                                       pyatspi.ROLE_LIST), "search did not return Settings hits")
                    key("Return")

                    def project_focused():
                        for row in walk(settings):
                            if plain(row.name) == say("settings-projects") and row.getRole() == pyatspi.ROLE_LIST_ITEM:
                                if any(item.getState().contains(pyatspi.STATE_FOCUSED) for item in walk(row)):
                                    return True
                        return False

                    wait(project_focused, "Return did not focus the Projects row")
                    key("Return")
                    field = wait(lambda: named(settings, say("settings-project-name"), pyatspi.ROLE_TEXT),
                                 "the project detail did not open")
                    tab_until(field, "project name")
                    draft = "Invented tern"
                    type_text(draft)
                    add = say("settings-project-add")
                    before = wait(lambda: named(settings, add, pyatspi.ROLE_PUSH_BUTTON), "missing project button")
                    output(binary.with_name("ibis"), "settings", "set", "learn_search", "false", env=environment)
                    wait(lambda: (button := named(settings, add, pyatspi.ROLE_PUSH_BUTTON)) and button != before,
                         "the project detail did not refresh")
                    wait(lambda: (entry := focused_field(settings, "settings-project-name"))
                         and entry.queryText().getText(0, -1) == draft, "a refresh lost the draft or its focus")
                    key("Escape")
                    wait(lambda: not named(settings, add, pyatspi.ROLE_PUSH_BUTTON), "Escape did not go back")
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
                    wait(lambda: search_field(frame), "the picker did not focus Search")
                    key("ctrl+a")
                    type_text("Synthetic signals")
                    wait(lambda: named(frame, paste_name(), pyatspi.ROLE_PUSH_BUTTON),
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
                wait(lambda: notices() == [say("picker-delivery-stopped")],
                     "Ibis did not report the stopped paste")
                print("A different clipboard owner during handoff left the editor empty.")

                with ATTEMPT.step("search") as look:
                    frame = open_for_paste()
                    before = clipboard()
                    key("ctrl+a")
                    type_text("zznosuchwork")
                    key("Return")
                    wait(lambda: query(frame) == "zznosuchwork" and named(frame, "0 results"),
                         "Return on a miss did not leave the picker open")
                    assert not editor_text() and clipboard() == before, "Return pasted the previous match"
                    key("ctrl+a")
                    type_text("Synthetic signals")
                    wait(lambda: named(frame, paste_name(), pyatspi.ROLE_PUSH_BUTTON),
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
                        wait(lambda: search_field(frame), "Search was not ready")
                        key("ctrl+a")
                        if missed:
                            type_text("zznosuchwork")
                            wait(lambda: query(frame) == "zznosuchwork" and named(frame, "0 results"),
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
                            wait(lambda: named(frame, paste_name(), pyatspi.ROLE_PUSH_BUTTON),
                                 "Return before the match did not show it")
                            assert editor_text() == there, "Return cited a match that was not on screen"
                            key("Return")
                        return frame, said

                    # A desktop that is too late in giving the editor its keyboard back: Ibis only copies, and says so.
                    try:
                        _, said = cite_at_once(False, lambda: wm.send_signal(signal.SIGSTOP))
                        wait(lambda: too_late(said), "Ibis did not report that the handoff stopped")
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
                        # The editor writes its evidence before GTK sees the completed transfer.
                        # Copy after receipt, still well inside the one-second restore interval.
                        time.sleep(0.1)
                        newer = expected.encode() if missed else b"newer invented copy"
                        copy_text(newer)
                        time.sleep(1.3)  # Beyond the one-second restoration delay.
                        assert clipboard() == newer, "the earlier text replaced a newer copy"
                    # The editor receives Ctrl+V but its requestor exits before
                    # GDK writes the reply. Keep the citation for a later paste.
                    for count, traffic in enumerate((b"", b"formats"), 4):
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
                        cited = (expected * count).join(SENTENCE)
                        wait(lambda: editor_text() == cited, "the delayed reader lost the citation")
                        subprocess.run([binary], env=environment, check=True, timeout=5)
                        output("xdotool", "windowactivate", "--sync", window)
                        frame = wait(lambda: showing_picker(desktop), "the picker did not reopen after the manual paste")
                        wait(lambda: named(frame, say("picker-delivery-no-answer")),
                             "an unconfirmed paste was silently treated as successful")
                        click(frame, say("picker-already-there"))
                        wait(lambda: query(frame) == "" and not named(frame, say("picker-delivery-no-answer")),
                             "confirming the manual paste did not clear the citation")
                        assert editor_text() == cited, "confirming a manual paste pasted again"
                        key("Escape")
                        wait(lambda: not frame.getState().contains(pyatspi.STATE_SHOWING), "Escape left the picker open")
                print(f"X11 Return hid the picker and pasted into the invented editor: {expected}")
                copy_text(b"before Alt+Enter")
                subprocess.run([binary], env=environment, check=True, timeout=5)
                output("xdotool", "windowactivate", "--sync", window)
                frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker did not reopen for copy")
                wait(lambda: query(frame) == "",
                     "the next citation did not start with an empty, focused Search")
                type_text("Synthetic signals")
                wait(lambda: named(frame, paste_name(), pyatspi.ROLE_PUSH_BUTTON),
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
                             (search := search_field(candidate)) and
                             search.getState().contains(pyatspi.STATE_FOCUSED) and candidate,
                             "Search did not regain focus before choosing a share preset")
                key("ctrl+a")
                type_text("Synthetic signals")
                wait(lambda: named(frame, paste_name(), pyatspi.ROLE_PUSH_BUTTON),
                     "automatic paste was missing before choosing a share preset")
                choose_format(frame, "BibTeX", "BibTeX")
                assert named(frame, say("picker-share-formats"), pyatspi.ROLE_HEADING), "no sharing formats"
                key("Return")
                wait(lambda: named(frame, say("picker-native-copy-references"), pyatspi.ROLE_PUSH_BUTTON),
                     "the engine did not replace Paste with Copy References")
                key("Return")
                wait(lambda: clipboard().startswith(b"@book{Example2026,"), "Return did not copy the BibTeX export")
                assert editor_text() == cited, "the share preset pasted into the editor"
                print("Return copied BibTeX with automatic paste enabled.")

                # Use the same invented reference and editor for Share from the draft.
                frame = open_for_paste()
                key("shift+Return")
                wait(lambda: query(frame) == "" and preview(frame, expected), "Share had no staged reference")
                key("ctrl+k")
                share = say("home-share-references")
                filter_menu(frame, "picker-commands", share.lower())
                wait(lambda: marked(frame, share), "the draft did not offer Share")
                key("Return")

                def focused_as():
                    return next((node for node in walk(desktop) if plain(node.name) == say("home-share-as")
                                 and node.getState().contains(pyatspi.STATE_FOCUSED)), None)

                row = wait(focused_as, "Share did not focus As")
                card = row
                while card.getRole() not in (pyatspi.ROLE_DIALOG, pyatspi.ROLE_FRAME):
                    card = card.parent
                assert named(card, say("intent-style")), "the style choice has no accessible name"
                key("space")
                wait(lambda: named(card, say("picker-peek-citation")), "As did not open from the keyboard")
                key("Down", "Return")
                wait(lambda: focused_as() and named(card, expected, pyatspi.ROLE_LABEL),
                     "choosing Citation lost focus or did not update the preview")
                click(card, say("preview-save-as"))
                click(desktop, say("home-export-rich-text"))
                title = say("preview-save-as")
                dialog = wait(lambda: output("xdotool", "search", "--onlyvisible", "--name", f"^{title}$"),
                              "the file dialog did not open for Rich Text")
                output("xdotool", "windowactivate", "--sync", dialog)
                key("Escape")
                wait(lambda: named(card, expected, pyatspi.ROLE_LABEL)
                     and (save := named(card, title, pyatspi.ROLE_PUSH_BUTTON))
                     and save.getState().contains(pyatspi.STATE_SENSITIVE),
                     "cancelling Save As lost the preview or left the buttons disabled")
                assert clipboard().startswith(b"@book{Example2026,"), "choosing a format changed the clipboard"
                tab_until(named(card, say("home-copy-pack"), pyatspi.ROLE_PUSH_BUTTON), "Copy")
                key("space")
                wait(lambda: clipboard("UTF8_STRING") == expected.encode(), "Share copied a different citation")
                for target in ("text/html", "text/rtf"):
                    assert b"Taylor" in clipboard(target), f"Share omitted the citation from {target}"
                assert editor_text() == cited, "Share pasted into the editor"
            finally:
                if daemon := daemon_pid(environment["XDG_RUNTIME_DIR"]):
                    os.kill(daemon, signal.SIGTERM)
                for process in (app, writer):
                    if process.poll() is None:
                        process.terminate()
                        process.wait(timeout=5)


class WaylandDriver:
    def __init__(self, desktop):
        self.hyprland = desktop == "hyprland"
        self.title = say("picker-native-app")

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
        search = search_field(frame)
        if not search:
            return None
        if self.hyprland:
            front = json.loads(output("hyprctl", "-j", "activewindow"))
            if front.get("pid") != pid or front.get("xwayland"):
                return None
            assert front["floating"], "Hyprland tiled the picker"
        return frame


def wayland_check(binary, desktop_name, shortcut, paste):
    app_id = output(binary, "--application-id")
    driver = WaylandDriver(desktop_name)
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
                wait(lambda: preview(frame, expected.decode()), "the citation preview was absent")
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
                         and named(frame, paste_name(), pyatspi.ROLE_PUSH_BUTTON),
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


def settings_steps(binary, gen):
    """Every row and switch of Settings, from the engine's description of them."""
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-settings-") as profile:
        environment = isolated_environment(profile)
        shelf = Path(profile) / "Invented shelf.bib"
        shelf.write_text(settings_try.SHELF, encoding="utf-8")
        settings = Path(profile) / "com.ibiscite.ibis.nightly/settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text(json.dumps({"schema_version": 2, "library": {"bibtex": str(shelf)}}))
        # Some rows depend on the desktop, so it is described on the one the app runs on.
        words = Path(profile) / "described"
        words.mkdir()
        subprocess.run([gen, words], env=environment, check=True, timeout=60)
        app = SettingsWindow(binary, environment)
        try:
            settings_try.run(app, ATTEMPT.step, settings_try.Declared(words, "linux"),
                             lambda key: settings_try.file_setting(binary.with_name("ibis"), environment, key))
        finally:
            stop_app(app.app, environment)


def welcome_steps(binary, _gen):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-new-") as profile, welcome_try.no_internet() as (offline, asked):
        environment = {**isolated_environment(profile), **offline}
        app = WelcomeWindow(binary, environment, Path(profile))
        try:
            welcome_try.run(app, ATTEMPT.step, asked)
        finally:
            stop_app(app.app, environment)


def menu_steps(binary, _gen):
    for hands, run in ((MenuPicker, menus_try.run), (WindowMenus, menus_try.run_windows)):
        app = hands(binary)
        try:
            run(app, ATTEMPT.step)
        finally:
            app.stop()


# What `scripts/dev.sh try NAME` runs alone. Each gets the app and the program that describes Settings.
PARTS = {"settings": settings_steps, "welcome": welcome_steps, "menus": menu_steps}


def x11_check(build, paste, only, gen):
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
            if only:
                PARTS[only](build, gen)
                return
            exercise(build, "formatted/citation-review.bib", single_result, "Alt+F4", restart=True)
            exercise(build, "website/sample.bib", move_then_copy, "ctrl+q")
            exercise(build, "website/sample.bib", enter_keys, "app.quit")
            exercise(build, "native-macos/Tidal Notebook.bib", preview_attachment, "app.quit")
            exercise(build, "website/sample.bib", move_then_copy, "app.quit", text_scale=2, step="large-text")
            with ATTEMPT.step("welcome") as look:
                first_run(build, look)
            with ATTEMPT.step("zotero-first") as look:
                zotero_first(build, look)
            x11_paste(build, wm)
            exercise(build, "website/sample.bib", format_once, "app.quit", step="format")
            exercise(build, "matrix/bibtex.bib", bibliography_delivery, "app.quit", step="bibliography")
            exercise(build, "website/sample.bib", library_page, "app.quit", chosen=True)
            review = json.loads((ROOT / "fixtures/review-scenarios.json").read_text())
            scenario = next(scenario for scenario in review["scenarios"] if scenario["id"] == "format-popover")
            exercise(build, ROOT / review["fixture"],
                     lambda frame, citation, reopen, _app: bundled_format(
                         frame, citation, reopen, scenario["query"], scenario["formatQuery"]),
                     "app.quit", step="every-style")
            for part in PARTS.values() if gen else ():
                part(build, gen)
            print("No stale clipboard write. A second launch reused each window and engine. The engines exited.")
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
    parser.add_argument("--gen", type=Path, help="ibis-gen, which describes Settings: adds the parts that need it")
    parser.add_argument("--only", choices=PARTS, help="run this part alone")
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
    if args.only:  # It leaves the record of the whole try alone.
        ATTEMPT.output = ATTEMPT.output.parent / args.only / "linux.json"
        ATTEMPT.pictures = ATTEMPT.output.with_suffix("")
        ATTEMPT.pictures.mkdir(parents=True, exist_ok=True)
    ATTEMPT.begin()
    try:
        if not (args.paste or os.environ.get("IBIS_PDFIUM") or build.with_name("libpdfium.so").is_file()):
            raise FileNotFoundError("PDFium is missing, so Ibis can read no PDF. Run scripts/pdfium.py and set IBIS_PDFIUM.")
        x11_check(build, args.paste, args.only, args.gen and args.gen.resolve())
    except (Exception, KeyboardInterrupt) as error:
        ATTEMPT.end(error)
        raise
    raise SystemExit(ATTEMPT.end())
