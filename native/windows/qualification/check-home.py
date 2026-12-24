"""Check the offline WinUI Library and an invented Quarto document in Home."""
import argparse
from contextlib import contextmanager
import ctypes
import shutil
from pathlib import Path
import subprocess
import sys

from shots import DOCUMENT_TITLE, capture_window, check, review_document, show_window, wait

say = check.native_check.say


LIBRARY_TITLE = "Invented Orchard Lantern Register"
LIBRARY_NOTES = "An invented note about lantern light on orchard rows."


def controls(driver, process, read):
    def owns_foreground(window):
        front = driver.foreground()
        # An open menu can have a window of its own; the file dialog is one the window waits for.
        menu = front != window and driver.kind(front) != "#32770" and driver.user32.GetAncestor(front, 3) == window
        return window and (front == window or menu) and driver.owner(window) == process.pid

    def require_foreground(window):
        if not owns_foreground(window):
            front = driver.foreground()
            whose = f"Ibis's {driver.title(front)!r} ({driver.kind(front)}), not {driver.title(window)!r}," if driver.owner(front) == process.pid else driver.kind(front) or "no window"
            raise check.Refused(f"The check stopped before acting on a window outside Ibis: {whose} was in front")

    def press(window, *keys, runs=False):
        require_foreground(window)
        driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)], runs=runs)

    def act(window, action, **options):
        require_foreground(window)
        return read(window, action=action, **options).get("ready")

    def file_dialog():
        candidate = driver.foreground()
        return candidate if owns_foreground(candidate) and driver.kind(candidate) == "#32770" else None

    def file_name(path):
        dialog = wait(process, file_dialog, "the native document picker")
        press(dialog, 0x12, 0x4E)  # Alt+N focuses File name in the English Windows dialog.
        wait(process, lambda: act(dialog, "HomeDocumentDialog"), "the file-name field")
        press(dialog, check.CTRL, 0x41)
        require_foreground(dialog)
        driver.text(str(path))
        press(dialog, check.ENTER)

    return require_foreground, press, act, file_name


def library_controls(driver, process, read):
    require_foreground, press, _, _ = controls(driver, process, read)

    def library_focus(home, control):
        wait(process, lambda: read(home, action="HomeLibraryFocus", reviewQuery={"id": control}).get("ready"),
             f"keyboard focus on {control}")

    def fill_field(home, control, text):
        library_focus(home, control)
        press(home, check.CTRL, 0x41)
        require_foreground(home)
        driver.text(text)
        wait(process, lambda: read(home, action="HomeEditReady",
                                   reviewQuery={"id": control, "text": text}).get("ready"), "the complete field")

    def save_field(home, control, text):
        fill_field(home, control, text)
        library_focus(home, "PrimaryButton")
        press(home, check.ENTER)

    def library_menu(home, button, *entries):
        library_focus(home, button)
        press(home, check.ENTER)
        for entry in entries:
            wait(process, lambda: read(home, action="HomeReviewControl",
                                       reviewQuery={"name": entry, "focus": True}).get("focused"),
                 f"keyboard focus on {entry}")
            press(home, check.ENTER)

    return library_focus, fill_field, save_field, library_menu


