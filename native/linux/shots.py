"""Capture the shared review states or the Ibis window in GTK under X11.

Run under xvfb-run and dbus-run-session with Openbox, xdotool, xmessage and ImageMagick's import:
    python3 native/linux/shots.py target/debug/ibis-gtk OUT_DIR
Each state opens in a fresh, invented profile and is saved as OUT_DIR/{light,dark}/ID.png.
The shots profile keeps the update check offline.
"""
import argparse
import http.client
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from contextlib import ExitStack
from pathlib import Path
from queue import Empty, Queue
from threading import Thread

spec = importlib.util.spec_from_file_location("check_picker", Path(__file__).with_name("check-picker.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
pyatspi = check.pyatspi
REVIEW = json.loads((check.ROOT / "fixtures/review-scenarios.json").read_text())
PREVIEW = {"id": "preview"}
PREVIEW_LINK = {"id": "preview-link"}
HOME = {"id": "home"}
DEMO = {"id": "demo", "library": "none"}
HOME_CITED = {"id": "home-cited"}
HOME_TIDY = {"id": "home-tidy"}
SETTINGS_CITATION_HISTORY = {"id": "settings-citation-history", "library": "ready"}
SETTINGS_SHORTCUTS = {"id": "settings-shortcuts", "library": "ready"}
SETTINGS_LIBRARIES = {"id": "settings-libraries", "library": "ready"}
SETTINGS_PAGES = {
    "settings-general": "settings-general",
    "settings-libraries": "settings-libraries",
    "settings-citing": "settings-citing",
    "settings-ai": "settings-ai-apps",
    "settings-about": "settings-about-title",
}
SETTINGS_BACKUP = {"id": "settings-backup-folder", "library": "ready"}
SETTINGS_UPDATES = {"id": "settings-updates", "library": "ready"}
SETTINGS_APPEARANCE = {"id": "settings-appearance", "library": "ready"}
SETTINGS_OBSIDIAN = {"id": "settings-obsidian", "library": "ready"}
SETTINGS_LIBREOFFICE = {"id": "settings-libreoffice", "library": "ready"}
CITED_TITLE = "Lantern gardens and the rhythm of imaginary cities"
# One journal spelled two ways and a capital a style would lowercase: Tidy File changes two entries.
UNTIDY = """@article{vale2024paper,
  author = {Vale, Iris},
  title = {Paper lanterns and DNA in invented towns},
  journal = {Journal of Imaginary Cities},
  year = {2024}
}

@article{reed2025maps,
  author = {Reed, Oskar},
  title = {Maps of tides},
  journal = {Journal of Imaginary Cities},
  year = {2025}
}

@article{okafor2019shore,
  author = {Okafor, Ada},
  title = {The shore at night},
  journal = {Journal of imaginary cities},
  year = {2019}
}
"""


def settle():
    # Results, previews and transitions finish well within this; screenshots need no exact moment.
    time.sleep(1.2)


def replace_query(text):
    check.key("ctrl+a")
    check.type_text(text) if text else check.key("BackSpace")


def open_home(binary, environment, app, picker, desktop):
    check.output("gapplication", "action", check.output(binary, "--application-id"), "ibis-window",
                 env=environment)
    window = check.wait(lambda: next((found for found in check.output(
        "xdotool", "search", "--onlyvisible", "--pid", str(app.pid)).split() if found != picker), None),
        "the Ibis Home window did not open")
    documents = check.say("home-documents")
    frame = check.wait(lambda: next((node for node in check.walk(desktop)
                                    if node.getRole() == pyatspi.ROLE_FRAME and check.named(node, documents)), None),
                       "the Ibis Home sidebar was absent")
    return window, frame


def choose_home_document(frame, document):
    choose = check.say("home-choose-document")
    title = choose.rstrip("…")
    check.click(frame, choose)
    window = check.wait(lambda: check.output("xdotool", "search", "--onlyvisible", "--name", f"^{title}$"),
                        f"the GTK file dialog did not open for {document.name}").splitlines()[-1]
    check.output("xdotool", "windowactivate", "--sync", window)
    desktop = pyatspi.Registry.getDesktop(0)
    dialog = check.wait(lambda: check.named(desktop, title), "the GTK file dialog was absent from AT-SPI")
    check.key("ctrl+l")
    check.wait(lambda: any(node.getState().contains(pyatspi.STATE_EDITABLE)
                           and node.getState().contains(pyatspi.STATE_FOCUSED) for node in check.walk(dialog)),
               "the document location field did not receive focus")
    check.key("ctrl+a")
    check.type_text(str(document))
    check.click(dialog, title)
    check.wait(lambda: check.output("xdotool", "getactivewindow") != window,
               f"the file dialog did not close for {document.name}")
    check.wait(lambda: check.named(frame, document.name), f"{document.name} did not appear in This Document")


def picture(window, out, appearance, state):
    settle()
    path = out / appearance / f"{state}.png"
    path.parent.mkdir(parents=True, exist_ok=True)
    check.output("import", "-window", window, str(path))
    print(f"{appearance}/{state}.png")


def capture_welcome(desktop, pid, out, appearance, opened):
    """Capture the question and the practice document, then choose an invented library."""
    title = check.say("onboarding-title")
    welcome = check.wait(lambda: check.named(desktop, title, pyatspi.ROLE_FRAME),
                         "the Welcome window did not open")
    window = check.wait(
        lambda: check.output("xdotool", "search", "--all", "--onlyvisible", "--pid", str(pid), "--name", f"^{title}$"),
        "the Welcome X11 window did not map").splitlines()[0]
    check.output("xdotool", "windowactivate", "--sync", window)

    def capture(state):
        picture(window, out, appearance, state)
        geometry = dict(line.split("=") for line in check.output("xdotool", "getwindowgeometry", "--shell", window).splitlines())
        check.output("xdotool", "windowsize", "--sync", window, "360", "320")
        picture(window, out, appearance, state + "-small")
        check.output("xdotool", "windowsize", "--sync", window, geometry["WIDTH"], geometry["HEIGHT"])

    check.welcome_question(welcome)
    capture("welcome")
    check.click(welcome, check.say("settings-welcome-writing-word"))
    check.wait(lambda: check.named(welcome, check.say("app-tray-open")), "practice did not appear")
    picture(window, out, appearance, "welcome-2")
    check.try_practice(desktop, welcome)
    check.key("Return")
    check.wait(lambda: check.named(welcome, check.say("welcome-cite-next")), "the citation did not land")
    capture("welcome-2-done")
    check.click(welcome, check.say("welcome-cite-next"))
    check.try_practice(desktop, welcome, "Turing 433")
    check.key("Return")
    check.wait(lambda: check.showing(welcome, "433"), "the page did not land")
    check.click(welcome, check.say("onboarding-next"))
    check.welcome_style(welcome)
    capture("welcome-2-more")
    check.click(welcome, check.say("welcome-set-up"))
    check.wait(lambda: check.named(welcome, check.say("welcome-not-now")), "no library choice")
    capture("welcome-3")
    found = check.wait(lambda: check.named(welcome, opened.name) or check.named(welcome, opened.stem),
                       "the invented JabRef library was not found")
    check.take_way(welcome, check.plain(found.name))
    check.wait(lambda: check.named(welcome, check.say("onboarding-next")), "the library did not open")
    capture("welcome-3-word")
    check.click(welcome, check.say("onboarding-next"))
    check.wait(lambda: check.named(welcome, check.say("welcome-ready-title")), "Ready did not appear")
    capture("welcome-4")


def open_format_chooser(frame, query, citation):
    check.output("xdotool", "mousemove", "0", "0")
    check.open_format_control(check.wait(lambda: next((node for node in check.walk(frame)
        if node.getRole() == pyatspi.ROLE_PUSH_BUTTON and check.plain(node.name).startswith(
            check.say("picker-native-format-value", format=""))), None), "no Format control"))
    entry = check.focus_format_search(frame)
    check.type_text(query)

    def searched():
        text = entry.queryText()
        return text.getText(0, text.characterCount) == query

    check.wait(searched, f"the header did not show the format query {query!r}")
    check.wait(lambda: check.named(frame, check.say("picker-format-options")), "the format footer was absent")
    check.wait(lambda: check.named(frame, check.say("picker-format-remember-app"), pyatspi.ROLE_PUSH_BUTTON),
               "the format footer did not offer to remember for the invented editor")
    choice = check.say("output-name-chicago-author-date")
    check.wait(lambda: check.format_choice(frame, choice), f"the chooser did not show {choice}")
    # The preview sets the citation inside an invented sentence.
    citation = " ".join(check.plain(citation).split())
    check.wait(lambda: any(node.getRole() == pyatspi.ROLE_LABEL
                           and citation in check.plain(node.name)
                           and node.getState().contains(pyatspi.STATE_SHOWING) for node in check.walk(frame)),
               f"{choice} did not show the citation preview {citation!r}")


def seed_document_editor(document):
    """Record what Open Document hands to the default editor in this disposable profile."""
    from gi.repository import Gio
    folder = document.parent
    apps = folder / "applications"
    apps.mkdir(exist_ok=True)
    mime = Gio.File.new_for_path(str(document)).query_info("standard::content-type", 0).get_content_type()
    (apps / "invented.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName=Invented editor\nMimeType={mime};\n"
        f'Exec=/usr/bin/cp %f "{folder / "opened"}"\n')
    (folder / "mimeapps.list").write_text(f"[Default Applications]\n{mime}=invented.desktop;\n")


def check_home_document(window, frame, document, out, appearance):
    choose_home_document(frame, document)
    finding = check.say("home-check-missing", key="clouds2052")
    offline = check.say("home-local-first")

    def missing(text=finding):
        # The finding may also name the correction offered by the engine.
        return next((node for node in check.walk(frame) if node.getRole() == pyatspi.ROLE_LIST_ITEM
                     and check.plain(node.name).startswith(text)), None)

    def checked_offline():
        # The library that was used comes first in the same line.
        return any(offline in check.plain(node.name) for node in check.walk(frame) if node.getRole() == pyatspi.ROLE_LABEL)

    check.wait(lambda: missing() and checked_offline(),
               "choosing the manuscript did not report the missing citation offline", seconds=30)
    picture(window, out, appearance, "home")
    actions = [check.say(key, key="clouds2025") for key in
               ("home-open-document", "home-reveal-file", "home-check-document", "reply-title", "home-fix-rename")]
    buttons = [node for node in check.walk(frame) if node.getRole() == pyatspi.ROLE_PUSH_BUTTON
               and check.plain(node.name) in actions]
    names = [check.plain(node.name) for node in buttons]
    assert names == actions, f"the document's buttons were {names}"
    assert all(node.getState().contains(pyatspi.STATE_SENSITIVE) for node in buttons), "a button of the document was off"
    citations = ["atlas2026, 12", "clouds2025, 12", "clouds2052, 14"]
    titles = [title for title, _ in check.result_rows(frame, citations)]
    assert titles == citations, f"the document's citations were {titles}"
    original = document.read_bytes()
    for label, expected in [(actions[-1], original.replace(b"clouds2052", b"clouds2025")),
                            (check.say("picker-undo"), original)]:
        check.output("xdotool", "windowactivate", "--sync", window)

        def focus():
            control = check.named(frame, label, pyatspi.ROLE_PUSH_BUTTON)
            if control is not None and control.getState().contains(pyatspi.STATE_FOCUSED):
                return True
            check.key("Tab")
            return False

        check.wait(focus, f"keyboard focus on {label}")
        check.click(frame, label)
        check.wait(lambda: document.read_bytes() == expected, f"the manuscript after {label}")
    check.wait(missing, "the original finding after Undo")

    # An unknown key without a suggested repair offers Open Document.
    with document.open("a") as manuscript:
        manuscript.write("\nA second survey [@nowhere1943].\n")
    check.click(frame, check.say("home-check-document"))
    check.wait(lambda: missing() and not checked_offline(),
               "the explicit check did not use the online-enabled settings")
    unknown = check.say("home-check-missing", key="nowhere1943")
    row = check.wait(lambda: missing(unknown), "the finding without a repair was absent")
    check.click(row, check.say("home-open-document"))
    opened = document.with_name("opened")
    check.wait(lambda: opened.exists() and opened.read_bytes() == document.read_bytes(),
               "Open Document did not send the manuscript to its editor")

    unreadable = document.with_name("Unreadable.docx")
    unreadable.write_bytes(b"PK\x03\x04")  # A truncated Office archive.
    choose_home_document(frame, unreadable)
    check.wait(lambda: check.named(frame, check.say("home-unreadable-document")),
               "the unreadable document did not show its check error")
    assert check.named(frame, unreadable.name), "the failed check lost the selected document"
    assert not missing() and not checked_offline(), "the prior report is still visible"
    picture(window, out, appearance, "home-error")


def seed_cited(cli, environment, library, app="org.example.WritingDesk", name="Writing Desk"):
    # The virtual desktop has no target editor. Seed a confirmed delivery for
    # an invented editor on a private connection before GTK reads the profile.
    with subprocess.Popen([cli, "__picker_stdio"], env=environment, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as engine:
        replies = Queue()

        def read_replies():
            try:
                while length := http.client.parse_headers(engine.stdout).get("Content-Length"):
                    replies.put(json.loads(engine.stdout.read(int(length))))
            finally:
                replies.put(None)

        Thread(target=read_replies, daemon=True).start()

        def write(value):
            body = json.dumps(value).encode("utf-8")
            engine.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body)
            engine.stdin.flush()

        def call(turn, method, **params):
            write(dict(jsonrpc="2.0", id=turn, method=method, params=params))
            try:
                reply = replies.get(timeout=10)
            except Empty:
                raise AssertionError(f"the cited fixture timed out in {method}") from None
            assert reply and reply.get("id") == turn and "result" in reply, f"the cited fixture was refused in {method}"
            result = reply["result"]
            if method == "library/open" and result["libraries"][0]["condition"] == "loading":
                change = replies.get(timeout=10)
                assert change["params"]["opening"]["revision"] == result["revision"]
                return change["params"]
            return result

        try:
            call(1, "library/open", app=app, file=str(library), language="en-US", presentation={"target_name": name})
            call(2, "picker/act", intent="use-format", id="apa")
            state = call(3, "picker/act", intent="type", query="lantern gardens")
            preview = state["screen"].get("preview")
            assert preview and "Lindqvist" in preview["text"], "the cited fixture did not find Lantern Gardens"
            call(4, "picker/deliver", ticket=preview["ticket"], content_hash=preview["content_hash"],
                 intent={"action": "copy"}, delivery=uuid.uuid4().hex)
            write("written")
            call(5, "settings/read", operation="read")
            engine.stdin.close()
            assert engine.wait(timeout=10) == 0, "the cited fixture could not save the delivery"
        finally:
            if engine.poll() is None:
                engine.kill()


def show_list(frame, title):
    """One of the Library's lists, whose entry in the Filter menu has its count."""
    entry, menu = f"{title} (1)", check.say("home-local-filter")
    check.wait(lambda: check.named(frame, menu), "the Library had no Filter menu")

    # The entries are there only while the menu is open, and a list that is drawn again closes it.
    def opened():
        if not check.named(frame, entry):
            check.click(frame, menu)
            settle()
        return check.named(frame, entry)

    check.wait(opened, f"the Library had no list {title}")
    check.click(frame, entry, item=True)
    check.wait(lambda: any(check.plain(node.name).startswith(check.say_one("home-library-references"))
                           for node in check.walk(frame)), f"{title} did not have one reference")


def check_cited_actions(window, frame, binary, environment, library, out, appearance):
    row = next(node for node in check.walk(frame) if check.plain(node.name).startswith(f"{CITED_TITLE}\n"))
    box = row.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
    check.output("xdotool", "mousemove", "--window", window, str(box.x + box.width // 2), str(box.y + box.height // 2),
                 "click", "1")
    check.key("Return")
    check.click(frame, check.say("home-local-cite"))
    check.wait(lambda: check.named(frame, check.say("home-copied")), "the Library did not copy the citation")
    picture(window, out, appearance, "home-cited-details")

    # The same reference is now cited in another editor too, and counts once.
    seed_cited(binary.with_name("ibis"), environment, library, app="org.example.Notepad", name="Invented Notepad")
    check.click(frame, check.say("picker-native-main-menu"))
    check.click(frame, check.say("home-refresh"), item=True)
    settle()
    show_list(frame, "Invented Notepad")
    show_list(frame, check.say("home-cited"))
    (history,) = Path(environment["IBIS_CONFIG_DIR"]).rglob("recents.json")
    history.unlink()
    check.output("gapplication", "action", check.output(binary, "--application-id"), "cited-changed", env=environment)
    check.wait(lambda: check.named(frame, check.say("home-no-citations")), "Cited kept a list after history was cleared")
    print("The Library copied a cited reference, followed another app's citation, and emptied with the history.")


def open_settings_page(settings, name):
    title = check.say("shortcuts-command-settings")
    sidebar = check.wait(lambda: check.named(settings, title, pyatspi.ROLE_LIST), "Settings sidebar was absent")
    page = next((i for i in range(sidebar.childCount)
                 if check.plain(sidebar.getChildAtIndex(i).name) == name), None)
    assert page is not None and sidebar.querySelection().selectChild(page), f"could not select {name}"


def reveal_row(settings, label, *, query=None):
    """Find a row by searching Settings for it, as a person would on a long page; Return opens its page and fold."""
    results_label = check.say("settings-results")

    def results():
        return next((node for node in check.walk(settings)
                     if check.plain(node.name) == results_label
                     and node.getState().contains(pyatspi.STATE_SHOWING)), None)

    check.key("ctrl+f")
    replace_query(query or label)
    check.wait(lambda: (found := results()) and check.named(found, label),
               f"Settings search did not find {label}")
    check.key("Return")
    check.wait(lambda: not results(), f"Settings search did not open {label}")
    check.wait(lambda: any(check.plain(node.name) == label and node.getState().contains(pyatspi.STATE_SHOWING)
                           for node in check.walk(settings)), f"searching Settings did not show {label}")
    settle()


def check_shortcuts(settings, window, out, appearance):
    """Every command can take a key: ones without a key wait under More options."""
    open_settings_page(settings, check.say("settings-shortcuts"))
    more = check.say("settings-more")
    why = check.say("picker-why-format")
    check.wait(lambda: check.named(settings, more), "More options was absent")

    def opened():
        return any(check.plain(node.name) == more and node.getState().contains(pyatspi.STATE_EXPANDED)
                   for node in check.walk(settings))
    assert not opened(), "More options was open before anyone opened it"
    check.output("xdotool", "windowactivate", "--sync", window)
    picture(window, out, appearance, SETTINGS_SHORTCUTS["id"] + "-closed")
    # Search finds a row under More options and opens it there.
    reveal_row(settings, why)
    check.wait(opened, "Searching for a row under More options did not open it")
    settle()
    picture(window, out, appearance, SETTINGS_SHORTCUTS["id"])


def seed_backup_folder(ibis, environment, profile):
    """Another computer keeps its settings in the shared folder first; this one then joins it."""
    folder = Path(profile) / "Cloud" / "Ibis"
    folder.mkdir(parents=True)
    other = Path(profile) / "other"
    other.mkdir()
    elsewhere = check.isolated_environment(other)
    for key, value in [("backup_folder", str(folder)), ("show_tips", "false"), ("row_year", "false")]:
        subprocess.run([ibis, "settings", "set", key, value], env=elsewhere, check=True, stdout=subprocess.DEVNULL)
    subprocess.run([ibis, "settings", "set", "backup_folder", str(folder)], env=environment, check=True,
                   stdout=subprocess.DEVNULL)


def check_backup_folder(settings, window, out, appearance):
    """The other computer's settings wait for review and nothing changes on its own."""
    # The row sits in General's backup group, below the fold: search brings it into view.
    reveal_row(settings, check.say("settings-backup-folder"))
    # With newer settings waiting, the row says so and opens its page.
    press_row(settings, window, check.say("settings-backup-folder"))
    apply = check.say("settings-backup-apply")
    check.wait(lambda: check.named(settings, apply), "the other computer's settings were not offered")
    assert check.named(settings, check.say("settings-backup-keep-mine")), "Keep Mine was absent"
    settle()
    picture(window, out, appearance, SETTINGS_BACKUP["id"])


def press_button(settings, label):
    """Press the button showing `label`, wherever it sits on the page."""
    def button():
        for node in check.walk(settings):
            if check.plain(node.name) == label and node.getRole() == pyatspi.ROLE_LABEL:
                parent = node.parent
                if (parent is not None and parent.getRoleName() in ("push button", "button")
                        and parent.getState().contains(pyatspi.STATE_SHOWING)
                        and parent.getState().contains(pyatspi.STATE_SENSITIVE)):
                    return parent
        return None
    found = check.wait(button, f"{label} was absent")
    action = found.queryAction()
    action.doAction(next((i for i in range(action.nActions) if action.getName(i) == "click"), 0))


def check_appearance(settings, window, out, appearance):
    """Two or three choices sit side by side, and a press saves one."""
    reveal_row(settings, check.say("settings-accent"))
    ibis_accent = check.say("settings-accent-ibis")

    def toggle():
        return next((node for node in check.walk(settings)
                     if check.plain(node.name) == ibis_accent
                     and node.getRole() in (pyatspi.ROLE_TOGGLE_BUTTON, pyatspi.ROLE_RADIO_BUTTON, pyatspi.ROLE_PUSH_BUTTON)
                     and node.getState().contains(pyatspi.STATE_SHOWING)), None)

    def chosen():
        found = toggle()
        return found is not None and (found.getState().contains(pyatspi.STATE_CHECKED)
                                      or found.getState().contains(pyatspi.STATE_PRESSED))
    button = check.wait(toggle, "The accent choices were absent")
    assert not chosen(), "The Ibis accent was chosen before anyone chose it"
    picture(window, out, appearance, SETTINGS_APPEARANCE["id"])
    actions = button.queryAction()
    actions.doAction(next((i for i in range(actions.nActions) if actions.getName(i) in ("click", "toggle")), 0))
    check.wait(chosen, "The Ibis accent did not stay chosen")
    print("The accent choices sat side by side and the Ibis accent stayed chosen.")


def check_updates(settings, window, out, appearance):
    """Check Now reports that the offline review profile could not reach the feed."""
    reveal_row(settings, check.say("settings-updates-check"))
    press_button(settings, check.say("settings-updates-check-now"))
    check.wait(lambda: check.named(settings, check.say("settings-updates-failed")),
               "Check Now did not finish")
    picture(window, out, appearance, SETTINGS_UPDATES["id"])


def seed_obsidian(profile):
    """Two invented vaults in Obsidian's list, neither set up yet."""
    vaults = {}
    for number, name in enumerate(["Field Notes", "Thesis"], start=1):
        folder = Path(profile) / "Vaults" / name
        (folder / ".obsidian").mkdir(parents=True)
        vaults[f"v{number}"] = {"path": str(folder), "ts": number}
    (Path(profile) / "obsidian").mkdir()
    (Path(profile) / "obsidian" / "obsidian.json").write_text(json.dumps({"vaults": vaults}))


def press_row(settings, window, name):
    """Clicks the middle of a showing list row: GTK gives its rows no accessible action."""
    row = check.wait(lambda: next((node for node in check.walk(settings)
                                   if check.plain(node.name) == name and node.getRole() == pyatspi.ROLE_LIST_ITEM
                                   and node.getState().contains(pyatspi.STATE_SHOWING)), None), f"{name} was absent")
    box = row.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
    check.output("xdotool", "windowactivate", "--sync", window)
    check.output("xdotool", "mousemove", "--window", window, str(box.x + box.width // 2),
                 str(box.y + box.height // 2), "click", "1")
    settle()


def check_obsidian(settings, window, out, appearance):
    """Turning a vault on puts the plugin in it and says to reopen it; off takes it out again."""
    reveal_row(settings, check.say("settings-obsidian"))
    press_row(settings, window, check.say("settings-obsidian"))
    states = {state: check.say(f"settings-obsidian-vault-{state}") for state in ("off", "on")}

    def subtitle_lines(name):
        """The row's subtitle contains the vault path as well as its status."""
        row = next((node for node in check.walk(settings) if check.plain(node.name) == name
                    and node.getRole() == pyatspi.ROLE_LIST_ITEM and node.getState().contains(pyatspi.STATE_SHOWING)), None)
        return [] if row is None else "\n".join(
            check.plain(node.name) for node in check.walk(row)
            if node.getRole() == pyatspi.ROLE_LABEL and check.plain(node.name) not in ("", name)).splitlines()

    check.wait(lambda: all(states["off"] in subtitle_lines(name) for name in ("Field Notes", "Thesis")),
               "both vaults did not appear as not installed")
    settle()
    picture(window, out, appearance, SETTINGS_OBSIDIAN["id"])
    press_row(settings, window, "Thesis")
    check.wait(lambda: states["on"] in subtitle_lines("Thesis"), "turning Thesis on did not install the plugin")
    assert check.say("settings-obsidian-reopen") in subtitle_lines("Thesis"), "no reopen note after setup"
    settle()
    picture(window, out, appearance, SETTINGS_OBSIDIAN["id"] + "-on")
    press_row(settings, window, "Thesis")
    check.wait(lambda: states["off"] in subtitle_lines("Thesis"), "turning Thesis off did not remove the plugin")
    print("Obsidian listed both vaults, set up Thesis, then took the plugin out again.")


def seed_libreoffice(profile, environment):
    """A stand-in LibreOffice that records what Ibis hands it."""
    program = Path(profile) / "soffice"
    program.write_text(f"#!/bin/sh\necho \"$@\" > '{Path(profile) / 'handed'}'\n")
    program.chmod(0o755)
    environment["IBIS_LIBREOFFICE_PROGRAM"] = str(program)
    environment["IBIS_LIBREOFFICE_PROFILE"] = str(Path(profile) / "libreoffice-user")
    return Path(profile) / "handed"


def check_libreoffice(settings, window, out, appearance, handed):
    """Add to LibreOffice hands LibreOffice the add-on, which then asks the person."""
    reveal_row(settings, check.say("settings-libreoffice"))
    add = check.say("settings-libreoffice-add")
    check.wait(lambda: check.named(settings, add), "Add to LibreOffice was absent")
    settle()
    picture(window, out, appearance, SETTINGS_LIBREOFFICE["id"])
    press_button(settings, add)
    check.wait(lambda: handed.exists(), "Ibis did not hand LibreOffice the add-on")
    oxt = Path(handed.read_text().strip())
    assert oxt.name == "ibis.oxt" and oxt.is_file(), f"LibreOffice was handed {oxt}"
    print("Add to LibreOffice handed LibreOffice the Ibis add-on.")


def check_citation_history(settings, cited, window, out, appearance):
    clear = check.say("settings-clear-history")
    reveal_row(settings, clear)
    history = check.say("settings-recent-citations")
    toggle = check.wait(lambda: next((node for node in check.walk(settings)
                                     if check.plain(node.name) == history
                                     and node.getState().contains(pyatspi.STATE_CHECKED)), None),
                        "Citation history was not on")
    check.output("xdotool", "windowactivate", "--sync", window)
    picture(window, out, appearance, SETTINGS_CITATION_HISTORY["id"])
    clear_button = check.say("settings-clear-button")
    # The search opens the detail page. The parent may still be in the accessibility tree.
    rows = [node for node in check.walk(settings)
            if node.getRole() == pyatspi.ROLE_LIST_ITEM and check.plain(node.name) == clear
            and check.named(node, clear_button, pyatspi.ROLE_PUSH_BUTTON)]
    assert len(rows) == 1, f"expected one Clear citation history action row, found {len(rows)}"

    press_button(rows[0], clear_button)
    check.wait(lambda: check.named(cited, check.say("home-no-citations")) and not check.named(cited, CITED_TITLE),
               "Clear did not empty the Library's Cited list")
    assert toggle.getState().contains(pyatspi.STATE_CHECKED), "Clear turned recording off"
    print("The accessible Clear button removed saved citations and kept Citation history enabled.")


def check_online_grant(settings):
    """The permission description leads to the switch and services together in Libraries."""
    online = check.say("settings-online-actions")
    grant = check.say("settings-permission-online-line")
    reveal_row(settings, online, query=grant)
    check.wait(lambda: check.showing(settings, grant), "Online actions had no grant description")
    switch = check.wait(lambda: next((node for node in check.walk(settings)
                                      if check.plain(node.name) == online
                                      and node.getRoleName() in ("switch", "toggle button", "check box")
                                      and node.getState().contains(pyatspi.STATE_SHOWING)), None),
                        "Online actions had no accessible switch")
    assert not switch.getState().contains(pyatspi.STATE_CHECKED), "Online actions was not off"
    # The service controls now sit inline below the switch.
    services = check.say("settings-online-services")
    check.wait(lambda: any(check.plain(node.name) == services and node.getState().contains(pyatspi.STATE_SHOWING)
                           for node in check.walk(settings)), "Online services was absent from Libraries")


def check_demo(binary, environment, out, appearance):
    """Cite in the Demo, step through the whole talk, and run its check and pack on the way."""
    title = check.say("demo-title")
    check.output("gapplication", "action", check.output(binary, "--application-id"), "demo", env=environment)
    window = check.wait(lambda: check.output("xdotool", "search", "--onlyvisible", "--name", f"^{title}$"),
                        "the Demo did not open", 30).splitlines()[0]
    check.output("xdotool", "windowactivate", "--sync", window)
    desktop = pyatspi.Registry.getDesktop(0)
    frame = check.wait(lambda: check.named(desktop, title, pyatspi.ROLE_FRAME), "the Demo was absent from AT-SPI")
    picture(window, out, appearance, "demo")

    def shown():
        return "\n".join(node.queryText().getText(0, -1) for node in check.walk(frame)
                         if node.getState().contains(pyatspi.STATE_EDITABLE))

    before = shown()
    check.click(frame, check.say("demo-cite"))
    check.wait(lambda: check.output("xdotool", "getactivewindow") != window, "the picker did not open over the Demo")
    settle()
    check.type_text("turing")
    settle()
    check.key("Return")
    check.wait(lambda: "uring" in shown().replace(before, ""), "the citation did not land in the Demo's document")
    check.output("xdotool", "windowactivate", "--sync", window)
    picture(window, out, appearance, "demo-cited")

    check.click(frame, check.say("demo-present"))
    settle()
    forward = check.say("demo-next-scene")
    ran = set()
    for stop in range(1, 30):
        picture(window, out, appearance, f"demo-talk-{stop:02}")
        for action in ("demo-check-action", "demo-share-action"):
            if action not in ran and check.named(frame, check.say(action)):
                check.click(frame, check.say(action))
                time.sleep(3)
                picture(window, out, appearance, f"demo-talk-{stop:02}-done")
                ran.add(action)
        button = check.named(frame, forward)
        if button is None or not button.getState().contains(pyatspi.STATE_SENSITIVE):
            break
        check.click(frame, forward)
    assert len(ran) == 2, "the talk left out the check or the pack"
    check.key("Escape")
    check.wait(lambda: check.named(frame, check.say("demo-present")), "Escape did not end the talk")


def check_tidy(window, frame, desktop, library, out, appearance):
    menu = check.say("picker-native-main-menu")
    check.wait(lambda: any(check.plain(node.name).startswith("Paper lanterns and DNA") for node in check.walk(frame)),
               "the Library did not list its references")
    check.click(frame, menu)
    check.wait(lambda: check.named(frame, check.say("check-library-never")), "the menu did not say it was never checked")
    check.click(frame, check.say("home-check-library"), item=True)
    check.wait(lambda: any(check.plain(node.name).startswith("No changes to suggest") for node in check.walk(frame)),
               "Check Library did not finish")
    check.click(frame, menu)
    check.wait(lambda: any(check.named(frame, check.say_variant("check-library-today", part)) for part in ("0", "other")),
               "the menu did not say it was checked")
    picture(window, out, appearance, "library")
    check.click(frame, check.say("home-tidy-file"), item=True)
    review = check.say("home-review-changes")
    check.wait(lambda: check.named(desktop, "{DNA}", None) or any(
        "{DNA}" in check.plain(node.name) for node in check.walk(frame)), "Review Changes did not show the capitals fix")
    assert library.read_text() == UNTIDY, "Tidy File wrote before Apply"
    picture(window, out, appearance, "home-tidy-review")
    apply = check.wait(lambda: next((check.plain(node.name) for node in check.walk(frame)
                                     if node.getRole() == pyatspi.ROLE_PUSH_BUTTON
                                     and check.plain(node.name).startswith("Apply 2")), None),
                       "Review Changes had no Apply button")
    check.click(frame, apply)
    check.wait(lambda: "{DNA}" in library.read_text(), "Apply did not tidy the file")
    undo = check.say("home-local-undo-file", file=library.name)
    check.wait(lambda: check.named(frame, undo), "no Undo after Apply")
    picture(window, out, appearance, "home-tidy-applied")
    check.click(frame, undo)
    check.wait(lambda: library.read_text() == UNTIDY, "Undo did not restore the file")
    check.wait(lambda: not check.named(frame, undo), "Undo stayed after undoing")
    print(f"Tidy File showed {review} before writing, Apply tidied the file and Undo restored it.")


def capture(binary, scenario, appearance, out):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-shots-") as profile, ExitStack() as processes:
        environment = check.isolated_environment(profile)
        # A picture taken halfway through an animation shows faults that are not there.
        gtk = Path(environment["XDG_CONFIG_HOME"]) / "gtk-4.0/settings.ini"
        gtk.parent.mkdir(parents=True, exist_ok=True)
        gtk.write_text("[Settings]\ngtk-enable-animations=false\n")
        subprocess.run([binary.with_name("ibis"), "settings", "set", "appearance", appearance],
                       env=environment, check=True, stdout=subprocess.DEVNULL)
        library = {
            "ready": [check.ROOT / REVIEW["fixture"]],
            "missing": [Path(profile) / "Moved library.csljson"],
            "none": [],
        }[scenario.get("library", "ready")]
        if scenario["id"] == "welcome":
            _, opened = check.invented_zotero(profile)
        if scenario == PREVIEW_LINK:
            folder = check.ROOT / "fixtures/native-macos"
            params = {"operation": "choose-file", "file": str(folder / "Tidal Notebook.bib")}
            body = json.dumps(dict(jsonrpc="2.0", id=1, method="settings/change", params=params)).encode()
            result = subprocess.run([binary.with_name("ibis"), "__picker_stdio"], env=environment,
                                    input=f"Content-Length: {len(body)}\r\n\r\n".encode() + body,
                                    capture_output=True, check=True, timeout=20)
            assert json.loads(result.stdout.partition(b"\r\n\r\n")[2])["result"]["libraries"]
            library = ["--preview", folder / "tidal-notebook.pdf"]
        if scenario == PREVIEW:
            library = ["--preview", check.ROOT / "fixtures/native-macos/tidal-notebook.pdf", "--find", "lighthouse"]
        if scenario == HOME:
            # Openbox has no GNOME Shell for the desktop portal. Drive GTK's
            # own dialog on the Xvfb display, using only the invented profile.
            environment["GDK_DEBUG"] = "no-portals"
            environment["GIO_USE_VFS"] = "local"
            # Keep online actions enabled to distinguish normal open from an explicit check.
            for key, value in [("online_actions", "true"), ("online_services", "[]")]:
                subprocess.run([binary.with_name("ibis"), "settings", "set", key, value],
                               env=environment, check=True, stdout=subprocess.DEVNULL)
            fixtures = check.ROOT / "fixtures/manuscripts"
            document = Path(profile) / "lanterns.qmd"
            bibliography = document.with_name("References.bib")
            shutil.copyfile(fixtures / document.name, document)
            seed_document_editor(document)
            shutil.copyfile(fixtures / "lanterns.bib", bibliography)
            library = [bibliography]
        if scenario == HOME_TIDY:
            library = [Path(profile) / "Invented.bib"]
            library[0].write_text(UNTIDY)
        if scenario["id"] == "settings-libraries":
            # The shots profile uses the real Online actions default.
            subprocess.run([binary.with_name("ibis"), "settings", "set", "online_actions", "false"],
                           env=environment, check=True, stdout=subprocess.DEVNULL)
        if scenario in (HOME_CITED, SETTINGS_CITATION_HISTORY):
            # The invented references have no citation keys, which an unlisted app's Pandoc would need.
            settings = next(Path(environment["IBIS_CONFIG_DIR"]).rglob("settings.json"))
            saved = json.loads(settings.read_text())
            saved["app_outputs"] = [{"app": {"system": "linux", "id": "org.example.writingdesk"}, "output": "apa"}]
            settings.write_text(json.dumps(saved))
            seed_cited(binary.with_name("ibis"), environment, library[0])
        if scenario == SETTINGS_BACKUP:
            seed_backup_folder(binary.with_name("ibis"), environment, profile)
        if scenario == SETTINGS_OBSIDIAN:
            seed_obsidian(profile)
        if scenario == SETTINGS_LIBREOFFICE:
            handed = seed_libreoffice(profile, environment)
        if "formatQuery" in scenario:
            # Give the app-specific Format action a named X11 client on the empty desktop.
            writer = processes.enter_context(subprocess.Popen(
                ["xmessage", "-title", "Invented editor", "Invented writing app"], env=environment))
            processes.callback(writer.terminate)
            writer_window = check.wait(lambda: check.output(
                "xdotool", "search", "--onlyvisible", "--pid", str(writer.pid), "--name", "^Invented editor$"),
                "the invented editor was absent").splitlines()[0]
            check.output("xdotool", "windowactivate", "--sync", writer_window)
        with subprocess.Popen([binary, *library], env=environment) as app:
            try:
                window = check.wait(lambda: check.output("xdotool", "search", "--onlyvisible", "--pid", str(app.pid)),
                                    "no Ibis window opened").splitlines()[0]
                check.output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                if scenario == PREVIEW_LINK:
                    check.click(desktop, check.say("preview-link"))
                    check.wait(lambda: any(node.getState().contains(pyatspi.STATE_FOCUSED)
                                           and node.getState().contains(pyatspi.STATE_EDITABLE)
                                           for node in check.walk(desktop)), "Reader search did not take focus")
                    check.type_text("tidal")
                    check.wait(lambda: check.named(desktop, "The Tidal Notebook"), "missing Tidal Notebook proposal")
                    picture(window, out, appearance, "preview-link")
                    check.key("Escape")
                    return
                if scenario == PREVIEW:
                    count = check.say("preview-match-count", index="1", count="1")
                    check.wait(lambda: check.named(desktop, count) and check.named(desktop, check.say("preview-page-text")),
                               "Preview did not load the page and find lighthouse in the invented notebook")
                    picture(window, out, appearance, "preview")
                    check.key("Escape")
                    check.wait(lambda: not check.named(desktop, count), "Escape did not close Find")
                    check.key("ctrl+f")
                    check.wait(lambda: any(node.getState().contains(pyatspi.STATE_FOCUSED)
                                           and node.getState().contains(pyatspi.STATE_EDITABLE)
                                           and node.queryText().characterCount == 0 for node in check.walk(desktop)),
                               "Preview did not reopen Find with an empty search")
                    assert not check.named(desktop, count), "Preview kept a stale Find result"
                    return
                if scenario == DEMO:
                    check_demo(binary, environment, out, appearance)
                    return
                if scenario == HOME:
                    window, frame = open_home(binary, environment, app, window, desktop)
                    check_home_document(window, frame, document, out, appearance)
                    return
                if scenario == HOME_TIDY:
                    window, frame = open_home(binary, environment, app, window, desktop)
                    check.output("xdotool", "windowactivate", "--sync", window)
                    check_tidy(window, frame, desktop, library[0], out, appearance)
                    return
                elif scenario in (HOME_CITED, SETTINGS_CITATION_HISTORY):
                    window, frame = open_home(binary, environment, app, window, desktop)
                    check.output("xdotool", "windowactivate", "--sync", window)
                    show_list(frame, "Writing Desk" if scenario == HOME_CITED else check.say("home-cited"))
                elif scenario.get("library") == "ready":
                    frame = check.wait(lambda: check.named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker was absent")
                    check.wait(lambda: (search := check.named(frame, check.say("picker-search-label")))
                               and search.getState().contains(pyatspi.STATE_FOCUSED), "Search did not take focus")
                    for term in scenario.get("add", []):
                        replace_query(term)
                        settle()
                        check.key("shift+Return")
                    if "add" in scenario:
                        replace_query("")
                    for query in scenario.get("queries", [scenario.get("query", "")]):
                        replace_query(query)
                        settle()
                    if scenario.get("openCitation"):
                        # The shelf is the one expandable button: opened, it rises under Search with its list.
                        shelf = check.wait(lambda: next((node for node in check.walk(frame)
                                                         if node.getRole() == pyatspi.ROLE_PUSH_BUTTON
                                                         and node.getState().contains(pyatspi.STATE_EXPANDABLE)), None),
                                           "the citation shelf was absent")
                        assert shelf.queryAction().doAction(0)
                        check.wait(lambda: any(node.getState().contains(pyatspi.STATE_EXPANDED)
                                               for node in check.walk(frame)), "the citation did not open")
                        settle()
                    if "formatQuery" in scenario:
                        records = json.loads(library[0].read_text(encoding="utf-8"))
                        record = next(record for record in records if record["id"] == "okafor2019")
                        citation = check.output(binary.with_name("ibis"), "cite", "--records", "--style", "chicago-author-date",
                                                input=json.dumps([record]), env=environment)
                        open_format_chooser(frame, scenario["formatQuery"], citation)
                        picture(window, out, appearance, scenario["id"])
                        return
                    if "actionQuery" in scenario:
                        # Commands open on their key over the highlighted reference, as people browse them.
                        check.key("ctrl+k")
                        settle()
                        if scenario["actionQuery"]:
                            check.type_text(scenario["actionQuery"])
                            settle()
                    if scenario["id"] == "peek":
                        check.output("xdotool", "mousemove", "0", "0")
                        check.click(frame, check.say("picker-peek-named", name="Shorelines in motion: sediment, memory and the invented coast"))
                        check.wait(lambda: check.named(frame, check.say("picker-peek-entry")),
                                   "Peek did not render the bibliography")
                if scenario["id"].startswith("settings"):
                    check.output("gapplication", "action", check.output(binary, "--application-id"), "settings",
                                 env=environment)
                    title = check.say("shortcuts-command-settings")
                    picker = window
                    window = check.wait(lambda: [found for found in check.output(
                        "xdotool", "search", "--onlyvisible", "--pid", str(app.pid), "--name", f"^{title}$").split()
                        if found != picker], "Settings did not open")[-1]
                    check.output("xdotool", "windowactivate", "--sync", window)
                    if scenario in (SETTINGS_CITATION_HISTORY, SETTINGS_SHORTCUTS, SETTINGS_BACKUP, SETTINGS_UPDATES,
                                    SETTINGS_APPEARANCE, SETTINGS_OBSIDIAN, SETTINGS_LIBREOFFICE):
                        settings = check.wait(lambda: check.named(desktop, title, pyatspi.ROLE_FRAME),
                                              "Settings was absent from AT-SPI")
                        if scenario == SETTINGS_SHORTCUTS:
                            check_shortcuts(settings, window, out, appearance)
                        elif scenario == SETTINGS_BACKUP:
                            check_backup_folder(settings, window, out, appearance)
                        elif scenario == SETTINGS_UPDATES:
                            check_updates(settings, window, out, appearance)
                        elif scenario == SETTINGS_APPEARANCE:
                            check_appearance(settings, window, out, appearance)
                        elif scenario == SETTINGS_OBSIDIAN:
                            check_obsidian(settings, window, out, appearance)
                        elif scenario == SETTINGS_LIBREOFFICE:
                            check_libreoffice(settings, window, out, appearance, handed)
                        else:
                            check_citation_history(settings, frame, window, out, appearance)
                        return
                    if heading := SETTINGS_PAGES.get(scenario["id"]):
                        settings = check.wait(lambda: check.named(desktop, title, pyatspi.ROLE_FRAME),
                                              "Settings was absent from AT-SPI")
                        open_settings_page(settings, check.say(heading))
                        settle()
                        if scenario["id"] == "settings-libraries":
                            check_online_grant(settings)
                if scenario["id"] == "welcome":
                    capture_welcome(desktop, app.pid, out, appearance, opened)
                    return
                picture(window, out, appearance, scenario["id"])
                if scenario == HOME_CITED:
                    check_cited_actions(window, frame, binary, environment, library[0], out, appearance)
            except AssertionError:
                # What was there instead tells more than the step that failed.
                check.output("import", "-window", "root", str(out / f"failed-{appearance}-{scenario['id']}.png"))
                raise
            finally:
                check.stop_app(app, environment)


if __name__ == "__main__":
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        raise SystemExit("Run under xvfb-run and dbus-run-session.")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--only", nargs="+", metavar="ID", help="capture only these review states")
    args = parser.parse_args()
    scenarios = list(REVIEW["scenarios"])
    extra = [HOME, DEMO, HOME_CITED, HOME_TIDY, SETTINGS_CITATION_HISTORY, SETTINGS_LIBRARIES, SETTINGS_SHORTCUTS, SETTINGS_BACKUP,
             SETTINGS_UPDATES, SETTINGS_APPEARANCE, SETTINGS_OBSIDIAN, SETTINGS_LIBREOFFICE]
    # A build can use a packaged or explicitly configured PDFium.
    if args.only or os.environ.get("IBIS_PDFIUM") or args.binary.resolve().with_name("libpdfium.so").is_file():
        extra.extend([PREVIEW, PREVIEW_LINK])
    else:
        print("Skipping Preview because the build has no PDFium. Set IBIS_PDFIUM or run with --only preview.", file=sys.stderr)
    included = {scenario["id"] for scenario in scenarios}
    scenarios.extend(scenario for scenario in extra if scenario["id"] not in included)
    if args.only:
        unknown = set(args.only) - {scenario["id"] for scenario in scenarios}
        if unknown:
            parser.error("unknown GTK review states: " + ", ".join(sorted(unknown)))
        scenarios = [scenario for scenario in scenarios if scenario["id"] in args.only]
    failed = []
    with ExitStack() as processes:
        wm = processes.enter_context(subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
        processes.callback(wm.terminate)
        check.wait(lambda: "window id #" in check.output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"),
                   "Openbox did not start")
        for scenario in scenarios:
            for appearance in ("light", "dark"):
                try:
                    capture(args.binary.resolve(), scenario, appearance, args.out.resolve())
                except (AssertionError, subprocess.SubprocessError) as error:
                    failed.append(f"{appearance}/{scenario['id']}: {error}")
    if failed:
        sys.exit("Not captured:\n" + "\n".join(failed))
