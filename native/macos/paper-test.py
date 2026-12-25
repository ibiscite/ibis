#!/usr/bin/env python3
"""The paper test on the Mac: a person writes one invented paper of 30 citations with the real picker, in the real Word
or TeXShop, moves paragraphs, deletes citations, undoes, changes the style, closes, reopens and goes on. After every
step the saved file is compared with what the paper must say (scripts/paper.py).

It types into the app in front, so it starts once nobody has touched the Mac for a while, and stops when another app
comes forward. Word and TeXShop must be closed. The person's own Ibis can stay open.

  python3 native/macos/paper-test.py target/native-macos/Ibis.app OUT_FOLDER --app word"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import paper as papers
from native_check import desktop_lock, say

spec = importlib.util.spec_from_file_location("smoke_native", ROOT / "scripts/smoke-native.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)

wait = smoke.wait_for
SHORTCUT = "ctrl+alt+shift+y"  # Not the default, which an installed Ibis answers.
TITLES = {work["id"]: work["title"] for work in json.loads(papers.TRUTH.read_text(encoding="utf-8"))}


def idle():
    """Seconds since anybody touched the keyboard or the mouse."""
    listed = subprocess.run(["ioreg", "-c", "IOHIDSystem"], capture_output=True, text=True).stdout
    found = re.search(r'"HIDIdleTime" = (\d+)', listed)
    return int(found[1]) / 1e9 if found else 0  # A busy Mac sometimes gives no answer.


def script(source, *arguments):
    """AppleScript, with every value as an argument."""
    done = subprocess.run(["osascript", "-", *map(str, arguments)], input=source, capture_output=True, text=True, timeout=60)
    if done.returncode:
        raise RuntimeError(done.stderr.strip())
    return done.stdout.removesuffix("\n")


class Desk:
    """One throwaway folder with the library, the paper and a profile for Ibis."""

    def __init__(self, bundle, out):
        self.out = out
        self.home = Path(tempfile.mkdtemp(prefix="ibis-paper-")).resolve()
        self.bib = self.home / "Invented.bib"
        shutil.copy(papers.BIB, self.bib)
        profile = self.home / "profile"
        settings = profile / smoke.NATIVE_MAC_IDENTIFIER / "settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_bytes(smoke.journey_settings(SHORTCUT, self.bib))
        self.hands = smoke.MacOS(self.home)
        self.ibis = self.hands.app = None
        self.bundle, self.profile = bundle, profile

    def start_ibis(self):
        self.ibis = self.hands.app = smoke.MacApp(self.bundle, self.profile)
        wait(self.hands.ibis_focused, "the first picker has the keyboard", timeout=60)
        self.hands.key("Escape")
        wait(lambda: not self.hands.picker_onscreen(), "Escape hides the first picker")

    def summon(self):
        self.hands.key(SHORTCUT)
        wait(self.hands.ibis_focused, "the shortcut opens the picker")

    def pick(self, cite, queries, early):
        """Summon the picker, find each work with its page, and press Return. `early` waits for nothing in between."""
        self.summon()
        for number, ref in enumerate(cite.refs, 1):
            self.hands.text(cite.typed(ref, queries))
            if not early:
                wait(lambda: self.hands.ibis_shows(TITLES[ref.key]), f"{TITLES[ref.key]} is found")
            if number < len(cite.refs):
                self.hands.key("shift+Return")
                if not early:
                    wait(lambda: self.hands.ibis_focused(""), "Shift+Return empties the search")
        if not early:
            wait(lambda: self.hands.ibis_shows(self.app.offer), f"the picker offers {self.app.offer}")
        self.hands.key("Return")

    def command(self, words):
        """A command of the picker, by its name."""
        self.summon()
        self.hands.text(">" + words)
        wait(lambda: self.hands.ibis_shows(words), f"the picker offers {words}")
        self.hands.key("Return")

    def said(self):
        return self.hands.ibis_strings()

    def picture(self, name):
        """Ibis's own window or the paper's, never the desktop behind them."""
        if self.hands.picker_onscreen():
            self.hands.picture(self.out / f"{name}.png")

    def close(self):
        if self.ibis:
            self.ibis.stop()
        self.hands.close()
        shutil.rmtree(self.home, ignore_errors=True)


class Editor:
    """What Word and TeXShop have in common."""

    def __init__(self, desk, draft):
        self.desk, self.hands, self.file = desk, desk.hands, desk.home / self.name
        self.new_file()
        if draft:
            shutil.copy(draft, self.file)
        self.open()

    def open(self):
        os.environ["IBIS_TRY_EDITOR"] = self.bundle  # The helper types into this app too.
        subprocess.run(["open", "-b", self.bundle, str(self.file)], check=True, timeout=30)
        self.front()
        self.opened()

    def front(self):
        if self.hands.front()["bundle"] != self.bundle:
            script("on run argv\ntell application id (item 1 of argv) to activate\nend run", self.bundle)
        self.pid = wait(lambda: (front := self.hands.front())["bundle"] == self.bundle and front["pid"], f"{self.app_name} in front")

    def pick(self, cite, queries, early):
        self.front()
        smoke.prime_clipboard(self.hands)
        self.desk.pick(cite, queries, early)

    def lost_clipboard(self):
        try:
            wait(lambda: self.hands.clipboard() == smoke.CLIPBOARD_SENTINEL, "the clipboard is given back", timeout=5)
        except AssertionError:
            return True
        return False

    def said(self):
        return self.desk.said()

    def picture(self, name):
        self.desk.picture(name)

    def keep(self, name):
        """A copy of the file as it is, beside the report."""
        self.save()
        shutil.copy(self.file, self.desk.out / (name + self.file.suffix))

    def write(self, text):
        self.front()
        self.hands.text(text)

    def key(self, *chords):
        self.front()
        for chord in chords:
            self.hands.key(chord)

    def reopen(self):
        self.save()
        self.quit()
        self.open()

    def quit(self):
        self.key("super+q")
        wait(lambda: not smoke.running(self.app_name), f"{self.app_name} closes", timeout=30)


class Word(Editor):
    offer, makes_notes, tried = say("picker-word-insert-editable"), True, "word-mac"
    name, bundle, app_name = "Invented paper.docx", "com.microsoft.Word", "Microsoft Word"

    # Every script works on the paper by its name, never on whatever document is in front.
    HEAD = 'on run argv\ntell application "Microsoft Word"\nset d to document "Invented paper.docx"\n'
    TAIL = "\nend tell\nend run"

    def new_file(self):
        seed = self.desk.home / "Invented paper.txt"
        seed.write_text("")
        subprocess.run(["textutil", "-convert", "docx", "-output", str(self.file), str(seed)], check=True, timeout=30)
        self.presses = []  # How often Undo had to be pressed, each time.

    def ask(self, source, *arguments):
        return script(self.HEAD + source + self.TAIL, *arguments)

    def opened(self):
        def there():
            try:
                return self.ask("return name of d")
            except RuntimeError as error:
                if "-1743" in str(error):
                    raise smoke.Unavailable("Allow this terminal to control Word in System Settings > Privacy & Security > Automation") from None
                return None
        wait(there, "Word opens the paper", timeout=90, interval=1)
        self.ask("activate object window 1 of d")
        time.sleep(1)

    def state(self):
        """How many fields and notes there are, and the length of the text: what any change of Ibis's changes."""
        return self.ask('return ((count of fields of d) as text) & " " & (count of footnotes of d) & " " & (end of content of text object of d)')

    def count(self):
        fields, notes, _ = map(int, self.state().split())
        return fields + notes

    def settled(self):
        """Waits until the picker has gone and Word has done what it was asked."""
        wait(lambda: not self.hands.picker_onscreen(), "the picker closes", timeout=30)
        last, since = None, time.monotonic()
        while time.monotonic() - since < .8:
            if (now := self.text()) != last:
                last, since = now, time.monotonic()
            time.sleep(.1)

    def text(self):
        return self.state() + self.ask("return content of text object of d")

    def caret(self, at):
        self.front()
        self.ask("set p to (item 1 of argv) as integer\nselect (create range d start p end p)", at)

    def after(self, words):
        """Puts the cursor right behind these words, as a click does."""
        self.front()
        found = self.ask("""set r to text object of d
set found to execute find (find object of r) find text (item 1 of argv) match case true wrap find find stop
if not found then return ""
return end of content of r""", words)
        assert found, f"{words!r} is not there"
        self.caret(found)

    def new_paragraph(self):
        self.key("Return")

    def start(self):
        self.caret(self.ask("return (end of content of text object of d) - 1"))

    def body(self):
        """Where each paragraph of the paper starts and ends, without the bibliography and its heading."""
        listed = self.ask("""set out to ""
repeat with p in (get paragraphs of d)
set r to text object of p
set out to out & (start of content of r) & " " & (end of content of r) & " " & (content of r) & (ASCII character 30)
end repeat
return out""")
        found = [entry.split(" ", 2) for entry in listed.split("\x1e") if entry]
        texts = [text.strip("\r\n\x07 ") for _, _, text in found]
        last = texts.index("References") if "References" in texts else len(texts)
        return [(int(start), int(end)) for (start, end, _), text in list(zip(found, texts))[:last] if text]

    def end(self):
        self.caret(self.body()[-1][1] - 1)

    def leave_note(self):
        """Ibis leaves the cursor behind the note's number, where writing goes on."""
        assert self.ask("return (story type of selection) is main text story") == "true", "the cursor is not in the text"

    def undo(self):
        """Presses Undo until the last thing Ibis or the person did is gone."""
        self.front()
        before, presses = self.before, 0
        while self.text() != before and presses < 60:
            self.key("super+z")
            time.sleep(.3)
            presses += 1
        assert self.text() == before, "Undo does not bring the text back"
        self.presses.append(presses)
        print("    Undo was pressed", presses, "times", flush=True)

    def pick(self, cite, queries, early):
        self.before = self.text()
        super().pick(cite, queries, early)

    def move(self, start, end):
        """Cuts a whole paragraph and pastes it before another, with the keyboard."""
        self.front()
        self.select(*self.body()[start])
        self.key("super+x")
        time.sleep(.6)
        self.caret(self.body()[end][0])
        self.key("super+v")
        time.sleep(1)

    def select(self, start, end):
        self.ask("select (create range d start ((item 1 of argv) as integer) end ((item 2 of argv) as integer))", start, end)

    def delete(self, number, notes):
        """Selects a citation with the space before it and presses Delete."""
        self.front()
        self.before = self.text()
        if notes:
            places = self.ask("""set out to ""
repeat with n in (get footnotes of d)
set r to note reference of n
set out to out & (start of content of r) & " " & (end of content of r) & linefeed
end repeat
return out""").splitlines()
            start, end = map(int, places[number].split())
        else:
            places = self.ask("""set out to ""
repeat with f in (get fields of d)
if content of field code of f contains "ZOTERO_ITEM" then
set out to out & (start of content of field code of f) & " " & (end of content of result range of f) & linefeed
end if
end repeat
return out""").splitlines()
            start, end = map(int, places[number].split())
            start, end = start - 2, end + 1  # The field's own marks stand around it, and the space before.
        self.select(start, end)
        self.key("Delete")
        time.sleep(.5)

    def done(self, before):
        """Waits for a command of the picker to change the paper and come to rest."""
        try:
            wait(lambda: self.text() != before, "Word changes", timeout=60)
        except AssertionError:
            if before is not None:
                raise
        self.settled()

    def bibliography(self):
        self.start()
        self.key("Return")
        before = self.text()
        self.desk.command(say("picker-word-bibliography"))
        self.done(before)

    def refresh(self):
        self.front()
        self.desk.command(say("picker-word-refresh"))
        time.sleep(3)  # It may change nothing, so there is nothing to wait for but the picker.
        self.settled()

    def restyle(self, style):
        self.front()
        self.before = before = self.text()
        name = {"apa": "APA", "ieee": "IEEE", "chicago-notes-bibliography": "Chicago (notes)"}[style]
        self.desk.summon()
        self.hands.key("super+shift+f")
        time.sleep(.5)
        self.hands.text(name)
        wait(lambda: self.hands.ibis_shows(name), f"the formats list {name}")
        self.hands.key("Return")
        wait(self.hands.ibis_focused, "the search is back after choosing the format")
        self.hands.text(">" + say("picker-word-restyle"))
        wait(lambda: self.hands.ibis_shows(say("picker-word-restyle-named", format=name)), "the picker offers to restyle")
        self.hands.key("Return")
        self.done(before)

    def save(self):
        self.key("super+s")
        wait(lambda: self.ask("return saved of d") == "true", "Word saves the paper", timeout=30)

    def compare(self, paper):
        self.save()
        return papers.compare(paper, papers.Document(self.file))


