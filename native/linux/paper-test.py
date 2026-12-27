#!/usr/bin/env python3
"""The paper test on GNOME: a person writes one invented paper of 30 citations with the real picker, in the real Writer
or TeXstudio, moves paragraphs, deletes citations, undoes, changes the style, closes, reopens and goes on. After every
step the saved file is compared with what the paper must say (scripts/paper.py).

Run it on a screen of its own, with nothing of the person's in reach:

  xvfb-run -a -s "-screen 0 1400x1000x24" dbus-run-session -- \\
      /usr/bin/python3 native/linux/paper-test.py BUILD_FOLDER OUT_FOLDER --app writer --source bib"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import paper as papers
from native_check import say

spec = importlib.util.spec_from_file_location("check_picker", ROOT / "native/linux/check-picker.py")
picker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(picker)
from pyatspi import Registry, ROLE_FRAME, ROLE_PUSH_BUTTON, STATE_FOCUSED, STATE_SENSITIVE

wait, output, named, walk, plain = picker.wait, picker.output, picker.named, picker.walk, picker.plain
TITLES = {work["id"]: work["title"] for work in json.loads(papers.TRUTH.read_text(encoding="utf-8"))}
TEX = [str(Path(found).resolve().parent)] if (found := shutil.which("pdflatex")) else []
KEPT = "what the person copied before"


def key(*keys):
    output("xdotool", "key", "--clearmodifiers", "--delay", "4", *keys)


def write(text):
    output("xdotool", "type", "--clearmodifiers", "--delay", "4", text)


class Desk:
    """One throwaway home with the library, Ibis and the app the paper is written in."""

    def __init__(self, build, out, source, style):
        self.build, self.out, self.source = build, out, source
        self.home = Path(tempfile.mkdtemp(prefix="ibis-paper-"))
        (self.home / ".ibis-test-profile").touch(exist_ok=False)
        (self.home / "run").mkdir(mode=0o700)
        self.settings = self.home / "com.ibiscite.ibis.nightly"
        self.settings.mkdir()
        self.bib = self.home / "Invented.bib"
        shutil.copy(papers.BIB, self.bib)
        self.running = []
        self.environment = {name: value for name, value in os.environ.items()
                            if not name.startswith(("IBIS_", "PYTHON")) and name != "WAYLAND_DISPLAY"}
        self.environment.update(
            {name: str(self.home) for name in ("HOME", "IBIS_CONFIG_DIR", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME")},
            XDG_RUNTIME_DIR=str(self.home / "run"), IBIS_TEST_PROFILE="1", GDK_BACKEND="x11", GSK_RENDERER="cairo",
            GDK_DEBUG="no-portals", GSETTINGS_BACKEND="memory", LANGUAGE="en", LANG="en_US.UTF-8", PATH=":".join(["/usr/bin:/bin", *TEX]),
            QT_QPA_PLATFORM="xcb")
        if source == "zotero":
            self.start_zotero()
        library = {"zotero": "user"} if source == "zotero" else {"bibtex": str(self.bib)}
        (self.settings / "settings.json").write_text(json.dumps(
            {"schema_version": 2, "library": library} | ({"output": style, "paste": True} if style else {})))

    def run(self, *command, **options):
        process = subprocess.Popen([str(part) for part in command], env=self.environment, stdin=subprocess.DEVNULL,
                                   stdout=open(self.out / "apps.log", "a"), stderr=subprocess.STDOUT, start_new_session=True, **options)
        self.running.append(process)
        return process

    def start_zotero(self):
        """A Zotero of the test's own, filled by its own import."""
        try:
            urllib.request.urlopen("http://127.0.0.1:23119/connector/ping", timeout=2)
        except OSError:
            pass
        else:
            raise SystemExit("A Zotero is already open: it may be the person's own")
        profiles = self.home / ".zotero/zotero"
        (profiles / "paper").mkdir(parents=True)
        (profiles / "profiles.ini").write_text("[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default\nIsRelative=1\nPath=paper\nDefault=1\n")
        (self.home / "Zotero").mkdir()
        (profiles / "paper/prefs.js").write_text("".join(f"user_pref({json.dumps(name)}, {json.dumps(value)});\n" for name, value in {
            "extensions.zotero.dataDir": str(self.home / "Zotero"), "extensions.zotero.useDataDir": True,
            "extensions.zotero.firstRun2": False, "extensions.zotero.firstRunGuidance": False,
            "extensions.zotero.httpServer.localAPI.enabled": True, "app.update.enabled": False,
            "extensions.zotero.automaticScraperUpdates": False}.items()))
        program = os.environ["ZOTERO"]
        self.run(program, "-profile", profiles / "paper", "-no-remote")
        ask = lambda path, body=None, **headers: urllib.request.urlopen(urllib.request.Request(
            "http://127.0.0.1:23119" + path, body, {"X-Zotero-Connector-API-Version": "3", **headers}), timeout=60).read()
        picker.wait(lambda: self.reached(ask), "Zotero did not start", seconds=60)
        # As CSL, because Zotero's own .bib import leaves the citation keys out. Its CSL import leaves out "van der".
        works = [work | {"citation-key": work["id"]} for work in json.loads(papers.TRUTH.read_text())]
        for name in (name for work in works for name in work.get("author", []) + work.get("editor", [])):
            if "non-dropping-particle" in name:
                name["family"] = name.pop("non-dropping-particle") + " " + name["family"]
        added = json.loads(ask("/connector/import?session=paper", json.dumps(works).encode(), **{"Content-Type": "text/plain"}))
        assert len(added) == len(TITLES), f"Zotero took in {len(added)} of {len(TITLES)}"

    @staticmethod
    def reached(ask):
        try:
            return ask("/connector/ping")
        except OSError:
            return None

    def start_ibis(self):
        self.ibis = self.run(self.build / "ibis-gtk")
        self.window = picker.picker_window(self.ibis)
        time.sleep(1.5)
        key("Escape")
        time.sleep(.5)

    def picture(self, name):
        time.sleep(.4)
        output("import", "-window", "root", str(self.out / f"{name}.png"))

    def frame(self):
        """The picker, once it can be typed in."""
        for app in Registry.getDesktop(0):
            if app and "ibis" in (app.name or "").lower():
                for frame in app:
                    if frame and frame.getRole() == ROLE_FRAME and plain(frame.name) == "Ibis":
                        search = named(frame, say("picker-search-label"))
                        if search and search.getState().contains(STATE_FOCUSED):
                            return frame
        return None

    def pick(self, cite, queries, early):
        """Summon the picker, find each work with its page, and press Return. `early` waits for nothing in between."""
        subprocess.run([str(self.build / "ibis-gtk")], env=self.environment, check=True, timeout=20, capture_output=True)
        output("xdotool", "windowactivate", "--sync", self.window)
        frame = wait(self.frame, "the picker did not open", seconds=20)
        for number, ref in enumerate(cite.refs, 1):
            write(cite.typed(ref, queries))
            if not early:
                wait(lambda: picker.selected(frame, TITLES[ref.key]), f"{TITLES[ref.key]} was not found", seconds=20)
            if number < len(cite.refs):
                key("shift+Return")
                if not early:
                    search = named(frame, say("picker-search-label"))
                    wait(lambda: search.queryText().getText(0, -1) == "", "Shift+Return added nothing")
        if not early:
            wait(lambda: any(node.getRole() == ROLE_PUSH_BUTTON and plain(node.name).startswith(self.app.offer)
                             and node.getState().contains(STATE_SENSITIVE) for node in walk(frame)),
                 "the picker did not offer to insert", seconds=20)
        key("Return")

    def said(self):
        """What the picker shows, for a report."""
        return list(dict.fromkeys(plain(node.name) for app in Registry.getDesktop(0) if app and "ibis" in (app.name or "").lower()
                                  for node in walk(app) if node.name and node.getState().contains(picker.pyatspi.STATE_SHOWING)))

    def close(self):
        for process in reversed(self.running):
            process.terminate()
        time.sleep(1)
        for pid in Path("/proc").iterdir():  # What they started: only processes that live in this throwaway home.
            try:
                if pid.name.isdigit() and int(pid.name) != os.getpid() and f"HOME={self.home}\0".encode() in (pid / "environ").read_bytes():
                    os.kill(int(pid.name), 9)
            except OSError:
                pass
        shutil.rmtree(self.home, ignore_errors=True)


