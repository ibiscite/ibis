#!/usr/bin/env python3
"""Qualify the installed Mac picker with invented TextEdit and Terminal input."""
import argparse
from contextlib import contextmanager, suppress
from contextvars import ContextVar
import json
import math
import os
from pathlib import Path
import platform
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from build_turn import turn
from kept_clipboard import kept_clipboard
from native_check import Try, Unavailable, library as library_steps, say, until


WAIT_DEADLINE = ContextVar("native_wait_deadline", default=None)

CLIPBOARD_SENTINEL = "Ibis native smoke clipboard sentinel"


def prime_clipboard(native):
    native.set_clipboard(CLIPBOARD_SENTINEL)
    assert native.clipboard() == CLIPBOARD_SENTINEL, "Native clipboard sentinel could not be established"

SYNTHETIC_EDITOR_SCRIPT = """import os, sys, tty
with open(sys.argv[1], "ab", buffering=0) as received:
    if len(sys.argv) > 2:
        tty.setraw(sys.stdin.fileno())
        print(chr(27) + "]0;" + sys.argv[3] + chr(7), end="", flush=True)
        with open(sys.argv[2], "x", encoding="ascii") as ready:
            print(os.getpid(), file=ready)
    else:
        tty.setcbreak(sys.stdin.fileno())
    while chunk := os.read(sys.stdin.fileno(), 4096):
        received.write(chunk)
"""


def wait_for(predicate, description, timeout=20, *, interval=.1, deadline=None):
    parent = WAIT_DEADLINE.get()
    if deadline is None:
        deadline = time.monotonic() + timeout
    deadline = min(deadline, parent if parent is not None else math.inf)
    token = WAIT_DEADLINE.set(deadline)
    try:
        while time.monotonic() < deadline:
            result = predicate()
            if result:
                return result
            time.sleep(min(interval, max(0, deadline - time.monotonic())))
        raise AssertionError(f"Timed out: {description}")
    finally:
        WAIT_DEADLINE.reset(token)

JOURNEY_LIBRARY = """@article{journey2026, author = {Example, Ada}, title = {An invented journey through citation},
  journal = {Journal of Tests}, year = {2026}}
@article{decoy2025, author = {Sample, Ben}, title = {A decoy about sleep}, year = {2025}}
@article{other2024, author = {Other, Cy}, title = {Another reference on memory}, year = {2024}}
"""

JOURNEY_QUERY = "invented journey"

JOURNEY_TITLE = "An invented journey through citation"

JOURNEY_DOCUMENT = "As shown in invented journey, sleep matters.\n"

JOURNEY_CITATION = "(Example, 2026)"  # The plain text of the formatted copy.

JOURNEY_PASTED = "As shown in (Example, 2026), sleep matters.\n"

NATIVE_MAC_IDENTIFIER = "com.ibiscite.ibis.native"


def journey_settings(shortcut, library):
    """The settings the journey starts from. The native Mac app is told the
    chord the journey presses, so the journey never depends on the default of
    the build under test: an installed Nightly can predate a default change.
    The library is chosen here because Ibis searches one named at launch alone,
    without its own references."""
    return json.dumps({"schema_version": 2, "update_checks": False, "paste": True,
                       "library": {"bibtex": str(library)},
                       "shortcut": {"macos": shortcut}}).encode()

COLLECTOR_TITLE = "ibis-journey-collector"

DEFAULT_SHORTCUT = "super+shift+y"

ANOTHER_IBIS = ("Quit every Ibis, the installed one included, before the journey; it answers the same shortcut. "
                "Or keep it open and pass another one, such as --shortcut ctrl+alt+shift+y")


ISOLATES = dict.fromkeys(range(0x2066, 0x206A))


def shows(strings, text):
    """Whether text is shown, also when highlighting splits it into pieces."""
    return text in strings or text in "".join(strings) or text in " ".join(strings)