class LibraryPage:
    """The Ibis window's hands for the Library steps every system shares: native_check.library."""

    held = False

    def __init__(self, folder, driver, process, read, home, find):
        self.folder, self.driver, self.process, self.home, self.found = folder, driver, process, home, find
        self.look = lambda window, **query: read(window, action="HomeReviewControl", reviewQuery=query)
        self.read = lambda action, **query: read(self.home, action=action, reviewQuery=query)
        self.require, self.keys, _, self.pick = controls(driver, process, read)
        self.focus, _, _, self.open_menu = library_controls(driver, process, read)

    def wait(self, condition, description):
        return wait(self.process, condition, description)

    def picture(self, path):
        # Looking a reference up in the picker closes this window.
        if self.home in self.driver.windows():
            capture_window(self.home, self.process.pid, path)

    def field(self, name, nth=0, **options):
        return self.read("HomeReviewControl", name=name, field=nth, **options)

    def bar(self, control, *entries):
        """Open a button in the Library's command bar, which keeps the ones that do not fit in More."""
        def ready():
            return self.read("HomeReviewControl", id=control, focus=True).get("focused")

        self.wait(lambda: self.read("HomeLibraryFocus", id="MoreButton").get("ready"), "the command bar")
        if not ready():
            self.keys(self.home, check.ENTER)
            self.wait(ready, f"{control} in More")
        self.keys(self.home, check.ENTER)
        for entry in entries:
            self.press(entry)

    def menu(self, button, *entries):
        if button != say("verify-add"):
            raise ValueError(f"No menu named {button}")
        self.bar("LibraryAdd", *entries)

    def filter(self, _shown, *entries):
        self.bar("LibraryFilter", *entries)

    def act(self, *entries):
        self.open_menu(self.home, "MoreButton", *entries)

    def undo(self, _button):
        self.bar("LibraryUndo")

    def press(self, name):
        self.wait(lambda: self.read("HomeReviewControl", name=name, focus=True).get("focused"), name)
        self.keys(self.home, check.ENTER)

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
        self.wait(lambda: self.read("HomeReviewControl", name=message, scrolled=True).get("name"), f"{message} in the review")

    def search(self, words):
        self.fill(say("picker-search-label"), words)
        self.keys(self.home, check.ENTER)

    def sort(self, by):
        self.bar("LibrarySort", by)

    def keep_search(self, name):
        self.act(say("home-local-save-search"))
        self.fill(say("home-local-name"), name)
        self.save()

    def order(self, *titles):
        def listed():
            rows = [self.read("HomeLibraryRow", title=title) for title in titles]
            return all(row.get("found") for row in rows) and [row["top"] for row in rows] == sorted(row["top"] for row in rows)

        self.wait(listed, f"the order {', '.join(titles)}")

    def merge(self, _keep, _other):
        self.act(say("local-merge"))
        self.save(say("local-merge"))  # The dialog offers to keep the one chosen first.

    def restore(self):
        self.bar("LibraryRestore")

    def row(self, title, *details):
        self.wait(lambda: (row := self.read("HomeLibraryRow", title=title)).get("found") and
                  all(word in row["details"] for word in details), f"{title} in the list")

    def gone(self, title):
        self.wait(lambda: self.read("HomeLibraryRow", title=title).get("found") is False, f"{title} to leave the list")

    def choose(self, *titles):
        if not self.held:
            self.focus(self.home, "LibraryRefresh")  # Ready again once the last change has redrawn the list.
        for title in titles:
            self.wait(lambda: self.read("HomeLibraryRow", title=title, select=title == titles[0],
                                        add=title != titles[0]).get("selected"), f"{title} selected")

    def select_all(self):
        self.act(say("home-local-select-all"))

    def counted(self, number):
        # One chosen reference has its details beside the list instead of a number.
        def shown():
            last = (self.read("HomeReviewControl", id="LibrarySummary").get("name") or "").split(" · ")[-1]
            return last == str(number) if number > 1 else last and not last.isdecimal()

        self.wait(shown, f"the commands to be for {number} references")

    def edit(self, title):
        self.choose(title)
        self.focus(self.home, "LibraryEdit")
        self.keys(self.home, check.ENTER)

    def back(self):
        pass  # The details stand beside the list.

    def tool(self, name):
        self.bar("LibraryInfo")
        self.press(name)

    def page_text(self, title):
        self.choose(title)
        self.bar("LibraryOpen")

        def opened():
            window = self.driver.foreground()
            ours = window != self.home and self.driver.owner(window) == self.process.pid
            return window if ours and self.look(window, id="MoreButton").get("name") else None

        self.reader = self.wait(opened, "the Reader")
        self.go(self.reader, id="MoreButton")
        self.go(self.reader, name=say("preview-page-text"))

    def go(self, window, **control):
        self.wait(lambda: self.look(window, focus=True, **control).get("focused"), f"keyboard focus on {control}")
        self.keys(window, check.ENTER)

    def can_highlight(self):
        save = self.look(self.reader, id="PrimaryButton")
        return False if save.get("disabled") else True if save.get("name") == say("preview-highlight") else None

    def select_text(self):
        self.wait(lambda: self.look(self.reader, name=say("preview-page-text"), field=0, focus=True).get("focused"), "the page's text")
        self.keys(self.reader, check.CTRL, 0x41)

    def leave_reader(self):
        self.keys(self.reader, check.ESCAPE)
        self.wait(lambda: self.can_highlight() is None, "Page Text to close")
        self.keys(self.reader, 0x12, 0x73)  # Alt+F4
        self.wait(lambda: self.reader not in self.driver.windows(), "the Reader to close")

    def library_file(self):
        return next(self.folder.parent.rglob("library.sqlite"))  # Beside the home folder of this test profile.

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