class WriterApp:
    """LibreOffice Writer, with the Ibis add-on."""

    offer, makes_notes, tried = "Insert", True, "writer"
    name = "Invented paper.odt"

    def __init__(self, desk, draft):
        import uno
        self.uno, self.desk = uno, desk
        self.file = desk.home / self.name
        office = f"-env:UserInstallation=file://{desk.home}/office"
        program, handed = desk.home / "soffice", desk.home / "handed"
        program.write_text(f'#!/bin/sh\nexec /usr/bin/soffice "{office}" "$@"\n')
        recorder = desk.home / "recorder"
        recorder.write_text(f'#!/bin/sh\necho "$@" > "{handed}"\n')
        for script in (program, recorder):
            script.chmod(0o755)
        desk.environment.update(IBIS_LIBREOFFICE_PROGRAM=str(program), IBIS_LIBREOFFICE_PROFILE=str(desk.home / "office/user"))
        subprocess.run([str(desk.build / "ibis"), "libreoffice", "setup"], check=True, capture_output=True,
                       env={**desk.environment, "IBIS_LIBREOFFICE_PROGRAM": str(recorder)})
        wait(handed.exists, "setup handed LibreOffice no add-on")
        subprocess.run(["unopkg", "add", office, handed.read_text().strip()], env=desk.environment, check=True, capture_output=True)
        registry = desk.home / "office/user/registrymodifications.xcu"
        item = '<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="{}" oor:op="fuse"><value>false</value></prop></item>'
        registry.write_text(registry.read_text().replace("</oor:items>", item.format("FirstRun") + item.format("ShowTipOfTheDay") + "</oor:items>"))
        seed = desk.home / "Invented paper.txt"
        seed.write_text("")
        subprocess.run([str(program), "--headless", "--convert-to", "odt:writer8", "--outdir", str(desk.home), str(seed)],
                       env=desk.environment, check=True, capture_output=True)
        if draft:
            shutil.copy(draft, self.file)
        listed = json.loads(output(desk.build / "ibis", "--json", "outputs", env=desk.environment))["data"]["outputs"]
        self.styles = [entry["output"]["style"] for entry in listed if entry["output"]["kind"] == "csl"]
        self.pipe = f"paper{os.getpid()}"
        self.program = program
        self.open()

    def open(self):
        self.process = self.desk.run(self.program, "--norestore", "--nologo", f"--accept=pipe,name={self.pipe};urp;", self.file)
        local = self.uno.getComponentContext()
        resolver = local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", local)

        def document():
            try:
                context = resolver.resolve(f"uno:pipe,name={self.pipe};urp;StarOffice.ComponentContext")
            except Exception:
                return None
            desktop = context.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", context)
            opened = desktop.getComponents().createEnumeration()
            while opened.hasMoreElements():
                component = opened.nextElement()
                if component.getURL().endswith(".odt"):
                    self.desktop = desktop
                    return component
        self.document = wait(document, "Writer did not open the paper", seconds=60)
        self.window = wait(lambda: output("xdotool", "search", "--onlyvisible", "--name", "^Invented paper"), "Writer has no window",
                           seconds=30).splitlines()[0]
        output("wmctrl", "-ir", self.window, "-b", "add,maximized_vert,maximized_horz") if shutil.which("wmctrl") else None
        self.front()

    def pick(self, cite, queries, early):
        output("sh", "-c", f"printf %s '{KEPT}' | xclip -selection clipboard -in >/dev/null 2>&1")
        self.desk.pick(cite, queries, early)

    def lost_clipboard(self):
        return False  # On Linux a citation stays on the clipboard, by design.

    def picture(self, name):
        self.desk.picture(name)

    def keep(self, name):
        """A copy of the file as it is, beside the report."""
        self.save()
        shutil.copy(self.file, self.desk.out / (name + self.file.suffix))

    def said(self):
        return self.desk.said()

    def write(self, text):
        self.front()
        write(text)

    def compare(self, paper):
        return papers.compare(paper, self.read())

    def front(self):
        output("xdotool", "windowactivate", "--sync", self.window)
        assert output("xdotool", "getactivewindow") == self.window, "the test document is not in front"

    @property
    def cursor(self):
        return self.document.getCurrentController().getViewCursor()

    def body(self):
        listed = self.document.getText().createEnumeration()
        found = []
        while listed.hasMoreElements():
            found.append(listed.nextElement())
        return found

    def after(self, words):
        """Puts the cursor right behind these words, as a click does."""
        self.front()
        search = self.document.createSearchDescriptor()
        search.SearchString, search.SearchCaseSensitive = words, True
        found = self.document.findAll(search)
        assert found.getCount() == 1, f"{words!r} is there {found.getCount()} times"
        self.cursor.gotoRange(found.getByIndex(0).getEnd(), False)

    def new_paragraph(self):
        key("Return")

    def start(self):
        self.front()
        key("ctrl+End")

    def end(self):
        """The end of the last paragraph before the bibliography and its heading."""
        self.front()
        own = [part for part in self.body() if part.supportsService("com.sun.star.text.Paragraph") and part.TextSection is None
               and part.getString() not in ("", "References")]
        self.cursor.gotoRange(own[-1].getEnd(), False)

    def count(self):
        marks = self.document.getReferenceMarks()
        return sum(name.startswith("ZOTERO_ITEM") for name in marks.getElementNames())

    def leave_note(self):
        """Typing goes on in the note, as with Writer's own. A click behind its number is the way back."""
        note = self.cursor.getText()
        if note.supportsService("com.sun.star.text.Footnote"):
            self.cursor.gotoRange(note.getAnchor().getEnd(), False)

    def undo(self):
        self.front()
        steps = self.document.getUndoManager()
        there = len(steps.getAllUndoActionTitles())
        key("ctrl+z")
        wait(lambda: len(steps.getAllUndoActionTitles()) < there, "Ctrl+Z undid nothing")
        self.settled()

    def move(self, start, end):
        """Cuts a whole paragraph and pastes it before another, with the keyboard."""
        self.front()
        listed = self.body()
        cursor = listed[start].getText().createTextCursorByRange(listed[start].getStart())
        cursor.gotoRange(listed[start + 1].getStart(), True)
        self.document.getCurrentController().select(cursor)
        key("ctrl+x")
        time.sleep(.5)
        self.cursor.gotoRange(self.body()[end].getStart(), False)
        key("ctrl+v")
        time.sleep(.8)

    def delete(self, number, notes):
        """Selects a citation with the space before it and presses Delete."""
        self.front()
        anchors = [mark.getAnchor() for mark in map(self.document.getReferenceMarks().getByName,
                   self.document.getReferenceMarks().getElementNames()) if mark.Name.startswith("ZOTERO_ITEM")]
        if notes:
            anchors = [self.document.getFootnotes().getByIndex(index).getAnchor() for index in range(self.document.getFootnotes().getCount())]
        else:
            compare = anchors[0].getText().compareRegionStarts
            anchors.sort(key=__import__("functools").cmp_to_key(lambda a, b: -compare(a, b)))
        anchor = anchors[number]
        cursor = anchor.getText().createTextCursorByRange(anchor.getStart())
        if not notes:
            cursor.goLeft(1, False)
        cursor.gotoRange(anchor.getEnd(), True)
        self.document.getCurrentController().select(cursor)
        key("Delete")
        time.sleep(.3)

    def command(self, name):
        """A command of the Ibis menu, by the address its menu entry has."""
        self.front()
        self.desk.run(self.program, f"vnd.sun.star.script:ibis.oxt|python|ibis.py${name}?language=Python&location=user:uno_packages")

    def settled(self):
        """Waits until Writer has done what it was asked."""
        steps = self.document.getUndoManager()
        last, since = None, time.monotonic()
        while time.monotonic() - since < .8:
            now = (steps.getAllUndoActionTitles()[:1], len(steps.getAllUndoActionTitles()), self.count())
            if now != last:
                last, since = now, time.monotonic()
            time.sleep(.1)

    def bibliography(self):
        self.start()
        key("Return")
        self.command("add_bibliography")
        wait(lambda: any(name.startswith("ZOTERO_BIBL") for name in self.document.getTextSections().getElementNames()),
             "no bibliography", seconds=30)
        self.settled()

    def refresh(self):
        self.command("refresh")
        time.sleep(1.5)
        self.settled()

    def restyle(self, style):
        self.command("restyle")
        title = say("libreoffice-addon-restyle").rstrip("…")
        dialog = wait(lambda: output("xdotool", "search", "--onlyvisible", "--name", f"^{title}"), "no style dialog", seconds=20).splitlines()[0]
        time.sleep(.5)
        self.desk.picture(f"restyle-{style}")
        key("Home", *["Down"] * self.styles.index(style))
        self.desk.picture(f"restyle-{style}")
        key("Return")
        wait(lambda: not picker_search(title), "the style dialog stayed", seconds=60)
        time.sleep(1)
        self.settled()

    def read(self):
        """The document as a file holds it now."""
        copy = self.desk.home / "copy.odt"
        self.document.storeToURL(f"file://{copy}", ())
        return papers.Document(copy)

    def save(self):
        self.front()
        key("ctrl+s")
        wait(lambda: not self.document.isModified(), "Writer did not save", seconds=20)
        time.sleep(1)  # Writer drops a key that comes while it writes the file.

    def reopen(self):
        self.save()
        key("ctrl+q")
        self.process.wait(timeout=30)
        wait(lambda: not picker_search("^Invented paper"), "Writer did not close", seconds=30)
        self.open()