class MacOS:
    """TextEdit, Terminal and Ibis through Accessibility and posted keys.

    Needs this terminal to have Accessibility access. Reads only the text of
    the journey's own TextEdit document and Ibis's own windows, and types only into Ibis."""

    name, terminal = "TextEdit", "Terminal"
    select_all = "super+a"
    pasted, pasted_citation = JOURNEY_PASTED, JOURNEY_CITATION

    @staticmethod
    def preflight(shortcut):
        if running("IbisNative") and shortcut == DEFAULT_SHORTCUT:
            raise Unavailable(ANOTHER_IBIS)

    def __init__(self, folder):
        self.picker_title = "Ibis, citation picker"
        if not shutil.which("swiftc"):
            raise Unavailable("The macOS journey needs swiftc (Xcode Command Line Tools)")
        self.helper_path = folder / "journey-helper"
        source = Path(__file__).resolve().parent / "macos-journey.swift"
        try:
            with turn() as env:
                subprocess.run(["swiftc", "-O", str(source), "-o", str(self.helper_path)], check=True,
                               capture_output=True, timeout=300, env=env)
        except (subprocess.SubprocessError, OSError):
            raise Unavailable("The macOS journey helper could not be built") from None
        if not self.helper("trusted")["accessibility"]:
            raise Unavailable("Give this terminal Accessibility access in System Settings > Privacy & Security")
        self.kept_clipboard = kept_clipboard(wait=30)
        try:
            self.kept_clipboard.__enter__()
        except TimeoutError as error:
            raise Unavailable(str(error)) from None
        self.app = None  # The Ibis process, set by the journey.
        self.last_picker = self.last_shown = None
        self.collector_pid = None
        self.collector = self.editor = None

    def helper(self, *arguments):
        result = subprocess.run([str(self.helper_path), *map(str, arguments)], capture_output=True, text=True, timeout=20)
        try:
            answer = json.loads(result.stdout)
        except ValueError:
            raise RuntimeError("macOS journey helper gave no answer") from None
        if result.returncode or "error" in answer:
            raise RuntimeError(f"macOS journey helper refused: {answer.get('error', 'unknown')}")
        return answer

    def key(self, chord):
        *modifiers, name = chord.split("+")
        names = {"super": "cmd", "ctrl": "ctrl", "shift": "shift", "alt": "alt"}
        self.helper("key", name.lower(), *(names[modifier] for modifier in modifiers))

    def text(self, text):
        self.helper("type", text)

    def ibis_focused(self, value=None, field="Search references"):
        """The picker is on screen and the system's focus is Ibis's search field, or its other `field`.

        Keys are posted only after this, so they cannot reach another app."""
        picker = self.helper("picker", self.app.pid)
        self.last_picker = {"onscreen": self.picker_title in picker["onscreen"], "role": picker["role"],
                            "search": picker["label"] == field,
                            "system_focus_is_ibis": picker["system_pid"] == self.app.pid,
                            "value_matches": value is None or picker["value"] == value}
        return all(self.last_picker[key] for key in ("onscreen", "search", "system_focus_is_ibis", "value_matches"))

    def ibis_strings(self):
        # Names inside sentences come wrapped in Unicode isolation marks
        # (U+2066 to U+2069) so they read right in either direction.
        return [text.translate(ISOLATES) for text in self.helper("strings", self.app.pid)["strings"]]

    def textedit_paste_offer(self):
        strings = self.ibis_strings()
        if shows(strings, "Paste into TextEdit"):
            return "paste"
        if not shows(strings, "Copy Citation"):
            return "unknown"
        reasons = {
            "Ibis needs Accessibility access to paste safely.": "accessibility-required",
            "Ibis needs your OK to paste.": "paste-permission-required",
            "Ibis replaces only text it showed you.": "selection-not-shown",
            "The target app or window changed.": "target-changed",
            "Automatic paste is unavailable in this app.": "copy-only",
        }
        return next((reason for message, reason in reasons.items() if message in strings), "copy")

    def picker_onscreen(self):
        return self.picker_title in self.helper("picker", self.app.pid)["onscreen"]

    def picture(self, path):
        """Ibis's front window alone, never the desktop behind it, nor a file dialog with the person's own folders."""
        if self.app is None or self.app.poll() is not None:
            return
        if self.helper("file-dialog", self.app.pid)["found"]:
            raise RuntimeError("a file dialog is open")
        subprocess.run(["screencapture", "-o", "-x", "-l", str(self.helper("picker", self.app.pid)["window"]), str(path)],
                       check=True, capture_output=True, timeout=20)

    def notice_onscreen(self):
        return "Ibis notice" in self.helper("picker", self.app.pid)["onscreen"]

    def ibis_shows(self, text):
        strings = self.ibis_strings()
        self.last_shown = {"strings": len(strings), "whole": text in strings,
                           "pieces": [word in " ".join(strings) for word in text.split()]}
        return shows(strings, text)

    def clipboard(self, *, timeout=20):
        return subprocess.run(["pbpaste"], capture_output=True, text=True, check=True, timeout=timeout).stdout

    def set_clipboard(self, text):
        subprocess.run(["pbcopy"], input=text, text=True, check=True, timeout=20)

    def front(self):
        return self.helper("front")

    def open_document(self, document):
        # A previous run can leave TextEdit running without windows. Open a
        # separate instance and accept only its exact disposable document.
        before = subprocess.run(["pgrep", "-x", "TextEdit"], capture_output=True, text=True, timeout=10)
        if before.returncode not in (0, 1):
            raise Unavailable("Cannot identify existing TextEdit processes")
        existing = set(before.stdout.split())
        subprocess.run(["open", "-n", "-a", "TextEdit", str(document)], check=True, timeout=30)

        def textedit():
            front = self.front()
            pid = front["pid"]
            if (front["bundle"] == "com.apple.TextEdit" and str(pid) not in existing
                    and self.helper("document", pid, document).get("available")):
                return pid
            return None
        self.editor = wait_for(textedit, "TextEdit in front with the invented document")
        self.document_path = document
        os.environ["IBIS_TRY_DOCUMENT"] = str(document)
        wait_for(lambda: self.document().get("text") == JOURNEY_DOCUMENT, "TextEdit shows the invented document")
        def writing():
            return (self.helper("focus").get("pid") == self.editor
                    or self.helper("click", self.editor, document)["done"] and time.sleep(.5))
        wait_for(writing, "the document has the keyboard")

    def document(self):
        return self.helper("document", self.editor, self.document_path)

    def select(self, start, length):
        self.helper("select", self.editor, self.document_path, start, length)

    def document_in_front(self):
        return self.front()["pid"] == self.editor

    def open_collector(self, folder, received):
        title = f"{COLLECTOR_TITLE}-{folder.name}"
        script = folder / f"{title}.command"
        ready = folder / "collector-ready"
        self.collector_arguments = [str(received), str(ready), title]
        arguments = shlex.join([sys.executable, "-c", SYNTHETIC_EDITOR_SCRIPT, *self.collector_arguments])
        script.write_text(f"#!/bin/sh\nexec {arguments}\n", encoding="utf-8")
        script.chmod(0o700)
        subprocess.run(["open", "-a", "Terminal", str(script)], check=True, timeout=30)
        self.collector = script

        def ready_pid():
            if not ready.is_file():
                return None
            record = ready.read_text(encoding="ascii")
            if record.endswith("\n") and record.strip().isdecimal():
                return int(record)

        self.collector_pid = wait_for(ready_pid, "the Terminal collector enters raw mode")

        def send_control_key():
            self.require_live_collector()
            front = self.front()
            return front["bundle"] == "com.apple.Terminal" and self.helper("collector-key", front["pid"], title)["posted"]

        wait_for(send_control_key, "the focused Terminal collector receives its control key")

        def observed_baseline():
            data = received.read_bytes()
            return data if data == b"z" else None

        baseline = wait_for(observed_baseline, "the Terminal collector records exactly its control key")
        self.require_live_collector()
        return baseline

    def require_live_collector(self):
        process = subprocess.run(["ps", "-ww", "-p", str(self.collector_pid), "-o", "state=,command="],
                                 capture_output=True, text=True, timeout=10)
        fields = process.stdout.strip().split(maxsplit=1)
        # Darwin ps escapes newlines, and framework Python can replace its launcher executable.
        code = SYNTHETIC_EDITOR_SCRIPT.replace("\n", r"\012")
        expected = " -c " + code + " " + " ".join(self.collector_arguments)
        if process.returncode or len(fields) != 2 or fields[0][0] in "TZ" or not fields[1].endswith(expected):
            raise AssertionError("The exact Terminal collector is no longer reading")

    def close(self):
        self.kept_clipboard.__exit__(None, None, None)
        # A person can open another window while the journey is running.
        if self.editor:
            os.environ.pop("IBIS_TRY_DOCUMENT", None)
            self.helper("close-document", self.editor, self.document_path)
        if self.collector:
            if self.collector_pid and self.collector_pid > 1:
                with suppress(AssertionError, ProcessLookupError):
                    self.require_live_collector()
                    os.kill(self.collector_pid, signal.SIGTERM)
            terminal = subprocess.run(["pgrep", "-x", "Terminal"], capture_output=True, text=True, timeout=10).stdout.split()
            for pid in terminal:
                self.helper("close", pid, self.collector.stem)