def welcome_library(app, module, driver):
    """The Library already behind Welcome must show the file without a manual refresh."""
    with check.TestProfile(prefix="ibis-welcome-") as profile:
        env = check.profile_environment(profile)
        library = Path(profile) / "Orchard.bib"
        library.write_text(f"@book{{orchard,title={{{LIBRARY_TITLE}}}}}", encoding="utf-8")
        with check.open_picker(app, env, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)
            _, press, act, file_name = controls(driver, process, read)
            welcome = show_window(driver, process, "Welcome to Ibis")
            wait(process, lambda: read(welcome, action="ReadWelcome").get("step") == 1, "Library setup")
            wait(process, lambda: act(welcome, "WelcomeSkip"), "Go to Library")
            for _ in range(3):  # Back past sample and connect to Open a Library File.
                press(welcome, check.SHIFT, check.TAB)
            press(welcome, check.ENTER)
            file_name(library)
            wait(process, lambda: driver.foreground() == welcome, "Welcome after choosing a file")
            wait(process, lambda: act(welcome, "WelcomeSkip"), "Go to Library")
            press(welcome, check.ENTER)
            home = show_window(driver, process, "Ibis")
            wait(process, lambda: read(home, action="HomeLibraryRow",
                                       reviewQuery={"title": LIBRARY_TITLE}).get("found"),
                 "the reference opened in Welcome without pressing Refresh")