class TeXShop(Editor):
    offer, makes_notes, tried = say("picker-bar-paste", app="TeXShop"), False, "latex"
    name, bundle, app_name = "Invented paper.tex", "TeXShop", "TeXShop"
    STYLES = {"apa": "authoryear", "ieee": "numeric", "chicago-notes-bibliography": "verbose"}

    def new_file(self):
        self.style, self.compiled, self.printing, self.before = "authoryear", None, [], None
        self.file.write_text(HEAD % self.style + "\n\n\\printbibliography\n\\end{document}\n", encoding="utf-8")

    def opened(self):
        wait(lambda: self.hands.helper("document", self.pid, self.file)["available"], "TeXShop shows the paper", timeout=60)
        time.sleep(1)

    def text(self):
        return self.hands.helper("document", self.pid, self.file)["text"]

    def select(self, start, end):
        self.front()
        text = self.text()
        units = lambda part: len(part.encode("utf-16-le")) // 2
        self.hands.helper("select", self.pid, self.file, units(text[:start]), units(text[start:end]))

    def place(self, words):
        text = self.text()
        assert text.count(words) == 1, f"{words!r} is there {text.count(words)} times"
        return text.index(words)

    def after(self, words):
        end = self.place(words) + len(words)
        self.select(end, end)

    def paragraphs(self):
        """Where each paragraph starts and ends, between \\maketitle and the bibliography."""
        text = self.text()
        first, last = text.index("\\maketitle") + len("\\maketitle"), text.index("\\printbibliography")
        return [(found.start() + first, found.end() + first) for found in re.finditer(r"[^\n]*\S[^\n]*", text[first:last])]

    def start(self):
        at = self.place("\\maketitle\n") + len("\\maketitle\n") + 1
        self.select(at, at)

    def end(self):
        at = self.paragraphs()[-1][1]
        self.select(at, at)

    def new_paragraph(self):
        self.key("Return", "Return")

    def count(self):
        return len(papers.LATEX.findall(self.text()))

    def settled(self):
        wait(lambda: not self.hands.picker_onscreen(), "the picker closes", timeout=30)
        time.sleep(.4)

    def leave_note(self):
        pass  # A command stands in the text whatever the style makes of it.

    bibliography = refresh = leave_note  # \\printbibliography stands in the file from the start.

    def undo(self):
        self.front()
        wanted, last = self.before or None, self.text()
        self.key("super+z")
        wait(lambda: self.text() != last, "Undo changes something")
        if wanted:
            for _ in range(20):
                if f"style={wanted}]" in self.text():
                    break
                self.key("super+z")
                time.sleep(.2)
            assert f"style={wanted}]" in self.text(), "Undo does not bring the style back"
            self.style, self.before = wanted, None

    def move(self, start, end):
        first, last = self.paragraphs()[start]
        self.select(first, last + 2)
        self.key("super+x")
        time.sleep(.4)
        left = self.paragraphs()
        at = left[end][0] if end < len(left) else self.place("\\printbibliography")
        self.select(at, at)
        self.key("super+v")
        time.sleep(.4)

    def delete(self, number, _notes):
        self.before, text = None, self.text()
        start = text.index("\\maketitle")
        found = list(papers.re.finditer(papers.ONE, text[start:]))[number]
        self.select(start + found.start() - 1, start + found.end())
        self.key("Delete")
        time.sleep(.3)

    def restyle(self, style):
        at = self.place(f"style={self.style}]") + len("style=")
        self.select(at, at + len(self.style))
        self.before, self.style = self.style, self.STYLES[style]
        self.write(self.style)
        wait(lambda: f"style={self.style}]" in self.text(), "the style is changed")

    def save(self):
        self.key("super+s")
        wait(lambda: self.file.read_text(encoding="utf-8") == self.text(), "TeXShop saves the paper", timeout=20)

    def compare(self, paper):
        """The commands now. The PDF is made at the end, once for each style and each time the file was opened."""
        self.save()
        if (self.style, self.pid) != self.compiled:
            self.compiled = self.style, self.pid
            copy = self.desk.out / f"{len(self.printing) + 1}-{self.style}.tex"
            shutil.copy(self.file, copy)
            self.printing.append((copy, paper.as_it_is()))
        return papers.compare_latex(paper, papers.Manuscript(self.file))

    def finish(self, run):
        if not shutil.which("pdftotext"):
            print("The PDFs were not read: there is no pdftotext. Compile the .tex files kept in the folder elsewhere.", flush=True)
            return
        for copy, paper in self.printing:
            lines, stopped = papers.printed(copy, self.desk.bib)
            run.note(f"PDF of {copy.name}", *((0, stopped) if stopped else papers.compare_printed(paper, lines)), paper)