class LibraryPage:
    """The Ibis window's hands for the Library steps every system shares: native_check.library."""

    fields = "AXTextField,AXTextArea"

    def __init__(self, native, folder):
        self.native, self.folder, self.picture = native, folder, native.picture
        self.open()

    def open(self):
        # The Mac has no default key for this window, so open it as a person would: from the picker's commands.
        self.command(say("home-open"))
        wait_for(lambda: self.control("AXMenuButton,AXPopUpButton", say("verify-add"))["found"], "the Library opens")

    def command(self, words):
        self.native.helper("key", "k", "cmd")
        wait_for(lambda: self.native.ibis_focused(field=say("palette-actions-title")), "Commands takes the keyboard")
        self.native.helper("type", words)
        # The search field echoes the query before the command has arrived.
        wait_for(lambda: self.native.helper("picker-press", self.native.app.pid, words)["done"],
                 f"the picker offers {words}")

    def control(self, roles, name, nth=0, *action):
        return self.native.helper("control", self.native.app.pid, roles, name, nth, *action)

    def keys(self, *arguments):
        """Post keys only while the Ibis window is in front, so they cannot reach another app."""
        wait_for(lambda: self.native.front()["pid"] == self.native.app.pid, "the Ibis window in front")
        self.native.helper(*arguments)

    def press(self, name):
        if name == say("home-attach-pdf"):  # What can be done with the chosen reference is in the menu.
            return self.act(name)
        if name == say("picker-undo"):
            # A refusal replaces the receipt. Commands still offers Undo for the same file.
            return self.act(say("home-local-undo-file", file=self.library_file))
        wait_for(lambda: self.control("AXButton", name, 0, "press").get("done"), f"{name} is available")

    def menu(self, button, *entries):
        wait_for(lambda: self.native.helper("menu", self.native.app.pid, button, *entries)["done"], f"{button} is available")

    filter = menu

    def act(self, *entries):
        self.menu(say("picker-commands"), *entries)

    def typing(self, field):
        wait_for(lambda: self.control(self.fields, field).get("focused"), f"the keyboard starts in {field}")

    def type(self, text):
        self.keys("type", text)

    def fill(self, field, text, nth=0):
        wait_for(lambda: self.control(self.fields, field, nth, "focus").get("focused"), f"{field} takes the keyboard")
        self.keys("key", "a", "cmd")
        self.type(text) if text else self.keys("key", "delete")
        wait_for(lambda: self.control(self.fields, field, nth).get("value") == text, f"{field} holds the typed text")

    def save(self, button=None):
        if button:
            self.press(button)
        else:
            self.keys("key", "return")
        wait_for(lambda: not self.control("AXSheet", "")["found"], "the form closes after saving")

    def pick(self, file, _title=None):
        self.go_to(file)

    def choose_library(self, file):
        self.go_to(file)
        self.library_file = file.name

    def go_to(self, file):
        dialog = lambda *press: self.native.helper("file-dialog", self.native.app.pid, *press)
        wait_for(lambda: dialog()["found"], "the file dialog opens")

        def name():
            self.keys("key", "g", "cmd", "shift")  # Go to Folder also takes a file's path.
            time.sleep(1)
            self.keys("key", "a", "cmd")
            self.type(str(file))
            time.sleep(1)
            self.keys("key", "return")
            time.sleep(1)

        def closed():  # The dialog can miss the path, or a press while it still finds the file.
            if not dialog()["found"]:
                return True
            if not dialog("press")["done"]:
                name()
            time.sleep(1)
            return False
        name()
        wait_for(closed, "the file dialog closes")

    def reviewed(self, title):
        wait_for(lambda: self.control("AXCheckBox", title).get("value") == "1", f"the review offers {title}")

    def noted(self, message):
        wait_for(lambda: message in self.native.ibis_strings(), f"the review says {message}")

    def search(self, words):
        self.fill(say("picker-search-label"), words)

    def sort(self, by):
        self.menu(say("home-local-filter"), say("home-local-sort"), by)

    def order(self, *titles):
        wait_for(lambda: [title for row in self.rows() for title in titles if title in row] == [*titles],
                 f"the list in the order {', '.join(titles)}")

    def rows(self):
        return self.native.helper("rows", self.native.app.pid)["rows"]

    def row(self, title, *details):
        wait_for(lambda: any(title in row and all(word in " ".join(row) for word in details) for row in self.rows()),
                 f"the list shows {title}")

    def gone(self, title):
        wait_for(lambda: (rows := self.rows()) and not any(title in row for row in rows), f"the list drops {title}")

    def choose(self, *titles):
        wait_for(lambda: self.native.helper("select-rows", self.native.app.pid, *titles)["done"],
                 f"{', '.join(titles)} selected")

    def select_all(self):
        self.act(say("home-local-select-all"))

    def counted(self, number):
        wait_for(lambda: number in self.native.helper("chosen", self.native.app.pid)["counts"], f"{number} references chosen")

    def undo(self, button):
        self.act(button)

    def said(self, message):
        wait_for(lambda: message in self.native.ibis_strings(), "the Library says what changed")

    def found(self, words, title):
        self.native.app.toggle()
        wait_for(self.native.ibis_focused, "the picker opens over the Library")
        self.native.key(self.native.select_all)
        self.native.helper("type", words)
        wait_for(lambda: shows(self.native.helper("strings", self.native.app.pid, self.native.picker_title)["strings"], title),
                 f"the picker finds {title}")

    def to_library(self):
        self.picker()
        self.open()

    def library_again(self):
        # Closing the file panel and returning the keyboard are separate AppKit events.
        wait_for(lambda: self.native.ibis_focused() or not self.native.last_picker["onscreen"],
                 "the picker takes the keyboard after the file panel")
        if self.native.last_picker["onscreen"]:
            self.native.key("Escape")
            wait_for(lambda: not self.native.picker_onscreen(), "Escape hides the picker")
        wait_for(lambda: self.native.helper("raise", self.native.app.pid)["done"], "the Library comes forward")
        wait_for(lambda: self.control(self.fields, say("picker-search-label")).get("value") == "",
                 "the new library clears the previous search")

    def leave_library(self):
        pass  # The steps after it read the clipboard.

    def offered(self, *names):
        return self.native.picker_onscreen() and any(name in self.native.ibis_strings() for name in names)

    def take(self, name):
        # A button of the picker, or of the question it asks in a window of its own.
        wait_for(lambda: self.native.helper("picker-press", self.native.app.pid, name)["done"]
                 or self.control("AXButton", name, 0, "press").get("done"), f"{name} is available")

    def tool(self, name):
        self.act(name)

    def preview_share(self, look):
        self.press(say("home-share-action"))
        wait_for(lambda: self.control("AXSheet", "")["found"]
                 and any("Paper coast" in line for line in self.native.ibis_strings()), "the bibliography preview")
        look(self.picture)
        self.keys("key", "escape")
        wait_for(lambda: not self.control("AXSheet", "")["found"], "Escape closes Share")

    def page_text(self, title, words):
        self.choose(title)
        self.act(say("home-open-reference"))
        self.menu(say("picker-commands"), say("preview-page-text"))

        wait_for(lambda: words in self.control("AXTextArea", say("preview-page-text")).get("value", ""), "the page's words show")

    def leave_reader(self):
        self.press("OK")  # The system names an alert's only button.
        wait_for(lambda: not self.control("AXTextArea", say("preview-page-text"))["found"], "Page Text closes")
        self.keys("key", "w", "cmd")

    @contextmanager
    def engine_held(self):
        engine = os.path.realpath(self.native.app.bundle / "Contents/MacOS/ibis")
        listed = subprocess.run(["ps", "-axww", "-o", "pid=,args="], capture_output=True, text=True, check=True, timeout=10).stdout
        engines = [int(pid) for pid, command in (line.split(None, 1) for line in listed.splitlines())
                   if os.path.realpath(command.split(" --")[0].split(" daemon")[0].split(" __")[0]) == engine]
        assert engines, "no engine to hold"
        for pid in engines:
            os.kill(pid, signal.SIGSTOP)
        try:
            yield
        finally:
            for pid in engines:
                os.kill(pid, signal.SIGCONT)

    def picker(self):
        # Left open while the person worked in the Library, it is no longer the one with the keyboard.
        if self.native.picker_onscreen() and not self.native.ibis_focused():
            self.native.app.toggle()
            time.sleep(1)
        if not self.native.picker_onscreen():
            self.native.app.toggle()
        wait_for(self.native.ibis_focused, "the picker has the keyboard")
        self.native.key(self.native.select_all)
        self.native.helper("key", "delete")
        wait_for(lambda: self.native.ibis_focused(""), "Search is empty")
        prime_clipboard(self.native)

    def typed(self, text):
        # With the list of commands open, the same field searches that.
        wait_for(lambda: self.native.ibis_focused() or self.native.ibis_focused(field=say("palette-actions-title")),
                 "the picker has the keyboard before typing")
        self.native.helper("type", text)

    def rub_out(self):
        self.native.key("delete")

    def press_down(self):
        self.native.key("down")

    def press_return(self):
        self.native.key("return")

    def shown(self):
        return self.native.helper("strings", self.native.app.pid, self.native.picker_title)["strings"]

    def listed(self, *titles):
        text = "".join(self.shown())  # Highlighting splits a title into pieces.
        return sorted((title for title in titles if title in text), key=text.index)

    def chosen(self, citation):
        wait_for(lambda: shows([text.translate(ISOLATES) for text in self.shown()], citation), f"the preview shows {citation}")

    def told(self, message):
        wait_for(lambda: shows([text.translate(ISOLATES) for text in self.shown()], message.translate(ISOLATES)),
                 f"the picker says {message}")

    def cited(self, seconds=15):
        return until(lambda: (text := self.native.clipboard()) != CLIPBOARD_SENTINEL and text, seconds=seconds)


