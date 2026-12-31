#!/usr/bin/env python3
"""The paper test on the Mac: a person writes one invented paper of 30 citations with the real picker, in the real Word
or TeXShop, moves paragraphs, deletes citations, undoes, changes the style, closes, reopens and goes on. After every
step the saved file is compared with what the paper must say (scripts/paper.py).

It types on the real screen, so nobody can use the Mac meanwhile. Every key first looks whether the Ibis under test or
the invented paper is in front, and anything else ends the run. What the person had copied comes back at the end.
Zotero, Word and TeXShop must be closed; its Zotero and TeXShop keep everything in a throwaway home.

  python3 native/macos/paper-test.py Ibis.app OUT_FOLDER --app word --source bib
  --source zotero uses a Zotero of the test's own, --app latex writes in TeXShop."""
import argparse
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
from types import SimpleNamespace
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import paper as papers
from native_check import Unavailable, desktop_lock, say

spec = importlib.util.spec_from_file_location("smoke", ROOT / "scripts/smoke-native.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)
TITLES = {work["id"]: work["title"] for work in json.loads(papers.TRUTH.read_text(encoding="utf-8"))}
SHORTCUT = "ctrl+alt+shift+y"  # Not the one an installed Ibis answers.
KEPT = "what the person copied before"
ZOTERO = Path(os.environ.get("ZOTERO", "/Applications/Zotero.app"))


def wait(condition, problem, seconds=20):
    return smoke.wait_for(condition, problem, timeout=seconds, interval=.05)


def pids(pattern, *options):
    return [int(pid) for pid in subprocess.run(["pgrep", *(options or ("-f",)), pattern], capture_output=True, text=True).stdout.split()]


def stop(*_):
    raise SystemExit("stopped")  # So a kill cleans up as an error does.


class Desk:
    """One throwaway home with the library, Ibis and the app the paper is written in."""

    def __init__(self, bundle, out, source, output):
        self.bundle, self.out, self.source = bundle, out, source
        self.home = Path(tempfile.mkdtemp(prefix="ibis-paper-")).resolve()
        self.running = []
        self.ignored = []  # Citations for which Return had to be pressed again.
        self.deaf = []  # When the shortcut opened nothing.
        self.lost_keys = 0  # How often the Mac lost what was typed.
        self.unsure = []  # Citations for which the picker first offered only Copy.
        self.bib = self.home / "Invented.bib"
        shutil.copy(papers.BIB, self.bib)
        (self.home / "Library").mkdir()  # TeXShop does not make it.
        self.hands = smoke.MacOS(self.home)
        # Without a home of its own, Ibis would read the person's Zotero.
        self.environment = {"HOME": self.home, "CFFIXED_USER_HOME": self.home, "IBIS_CONFIG_DIR": self.home / "profile",
                            "IBIS_TEST_PROFILE": "1"}
        settings = self.home / "profile" / smoke.NATIVE_MAC_IDENTIFIER / "settings.json"
        settings.parent.mkdir(parents=True)
        (self.home / "profile/.ibis-test-profile").touch(exist_ok=False)
        chosen = json.loads(smoke.journey_settings(SHORTCUT, self.bib))
        if source == "zotero":
            chosen["library"] = {"zotero": "user"}
        settings.write_text(json.dumps(chosen | ({"output": output} if output else {})))

    def open(self, bundle, *arguments, executable=None):
        """Starts an app of its own with the throwaway home, and gives its process."""
        program = str(executable or smoke.app_executable(bundle).resolve())
        environment = [part for name, value in self.environment.items() for part in ("--env", f"{name}={value}")]
        subprocess.run(["open", "-n", *environment, "--stdout", str(self.out / "apps.log"), "--stderr", str(self.out / "apps.log"),
                        str(bundle), "--args", *map(str, arguments)], check=True, timeout=30)
        return wait(lambda: pids(program), f"{bundle.name} did not start", seconds=30)[0]

    def start_zotero(self):
        """A Zotero of the test's own, filled by its own import."""
        profiles = self.home / "Library/Application Support/Zotero"
        (profiles / "Profiles/paper").mkdir(parents=True)
        (profiles / "profiles.ini").write_text("[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default\nIsRelative=1\n"
                                               "Path=Profiles/paper\nDefault=1\n")
        (self.home / "Zotero").mkdir()
        (profiles / "Profiles/paper/prefs.js").write_text("".join(f"user_pref({json.dumps(name)}, {json.dumps(value)});\n" for name, value in {
            "extensions.zotero.dataDir": str(self.home / "Zotero"), "extensions.zotero.useDataDir": True,
            "extensions.zotero.firstRun2": False, "extensions.zotero.firstRunGuidance": False,
            "extensions.zotero.httpServer.localAPI.enabled": True, "app.update.enabled": False,
            "extensions.zotero.automaticScraperUpdates": False,
            # The person's Word keeps the Zotero add-in it has.
            "extensions.zoteroMacWordIntegration.skipInstallation": True,
            "extensions.zoteroOpenOfficeIntegration.skipInstallation": True}.items()))
        # Somebody can have opened their own since the test looked.
        assert not pids("zotero", "-ix"), "a Zotero runs already, which may be the person's own"
        self.open(ZOTERO, "-profile", profiles / "Profiles/paper", "-no-remote")
        # Somebody's own can have started just now, so it is known by its throwaway profile.
        started = wait(lambda: pids(re.escape(f"profile {profiles / 'Profiles/paper'}")), "Zotero did not start", seconds=30)[0]
        self.running.append(started)
        ask = lambda path, body=None, **headers: urllib.request.urlopen(urllib.request.Request(
            "http://127.0.0.1:23119" + path, body, {"X-Zotero-Connector-API-Version": "3", **headers}), timeout=60).read()

        def reached():
            try:
                return ask("/connector/ping")
            except OSError:
                return None
        wait(reached, "Zotero did not start", seconds=60)
        answers = subprocess.run(["lsof", "-nP", "-t", "-iTCP:23119", "-sTCP:LISTEN"], capture_output=True, text=True).stdout.split()
        assert answers == [str(started)], "another Zotero answers"
        wait((self.home / "Zotero/zotero.sqlite").exists, "Zotero keeps its library somewhere else")
        # As CSL, because Zotero's own .bib import leaves the citation keys out. Its CSL import leaves out "van der".
        works = [work | {"citation-key": work["id"]} for work in json.loads(papers.TRUTH.read_text(encoding="utf-8"))]
        for name in (name for work in works for name in work.get("author", []) + work.get("editor", [])):
            if "non-dropping-particle" in name:
                name["family"] = name.pop("non-dropping-particle") + " " + name["family"]
        added = json.loads(ask("/connector/import?session=paper", json.dumps(works).encode(), **{"Content-Type": "text/plain"}))
        assert len(added) == len(TITLES), f"Zotero took in {len(added)} of {len(TITLES)}"

    def start_ibis(self):
        self.ibis = self.open(self.bundle, "--show")
        self.running.append(self.ibis)
        self.hands.app = SimpleNamespace(pid=self.ibis, bundle=self.bundle, poll=lambda: None if self.ibis in self.programs() else 0)
        os.environ["IBIS_TRY_PID"] = str(self.ibis)
        os.environ["IBIS_TRY_EDITOR"] = ""
        wait(self.hands.picker_onscreen, "Ibis showed no picker")
        time.sleep(1.5)
        if self.hands.ibis_focused():
            self.key("escape")
        wait(lambda: not self.hands.picker_onscreen(), "the first picker stayed")

    def key(self, chord):
        self.hands.key(chord.replace("cmd", "super"))

    def said(self):
        """What the picker shows, for a report."""
        return list(dict.fromkeys(self.hands.ibis_strings()))

    def picture(self, name):
        """The picker alone, never the desktop behind it."""
        try:
            self.hands.picture(self.out / f"{name}.png")
        except (subprocess.SubprocessError, RuntimeError, OSError):
            pass  # There is no picker to show.

    def first(self):
        """The work in the first row. The rows stand above the citation being made."""
        shown = " ".join(self.hands.ibis_strings())
        places = {title: shown.find(title) for title in TITLES.values() if title in shown}
        return min(places, key=places.get) if places else None

    def summon(self):
        self.key(SHORTCUT)
        try:
            wait(self.hands.ibis_focused, "the picker did not open", seconds=4)
        except AssertionError:
            # A person presses again. What Ibis did meanwhile is kept, and how often that was needed is in the report.
            self.deaf.append(time.strftime("%H:%M:%S"))
            print("    the shortcut opened no picker", flush=True)
            for pid in self.programs():
                subprocess.run(["sample", str(pid), "1", "-file", str(self.out / f"deaf-{len(self.deaf)}-{pid}.txt")], capture_output=True)
            if not self.hands.picker_onscreen():
                self.key(SHORTCUT)
            wait(self.hands.ibis_focused, "the picker did not open")
        os.environ["IBIS_TRY_EDITOR"] = ""  # From here on the keys are for the picker.
        wait(lambda: self.hands.ibis_focused(""), "the picker opened with an earlier search", seconds=3)

    def pick(self, cite, queries, early):
        """Summon the picker, find each work with its page, and press Return. `early` waits for nothing in between."""
        self.summon()
        for number, ref in enumerate(cite.refs, 1):
            typed = cite.typed(ref, queries)
            self.hands.text(typed)
            if not early:
                wait(lambda: self.hands.ibis_focused(typed) and self.first() == TITLES[ref.key], f"{TITLES[ref.key]} was not found")
            if number < len(cite.refs):
                self.key("shift+return")
                # A quick Add can wait for its one clear match. Type the next search
                # only after it lands, since another input cancels that press.
                wait(lambda: self.hands.ibis_focused(""), "Shift+Return added nothing")
        if not early:
            try:
                wait(self.offers, "the picker did not offer to insert", seconds=6)
            except AssertionError:
                # It may only offer to copy, when it could not tell where the text would go. A person closes it and tries again.
                assert len(self.unsure) < 3, "the picker did not offer to insert"
                self.unsure.append(cite.source)
                print("    only Copy was offered for", cite.source, flush=True)
                def closed():
                    if self.hands.picker_onscreen():
                        self.key("escape")
                        time.sleep(.5)
                    return not self.hands.picker_onscreen()
                wait(closed, "Escape did not close the picker")
                self.app.front()
                return self.pick(cite, queries, early)
        self.key("return")
        # A person who sees nothing happen presses again. How often that was needed is in the report.
        began = waiting = time.monotonic()
        while self.hands.picker_onscreen():
            assert time.monotonic() - began < 240, "the picker never closed"
            if time.monotonic() - waiting > 3:
                if self.offers() and not self.scripting():
                    self.ignored.append(cite.source)
                    print("    Return did nothing for", cite.source, flush=True)
                    self.key("return")
                waiting = time.monotonic()
            time.sleep(.1)

    def offers(self):
        """Whether the picker's button would put the citation in."""
        return any(text.startswith(self.app.offer) for text in self.hands.ibis_strings())

    def command(self, words):
        """One of the picker's commands, found by its name."""
        self.summon()
        self.key("cmd+k")
        self.hands.text(words)
        wait(lambda: any(text.startswith(words) for text in self.hands.ibis_strings()), f"the picker has no {words}")
        time.sleep(.3)
        self.key("return")
        wait(lambda: not self.hands.picker_onscreen(), "the picker stayed", seconds=60)

    def format(self, words):
        """Chooses a format in the open picker."""
        self.key("cmd+shift+f")
        time.sleep(1)
        self.hands.text(words)
        time.sleep(1)
        self.key("return")
        time.sleep(1)

    def scripting(self):
        """Whether Ibis is still talking to Word: it does so in a process it starts, which thinks between two scripts."""
        writing = re.escape(str(self.bundle).removeprefix("/private")) + "/Contents/MacOS/ibis (--json )?word "
        return bool(pids(writing)) or any(pids("osascript", "-x", "-P", str(pid)) for pid in self.programs())

    def programs(self):
        """Every process of the Ibis under test, by its path."""
        return pids(re.escape(str(self.bundle).removeprefix("/private")) + "/Contents/MacOS/")

    def close(self):
        for pid in reversed(self.running):
            subprocess.run(["kill", str(pid)], capture_output=True)
        for pid in self.programs():  # The engine it started.
            subprocess.run(["kill", str(pid)], capture_output=True)
        self.hands.close()
        time.sleep(1.5)
        shutil.rmtree(self.home, ignore_errors=True)


class App:
    """What both apps do the same way."""

    def __init__(self, desk):
        self.desk, self.hands, self.presses = desk, desk.hands, []
        self.before = None  # The document as it was before the last thing that can be undone.
        if pids(self.program, "-x"):
            raise Unavailable(f"Quit {self.program} first; the test opens its own invented paper")

    def key(self, *chords):
        self.front()
        for chord in chords:
            self.desk.key(chord)

    def write(self, text):
        self.arrives(lambda: self.hands.text(text), len(text))

    def arrives(self, send, length):
        """Sends keys and sees that they moved the cursor. A Mac can lose them for seconds, before any app gets them."""
        self.front()
        for _ in range(3):
            start = self.cursor()
            send()
            try:
                return wait(lambda: self.cursor() == start + length, "", seconds=3)
            except AssertionError:
                if self.cursor() != start:
                    self.take_back(start)
                self.desk.lost_keys += 1
                print("    the Mac lost the keys", flush=True)
        raise AssertionError("the Mac loses every key")

    def take_back(self, start):
        raise AssertionError("only a part of the keys arrived")

    def front(self):
        """The invented paper has the keyboard. The helper looks again before every key."""
        os.environ["IBIS_TRY_EDITOR"] = f"{self.pid}:{self.file}"
        if self.hands.front()["pid"] != self.pid:
            subprocess.run(["open", "-a", str(self.bundle), str(self.file)], check=True, timeout=30)
            wait(lambda: self.hands.front()["pid"] == self.pid, f"{self.program} is not in front")
            time.sleep(.3)
        since = time.monotonic()
        # A busy app may not say where its cursor is.
        wait(lambda: self.hands.helper("focus")["pid"] in (0, self.pid), f"the keyboard never came back to {self.program}")
        if time.monotonic() - since > .15:
            print(f"    the keyboard came back after {time.monotonic() - since:.1f} seconds", flush=True)

    def pick(self, cite, queries, early):
        self.front()
        self.before = self.state()
        self.hands.set_clipboard(KEPT)
        self.desk.pick(cite, queries, early)

    def lost_clipboard(self):
        """Ibis gives the clipboard back about a second after a paste."""
        until = time.monotonic() + 4
        while self.hands.clipboard() != KEPT:
            if time.monotonic() > until:
                return True
            time.sleep(.2)
        return False

    def undo(self):
        """Command-Z until the document is what it was. How often is in the report."""
        for presses in range(1, 401):
            self.key("cmd+z")
            time.sleep(.35 if presses < 10 else .1)
            if self.state() == self.before:
                self.presses.append(presses)
                break
        else:
            self.presses.append(None)
            print("    Command-Z never brought the document back", flush=True)
        self.settled()

    def picture(self, name):
        self.desk.picture(name)

    def said(self):
        return self.desk.said()

    def keep(self, name):
        """A copy of the file as it is, beside the report."""
        self.save()
        shutil.copy(self.file, self.desk.out / (name + self.file.suffix))


class WordApp(App):
    """Microsoft Word, with the live citations Ibis puts in through Word's own scripting."""

    offer, makes_notes, program, tried = "Paste", True, "Microsoft Word", "word-mac"
    bundle = Path("/Applications/Microsoft Word.app")
    STYLES = {
        "apa": ("apa", "APA"),
        "ieee": ("ieee", "IEEE"),
        "chicago-notes-bibliography": ("chicago notes", say("output-name-chicago-notes-bibliography")),
    }

    def __init__(self, desk, draft):
        super().__init__(desk)
        self.scripts = subprocess.Popen(["osascript", "-l", "JavaScript", "-e", SCRIPTS], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, text=True)
        self.file = desk.home / "Invented paper.docx"
        shutil.copy(draft, self.file) if draft else empty_docx(self.file)
        self.open()

    def open(self):
        subprocess.run(["open", "-a", str(self.bundle), str(self.file)], check=True, timeout=30)
        self.pid = wait(lambda: pids(self.program, "-x"), "Word did not start", seconds=60)[0]
        wait(lambda: self.asked("return name of active document") == self.file.name, "Word did not open the paper", seconds=60)
        time.sleep(1.5)
        self.front()

    @property
    def names(self):
        """The invented paper as Word may name it: /var is a link to /private/var."""
        return "{" + ", ".join(json.dumps(name) for name in (str(self.file), str(self.file).removeprefix("/private"))) + "}"

    def asked(self, script, *arguments):
        """Word's answer, or nothing while it is busy. The script reads or selects; only keys change the paper."""
        values = ", ".join(json.dumps(value, ensure_ascii=False) for value in arguments)
        source = f'set argv to {{{values}}}\nwith timeout of 20 seconds\ntell application "Microsoft Word"\n{script}\nend tell\nend timeout'
        self.scripts.stdin.write(json.dumps(source) + "\n")
        self.scripts.stdin.flush()
        return json.loads(self.scripts.stdout.readline())

    def ask(self, script, *arguments):
        """The same, once Word is ready, and only about the invented paper."""
        guarded = f'if posix full name of active document is not in {self.names} then error "another document"\n' + script
        answer = []

        def answered():
            answer[:] = [self.asked(guarded, *arguments)]
            return answer[0] is not None
        wait(answered, f"Word did not answer: {script[:80]}")
        return answer[0]

    def state(self):
        return self.ask("set d to active document\n"
                        "return ((count of fields of d) as text) & \"/\" & ((count of footnotes of d) as text) & \"/\" & (content of text object of d)")

    def count(self):
        """Every citation adds a field to the text, or a note."""
        answer = self.asked("return (count of fields of active document) + (count of footnotes of active document)")
        return int(answer) if answer else 0

    def settled(self):
        """Waits until Ibis and Word have done what they were asked. Ibis thinks for up to a second between two steps."""
        since = time.monotonic()
        end = since + 240
        while time.monotonic() - since < 1.2:
            assert time.monotonic() < end, "Ibis never finished:\n" + "\n".join(
                line for line in subprocess.run(["ps", "-axo", "pid,etime,command"], capture_output=True, text=True).stdout.splitlines()
                if str(self.desk.bundle).removeprefix("/private") in line or "osascript" in line)
            if self.desk.scripting() or self.hands.picker_onscreen() or self.unfinished():
                since = time.monotonic()
            time.sleep(.1)
        if self.line:
            line, self.line = self.line, None
            assert self.cursor_line() == line, f"the cursor went from paragraph {line} to {self.cursor_line()}"

    def pick(self, cite, queries, early):
        self.front()
        self.line = self.cursor_line()
        super().pick(cite, queries, early)

    line = None

    def cursor_line(self):
        return int(self.ask("return (count of paragraphs of (create range active document start 0 end (selection end of selection))) as text"))

    def unfinished(self):
        """Whether a citation still is the empty field Ibis starts with."""
        return self.ask("set places to {active document}\n"
                        "repeat with n in (get footnotes of active document)\nset end of places to text object of n\nend repeat\n"
                        "repeat with p in places\nrepeat with f in (get fields of p)\n"
                        'if content of field code of f contains "CSL_CITATION {}" then return "yes"\nend repeat\nend repeat\nreturn ""') == "yes"

    def paragraphs(self):
        return self.ask("return content of text object of active document").split("\r")

    def go(self, start, end=None):
        self.front()
        self.ask("select (create range active document start (item 1 of argv) end (item 2 of argv))",
                 start, start if end is None else end)

    def paragraph(self, number):
        """Where a paragraph starts and ends, its mark included."""
        answer = self.ask("set r to text object of paragraph (item 1 of argv) of active document\n"
                          'return ((start of content of r) as text) & " " & ((end of content of r) as text)', number + 1)
        return tuple(map(int, answer.split()))

    def after(self, words):
        """Puts the cursor right behind these words, as a click does. A place is a number here, and Ibis can still be
        writing the codes before it, so it is looked up again when it moved."""
        for left in reversed(range(3)):
            there = self.behind(words)
            if there == words:
                return
            assert left, f"the cursor is behind {there!r}, not {words!r}"
            print(f"    the text before {words[-20:]!r} moved", flush=True)
            self.settled()

    def behind(self, words):
        found = self.ask("set r to text object of active document\n"
                         "set f to find object of selection\n"
                         "select (create range active document start 0 end 0)\n"
                         "clear formatting f\n"
                         "if not (execute find f find text (item 1 of argv) match case true match forward true wrap find find stop) then return \"\"\n"
                         "return (selection end of selection) as text", words)
        assert found, f"{words!r} is not there"
        assert sum(words in line for line in self.paragraphs()) == 1, f"{words!r} is there more than once"
        self.go(found)
        return self.ask("set p to selection end of selection\n"
                        "return content of (create range active document start (p - (item 1 of argv)) end p)", len(words))

    def new_paragraph(self):
        self.arrives(lambda: self.key("return"), 1)

    def cursor(self):
        return int(self.ask("return (selection end of selection) as text"))

    def take_back(self, start):
        """Without the few letters that did arrive, the same words can be typed again."""
        self.ask("set content of (create range active document start (item 1 of argv) end (selection end of selection)) to \"\"\n"
                 "return \"\"", start)
        assert self.cursor() == start, "the half-typed words did not go away"

    def start(self):
        self.go(0)

    def last(self):
        """The last paragraph before the bibliography and its heading."""
        lines = self.paragraphs()
        stop = next((number for number, line in enumerate(lines) if line in papers.HEADINGS), len(lines))
        return max(number for number, line in enumerate(lines[:stop]) if line.strip())

    def end(self):
        self.go(self.paragraph(self.last())[1] - 1)

    def leave_note(self):
        """Typing goes on in the note, as with Word's own. A click behind its number is the way back."""
        place = self.ask("if story type of selection is main text story then return \"\"\n"
                         "set n to 0\n"
                         "repeat with i from 1 to count of footnotes of active document\n"
                         "if (start of content of text object of footnote i of active document) ≤ (selection start of selection) then set n to i\n"
                         "end repeat\n"
                         "return (end of content of (note reference of footnote n of active document)) as text")
        if place:
            self.go(place)

    def move(self, start, end):
        """Cuts a whole paragraph and pastes it before another, with the keyboard."""
        length = lambda: self.ask("return (end of content of text object of active document) as text")
        whole = length()
        self.go(*self.paragraph(start))
        self.key("cmd+x")
        wait(lambda: length() != whole, "Word did not cut the paragraph")
        self.go(self.paragraph(end)[0])
        self.key("cmd+v")
        wait(lambda: length() == whole, "Word did not paste the paragraph")
        time.sleep(.5)

    def delete(self, number, notes):
        """Selects a citation with the space before it and presses Delete."""
        self.before = self.state()
        if notes:
            script = "set r to note reference of footnote (item 1 of argv) of active document\n" \
                     'return ((start of content of r) as text) & " " & ((end of content of r) as text)'
        else:
            script = "set n to 0\n" \
                     "repeat with f in (get fields of active document)\n" \
                     'if (content of field code of f) contains "CSL_CITATION" then\n' \
                     "set n to n + 1\n" \
                     "if n is (item 1 of argv) then return ((start of content of field code of f) - 2 as text) & \" \" & " \
                     "((end of content of result range of f) + 1 as text)\n" \
                     "end if\nend repeat"
        self.go(*map(int, self.ask(script, number + 1).split()))
        self.key("delete")
        time.sleep(.4)

    def bibliography(self):
        self.go(self.paragraph(self.last())[1] - 1)
        self.key("return")
        before = self.count()
        self.desk.command(say("picker-word-bibliography"))
        wait(lambda: self.count() > before, "no bibliography", seconds=30)
        self.settled()

    def refresh(self):
        self.front()
        self.desk.command(say("picker-word-refresh"))
        self.answered()

    def answered(self):
        """Hands off until Ibis says it is done: moving 25 citations into notes takes it 22 seconds."""
        started, told = time.monotonic(), []
        wait(lambda: told.extend(self.desk.said()) or told, "Ibis never said that it was done", seconds=120)
        print(f"    {told[0]} ({time.monotonic() - started:.0f} seconds)", flush=True)
        self.settled()

    def restyle(self, style):
        self.front()
        self.before = self.state()
        commands = say("palette-actions-title")
        restyle = say("picker-word-restyle")
        unavailable = say("picker-document-unavailable")

        def refused():
            return unavailable in self.hands.helper("strings", self.hands.app.pid, self.hands.picker_title)["strings"]

        def press_button(label):
            return self.hands.helper("picker-press", self.hands.app.pid, label)["done"]

        for attempt in range(2):
            self.desk.summon()
            self.desk.key("cmd+k")
            wait(lambda: self.hands.ibis_focused("", field=commands) or refused(), "Commands did not take the keyboard")
            if not refused():
                self.hands.text(restyle)
                wait(lambda: refused() or press_button(restyle),
                     "the picker did not offer the Restyle Document button")
            if not refused():
                break
            if attempt:
                raise AssertionError(unavailable)
            print(f"    {unavailable} Reopening the picker once.", flush=True)
            wait(lambda: self.hands.ibis_focused() or self.hands.ibis_focused(field=commands),
                 "the refused picker no longer has the keyboard")
            self.desk.key(SHORTCUT)
            wait(lambda: not self.hands.picker_onscreen(), "the refused picker stayed open")
            self.front()
            assert self.state() == self.before, "Word changed after refusing to open Restyle Document"

        format_field = say("picker-format-label")
        wait(lambda: self.hands.ibis_focused("", field=format_field), "the citation format search did not take the keyboard")
        query, label = self.STYLES[style]
        self.hands.text(query)
        wait(lambda: self.hands.ibis_focused(query, field=format_field), "the format search did not take the style name")
        self.desk.picture(f"restyle-{style}")
        wait(lambda: self.hands.ibis_focused(query, field=format_field) and press_button(label),
             f"the picker did not offer the {label} format button")
        wait(lambda: not self.hands.picker_onscreen(), "the picker stayed", seconds=60)
        self.answered()

    def compare(self, paper):
        return papers.compare(paper, self.read())

    def read(self):
        self.save()
        copy = self.desk.home / "copy.docx"
        shutil.copy(self.file, copy)
        return papers.Document(copy)

    def save(self):
        self.front()
        self.ask("save active document")
        time.sleep(.3)

    def reopen(self):
        self.save()
        self.quit()
        self.open()

    def quit(self):
        self.key("cmd+q")
        wait(lambda: not pids(self.program, "-x"), "Word did not quit", seconds=30)
        time.sleep(1)

    def rescue(self):
        """Keeps the paper as it is without a key, because anything may be in front."""
        self.ask("save active document")
        shutil.copy(self.file, self.desk.out / "stopped.docx")

    def abandon(self):
        """Closes the invented paper after a failure, and Word, which the test started."""
        self.asked(f'repeat with d in (get documents)\nif posix full name of d is in {self.names} then close d saving no\nend repeat\n'
                   "if (count of documents) is 0 then quit saving no")
        self.scripts.stdin.close()


PDFTOTEXT = """#!/usr/bin/osascript -l JavaScript
ObjC.import("Quartz")
function run(argv) {
  const file = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[1]))
  return Array.from({length: Number(file.pageCount)}, (_, page) => ObjC.unwrap(file.pageAtIndex(page).string)).join("\\n")
    // It reads the numbers of a list as a column of their own, before the entries.
    .replace(/^((?:\\[\\d+\\] ){2,})([^]*)/m, (_, numbers, entries) => {
      const lines = entries.split("\\n")
      return numbers.trim().split(" ").map((number, at) => `${number} ${lines[at]}`).concat(lines.slice(numbers.trim().split(" ").length)).join("\\n")
    })
}
"""


class TexApp(App):
    """TeXShop, with keys for biblatex. The person compiles; Ibis only writes the commands."""

    offer, makes_notes, program, tried = "Paste", False, "TeXShop", "latex"
    bundle = Path("/Applications/TeX/TeXShop.app")
    STYLES = {"apa": "authoryear", "ieee": "numeric", "chicago-notes-bibliography": "verbose"}

    def __init__(self, desk, draft):
        super().__init__(desk)
        self.file = desk.home / "Invented paper.tex"
        self.style, self.compiled, self.printing = "authoryear", None, []
        self.file.write_text(HEAD % self.style + "\n\n\\printbibliography\n\\end{document}\n", encoding="utf-8")
        if draft:
            shutil.copy(draft, self.file)
        self.open()

    def open(self):
        self.pid = self.desk.open(self.bundle)
        self.desk.running.append(self.pid)
        # In a new home it first puts its own files there, and shows an error to whoever does not wait.
        wait((self.desk.home / "Library/TeXShop/Macros/Macros_Latex.plist").exists, "TeXShop did not fill its home", seconds=60)
        time.sleep(4)
        # The one that runs, which has the throwaway home, opens it.
        subprocess.run(["open", "-a", str(self.bundle), str(self.file)], check=True, timeout=30)
        assert pids(self.program, "-x") == [self.pid], "another TeXShop started"
        wait(lambda: self.area().get("available"), "TeXShop did not open the paper", seconds=30)
        time.sleep(1)
        self.front()
        wait(lambda: self.hands.helper("click", self.pid, self.file)["done"], "the paper takes no click")

    def area(self):
        return self.hands.helper("document", self.pid, self.file)

    def state(self):
        return self.area()["text"]

    def count(self):
        # Ibis pastes into the window that comes back to the front: hands off until it has.
        wait(lambda: not self.hands.picker_onscreen() and self.hands.front()["pid"] == self.pid, "the picker stayed", seconds=25)
        return len(papers.LATEX.findall(self.state()))

    def settled(self):
        time.sleep(.5)

    def go(self, start, end=None):
        """The accessibility of a Mac counts as UTF-16 does."""
        self.front()
        units = lambda text: len(text.encode("utf-16-le")) // 2
        text = self.state()
        self.hands.helper("select", self.pid, self.file, units(text[:start]), units(text[start:end]) if end else 0)
        time.sleep(.1)

    def body(self):
        """Where each paragraph starts and ends."""
        text = self.state()
        start, stop = text.index("\\maketitle") + len("\\maketitle\n"), text.index("\\printbibliography")
        return [(start + line.start(), start + line.end()) for line in re.finditer(r"[^\n]*\S[^\n]*", text[start:stop])]

    def after(self, words):
        text = self.state()
        assert text.count(words) == 1, f"{words!r} is there {text.count(words)} times"
        self.go(text.index(words) + len(words))

    def start(self):
        self.go(self.state().index("\\maketitle") + len("\\maketitle\n\n"))

    def end(self):
        self.go(self.body()[-1][1])

    def new_paragraph(self):
        self.arrives(lambda: self.key("return", "return"), 2)

    def cursor(self):
        """The length will do: writing only adds."""
        return len(self.state())

    def move(self, start, end):
        first, last = self.body()[start]
        self.go(first, last + 2)
        self.key("cmd+x")
        time.sleep(.4)
        body = self.body()
        self.go(body[end][0] if end < len(body) else self.state().index("\\printbibliography"))
        self.key("cmd+v")
        time.sleep(.4)

    def delete(self, number, _notes):
        self.before = self.state()
        start = self.before.index("\\maketitle")
        command = list(papers.re.finditer(papers.ONE, self.before[start:]))[number]
        self.go(start + command.start() - 1, start + command.end())
        self.key("delete")
        time.sleep(.2)

    def leave_note(self):
        pass  # A command stands in the text whatever the style makes of it.

    bibliography = refresh = leave_note

    def restyle(self, style):
        self.before = self.state()
        self.previous = self.style
        start = self.before.index("style=") + len("style=")
        self.go(start, start + len(self.style))
        self.style = self.STYLES[style]
        self.key("delete")  # So that writing only adds, as `cursor` needs.
        time.sleep(.2)
        self.write(self.style)
        assert f"style={self.style}]" in self.state(), "the style was not changed"

    def undo(self):
        super().undo()
        self.style = re.search(r"style=(\w+)\]", self.state())[1]

    def compare(self, paper):
        """The commands now. The PDF is made after the run, once for each style and each time the file was opened."""
        self.save()
        if (self.style, self.pid) != self.compiled:
            self.compiled = self.style, self.pid
            copy = self.desk.out / f"{len(self.printing) + 1}-{self.style}.tex"
            shutil.copy(self.file, copy)
            self.printing.append((copy, paper.as_it_is()))
        return papers.compare_latex(paper, papers.Manuscript(self.file))

    def finish(self, run):
        if not shutil.which("pdftotext"):  # The Mac reads a PDF itself.
            reader = self.desk.home / "bin/pdftotext"
            reader.parent.mkdir()
            reader.write_text(PDFTOTEXT, encoding="utf-8")
            reader.chmod(0o755)
            os.environ["PATH"] = f"{reader.parent}:{os.environ['PATH']}"
        for copy, paper in self.printing:
            lines, stopped = papers.printed(copy, self.desk.bib)
            run.note(f"PDF of {copy.name}", *((0, stopped) if stopped else papers.compare_printed(paper, lines)), paper)

    def save(self):
        self.key("cmd+s")
        wait(lambda: self.file.read_text(encoding="utf-8") == self.state(), "TeXShop did not save")

    def reopen(self):
        self.save()
        self.quit()
        self.open()

    def quit(self):
        self.key("cmd+q")
        wait(lambda: not pids(self.program, "-x"), "TeXShop did not quit", seconds=30)
        time.sleep(1)

    def rescue(self):
        (self.desk.out / "stopped.tex").write_text(self.state(), encoding="utf-8")

    def abandon(self):
        subprocess.run(["kill", str(self.pid)], capture_output=True)


HEAD = r"""\documentclass{article}
\usepackage[backend=biber,style=%s]{biblatex}
\addbibresource{Invented.bib}
\title{Work and weather in an invented harbor}
\author{Avery Vale}
\begin{document}
\maketitle
"""


# Runs one AppleScript a line, in one process for the whole test: a new one each time can take a minute to end.
SCRIPTS = """
ObjC.import('Foundation')
const input = $.NSFileHandle.fileHandleWithStandardInput, output = $.NSFileHandle.fileHandleWithStandardOutput
for (let text = $.NSMutableData.data;;) {
  const data = input.availableData
  if (!Number(data.length)) break
  text.appendData(data)
  const line = $.NSString.alloc.initWithDataEncoding(text, 4)
  if (line.isNil() || !line.js.endsWith('\\n')) continue
  text = $.NSMutableData.data
  const answer = $.NSAppleScript.alloc.initWithSource($(JSON.parse(line.js))).executeAndReturnError(null)
  const said = JSON.stringify(answer.isNil() ? null : answer.stringValue.js ?? '')
  output.writeData($(said + '\\n').dataUsingEncoding(4))
}
"""


def empty_docx(file):
    """An empty document as Word itself makes it: US English, and no older version's rules."""
    main = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    package = "http://schemas.openxmlformats.org/package/2006"
    kind = "application/vnd.openxmlformats-officedocument.wordprocessingml"
    head = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
    with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", f'{head}<Types xmlns="{package}/content-types">'
                         '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                         f'<Override PartName="/word/document.xml" ContentType="{kind}.document.main+xml"/>'
                         f'<Override PartName="/word/settings.xml" ContentType="{kind}.settings+xml"/></Types>')
        archive.writestr("_rels/.rels", f'{head}<Relationships xmlns="{package}/relationships">'
                         f'<Relationship Id="rId1" Type="{office}/officeDocument" Target="word/document.xml"/></Relationships>')
        archive.writestr("word/_rels/document.xml.rels", f'{head}<Relationships xmlns="{package}/relationships">'
                         f'<Relationship Id="rId1" Type="{office}/settings" Target="settings.xml"/></Relationships>')
        archive.writestr("word/settings.xml", f'{head}<w:settings xmlns:w="{main}"><w:compat><w:compatSetting w:name="compatibilityMode" '
                         'w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>')
        archive.writestr("word/document.xml", f'{head}<w:document xmlns:w="{main}"><w:body><w:p/><w:sectPr/></w:body></w:document>')


