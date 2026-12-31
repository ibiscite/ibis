"""Check an invented Quarto document in the Ibis window, or with --try the whole way a new person goes."""
import argparse
from contextlib import contextmanager
import ctypes
import json
import shutil
from pathlib import Path
import subprocess
import sys

from shots import DOCUMENT_TITLE, capture_window, check, controls, review_document, show_window, wait, welcome_tour

say = check.native_check.say


def library_controls(driver, process, read):
    _, press, _, _ = controls(driver, process, read)

    def library_focus(home, control):
        wait(process, lambda: read(home, action="HomeLibraryFocus", reviewQuery={"id": control}).get("ready"),
             f"keyboard focus on {control}")

    def library_menu(home, button, *entries):
        library_focus(home, button)
        press(home, check.ENTER)
        for entry in entries:
            wait(process, lambda: read(home, action="HomeReviewControl",
                                       reviewQuery={"name": entry, "focus": True}).get("focused"),
                 f"keyboard focus on {entry}")
            press(home, check.ENTER)

    return library_focus, library_menu


class LibraryPage:
    """The Ibis window's hands for the Library steps every system shares: native_check.library."""

    held = False
    reader = None

    def __init__(self, folder, driver, process, read, home, find):
        self.folder, self.driver, self.process, self.home, self.found = folder, driver, process, home, find
        self.look = lambda window, **query: read(window, action="HomeReviewControl", reviewQuery=query)
        self.read = lambda action, **query: read(self.home, action=action, reviewQuery=query)
        self.require, self.keys, _, self.file_name = controls(driver, process, read)
        self.focus, self.open_menu = library_controls(driver, process, read)

    def wait(self, condition, description):
        return wait(self.process, condition, description)

    def picture(self, path):
        # Looking a reference up in the picker closes this window.
        window = self.reader or self.home
        if window in self.driver.windows():
            capture_window(window, self.process.pid, path)

    def field(self, name, nth=0, **options):
        return self.read("HomeReviewControl", name=name, field=nth, **options)

    def bar(self, control, *entries, expected=None):
        """Open a button in the Library's command bar, which keeps the ones that do not fit in More."""
        def ready():
            item = self.read("HomeReviewControl", id=control, focus=True)
            if item.get("focused") and expected is not None and item.get("name") != expected:
                raise AssertionError(f"{control} in More names a different file")
            return item.get("focused")

        for _ in range(3):
            self.wait(lambda: self.read("HomeLibraryFocus", id="MoreButton").get("ready"), "the command bar")
            if ready():
                break
            self.keys(self.home, check.ENTER)
            # A search that starts just now takes the keyboard back, and Return with it. Then More is still closed.
            if check.native_check.until(ready, seconds=5):
                break
        else:
            raise AssertionError(f"Timed out waiting for {control} in More")
        self.keys(self.home, check.ENTER)
        for entry in entries:
            self.press(entry)

    def menu(self, button, *entries):
        if button != say("verify-add"):
            raise ValueError(f"No menu named {button}")
        self.bar("LibraryAdd", *entries)

    def act(self, *entries):
        self.open_menu(self.home, "MoreButton", *entries)

    def undo(self, _button):
        self.bar("LibraryUndo")
        # A PDF warning stays open and hides the next save confirmation.
        notices = [say("claim-addition-back"), say("claim-detached", file="tide.pdf")]
        self.wait(lambda: self.read("HomeReviewControl", id="LibraryStatus", dismiss=notices).get("dismissed"),
                  "the Library to report what happened to the PDF after Undo")

    def press(self, name):
        if name == say("picker-undo"):
            # More keeps Undo available after a refusal. Check its target before either press.
            return self.bar("LibraryUndo", expected=say("home-local-undo-file", file=self.library_file))
        if name == say("home-attach-pdf"):  # Every command of the Library is in the bar or in More, always.
            return self.act(name)
        applying = name == check.native_check.say_one("bib-change-apply")
        if applying:
            self.wait(lambda: not self.read("HomeReviewControl", id="LibraryStatus"), "the previous receipt to close")
        self.wait(lambda: self.read("HomeReviewControl", name=name, focus=True).get("focused"), name)
        self.keys(self.home, check.ENTER)
        if applying:
            # The file changes before WinUI finishes reloading the list and replacing Undo in More.
            applied = say("home-applied")
            self.wait(lambda: (self.read("HomeReviewControl", id="LibraryStatus").get("name") or "").startswith(applied),
                      applied)

    def pick(self, file, _title=None):
        self.file_name(file)

    def typing(self, name):
        self.wait(lambda: self.field(name).get("focused"), f"the keyboard to start in {name}")
        self.typed_in = name, 0

    def type(self, text):
        self.require(self.home)
        self.driver.text(text)
        # The next button takes the keyboard at once, also from letters still on their way.
        self.wait(lambda: self.field(*self.typed_in).get("text") == text, f"{text} in {self.typed_in[0]}")

    def fill(self, name, text, nth=0):
        self.wait(lambda: self.field(name, nth, focus=True).get("focused"), f"keyboard focus on {name}")
        self.keys(self.home, check.CTRL, 0x41)
        self.typed_in = name, nth
        self.type(text) if text else self.keys(self.home, 0x08)
        self.wait(lambda: self.field(name, nth).get("text") == text, f"the typed text in {name}")

    def save(self, button=None):
        if button:
            self.wait(lambda: self.read("HomeReviewControl", id="PrimaryButton").get("name") == button, button)
            self.focus(self.home, "PrimaryButton")
        self.keys(self.home, check.ENTER)
        self.wait(lambda: not self.read("HomeReviewControl", id="PrimaryButton").get("name"), "the form to close after saving")

    def said(self, message):
        self.wait(lambda: self.read("HomeReviewControl", id="LibraryStatus").get("name") == message, message)

    def reviewed(self, title):
        self.wait(lambda: self.read("HomeReviewControl", name=title, scrolled=True).get("checked") == "On", f"{title} in the review")

    def noted(self, message):
        try:
            self.wait(lambda: self.read("HomeReviewControl", name=message, scrolled=True).get("name"), f"{message} in the review")
        except AssertionError:
            if message == say("reason-addition-changed") and self.process.poll() is None:
                for control in ("Problem", "LibraryStatus", "LibraryUndo", "MoreButton"):
                    state = self.read("HomeReviewControl", id=control)
                    print(control, "absent" if not state else "disabled" if state.get("disabled")
                          else "focused" if state.get("focused") else "visible")
            raise

    def search(self, words):
        self.fill(say("picker-search-label"), words)
        self.keys(self.home, check.ENTER)

    def sort(self, by):
        self.bar("LibraryFilter", say("home-local-sort"), by)

    def order(self, *titles):
        def listed():
            rows = [self.read("HomeLibraryRow", title=title) for title in titles]
            return all(row.get("found") and row["top"] is not None for row in rows) and [row["top"] for row in rows] == sorted(row["top"] for row in rows)

        self.wait(listed, f"the order {', '.join(titles)}")

    def row(self, title, *details):
        self.wait(lambda: (row := self.read("HomeLibraryRow", title=title)).get("found") and
                  all(word in row["details"] for word in details), f"{title} in the list")

    def gone(self, title):
        self.wait(lambda: self.read("HomeLibraryRow", title=title).get("found") is False, f"{title} to leave the list")

    def choose(self, *titles):
        if not self.held:
            self.focus(self.home, "LibraryAdd")  # Ready again once the last change has redrawn the list.
        for title in titles:
            self.wait(lambda: self.read("HomeLibraryRow", title=title, select=title == titles[0],
                                        add=title != titles[0]).get("selected"), f"{title} selected")

    def select_all(self):
        self.act(say("home-local-select-all"))

    def counted(self, number):
        self.wait(lambda: (self.read("HomeReviewControl", id="LibrarySummary").get("name") or "").startswith(f"{number} of "),
                  f"the commands to be for {number} references")

    def tool(self, name):
        self.act(name)

    def page_text(self, title, words):
        self.choose(title)
        self.bar("LibraryOpen")

        def opened():
            window = self.driver.foreground()
            if not window or window == self.home or self.driver.owner(window) != self.process.pid:
                return None
            # The Library's closing More popup can still be in front. Only the Reader
            # itself owns the page, which takes focus once loading finishes.
            page = self.look(window, id="Viewport", windowOnly=True)
            return window if page.get("focused") and self.driver.foreground() == window else None

        self.reader = self.wait(opened, "the Reader with keyboard focus on the page")
        self.wait(lambda: self.look(self.reader, id="PreviewShare").get("name") == say("preview-share"),
                  "Share visible beside the reader commands")
        self.go(self.reader, id="MoreButton", windowOnly=True)
        self.go(self.reader, name=say("preview-page-text"))
        self.wait(lambda: words in (self.page_words().get("text") or ""), f"{words} in Page Text")

    def go(self, window, **control):
        self.wait(lambda: self.look(window, focus=True, **control).get("focused"), f"keyboard focus on {control}")
        self.keys(window, check.ENTER)

    def page_words(self):
        return self.look(self.reader, name=say("preview-page-text"), field=0)

    def leave_reader(self):
        self.keys(self.reader, check.ESCAPE)
        self.wait(lambda: self.page_words().get("text") is None, "Page Text to close")
        self.keys(self.reader, 0x12, 0x73)  # Alt+F4
        self.wait(lambda: self.reader not in self.driver.windows(), "the Reader to close")
        self.reader = None

    @contextmanager
    def engine_held(self):
        """Nothing the Library asks for is answered until this ends."""
        kernel, ntdll = ctypes.WinDLL("kernel32", use_last_error=True), ctypes.WinDLL("ntdll")
        kernel.OpenProcess.restype = ctypes.c_void_p
        engine = Path(self.process.args[0]).with_name("ibis.exe")
        found = subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='ibis.exe'\" | "
                                "ForEach-Object { \"$($_.ProcessId) $($_.ExecutablePath)\" }"],
                               capture_output=True, text=True, check=True, timeout=30).stdout.splitlines()
        engines = [int(pid) for pid, _, path in (line.partition(" ") for line in found) if path and Path(path) == engine]
        assert engines, "no engine to hold"
        handles = [ctypes.c_void_p(kernel.OpenProcess(0x0800, False, pid)) for pid in engines]  # PROCESS_SUSPEND_RESUME
        for handle in handles:
            ntdll.NtSuspendProcess(handle)
        self.held = True
        try:
            yield
        finally:
            self.held = False
            for handle in handles:
                ntdll.NtResumeProcess(handle)
                kernel.CloseHandle(handle)