class TexApp:
    """TeXstudio, with keys for biblatex. The person compiles; Ibis only writes the commands."""

    offer, makes_notes, tried = "Paste", False, "latex"
    name = "Invented paper.tex"
    STYLES = {"apa": "authoryear", "ieee": "numeric", "chicago-notes-bibliography": "verbose"}

    def __init__(self, desk, draft):
        self.desk, self.file = desk, desk.home / self.name
        self.keys, self.style, self.compiled = None, "authoryear", None
        self.before = None  # The style before the last change of it, until it is undone.
        self.printing, self.printer = [], ThreadPoolExecutor(2)
        self.file.write_text(HEAD % self.style + "\n\n\\printbibliography\n\\end{document}\n", encoding="utf-8")
        if draft:
            shutil.copy(draft, self.file)
        folder = desk.home / "texstudio"
        folder.mkdir()
        # One paragraph is one line, and nothing is typed or changed but by the person and Ibis.
        (folder / "texstudio.ini").write_text("[texmaker]\nFiles\\Autosave=0\nUpdate\\AutoCheck=false\nEditor\\WordWrapMode=0\n"
                                              "Editor\\Completion=false\nEditor\\Auto%20Insert%20LRM=false\nEditor\\Auto%20Replace%20Commands=false\n"
                                              "Editor\\Parentheses%20Completion=false\nEditor\\Real-Time%20Spellchecking=false\n")
        self.open()

    def open(self):
        self.process = self.desk.run("texstudio", "--no-session", self.file)
        self.window = wait(lambda: picker_search("^/.*Invented paper.tex.* - TeXstudio"), "TeXstudio did not open", seconds=60).splitlines()[-1]
        time.sleep(3)
        self.front()

    lost_clipboard, keep, pick, picture = WriterApp.lost_clipboard, WriterApp.keep, WriterApp.pick, WriterApp.picture
    said, write, front = WriterApp.said, WriterApp.write, WriterApp.front

    def compare(self, paper):
        """The commands now. The PDF is made beside the test whenever the style changed or the file was opened again."""
        manuscript = self.read()
        if (self.style, self.process) != self.compiled:
            self.compiled = self.style, self.process
            copy = self.desk.out / f"{len(self.printing) + 1}-{self.style}.tex"
            shutil.copy(self.file, copy)
            self.printing.append((copy, paper.as_it_is(), self.printer.submit(papers.printed, copy, self.desk.bib)))
        return papers.compare_latex(paper, manuscript)

    def finish(self, run):
        for copy, paper, printed in self.printing:
            lines, stopped = printed.result()
            run.note(f"PDF of {copy.name}", *((0, stopped) if stopped else papers.compare_printed(paper, lines)), paper)

    def new_paragraph(self):
        key("Return", "Return")

    def lines(self):
        """The file as saved now, line by line."""
        self.save()
        return self.file.read_text(encoding="utf-8").split("\n")

    def go(self, line, column=0):
        self.front()
        key("ctrl+g")
        time.sleep(.15)
        key("ctrl+a")
        write(str(line + 1))
        key("Return")
        time.sleep(.15)
        key("Home")
        if column:
            output("xdotool", "key", "--delay", "1", "--repeat", str(column), "Right")

    def line_of(self, paragraph):
        lines = self.lines()
        return [number for number, line in enumerate(lines) if line.strip() and lines.index("\\maketitle") < number][paragraph]

    def after(self, words):
        places = [(number, line.index(words) + len(words)) for number, line in enumerate(self.lines()) if words in line]
        assert len(places) == 1, f"{words!r} is there {len(places)} times"
        self.go(*places[0])

    def start(self):
        self.go(self.lines().index("\\maketitle") + 2)

    def end(self):
        lines = self.lines()
        last = max(number for number in range(lines.index("\\printbibliography")) if lines[number].strip())
        self.go(last, len(lines[last]))

    def count(self):
        # Ibis pastes into the window that comes back to the front: hands off until it has.
        wait(lambda: not picker_search("^Ibis$") and output("xdotool", "getactivewindow") == self.window, "the picker stayed", seconds=25)
        time.sleep(.35)
        self.save()
        return len(papers.LATEX.findall(self.file.read_text(encoding="utf-8")))

    def settled(self):
        time.sleep(.4)

    def undo(self):
        self.front()
        key("ctrl+z")
        time.sleep(.2)
        for _ in range(20):  # A word typed is several steps here.
            if not self.before or f"style={self.before}]" in "".join(self.lines()):
                break
            key("ctrl+z")
        self.style, self.before = self.before or self.style, None

    def move(self, start, end):
        self.go(self.line_of(start))
        key("shift+Down", "shift+Down")
        key("ctrl+x")
        time.sleep(.3)
        self.go(self.line_of(end) if end < len(papers.Manuscript(self.file).paragraphs) else self.lines().index("\\printbibliography"))
        key("ctrl+v")
        time.sleep(.3)

    def delete(self, number, _notes):
        self.before = None
        found, lines = 0, self.lines()
        for line, text in enumerate(lines):
            for command in papers.re.finditer(papers.ONE, text) if line > lines.index("\\maketitle") else ():
                if found == number:
                    self.go(line, command.start() - 1)
                    output("xdotool", "key", "--delay", "1", "--repeat", str(command.end() - command.start() + 1), "shift+Right")
                    key("Delete")
                    return
                found += 1

    def leave_note(self):
        pass  # A command stands in the text whatever the style makes of it.

    def bibliography(self):
        pass  # \\printbibliography stands in the file from the start.

    def refresh(self):
        pass

    def restyle(self, style):
        lines = self.lines()
        line = next(number for number, text in enumerate(lines) if "{biblatex}" in text)
        self.go(line, lines[line].index("style=") + 6)
        output("xdotool", "key", "--delay", "1", "--repeat", str(len(self.style)), "shift+Right")
        self.before, self.style = self.style, self.STYLES[style]
        # Pasted, because TeXstudio's list of options takes the keys of whoever types here.
        output("sh", "-c", f"printf %s '{self.style}' | xclip -selection clipboard -in >/dev/null 2>&1")
        key("ctrl+v")
        time.sleep(.3)
        assert f"style={self.style}]" in self.lines()[line], "the style was not changed"

    def read(self):
        self.save()
        return papers.Manuscript(self.file, self.keys)

    def save(self):
        self.front()
        before = self.file.stat().st_mtime_ns
        key("ctrl+s")
        end = time.monotonic() + .6
        while time.monotonic() < end and self.file.stat().st_mtime_ns == before:
            time.sleep(.02)

    def reopen(self):
        self.save()
        key("ctrl+q")
        self.process.wait(timeout=30)
        self.open()