def idle():
    """Seconds since anybody touched the keyboard or the mouse."""
    listed = subprocess.run(["ioreg", "-c", "IOHIDSystem"], capture_output=True, text=True).stdout
    found = re.search(r'"HIDIdleTime" = (\d+)', listed)
    return int(found[1]) / 1e9 if found else 0  # A busy Mac sometimes gives no answer.


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("bundle", type=Path, help="the Ibis.app to test, never the installed one")
    parser.add_argument("out", type=Path)
    parser.add_argument("--app", choices=("word", "latex"), default="word")
    parser.add_argument("--source", choices=("bib", "zotero"), default="bib")
    parser.add_argument("--keys", default="autocite", help="the command Ibis writes in LaTeX")
    parser.add_argument("--draft", type=Path, help="go on from the first draft another run kept")
    parser.add_argument("--idle", type=int, default=300, help="seconds nobody must have touched the Mac before it starts")
    args = parser.parse_args()
    bundle = args.bundle.resolve()
    if bundle.parent == Path("/Applications"):
        raise SystemExit("That is the person's own Ibis. Test a build in its own folder")
    if pids(str(smoke.app_executable(bundle))):
        raise SystemExit("That Ibis runs already")
    if pids("zotero", "-ix"):
        raise SystemExit("Quit Zotero first: it may be the person's own")
    args.out.mkdir(parents=True, exist_ok=True)
    while idle() < args.idle:
        time.sleep(5)
    signal.signal(signal.SIGTERM, stop)
    with desktop_lock():
        desk = Desk(bundle, args.out.resolve(), args.source, args.keys if args.app == "latex" else None)
        run, app = papers.Run(None), None
        try:
            if args.source == "zotero":
                desk.start_zotero()
            app = run.app = desk.app = (WordApp if args.app == "word" else TexApp)(desk, args.draft)
            desk.start_ibis()
            run.whole(args.draft)
            app.quit()
            if args.app == "latex":
                app.finish(run)
        except (Exception, SystemExit):
            if desk.hands.app:
                desk.picture("stopped")
                print("the picker says", desk.said())
            try:
                app.rescue()
            except (Exception, SystemExit):
                pass  # There may be nothing to keep.
            raise
        finally:
            (args.out / "result.json").write_text(json.dumps(dict(
                steps=run.steps, held=run.held, lost_clipboard=run.lost, seconds=run.took, return_ignored=desk.ignored,
                shortcut_ignored=desk.deaf, only_copy=desk.unsure, lost_keys=desk.lost_keys, undo_presses=app.presses if app else []), ensure_ascii=False, indent=1))
            try:
                if app and pids(app.program, "-x"):
                    app.abandon()
            finally:
                desk.close()
    run.finish()


if __name__ == "__main__":
    main()