HEAD = r"""\documentclass{article}
\usepackage[backend=biber,style=%s]{biblatex}
\addbibresource{Invented.bib}
\title{Work and weather in an invented harbor}
\author{Avery Vale}
\begin{document}
\maketitle
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--app", choices=("word", "latex"), default="word")
    parser.add_argument("--draft", type=Path, help="go on from the first draft another run kept")
    parser.add_argument("--idle", type=int, default=300, help="seconds nobody must have touched the Mac before it starts")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    kind = Word if args.app == "word" else TeXShop
    while idle() < args.idle:
        time.sleep(5)
    if smoke.running(kind.app_name):
        raise SystemExit(f"{kind.app_name} is open: it may hold the person's own work")
    with desktop_lock():  # Only one check at a time has the screen.
        test(args, kind)


def test(args, kind):
    desk = Desk(args.bundle.resolve(), args.out.resolve())
    run = papers.Run(None)
    try:
        desk.start_ibis()
        run.app = desk.app = kind(desk, args.draft)
        run.whole(args.draft)
        if args.app == "latex":
            run.app.finish(run)
        run.finish()
    except Exception:
        if desk.ibis:
            desk.picture("stopped")
            print("the picker says", desk.said())
        raise
    finally:
        (args.out / "result.json").write_text(json.dumps(dict(steps=run.steps, held=run.held, lost_clipboard=run.lost, seconds=run.took,
                                                              undo_presses=getattr(run.app, "presses", [])), ensure_ascii=False, indent=1))
        # It was closed before the test, so nothing but the invented paper is in it.
        if run.app:
            subprocess.run(["pkill", "-x", kind.app_name], capture_output=True, timeout=10)
        desk.close()


if __name__ == "__main__":
    main()