HEAD = r"""\documentclass{article}
\usepackage[backend=biber,style=%s]{biblatex}
\addbibresource{Invented.bib}
\title{Work and weather in an invented harbor}
\author{Avery Vale}
\begin{document}
\maketitle
"""

def picker_search(title):
    return subprocess.run(["xdotool", "search", "--onlyvisible", "--name", title], capture_output=True, text=True).stdout.strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--app", choices=("writer", "latex"), default="writer")
    parser.add_argument("--source", choices=("bib", "zotero"), default="bib")
    parser.add_argument("--keys", default="autocite", help="the command Ibis writes in LaTeX")
    parser.add_argument("--draft", type=Path, help="go on from the first draft another run kept")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    manager = subprocess.Popen(["openbox"], stderr=subprocess.DEVNULL)
    desk = Desk(args.build.resolve(), args.out.resolve(), args.source, args.keys if args.app == "latex" else None)
    try:
        run = papers.Run(None)
        try:
            run.app = desk.app = (WriterApp if args.app == "writer" else TexApp)(desk, args.draft)
            desk.start_ibis()
            run.whole(args.draft)
            if args.app == "latex":
                run.app.finish(run)
        except Exception:
            desk.picture("stopped")
            print("the picker says", desk.said())
            raise
        finally:
            (args.out / "result.json").write_text(json.dumps(dict(steps=run.steps, held=run.held, lost_clipboard=run.lost, seconds=run.took), ensure_ascii=False, indent=1))
    finally:
        desk.close()
        manager.terminate()
    run.finish()


if __name__ == "__main__":
    main()