class MacApp:
    """Launch the staged bundle so it owns paste permission."""

    def __init__(self, path, profile):
        self.bundle = path
        self.profile = profile
        self.marker = str(app_executable(path).resolve())
        subprocess.run(["open", "-n", "--env", f"IBIS_CONFIG_DIR={profile}", "--env", "IBIS_TEST_PROFILE=1", str(path),
                        "--args", "--show"], check=True, timeout=30)
        self.pid = wait_for(self.running, "Ibis started through LaunchServices")[0]
        os.environ["IBIS_TRY_PID"] = str(self.pid)  # The helper types only while this one has the keyboard.

    def running(self):
        ps = subprocess.run(["ps", "-axww", "-o", "pid=,args="], capture_output=True, text=True, check=True, timeout=10)
        rows = (line.split(None, 1) for line in ps.stdout.splitlines())
        return [int(parts[0]) for parts in rows if len(parts) == 2
                and (parts[1] == self.marker or parts[1].startswith(self.marker + " "))]

    def require_single_instance(self):
        assert self.running() == [self.pid], "Bundled toggle must keep exactly the original native app process"

    def toggle(self):
        bundled = self.bundle / "Contents/MacOS/ibis"
        environment = dict(os.environ, IBIS_CONFIG_DIR=str(self.profile))
        with subprocess.Popen([str(bundled), "toggle", "--json"], stdout=subprocess.PIPE, env=environment,
                              stderr=subprocess.DEVNULL, text=True) as command:
            try:
                def answered():
                    self.require_single_instance()
                    return command.poll() is not None

                wait_for(answered, "the installed app acknowledges bundled toggle", timeout=15, interval=.05)
                assert command.returncode == 0, f"Bundled ibis toggle failed with exit {command.returncode}"
                assert json.load(command.stdout) == {"ibis": 1, "ok": True, "data": {"toggled": True}}, (
                    "Bundled ibis toggle did not report an acknowledged request"
                )
            finally:
                if command.poll() is None:
                    command.kill()

    def poll(self):
        return None if self.pid in self.running() else 0

    def stop(self):
        # A failed one-process check can leave several copies of this
        # exact staged executable. The path match excludes other installs.
        def signal_staged(signum):
            for pid in self.running():
                with suppress(ProcessLookupError):
                    os.kill(pid, signum)

        signal_staged(signal.SIGTERM)
        try:
            wait_for(lambda: not self.running(), "the staged native app processes stop", timeout=10)
        except AssertionError:
            signal_staged(signal.SIGKILL)
            wait_for(lambda: not self.running(), "the staged native app processes exit", timeout=10)