def exercise(app, environment, document, unreadable, module, driver, pictures):
    with review_document() as foreground:
        show_window(driver, foreground, DOCUMENT_TITLE)
        with check.open_picker(app, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            require_foreground, press, act, file_name = controls(driver, process, read)

            def checked(home, page=14):
                result = read(home, action="HomeReport")
                citations = result.get("citations", [])
                return (result.get("document") == document.name and result.get("finding")
                        and [row.splitlines()[0] for row in citations] == ["atlas2026, 12", "clouds2025, 12", f"clouds2052, {page}"])

            def report_control(action, focus=False):
                return read(home, action="HomeReviewControl", reviewQuery={"id": action, "focus": focus})

            def described(action):
                item = report_control(action)
                return item.get("name") and item.get("help")

            def more():
                wait(process, lambda: report_control("MoreButton", True).get("focused"), "More document actions")
                press(home, check.ENTER)

            def refused(home):
                result = read(home, action="HomeReport")
                return result.get("document") == unreadable.name and result.get("problem") and not result.get("finding")

            def open_document(home, path, picture=None):
                wait(process, lambda: act(home, "HomeChooseDocument"), "the Choose Document control")
                if picture is not None:
                    capture_window(home, process.pid, picture)
                press(home, check.ENTER)
                file_name(path)

            picker = show_window(driver, process, "Ibis Picker")
            wait(process, lambda: read(picker).get("focus") == "Search", "the picker's search focus")
            press(picker, check.CTRL, check.SHIFT, 0x4C)  # Ctrl+Shift+L
            home = show_window(driver, process, "Ibis")
            open_document(home, document, pictures / "home.png" if pictures is not None else None)
            try:
                wait(process, lambda: checked(home), "the selected document and its missing citation finding")
            except AssertionError:
                if pictures is not None:
                    capture_window(home, process.pid, pictures / "home-document-missing.png")
                raise
            wait(process, lambda: described("repair-key-fix-rename"), "the suggested correction and its help")
            # WinUI can move a group of actions into the command bar overflow.
            toolbar = ("home-check-document", "home-open-document", "home-reveal-file", "reply-title")
            hidden = [action for action in toolbar if not described(action)]
            if hidden:
                more()
                for action in hidden:
                    wait(process, lambda: described(action), f"{action} and its help in More")
                press(home, check.ESCAPE)
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-document.png")
            wait(process, lambda: read(home, action="HomeReviewControl",
                                       reviewQuery={"name": "Review Next", "focus": True}).get("focused"),
                 "Review Next")
            press(home, check.ENTER)
            original = document.read_bytes()
            for control in ("repair-key-fix-rename", "UndoChange"):
                wait(process, lambda: read(home, action="HomeReport", reviewQuery={"focus": control}).get("focused"),
                     f"keyboard focus on {control}")
                press(home, check.ENTER)
                expected = original.replace(b"clouds2052", b"clouds2025") if control == "repair-key-fix-rename" else original
                wait(process, lambda: document.read_bytes() == expected, f"the manuscript after {control}")
            wait(process, lambda: checked(home), "the original finding after Undo")

            open_document(home, unreadable)
            wait(process, lambda: refused(home), "the selected Word document and its check error")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-document-check-error.png")
            print("WinUI kept the selected Word document after its check failed and cleared the previous finding.",
                  flush=True)

            wait(process, lambda: read(home, action="HomeSelectDocuments").get("selected"), "the Documents item")
            wait(process, lambda: read(home, action="HomeRecentDocument", reviewQuery={"name": document.name}).get("focused"),
                 "the recent manuscript")
            press(home, check.ENTER)
            wait(process, lambda: checked(home), "the reopened manuscript and its finding")
            prose = b"An invented observation shifts the citation line.\n\n"
            document.write_bytes(original.replace(b"Its final map", prose + b"Its final map", 1)
                                 .replace(b"[@clouds2052, p. 14]", b"[@clouds2052, p. 17]", 1))
            assert document.read_bytes() != original
            if not described("home-check-document"):
                more()
            wait(process, lambda: report_control("home-check-document", True).get("focused"),
                 "the check action after an external prose edit")
            press(home, check.ENTER)
            wait(process, lambda: checked(home, page=17), "the report after the prose edit")

            press(home, check.CTRL, 0x46)  # Ctrl+F from This Document
            wait(process, lambda: read(home, action="HomeReviewControl", reviewQuery={"id": "LibrarySearch"}).get("name"),
                 "the Library search after Ctrl+F")
            require_foreground(home)
            driver.text("Invented Atlas")
            wait(process, lambda: read(home, action="HomeLibraryRow", reviewQuery={"title": "An Invented Atlas"}).get("found")
                 and read(home, action="HomeLibraryRow", reviewQuery={"title": "An Invented Cloud Survey"}).get("found") is False,
                 "the Library filtered by the keys typed after Ctrl+F")


def journey(app, env, step):
    module = check.load_driver()
    try:
        driver = module.Windows()
        check.require_picker_closed(env)
    except (module.Unavailable, subprocess.CalledProcessError) as error:
        raise check.native_check.Unavailable() from error
    sequence = driver.user32.GetClipboardSequenceNumber

    def clipboard(*command):
        return subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", *command], capture_output=True, text=True,
                              check=True, timeout=30, creationflags=subprocess.CREATE_NO_WINDOW).stdout.strip()
    shortcut = (check.CTRL, check.SHIFT, 0x59)
    library = Path(env["HOME"]) / "Lanterns.bib"

    def window(title, after=None):
        def front():
            w = driver.foreground()
            return w if w and driver.owner(w) == process.pid and driver.title(w) == title else None
        return wait(process, front, f"{title} in front after {after}" if after else title)

    def search(*, library_ready=False, after=None):
        picker = window("Ibis Picker", after)
        # During a reopen Search accepts typing before the command bindings arrive.
        def ready():
            state = read(picker)
            return state.get("focus") == "Search" and (not library_ready or state.get("libraryReady"))
        wait(process, ready, "Search focus and picker commands")
        return picker

    def exited():
        if code := process.wait(timeout=10):
            raise AssertionError(f"Ibis did not quit normally (exit {code})")

    def picture(window):
        return lambda path: capture_window(window, process.pid, path)

    process = None
    every_step = step

    @contextmanager
    def step(name, **options):
        """A step that shows how it failed: Ibis's own window alone."""
        with every_step(name, **options) as look:
            try:
                yield look
            except AssertionError:
                ours = [w for w in driver.windows() if process and driver.owner(w) == process.pid]
                print(f"windows {name}: {len(ours)} of Ibis's windows open, {driver.kind(driver.foreground())} in front")
                if ours:
                    look(picture(driver.foreground() if driver.foreground() in ours else ours[0]))
                raise

    with step("welcome") as look:
        before = sequence()
        with check.open_picker(app, env, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)
            _, press, _, _ = controls(driver, process, read)
            welcome = show_window(driver, process, "Welcome to Ibis")
            # Ctrl+Shift+Y is still available to the OS on the first page.
            def shortcut_taken():
                if not driver.user32.RegisterHotKey(None, 1, 0x0006, 0x59):
                    return True
                driver.user32.UnregisterHotKey(None, 1)

            if shortcut_taken():
                raise AssertionError("The opening shortcut was registered before Welcome explained it")

            welcome_tour(driver, process, read, welcome, library, shortcut=shortcut,
                         capture=lambda name: look(picture(welcome)) if name == "welcome-landed" else None)
            if sequence() != before:
                raise AssertionError("Practice changed the clipboard")
            press(window("Ibis"), *shortcut)
            picker = search()
            driver.text("lamp")
            wait(process, lambda: read(picker, reviewQuery="lamp").get("reviewQuery"), "the old search")
            # Typed at once: the letters belong to the commands, not to the old search.
            press(picker, check.CTRL, 0x4B)
            driver.text("add reference")
            wait(process, lambda: read(picker, reviewQuery="add reference").get("reviewQuery"), "a clean command search")
            # Search takes the words before the commands are there, and a second press until then is not for closing.
            wait(process, lambda: read(picker, action="ReadAddPalette").get("chosen"), "the commands")
            # Closed, they give the search back. Add Reference would look it up, so it goes first.
            press(picker, check.CTRL, 0x4B)
            wait(process, lambda: read(picker, reviewQuery="lamp").get("reviewQuery"), "the old search again")
            press(picker, check.CTRL, 0x41)
            press(picker, 0x08)
            wait(process, lambda: read(picker).get("query") == "", "an empty search")
            press(picker, check.CTRL, 0x4B)
            driver.text("add reference")
            wait(process, lambda: read(picker, action="ReadAddPalette").get("chosen"), "Add Reference")
            press(picker, check.ENTER, runs=True)
            home = window("Ibis")
            wait(process, lambda: read(home, action="HomeReviewControl", reviewQuery={"id": "CloseButton"}).get("name"),
                 "the Add Reference form")
            press(home, check.ESCAPE)
            if driver.owner(picker) != process.pid or picker in driver.windows():
                raise check.Refused("Expected the owned, hidden picker")
            driver.message(picker, 0x0010)  # WM_CLOSE
            exited()
        if library.read_bytes():
            raise AssertionError("Expected an empty new library")
        library.write_bytes((check.ROOT / "fixtures/matrix/bibtex.bib").read_bytes())
        # The editor is no app Ibis lists, and those get a key. The steps read a citation in a style.
        subprocess.run([str(app.with_name("ibis.exe")), "settings", "set", "output", "apa"], cwd=app.parent, env=env,
                       check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)

    paste_result = None
    if env.get("IBIS_TEST_PROFILE") == "1":
        # Leave the gate absent. The DEBUG picker records the decision without waiting.
        gate = Path(env["HOME"]) / "matches-handoff"
        env = dict(env, IBIS_CHECK_HANDOFF=str(gate))
        paste_result = gate.with_suffix(".result")
    with check.open_picker(app, env, module, driver) as (process, automation):
        read = check.picker_snapshot(process, automation)
        require, press, act, _ = controls(driver, process, read)
        editor = None
        try:
            with step("shortcut"):
                picker = show_window(driver, process, "Ibis Picker")
                search()
                press(picker, check.ESCAPE)
                wait(process, lambda: picker not in driver.windows(), "picker to hide")
                editor = module.Editor(driver, env)
                editor.press(*shortcut)
                picker = search()
            with step("search") as look:
                require(picker)
                driver.text("lantern")
                citation = "(Vale & Øster, 2024)"

                def selected():
                    state = read(picker)
                    return (state.get("focus") == "Search" and state.get("query") == "lantern" and
                            state.get("selected") == [check.TITLES[1]] and state.get("preview") == citation)
                wait(process, selected, "selected reference and preview")
                before = sequence()
                press(picker, check.CTRL, 0x41)
                driver.text("zznosuchwork")
                press(picker, check.ENTER)
                wait(process, lambda: (state := read(picker, reviewQuery="zznosuchwork")).get("reviewQuery") and
                     not state.get("selected") and state.get("preview") == "unavailable", "no stale result")
                require(picker)
                if sequence() != before or driver.message(editor.edit, 0xB8):
                    raise AssertionError("Return on a miss touched the clipboard or the editor")
                press(picker, check.CTRL, 0x41)
                driver.text("lantern")
                wait(process, selected, "the correct citation after a miss")
                look(picture(picker))
            with step("cite"):
                copied = "Invented words copied before"
                clipboard("Set-Clipboard", f"'{copied}'")
                press(picker, check.ENTER)
                wait(process, lambda: editor.matches(citation), "one citation in the editor")
                wait(process, lambda: clipboard("Get-Clipboard", "-Raw") == copied, "what was copied before on the clipboard again")
            with step("undo"):
                editor.press(check.CTRL, 0x5A, suffix=citation)
                wait(process, editor.matches, "one Undo in the editor")
            with step("home") as look:
                editor.press(*shortcut)
                picker = search(library_ready=True)
                press(picker, check.CTRL, check.SHIFT, 0x4C)
                home = wait(process, lambda: next((w for w in driver.windows()
                    if driver.owner(w) == process.pid and driver.title(w) == "Ibis"), None), "Ibis window")
                if driver.foreground() != home and not editor.matches():
                    raise check.Refused("Lost foreground while opening Ibis")
                show_window(driver, process, "Ibis")
                wait(process, lambda: act(home, "HomeLibraryFocus", reviewQuery={"id": "LibraryAdd"}),
                     "Add in My Library")
                look(picture(home))
                press(home, check.CTRL, 0xBC)
                settings = window("Ibis Settings")
                wait(process, lambda: read(settings, settingsPage="General").get("settings"), "Settings to be ready for keys")
                press(settings, check.ESCAPE)
                wait(process, lambda: settings not in driver.windows(), "Settings to close")
                show_window(driver, process, "Ibis")
                press(home, 0x12, 0x73)
                wait(process, lambda: home not in driver.windows(), "Home to close")

            wait(process, editor.matches, "the editor in front")
            editor.press(*shortcut)
            picker = search(library_ready=True)
            press(picker, check.CTRL, check.SHIFT, 0x4C)
            home = show_window(driver, process, "Ibis")

            def found(words, title):
                page.leave_library()
                wait(process, editor.matches, "the editor in front")
                editor.press(*shortcut)
                picker = search(library_ready=True)
                require(picker)
                driver.text(words)
                wait(process, lambda: read(picker).get("selected") == [title], f"{title} in the picker")
                press(picker, check.CTRL, 0x41)
                press(picker, 0x08)  # Backspace: the next step starts from an empty Search.
                press(picker, check.ESCAPE)
                wait(process, lambda: picker not in driver.windows(), "picker to hide")

            class Page(LibraryPage):
                """Its hands in the picker, which cites into the editor and leaves it and the clipboard as they were."""

                open = None

                def picture(self, path):
                    if self.open in driver.windows():
                        capture_window(self.open, process.pid, path)
                    else:
                        super().picture(path)

                def preview_share(self, look):
                    home = self.home
                    # Share is reachable without More. The first answer already has a bibliography.
                    def share_focus():
                        return read(home, action="HomeReviewControl", reviewQuery={"id": "LibraryShare", "focus": True}).get("focused")

                    try:
                        wait(process, share_focus, "Share beside the Library commands")
                    except AssertionError:
                        if process.poll() is None:
                            for control in ("LibraryCommands", "LibraryShare", "LibrarySummary"):
                                state = read(home, action="HomeReviewControl", reviewQuery={"id": control})
                                print(control, "missing or offscreen" if not state else "disabled" if state.get("disabled")
                                      else "focused" if state.get("focused") else "enabled", state.get("name", ""))
                        raise
                    press(home, check.ENTER)
                    wait(process, lambda: read(home, action="HomeReviewControl",
                                               reviewQuery={"id": "SharePreview", "scrolled": True}).get("name"),
                         "the bibliography preview without a Review step")
                    look(self.picture)
                    press(home, check.ESCAPE)
                    wait(process, lambda: act(home, "HomeLibraryFocus", reviewQuery={"id": "LibraryAdd"}),
                         "Escape to return to the Library")

                def picker(self):
                    # Ibis can leave its picker visible behind its own Library.
                    if driver.foreground() == self.home:
                        press(self.home, *shortcut)
                    elif self.open not in driver.windows():
                        wait(process, editor.matches, "the editor in front")
                        editor.press(*shortcut)
                    self.open = search(library_ready=True, after="returning to the picker")
                    press(self.open, check.CTRL, 0x41)
                    press(self.open, 0x08)  # Backspace
                    wait(process, lambda: read(self.open).get("query") == "", "an empty Search")

                def command(self, words):
                    press(self.open, check.CTRL, 0x4B)  # K
                    self.typed(words)
                    wait(process, lambda: self.look(self.open, name=words).get("name"), f"{words} in Commands")
                    press(self.open, check.ENTER, runs=True)

                def take(self, name):
                    self.wait(lambda: self.look(self.open, name=name, focus=True).get("focused"), name)
                    press(self.open, check.ENTER, runs=True)

                def choose_library(self, file):
                    self.pick(file)
                    self.open = search(after="choosing the library file")
                    self.library_file = file.name

                def offered(self, *names):
                    return any(self.look(self.open, name=name).get("name") for name in names)

                def to_library(self):
                    self.picker()
                    press(self.open, check.CTRL, check.SHIFT, 0x4C)
                    self.home = show_window(driver, process, "Ibis")

                def library_again(self):
                    if self.open in driver.windows():
                        press(self.open, check.ESCAPE)
                        if not check.native_check.until(lambda: self.open not in driver.windows()):
                            left = {key: value for key, value in read(self.open).items()
                                    if key in ("focus", "other", "query", "libraryReady")}
                            raise AssertionError(f"Escape left the picker open: {left}")
                    show_window(driver, process, "Ibis")
                    # The old library still shows the previous query until
                    # LibrarySourcesChanged commits the picker's choice.
                    self.wait(lambda: self.field(say("picker-search-label")).get("text") == "",
                              "the new library to clear the previous search")

                def leave_library(self):
                    if self.home in driver.windows():
                        show_window(driver, process, "Ibis")
                        press(self.home, 0x12, 0x73)  # Alt+F4
                        wait(process, lambda: self.home not in driver.windows(), "the Library to close")

                def typed(self, text):
                    require(self.open)
                    driver.text(text)

                def rub_out(self):
                    press(self.open, 0x08)

                def press_down(self):
                    press(self.open, 0x28)

                def press_return(self):
                    if paste_result is not None:
                        paste_result.unlink(missing_ok=True)
                        self.guard = paste_result.with_suffix(".guard")
                        try:
                            self.guard.unlink(missing_ok=True)
                        except OSError:
                            self.guard = None  # Never attribute a previous refusal to this Return.
                    # The editor's one Undo would join this citation to the one undone before it.
                    driver.message(editor.edit, 0x00CD)  # EM_EMPTYUNDOBUFFER
                    press(self.open, check.ENTER)

                def listed(self, *titles):
                    return [title for title in dict.fromkeys(read(self.open).get("titles", [])) if title in titles]

                def chosen(self, citation):
                    # Several works are counted after the citation, which then stands between marks.
                    wait(process, lambda: (read(self.open).get("preview") or "").split("\u2069")[0].strip("\u2068") == citation,
                         f"the preview {citation}")

                def told(self, message):
                    wait(process, lambda: self.look(self.open, name=message).get("name"), f"the picker to say {message}")

                def cited(self, seconds=15):
                    text = check.native_check.until(editor.added, seconds=seconds)
                    # Only an open picker can be waiting for another choice. A hidden one
                    # may still be handing off, so give the editor the usual observation time.
                    if not text and seconds < 15 and self.open not in driver.windows():
                        text = check.native_check.until(editor.added, seconds=15 - seconds)
                        seconds = 15
                    if text:
                        editor.press(check.CTRL, 0x5A, suffix=text)
                        wait(process, editor.matches, "one Undo in the editor")
                        return text
                    try:
                        decision = paste_result.read_text(encoding="ascii") if paste_result is not None else None
                    except (OSError, UnicodeError):
                        decision = None
                    if seconds < 15 and not decision:
                        return None
                    effect = json.loads(decision) if decision else {}
                    decision = effect.get("reason") or effect.get("uncertainty") or effect.get("outcome", "unavailable")
                    front = driver.foreground()
                    where = ("editor" if front == editor.window else "picker" if front == self.open else
                             "Ibis" if front and driver.owner(front) == process.pid else "other")
                    message = (f"No citation in the editor after {seconds}s. Paste={decision}, "
                               f"pickerOpen={self.open in driver.windows()}, frontAtTimeout={where}")
                    if decision == "target-changed":
                        message += f", round={self.matches_round}" + check.native_check.paste_guard(self.guard)
                    if decision == "paste-expired":
                        raise check.native_check.PasteExpired(message)
                    raise AssertionError(message)

            page = Page(Path(env["HOME"]), driver, process, read, home, found)
            check.native_check.library(page, step)
            page.leave_library()
            with step("settings") as look:
                page.picker()
                picker = page.open
                press(picker, check.CTRL, 0xBC)
                settings = window("Ibis Settings")
                wait(process, lambda: read(settings, settingsPage="General").get("settings"), "Open Ibis")
                look(picture(settings))
                press(settings, check.ESCAPE)
                wait(process, lambda: settings not in driver.windows(), "Settings to close")
                # Settings.Closed queues focus restoration after its HWND disappears.
                picker = search(library_ready=True)
            with step("quit"):
                require(picker)
                # Explorer's version 4 callback for icon 1, WM_CONTEXTMENU at (0, 0).
                if not driver.user32.PostMessageW(picker, 0x8001, 0, 0x1007B):
                    raise AssertionError("Could not open the tray menu")
                menu = wait(process, lambda: next((w for w in driver.windows()
                    if driver.owner(w) == process.pid and driver.kind(w) == "#32768"), None), "Ibis tray menu")
                handle = driver.message(menu, 0x01E1)  # MN_GETHMENU
                last = driver.user32.GetMenuItemCount(handle) - 1
                press(picker, 0x26)  # Up selects Quit, the last menu item.
                wait(process, lambda: driver.user32.GetMenuState(handle, last, 0x0400) == 0x0080,
                     "Quit highlighted by position")
                if picker not in driver.windows():
                    raise AssertionError("Picker hid before Quit")
                press(picker, check.ENTER, runs=True)
                exited()
                wait(editor.process, editor.matches, "the editor after quitting Ibis")
                editor.close()
                editor = None
        finally:
            if editor:
                editor.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--try", dest="bash", nargs="?", const="", help="build and run the new-user check")
    parser.add_argument("--shots", type=Path, help="save the start and checked views in light and dark")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI journey runs in an interactive Windows session")
    app = args.app.resolve()
    cli = app.with_name("ibis.exe")
    if args.bash is not None:
        if args.shots:
            parser.error("Use dev.sh shots for captures")
        artifacts = [app, app.with_suffix(".dll"), cli, app.with_name("ibis_native_ffi.dll")]
        sys.exit(check.native_check.run("windows", "win32", artifacts, lambda env, step: journey(app, env, step),
                                        build=[args.bash, "scripts/dev.sh", "build"] if args.bash else None,
                                        lacks=("picker-drop",)))  # No key drops a file, and the check uses no mouse.
    if app.name != "IbisPicker.exe" or not app.is_file() or not cli.is_file():
        parser.error("pass the staged IbisPicker.exe with its engine beside it")

    check.require_picker_closed()
    module = check.load_driver()
    driver = module.Windows()
    for theme in ("light", "dark") if args.shots else (None,):
        with check.TestProfile(prefix="ibis-winui-home-") as profile:
            environment = check.profile_environment(profile)
            settings = [("interface_language", "en-US")]
            if theme:
                settings.append(("appearance", theme))
            for key, value in settings:
                subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                               check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            fixtures = check.ROOT / "fixtures/manuscripts"
            document = Path(profile) / "lanterns.qmd"
            bibliography = document.with_name("References.bib")
            shutil.copyfile(fixtures / document.name, document)
            shutil.copyfile(fixtures / "lanterns.bib", bibliography)
            check.save_fixture(cli, bibliography, environment)
            unreadable = Path(profile) / "Invented unreadable.docx"
            unreadable.write_text("This invented file is not a Word package.", encoding="utf-8")
            pictures = args.shots.resolve() / theme if theme else None
            exercise(app, environment, document, unreadable, module, driver, pictures)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Home check failed: {error}")