def exercise(app, environment, document, unreadable, module, driver, pictures, *, reopen=False):
    with review_document() as foreground:
        show_window(driver, foreground, DOCUMENT_TITLE)
        with check.open_picker(app, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            require_foreground, press, act, file_name = controls(driver, process, read)
            library_focus, fill_field, save_field, library_menu = library_controls(driver, process, read)

            def checked(home, page=14):
                result = read(home, action="HomeReport")
                actions = result.get("actions", [])
                citations = result.get("citations", [])
                return (result.get("document") == document.name and result.get("finding")
                        and [a["id"] for a in actions] == ["home-check-document", "home-open-document",
                                                          "home-reveal-file", "home-fix-rename"]
                        and all(a["enabled"] and a["name"] and a["help"] for a in actions)
                        and [row.splitlines()[0] for row in citations] == ["atlas2026, 12", "clouds2025, 12", f"clouds2052, {page}"])

            def refused(home):
                result = read(home, action="HomeReport")
                return result.get("document") == unreadable.name and result.get("problem") and not result.get("finding")

            def open_document(home, path, picture=None):
                wait(process, lambda: act(home, "HomeChooseDocument"), "the Choose Document control")
                if picture is not None:
                    capture_window(home, process.pid, picture)
                press(home, check.ENTER)
                file_name(path)

            def exercise_library(home):
                title = LIBRARY_TITLE

                def row(select=False):
                    return read(home, action="HomeLibraryRow", reviewQuery={"title": title, "select": select})

                def search(query):
                    fill_field(home, "LibrarySearch", query)
                    press(home, check.ENTER)

                root = Path(environment["IBIS_TEST_ROOT"])
                for n in (1, 2):
                    (root / f"chart{n}.bib").write_text(f"@book{{chart{n},title={{Invented chart {n}}}}}", encoding="utf-8")
                library_menu(home, "LibraryAdd", "Import Files…")
                file_name('"chart1.bib" "chart2.bib"')
                library_focus(home, "PrimaryButton")  # The intake review, with both references ticked.
                press(home, check.ENTER)
                for n in (1, 2):
                    wait(process, lambda: read(home, action="HomeLibraryRow",
                                               reviewQuery={"title": f"Invented chart {n}"}).get("found"),
                         f"reference from file {n} in one import")

                library_menu(home, "LibraryAdd", "Add Reference")
                save_field(home, "LibraryEdit-title", title)
                wait(process, lambda: row().get("found"), "the added offline reference")

                notes = LIBRARY_NOTES
                library_focus(home, "LibraryEdit")
                press(home, check.ENTER)
                save_field(home, "LibraryEdit-note", notes)
                wait(process, lambda: read(home, action="HomeLibraryNotes", reviewQuery={"text": notes}).get("found"),
                     "the saved prose in the reference details")

                library_focus(home, "LibraryCite")
                press(home, check.ENTER)
                wait(process, lambda: read(home, action="HomeCitedClipboard", reviewQuery={"title": title}).get("text"),
                     "the copied citation for the offline reference")

                search("no invented orchards match this phrase")
                library_focus(home, "LibraryRefresh")
                wait(process, lambda: not row().get("found"), "the reference hidden by search")
                search("Orchard Lantern")
                wait(process, lambda: row(select=True).get("selected"), "the selected search result")
                library_focus(home, "LibraryRefresh")
                press(home, check.ENTER)
                wait(process, lambda: row().get("selected"), "the selection after Library refresh")

                for action, description in (("LibraryMoveToTrash", "the reference moved to Trash"),
                                            ("LibraryRestore", "the reference restored from Trash")):
                    if action == "LibraryMoveToTrash":
                        library_menu(home, "MoreButton", "Move to Trash")
                    else:
                        library_focus(home, action)
                        press(home, check.ENTER)
                    wait(process, lambda: not row().get("found"), description)
                    library_menu(home, "LibraryFilter", "Trash")
                    wait(process, lambda: row(select=True).get("selected"), "the selected reference after switching Trash")

                library_menu(home, "MoreButton", "Save Search")
                save_field(home, "LibraryFilterName", "Invented orchard records")
                wait(process, lambda: "Save Search" in read(home, action="HomeReviewControl",
                                                           reviewQuery={"id": "LibraryStatus"}).get("name", ""),
                     "the saved search confirmation")
                search("no invented orchards match this phrase")
                library_focus(home, "LibraryRefresh")
                wait(process, lambda: not row().get("found"), "the reference hidden before reopening the named search")
                library_menu(home, "LibraryFilter", "Saved Searches", "Invented orchard records")
                wait(process, lambda: row(select=True).get("selected"), "the selected result after reopening the named search")

                require_foreground(home)
                driver.resize(home, 750)
                if not read(home, action="HomeLibraryFocus", reviewQuery={"id": "LibraryBack"}).get("ready"):
                    wait(process, lambda: read(home, action="HomeLibraryRow",
                                               reviewQuery={"title": title, "focus": True}).get("focused"),
                         "the focused row at narrow width")
                    press(home, check.ENTER)
                library_focus(home, "LibraryBack")
                press(home, check.ENTER)
                wait(process, lambda: row().get("selected"), "the selected row after narrow Back")
                require_foreground(home)
                driver.resize(home, 930)

            picker = show_window(driver, process, "Ibis Picker")
            wait(process, lambda: read(picker).get("focus") == "Search", "the picker's search focus")
            press(picker, check.CTRL, check.SHIFT, 0x4C)  # Ctrl+Shift+L
            home = show_window(driver, process, "Ibis")
            if reopen:
                wait(process, lambda: read(home, action="HomeLibraryRow",
                                           reviewQuery={"title": LIBRARY_TITLE, "select": True}).get("selected"),
                     "the restored reference after restarting Ibis")
                wait(process, lambda: read(home, action="HomeLibraryNotes",
                                           reviewQuery={"text": LIBRARY_NOTES}).get("found"),
                     "the saved reference notes after restart")
                library_menu(home, "LibraryFilter", "Saved Searches", "Invented orchard records")
                wait(process, lambda: read(home, action="HomeEditReady",
                                           reviewQuery={"id": "LibrarySearch", "text": "Orchard Lantern"}).get("ready"),
                     "the named offline search after restart")
                return
            exercise_library(home)
            open_document(home, document, pictures / "home.png" if pictures is not None else None)
            wait(process, lambda: checked(home), "the selected document and its missing citation finding")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-document.png")
            wait(process, lambda: read(home, action="HomeReviewControl",
                                       reviewQuery={"name": "Review Next", "focus": True}).get("focused"),
                 "Review Next")
            press(home, check.ENTER)
            original = document.read_bytes()
            for control in ("home-fix-rename", "UndoChange"):
                wait(process, lambda: read(home, action="HomeReport", reviewQuery={"focus": control}).get("focused"),
                     f"keyboard focus on {control}")
                press(home, check.ENTER)
                expected = original.replace(b"clouds2052", b"clouds2025") if control == "home-fix-rename" else original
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
            wait(process, lambda: read(home, action="HomeReport", reviewQuery={"focus": "home-check-document"}).get("focused"),
                 "the check action after an external prose edit")
            press(home, check.ENTER)
            wait(process, lambda: checked(home, page=17), "the report after the prose edit")
            wait(process, lambda: read(home, action="HomeSelectLibrary").get("selected"), "My Library after document work")
            wait(process, lambda: read(home, action="HomeLibraryRow",
                                       reviewQuery={"title": LIBRARY_TITLE}).get("selected"),
                 "the restored Library selection after returning from This Document")


def journey(app, env, step):
    module = check.load_driver()
    try:
        driver = module.Windows()
        check.require_picker_closed(env)
    except (module.Unavailable, subprocess.CalledProcessError) as error:
        raise check.native_check.Unavailable() from error
    if any(driver.kind(w) == "Notepad" for w in driver.windows(visible=False)):
        raise check.native_check.Unavailable()
    sequence = driver.user32.GetClipboardSequenceNumber
    shortcut = (check.CTRL, check.SHIFT, 0x59)
    library = Path(env["HOME"]) / "Lanterns.bib"

    def window(title):
        def front():
            w = driver.foreground()
            return w if w and driver.owner(w) == process.pid and driver.title(w) == title else None
        return wait(process, front, title)

    def search(*, library_ready=False):
        picker = window("Ibis Picker")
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
                if ours:
                    look(picture(driver.foreground() if driver.foreground() in ours else ours[0]))
                raise

    with step("welcome") as look:
        before = sequence()
        with check.open_picker(app, env, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)
            require, press, act, file_name = controls(driver, process, read)
            welcome = show_window(driver, process, "Welcome to Ibis")
            # Ctrl+Shift+Y is still available to the OS on the first page.
            if not driver.user32.RegisterHotKey(None, 1, 0x0006, 0x59):
                raise AssertionError("The opening shortcut was registered before Welcome explained it")
            driver.user32.UnregisterHotKey(None, 1)

            def page(number, *, practiced=False):
                def ready():
                    state = read(welcome, action="ReadWelcome")
                    return (state.get("step") == number and state.get("fills")
                            and (not practiced or state.get("practiced")))
                wait(process, ready, f"visible Welcome page {number}")
                if not practiced and number == 2:
                    press(welcome, *shortcut)
                else:
                    wait(process, lambda: act(welcome, "WelcomeNext"), "Continue")
                    press(welcome, check.ENTER)

            page(1)
            look(picture(welcome))
            page(2)
            picker = search()
            require(picker)
            driver.text("shannon")
            wait(process, lambda: read(picker).get("preview") == "(Shannon, 1948) [Sample]", "practice preview")
            press(picker, check.ENTER, runs=True)
            window("Welcome to Ibis")
            wait(process, lambda: picker not in driver.windows(), "practice to close")
            page(2, practiced=True)
            page(3)
            if sequence() != before:
                raise AssertionError("Practice changed the clipboard")
            picker = search()
            press(picker, check.CTRL, 0x4B)
            wait(process, lambda: read(picker).get("query") == "", "command search")
            require(picker)
            driver.text("add reference")
            wait(process, lambda: read(picker, action="ReadAddPalette").get("chosen"), "Add Reference")
            press(picker, check.ENTER, runs=True)
            home = window("Ibis")
            wait(process, lambda: read(home, action="HomeReviewControl", reviewQuery={"id": "CloseButton"}).get("name"),
                 "the Add Reference form")
            press(home, check.ESCAPE)
            library_controls(driver, process, read)[3](home, "LibraryAdd", say("home-start-references"))
            file_name(library)
            wait(process, library.is_file, "new references file")
            wait(process, lambda: read(home, action="HomeReviewControl", reviewQuery={"name": library.stem}).get("name"),
                 "the new file as the library")
            if driver.owner(picker) != process.pid or picker in driver.windows():
                raise check.Refused("Expected the owned, hidden picker")
            driver.message(picker, 0x0010)  # WM_CLOSE
            exited()
        if library.read_bytes():
            raise AssertionError("Expected an empty new library")
        library.write_bytes((check.ROOT / "fixtures/matrix/bibtex.bib").read_bytes())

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
                editor = module.Notepad(driver, env)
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
                    raise AssertionError("Return on a miss touched the clipboard or Notepad")
                press(picker, check.CTRL, 0x41)
                driver.text("lantern")
                wait(process, selected, "the correct citation after a miss")
                look(picture(picker))
            with step("cite"):
                before = sequence()
                if not act(picker, "KeepClipboard") or sequence() != before:
                    raise check.native_check.Unavailable()
                try:
                    press(picker, check.ENTER)
                    wait(process, lambda: editor.matches(citation), "one citation in Notepad")
                finally:
                    if driver.owner(driver.user32.GetClipboardOwner()) != process.pid:
                        raise check.Refused("Clipboard ownership changed")
                    if not read(picker, action="RestoreClipboard", reviewQuery=citation).get("ready"):
                        raise AssertionError("Clipboard restoration failed")
            with step("undo"):
                editor.press(check.CTRL, 0x5A, suffix=citation)
                wait(process, editor.matches, "one Undo in Notepad")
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
                press(home, 0x12, 0x73)
                wait(process, lambda: home not in driver.windows(), "Home to close")

            wait(process, editor.matches, "Notepad foreground")
            editor.press(*shortcut)
            picker = search(library_ready=True)
            press(picker, check.CTRL, check.SHIFT, 0x4C)
            home = show_window(driver, process, "Ibis")

            def found(words, title):
                page.leave_library()
                wait(process, editor.matches, "Notepad foreground")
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
                """Its hands in the picker, which cites into Notepad and leaves Notepad and the clipboard as they were."""

                open = None

                def picture(self, path):
                    if self.open in driver.windows():
                        capture_window(self.open, process.pid, path)
                    else:
                        super().picture(path)

                def picker(self):
                    self.leave_settings()
                    if self.open not in driver.windows():
                        if driver.foreground() == self.home:
                            press(self.home, *shortcut)
                        else:
                            wait(process, editor.matches, "Notepad foreground")
                            editor.press(*shortcut)
                    self.open = search(library_ready=True)
                    press(self.open, check.CTRL, 0x41)
                    press(self.open, 0x08)  # Backspace
                    wait(process, lambda: read(self.open).get("query") == "", "an empty Search")

                def command(self, words):
                    self.typed(f">{words}")
                    wait(process, lambda: self.look(self.open, name=words).get("name"), f"{words} in Commands")
                    press(self.open, check.ENTER, runs=True)

                def take(self, name):
                    self.wait(lambda: self.look(self.front(), name=name, focus=True).get("focused"), name)
                    press(self.front(), check.ENTER, runs=True)

                def front(self):
                    """The window of Ibis the person is in: Choose Library opens its menu in Settings."""
                    window = driver.foreground()
                    return window if driver.owner(window) == process.pid else self.open

                def leave_settings(self):
                    settings = self.front()
                    if settings in driver.windows() and driver.title(settings) == "Ibis Settings":
                        press(settings, 0x12, 0x73)  # Alt+F4
                        wait(process, lambda: settings not in driver.windows(), "Settings to close")

                def choose_library(self, file):
                    self.pick(file)
                    wait(process, lambda: read(self.front(), action="HomeReviewControl",
                                               reviewQuery={"name": file.name}).get("name"), f"{file.name} as the library")
                    self.picker()

                def offered(self, *names):
                    return any(self.look(self.open, name=name).get("name") for name in names)

                def to_library(self):
                    self.picker()
                    press(self.open, check.CTRL, check.SHIFT, 0x4C)
                    self.home = show_window(driver, process, "Ibis")

                def library_again(self):
                    if self.open in driver.windows():
                        press(self.open, check.ESCAPE)
                        wait(process, lambda: self.open not in driver.windows(), "picker to hide")
                    show_window(driver, process, "Ibis")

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
                    if not act(self.open, "KeepClipboard"):
                        raise check.native_check.Unavailable()
                    press(self.open, check.ENTER)

                def listed(self, *titles):
                    return [title for title in dict.fromkeys(read(self.open).get("titles", [])) if title in titles]

                def chosen(self, citation):
                    wait(process, lambda: read(self.open).get("preview") == citation, f"the preview {citation}")

                def told(self, message):
                    wait(process, lambda: self.look(self.open, name=message).get("name"), f"the picker to say {message}")

                def cited(self, seconds=15):
                    text = check.native_check.until(editor.added, seconds=seconds)
                    if text:
                        if not read(self.open, action="RestoreClipboard", reviewQuery=text).get("ready"):
                            raise AssertionError("Clipboard restoration failed")
                        editor.press(check.CTRL, 0x5A, suffix=text)
                        wait(process, editor.matches, "one Undo in Notepad")
                    return text

            page = Page(Path(env["HOME"]), driver, process, read, home, found)
            check.native_check.library(page, step)
            page.leave_library()
            with step("settings") as look:
                wait(process, editor.matches, "Notepad foreground")
                editor.press(*shortcut)
                picker = search(library_ready=True)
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
                wait(editor.process, editor.matches, "Notepad after quitting Ibis")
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
                                        build=[args.bash, "scripts/dev.sh", "build"] if args.bash else None))
    if app.name != "IbisPicker.exe" or not app.is_file() or not cli.is_file():
        parser.error("pass the staged IbisPicker.exe with its engine beside it")

    check.require_picker_closed()
    module = check.load_driver()
    driver = module.Windows()
    welcome_library(app, module, driver)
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
            exercise(app, environment, document, unreadable, module, driver, None, reopen=True)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Home check failed: {error}")