def app_executable(path):
    """The bundle's executable."""
    if path.suffix != ".app":
        return path
    import plistlib
    with (path / "Contents/Info.plist").open("rb") as info:
        return path / "Contents/MacOS" / plistlib.load(info)["CFBundleExecutable"]


def running(name):
    return subprocess.run(["pgrep", "-x", name], capture_output=True, timeout=10).returncode == 0


def journey_main(args):
    system = platform.system()
    attempt = Try("mac", "aqua", output=args.output)
    # Beside the steps, what helps to find why a run failed.
    report = attempt.report
    report.update(status="failed", checks=[])
    native = app = temporary = None
    exit_code = 1

    def passed(name):
        report["checks"].append({"name": name, "status": "passed"})
        print(f"PASS {name}", flush=True)

    try:
        attempt.begin()
        if system != "Darwin":
            raise Unavailable("The installed journey requires macOS")
        if args.app.suffix != ".app" or not app_executable(args.app).is_file():
            raise Unavailable("Build or install the app before the journey")
        MacOS.preflight(args.shortcut)
        temporary = tempfile.TemporaryDirectory(prefix="ibis-journey-")
        folder = Path(temporary.name).resolve()
        library = folder / "journey.bib"
        library.write_text(JOURNEY_LIBRARY, encoding="utf-8")
        document = folder / "journey.txt"
        document.write_bytes(JOURNEY_DOCUMENT.encode())  # LF on every system
        profile = folder / "profile"
        settings = profile / NATIVE_MAC_IDENTIFIER / "settings.json"
        settings.parent.mkdir(parents=True)
        (profile / ".ibis-test-profile").touch(exist_ok=False)
        settings.write_bytes(journey_settings(args.shortcut, library))
        native = MacOS(folder)
        editor, terminal = native.name, native.terminal

        attempt.next("shortcut")
        app = MacApp(args.app, profile)
        native.app = app
        # Ibis shows its picker once it starts; wait for the library, then hide it.
        wait_for(lambda: native.ibis_focused() and shows(native.ibis_strings(), JOURNEY_TITLE),
                 "the first picker has the keyboard and shows the library", timeout=60)
        native.key("Escape")
        wait_for(lambda: not native.picker_onscreen(), "Escape hides the first picker")
        passed("the app starts and Escape hides its first picker")

        native.open_document(document)
        start = JOURNEY_DOCUMENT.index(JOURNEY_QUERY)
        report["paste_attempts"] = 0
        while True:
            # Ibis copies instead when its last check before pasting cannot
            # finish in time, as on a busy runner. That safe copy, with the
            # document untouched and exactly the citation copied, earns one retry.
            report["paste_attempts"] += 1
            native.select(start, len(JOURNEY_QUERY))
            assert native.document().get("selection") == [start, len(JOURNEY_QUERY)], f"{editor} did not select the placeholder"
            native.key(args.shortcut)
            selection_failure = None
            try:
                wait_for(lambda: native.ibis_focused(JOURNEY_QUERY), "the shortcut opens Ibis with the selection as its search")
            except AssertionError as error:
                selection_failure = error
                report["selection_at_timeout"] = native.last_picker
            if selection_failure:
                wait_for(native.ibis_focused, f"the shortcut opens Ibis from {editor}")
                native.key(native.select_all)
                native.text(JOURNEY_QUERY)
                wait_for(lambda: native.ibis_focused(JOURNEY_QUERY), "the search holds the typed query")
            wait_for(lambda: native.ibis_shows(JOURNEY_TITLE), "the invented reference is found")
            wait_for(lambda: native.ibis_shows(JOURNEY_CITATION) and native.textedit_paste_offer() != "unknown",
                     "the citation and its TextEdit action are both shown")
            offer = native.textedit_paste_offer()
            report["textedit_paste_offer"] = offer
            if offer in {"accessibility-required", "paste-permission-required"}:
                raise Unavailable(f"The staged app reports {offer} for TextEdit.")
            if selection_failure:
                raise selection_failure
            assert offer == "paste", "Ibis did not offer to paste into TextEdit"
            if report["paste_attempts"] == 1:
                passed(f"the shortcut opens the picker from {editor} and searches the selection")
                look = attempt.next("search")
                native.key(native.select_all)
                native.text("zznosuchwork")
                native.key("Return")
                wait_for(lambda: native.ibis_focused("zznosuchwork") and not native.ibis_shows(JOURNEY_TITLE),
                         "Return on a miss keeps the picker open")
                assert native.document().get("text") == JOURNEY_DOCUMENT, "Return pasted the old result"
                native.key(native.select_all)
                native.text(JOURNEY_QUERY)
                wait_for(lambda: native.ibis_focused(JOURNEY_QUERY) and native.ibis_shows(JOURNEY_TITLE),
                         "the original reference after correcting the query")
                wait_for(lambda: native.ibis_shows(JOURNEY_CITATION) and native.textedit_paste_offer() == "paste",
                         "the corrected search offers to paste the citation")
                look(native.picture)
                attempt.next("cite")
            prime_clipboard(native)
            native.key("Return")

            def pasted():
                return native.document().get("text") == native.pasted
            try:
                wait_for(pasted, f"the citation replaces the selection in {editor}", timeout=15)
                break
            except AssertionError:
                text = native.document().get("text", "")
                report["paste_failure"] = {"document_unchanged": text == JOURNEY_DOCUMENT,
                                           "citation_in_document": native.pasted_citation in text,
                                           "copied_exactly": native.clipboard() == native.pasted_citation}
                safe_copy = report["paste_failure"]["document_unchanged"] and report["paste_failure"]["copied_exactly"]
                if not safe_copy or report["paste_attempts"] == 2:
                    raise AssertionError(f"{editor} did not end up with exactly the chosen citation") from None
                wait_for(lambda: not native.notice_onscreen(), "the notice goes away", timeout=15)
                wait_for(native.document_in_front, f"{editor} in front again")
        wait_for(lambda: not native.notice_onscreen(), "the notice goes away", timeout=15)
        assert native.document().get("text") == native.pasted, f"{editor} changed again after the paste: pasted more than once"
        passed(f"Enter pastes exactly the chosen citation into {editor}, once")
        attempt.next("terminal")

        # Refusal: a terminal runs pasted text as commands, so Ibis only copies.
        received = folder / "received"
        received.touch()
        terminal_baseline = native.open_collector(folder, received)
        passed(f"the focused {terminal} collector records its single control key")

        def terminal_unchanged():
            actual = received.read_bytes()
            native.require_live_collector()
            return actual == terminal_baseline

        native.key(args.shortcut)
        wait_for(native.ibis_focused, f"the shortcut opens Ibis from {terminal}")
        native.key(native.select_all)
        native.text(JOURNEY_QUERY)
        wait_for(lambda: native.ibis_focused(JOURNEY_QUERY), "the search holds the typed query")
        wait_for(lambda: native.ibis_shows(JOURNEY_TITLE), "the invented reference is found again")
        wait_for(lambda: native.ibis_shows(JOURNEY_CITATION) and native.ibis_shows("Copy Citation"),
                 "the exact citation is offered for copying")
        prime_clipboard(native)
        native.key("Return")

        def copied():
            return native.clipboard() == JOURNEY_CITATION
        try:
            wait_for(copied, "the copied citation", timeout=15)
        except AssertionError:
            clipboard = native.clipboard()
            report["terminal"] = {"clipboard": "expected" if clipboard == JOURNEY_CITATION else
                                  "sentinel" if clipboard == CLIPBOARD_SENTINEL else "other"}
            raise AssertionError(f"{terminal} did not get exactly the copied citation") from None
        wait_for(lambda: not native.notice_onscreen(), "the notice goes away", timeout=15)
        assert terminal_unchanged(), "Ibis typed or pasted into the terminal"
        passed("a terminal gets exactly the citation copied and no keystrokes")
        attempt.next("toggle")

        wait_for(lambda: not native.picker_onscreen(), "the picker is hidden before bundled toggle")
        for action, visible in (("open", True), ("hide", False), ("reopen", True)):
            app.require_single_instance()
            app.toggle()
            if visible:
                wait_for(native.ibis_focused, f"bundled toggle can {action} and focus the picker")
            else:
                wait_for(lambda: not native.picker_onscreen(), "bundled toggle can hide the picker")
            app.require_single_instance()
        assert terminal_unchanged(), "Bundled toggle sent keystrokes to the terminal"
        clipboard = native.clipboard()
        report["clipboard_after_toggle"] = ("citation" if clipboard == JOURNEY_CITATION else
                                            "sentinel" if clipboard == CLIPBOARD_SENTINEL else
                                            "empty" if not clipboard else "other")
        assert clipboard == JOURNEY_CITATION, "Bundled toggle changed the copied citation"
        passed("bundled toggle opens, hides and reopens the picker in the same native app process")
        attempt.next()
        library_steps(LibraryPage(native, folder), attempt.step)
        exit_code = attempt.end()
        report["status"] = "failed" if exit_code else "passed"
    except Unavailable as error:
        exit_code = attempt.end(error)
        report.update(status="unavailable", reason=str(error))
    except (AssertionError, RuntimeError, ValueError, KeyError, TypeError, subprocess.SubprocessError, OSError) as error:
        attempt.end(error)
        report["reason"] = str(error) if isinstance(error, (AssertionError, RuntimeError)) else type(error).__name__
        if native:
            with suppress(RuntimeError, subprocess.SubprocessError, OSError):
                native.picture(args.output.parent / "mac" / "stopped.png")
            report["last_picker"] = native.last_picker  # Booleans and a role name only.
            report["last_shown"] = native.last_shown
            report["app_running"] = bool(app) and app.poll() is None
    finally:
        for cleanup in (app.stop if app else None, native.close if native else None,
                        temporary.cleanup if temporary else None):
            try:
                if cleanup:
                    cleanup()
            except (OSError, subprocess.SubprocessError, RuntimeError, AssertionError):
                report.update(status="failed", result="fail", reason="Journey cleanup failed")
                exit_code = 1
        print("NATIVE JOURNEY " + json.dumps(report), flush=True)
        attempt.save()
    return exit_code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--shortcut", default=DEFAULT_SHORTCUT, help="key chord")
    args = parser.parse_args()
    return journey_main(args)


if __name__ == "__main__":
    sys.exit(main())
