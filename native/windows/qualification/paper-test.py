"""The paper test on Windows: a person writes one invented paper of 30 citations with the real picker in the real Word,
moves paragraphs, deletes citations, undoes, changes the style, updates from the pane, closes, reopens and goes on.
After every step the saved file is compared with what the paper must say (scripts/paper.py).

Run it on an unlocked desktop that nobody uses, with Word, Zotero and Ibis closed:

  python scripts/kept_clipboard.py python native/windows/qualification/paper-test.py BUILD\\IbisPicker.exe OUT --source bib

The pane needs a certificate this account trusts already: --certificate names the folder where `ibis word setup` made it.
Setup runs once more for the test's own profile, and what it and Word change in the registry is put back at the end."""
import argparse
import base64
from contextlib import contextmanager, nullcontext
import ctypes
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import time
import urllib.request
import winreg
import zipfile

from shots import capture_window, check
import paper as papers

TITLES = {work["id"]: work["title"] for work in json.loads(papers.TRUTH.read_text(encoding="utf-8"))}
KEPT = "what the person copied before"
ADD_IN = "c34400e2-53c9-4fdf-9fca-b33df84f7e78"
DEVELOPER = r"Software\Microsoft\Office\16.0\WEF\Developer"
OPTIONS = r"Software\Microsoft\Office\16.0\Word\Options"
QUIET = dict(creationflags=subprocess.CREATE_NO_WINDOW)
CTRL, SHIFT, ENTER, ESCAPE = check.CTRL, check.SHIFT, check.ENTER, check.ESCAPE

# Answers one line with one line: PowerShell in, JSON out, both in base64. $word and $d are the test's own Word.
HELPER = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms
$a = [Windows.Automation.AutomationElement]
$down = [Windows.Automation.TreeScope]::Descendants
function By($id, $root) { $root.FindFirst($down, [Windows.Automation.PropertyCondition]::new($a::AutomationIdProperty, $id)) }
function Plain($text) { $text -creplace '[\u2066-\u2069]', '' }
function Picker($handle) {
  $root = $a::FromHandle([IntPtr][long]$handle)
  $search = By 'Search' $root; $value = $null; $chosen = @(); $said = @(); $pattern = $null
  $menu = By 'MenuFilter' $root
  if ($menu -and -not $menu.Current.IsOffscreen) { $search = $menu }
  if ($search) { $value = $search.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value }
  $list = $root.FindFirst($down, [Windows.Automation.PropertyCondition]::new($a::NameProperty, 'Search results'))
  if ($search -eq $menu) { $list = By 'MenuList' $root }
  if ($list -and $list.TryGetCurrentPattern([Windows.Automation.SelectionPattern]::Pattern, [ref]$pattern)) {
    foreach ($item in $pattern.Current.GetSelection()) {
      $chosen += $item.Current.Name
      foreach ($part in $item.FindAll($down, [Windows.Automation.Condition]::TrueCondition)) { $chosen += Plain $part.Current.Name }
    }
  }
  $button = By 'MainButton' $root; $card = By 'CitationPreviewButton' $root
  foreach ($id in 'NoticeBar', 'Status', 'ReadsAs', 'EmptyTitle', 'EmptyDetail') {
    $part = By $id $root
    if ($part -and -not $part.Current.IsOffscreen) {
      $said += Plain $part.Current.Name
      foreach ($inner in $part.FindAll($down, [Windows.Automation.Condition]::TrueCondition)) { if ($inner.Current.Name) { $said += Plain $inner.Current.Name } }
    }
  }
  @{ focused = [bool]($search -and $search.Current.HasKeyboardFocus); query = $value; chosen = $chosen; said = $said
     offer = $(if ($button -and $button.Current.IsEnabled) { Plain $button.Current.Name })
     preview = $(if ($card -and -not $card.Current.IsOffscreen) { Plain $card.Current.Name }) }
}
function Story($range) { $range.TextRetrievalMode.IncludeFieldCodes = $true; [string]$range.Text }
# Ibis writes a citation, a bibliography or a style as one Undo, which stays open until all of it is there.
function Everything { if ($word.UndoRecord.IsRecordingCustomRecord) { return $null }; (Story $d.Content) + $(if ($d.Footnotes.Count) { Story $d.StoryRanges.Item(2) }) }
function Go($range) { $range.Select(); $d.ActiveWindow.SetFocus() }
while ($null -ne ($line = [Console]::In.ReadLine())) {
  try { $answer = @{ value = . ([scriptblock]::Create([Text.Encoding]::Unicode.GetString([Convert]::FromBase64String($line)))) } }
  catch { $answer = @{ error = $_.Exception.Message } }
  [Console]::Out.WriteLine([Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject $answer -Depth 6 -Compress))))
  [Console]::Out.Flush()
}
"""

# The pane is a web page that Word draws itself, out of reach of accessibility. One expression a line in, its value out.
PANE = r"""
import readline from "node:readline";
let socket, next = 0;
const waiting = new Map();
const ask = (method, params) => new Promise((done) => { waiting.set(++next, done); socket.send(JSON.stringify({ id: next, method, params })); });
for await (const line of readline.createInterface({ input: process.stdin })) {
  let answer = {};
  try {
    if (!socket) {
      const page = (await (await fetch(`http://127.0.0.1:${process.argv[1]}/json`)).json()).find((one) => one.type === "page" && one.url.startsWith("https://localhost:37477/taskpane"));
      const opened = new WebSocket(page.webSocketDebuggerUrl);
      await new Promise((done, failed) => { opened.onopen = done; opened.onerror = failed; });
      opened.onmessage = ({ data }) => { const reply = JSON.parse(data); waiting.get(reply.id)?.(reply); waiting.delete(reply.id); };
      socket = opened;
    }
    const { result } = await ask("Runtime.evaluate", { expression: JSON.parse(line), awaitPromise: true, returnByValue: true, userGesture: true });
    answer = result.exceptionDetails ? { error: result.exceptionDetails.exception?.description } : { value: result.result.value };
  } catch (error) { answer = { error: String(error?.message ?? error) }; }
  console.log(JSON.stringify(answer));
}
process.exit();
"""


def quoted(text):
    return "'" + str(text).replace("'", "''").replace("\u2018", "\u2018\u2018").replace("\u2019", "\u2019\u2019") + "'"


def until(condition, problem, seconds=20, pause=.1):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if value := condition():
            return value
        time.sleep(pause)
    raise AssertionError(problem() if callable(problem) else problem)


def running(program):
    listed = subprocess.run(["tasklist", "/fi", f"imagename eq {program}", "/fo", "csv", "/nh"], capture_output=True, text=True, **QUIET).stdout
    return [int(line.split('","')[1]) for line in listed.splitlines() if line.startswith('"')]


@contextmanager
def registry_kept(path, names):
    """Gives these values back as they were."""
    def read(name):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
                return winreg.QueryValueEx(key, name)
        except FileNotFoundError:
            return None
    before = {name: read(name) for name in names}
    try:
        yield
    finally:
        for name, value in before.items():
            if read(name) != value:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_SET_VALUE) as key:
                    winreg.DeleteValue(key, name) if value is None else winreg.SetValueEx(key, name, 0, value[1], value[0])
        print("the registry is as before:", path, all(read(name) == value for name, value in before.items()), flush=True)


class Pane:
    def __init__(self, port):
        self.process = subprocess.Popen(["node", "--input-type=module", "-e", PANE, str(port)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        encoding="utf-8", **QUIET)

    def __call__(self, expression):
        self.process.stdin.write(json.dumps(expression) + "\n")
        self.process.stdin.flush()
        answer = json.loads(self.process.stdout.readline())
        if "error" in answer:
            raise RuntimeError(f"the pane: {answer['error']}")
        return answer.get("value")

    def close(self):
        self.process.stdin.close()
        self.process.wait(timeout=20)


class Helper:
    def __init__(self, folder):
        script = folder / "helper.ps1"
        script.write_text(HELPER, encoding="utf-8-sig")
        self.process = subprocess.Popen([str(check.windows_powershell()), "-NoProfile", "-NonInteractive", "-STA", "-File", str(script)],
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="ascii", **QUIET)

    def __call__(self, code):
        self.process.stdin.write(base64.b64encode(code.encode("utf-16-le")).decode() + "\n")
        self.process.stdin.flush()
        answer = json.loads(base64.b64decode(self.process.stdout.readline()).decode("utf-8"))
        if "error" in answer:
            raise RuntimeError(answer["error"])
        return answer["value"]

    def close(self):
        self.process.stdin.close()
        self.process.wait(timeout=20)


def blank(file, version):
    """An empty Word document that opens with the Ibis pane, as Word saves one where the pane was open."""
    package, office = "http://schemas.openxmlformats.org/package/2006", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    main, web = "http://schemas.openxmlformats.org/wordprocessingml/2006/main", "http://schemas.microsoft.com/office"
    kind = "application/vnd.openxmlformats-officedocument.wordprocessingml"
    parts = {
        "[Content_Types].xml": f'<Types xmlns="{package}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            f'<Override PartName="/word/document.xml" ContentType="{kind}.document.main+xml"/><Override PartName="/word/settings.xml" ContentType="{kind}.settings+xml"/>'
            '<Override PartName="/word/webextensions/taskpanes.xml" ContentType="application/vnd.ms-office.webextensiontaskpanes+xml"/>'
            '<Override PartName="/word/webextensions/webextension.xml" ContentType="application/vnd.ms-office.webextension+xml"/></Types>',
        "_rels/.rels": f'<Relationships xmlns="{package}/relationships"><Relationship Id="rId1" Type="{office}/officeDocument" Target="word/document.xml"/>'
            f'<Relationship Id="rId2" Type="{web}/2011/relationships/webextensiontaskpanes" Target="word/webextensions/taskpanes.xml"/></Relationships>',
        "word/document.xml": f'<w:document xmlns:w="{main}"><w:body><w:p/><w:sectPr/></w:body></w:document>',
        "word/_rels/document.xml.rels": f'<Relationships xmlns="{package}/relationships"><Relationship Id="rId1" Type="{office}/settings" Target="settings.xml"/></Relationships>',
        "word/settings.xml": f'<w:settings xmlns:w="{main}"><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="{web}/word" w:val="15"/></w:compat></w:settings>',
        "word/webextensions/taskpanes.xml": f'<wetp:taskpanes xmlns:wetp="{web}/webextensions/taskpanes/2010/11"><wetp:taskpane dockstate="right" visibility="1" width="350" row="0">'
            f'<wetp:webextensionref xmlns:r="{office}" r:id="rId1"/></wetp:taskpane></wetp:taskpanes>',
        "word/webextensions/_rels/taskpanes.xml.rels": f'<Relationships xmlns="{package}/relationships"><Relationship Id="rId1" Type="{web}/2011/relationships/webextension" Target="webextension.xml"/></Relationships>',
        "word/webextensions/webextension.xml": f'<we:webextension xmlns:we="{web}/webextensions/webextension/2010/11" id="{{635BF0CD-42CC-4174-B8D2-6D375C9A759E}}">'
            f'<we:reference id="{ADD_IN}" version="{version}" store="developer" storeType="Registry"/><we:alternateReferences/>'
            '<we:properties><we:property name="Office.AutoShowTaskpaneWithDocument" value="true"/></we:properties><we:bindings/></we:webextension>'}
    with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' + text)


class WordApp:
    """Word with the Ibis pane, and the picker over it."""

    makes_notes, tried = True, "word-windows"
    FORMATS = {"apa": "apa", "ieee": "ieee", "chicago-notes-bibliography": "chicago notes"}

    def __init__(self, home, out, driver, ibis, draft):
        self.home, self.out, self.driver, self.ibis = home, out, driver, ibis
        self.file, self.program = home / "Invented paper.docx", office_program()
        self.ask, self.pane, self.seen, self.word_pid = Helper(home), None, 0, None
        if draft:
            shutil.copy(draft, self.file)
        else:
            manifest = (Path(os.environ["IBIS_PAPER_WORD"]) / "manifest.xml").read_text(encoding="utf-8")
            blank(self.file, manifest.split("<Version>")[1].split("<")[0])

    # Word itself

    def open(self):
        if running("WINWORD.EXE"):
            raise check.Refused("Another Word is open")
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            port = free.getsockname()[1]
        subprocess.Popen([self.program, "/w", str(self.file)],
                         env=dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}"))
        self.word_pid, = until(lambda: running("WINWORD.EXE"), "Word did not start", 60, .5)
        self.driver.started.add(self.word_pid)

        def document():
            try:
                return self.ask(f"$d = [Runtime.InteropServices.Marshal]::BindToMoniker({quoted(self.file)}); $word = $d.Application; "
                                "$d.ActiveWindow.View.ShowFieldCodes = $false; $d.ActiveWindow.Hwnd")
            except RuntimeError:
                return None
        until(lambda: any(self.driver.owner(w) == self.word_pid and self.file.stem in self.driver.title(w) for w in self.driver.windows()),
              "Word did not open the paper", 60, .5)
        self.window = until(document, "Word did not answer", 60, 1)
        assert self.driver.owner(self.window) == self.word_pid, "the paper is in another Word"
        self.front()
        self.pane = Pane(port)
        time.sleep(5)
        if not self.pane_ready():
            self.press_ibis()
        until(self.pane_ready, lambda: f"the pane did not open: {self.trouble}", 60, 1)
        self.front()

    def pane_ready(self):
        """The document asks for its pane, and the pane's page comes from the server that Ibis started."""
        try:
            return self.pane("!!document.getElementById('controls') && !document.getElementById('controls').hidden")
        except RuntimeError as error:
            self.trouble = error
            return False

    def press_ibis(self):
        """The add-in's button on Home, for a Word that leaves the document's pane closed."""
        assert self.ask(f"""$pressed = $false; $use = $null
            foreach ($e in $a::FromHandle([IntPtr]{self.window}).FindAll($down, [Windows.Automation.PropertyCondition]::new($a::NameProperty, 'Ibis'))) {{
              if (-not $pressed -and $e.Current.ClassName -ceq 'NetUIRibbonButton' -and $e.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$use)) {{
                $use.Invoke(); $pressed = $true }} }}; $pressed"""), "Word has no Ibis button on Home"

    def front(self):
        """Word in front, with the keyboard in the text and not in the pane."""
        if self.driver.foreground() != self.window:
            self.ask("$word.Activate(); $d.Activate()")
            if self.driver.foreground() != self.window:
                self.driver.bring_forward(self.window)
            try:
                until(lambda: self.driver.foreground() == self.window, "Word did not come to the front", 8)
            except AssertionError as error:
                front = self.driver.foreground()
                raise AssertionError(f"{error}: {self.driver.title(front)!r} ({self.driver.kind(front)}) is there") from None
        self.ask("$d.ActiveWindow.SetFocus()")

    def back(self):
        """After citing, Word must be in front again by itself, ready for the next word."""
        until(lambda: self.driver.foreground() == self.window, "Word is not in front after citing", 8)

    def press(self, *keys, **how):
        self.driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)], **how)

    def everything(self):
        """All text with the codes of its fields. None while Word is busy or Ibis writes."""
        try:
            return self.ask("Everything")
        except RuntimeError:
            return None

    def settled(self, changed_from=None, seconds=60):
        """Waits until the picker is gone and the document stands still."""
        until(lambda: not self.picker(), "the picker stayed", seconds)
        if changed_from is not None:
            until(lambda: self.everything() not in (None, changed_from), "nothing changed in the document", seconds, .3)
        last, since, end = None, time.monotonic(), time.monotonic() + seconds
        while time.monotonic() - since < .8:
            now = self.everything()
            if now is None or now != last:
                last, since = now, time.monotonic()
            assert time.monotonic() < end, "the document did not come to rest"
            time.sleep(.2)

    def write(self, text):
        if not text:
            return
        self.back()
        for start in range(0, len(text), 40):
            self.driver.text(text[start:start + 40])
            time.sleep(.02)

    def type(self, text):
        """In the picker: letter by letter, four times as fast as a fast typist."""
        for letter in text:
            self.driver.text(letter)
            time.sleep(.015)

    def new_paragraph(self):
        self.back()
        self.press(ENTER)

    def go(self, place):
        self.front()
        self.ask(f"Go ({place})")

    def start(self):
        self.go("$d.Range($d.Content.End - 1, $d.Content.End - 1)")

    def end(self):
        """The end of the last paragraph before the bibliography and its heading."""
        self.front()
        self.ask("""$last = $null
            foreach ($p in $d.Paragraphs) { if ($p.Range.Text -ceq "References`r") { break }; if ($p.Range.Text.Trim()) { $last = $p.Range } }
            Go ($d.Range($last.End - 1, $last.End - 1))""")

    def after(self, words):
        """Puts the cursor right behind these words, as a click does."""
        self.front()
        found = self.ask(f"""$r = $d.Content; $places = @(); $r.Find.ClearFormatting(); $r.Find.MatchCase = $true; $r.Find.Forward = $true; $r.Find.Wrap = 0
            while ($r.Find.Execute({quoted(words[-200:])})) {{ $places += $r.End; $r.Collapse(0) }}
            if ($places.Count -eq 1) {{ Go ($d.Range($places[0], $places[0])) }}; $places.Count""")
        assert found == 1, f"{words!r} is there {found} times"

    def leave_note(self):
        """A click behind a note's number, where Word left the cursor in the note."""
        self.ask("""if ($word.Selection.StoryType -eq 2) { foreach ($n in $d.Footnotes) {
            if ($n.Range.Start -le $word.Selection.Start -and $n.Range.End -ge $word.Selection.Start) { Go ($d.Range($n.Reference.End, $n.Reference.End)); break } } }""")

    def undo(self):
        self.front()
        before = self.everything()
        self.press(CTRL, 0x5A)
        self.settled(before)

    def move(self, start, end):
        """Cuts a whole paragraph and pastes it before another, with the keyboard."""
        self.go(f"$d.Paragraphs.Item({start + 1}).Range")
        before = self.everything()
        self.press(CTRL, 0x58)
        self.settled(before)
        self.go(f"$d.Range($d.Paragraphs.Item({end + 1}).Range.Start, $d.Paragraphs.Item({end + 1}).Range.Start)")
        before = self.everything()
        self.press(CTRL, 0x56)
        self.settled(before)

    def delete(self, number, notes):
        """Selects a citation with the space before it and presses Delete."""
        self.go(f"$d.Footnotes.Item({number + 1}).Reference" if notes else f"""$(
            $own = @(foreach ($f in $d.Fields) {{ if ($f.Code.Text -match 'CSL_CITATION') {{ $f }} }})
            $d.Range($own[{number}].Code.Start - 2, $own[{number}].Result.End + 1))""")
        before = self.everything()
        self.press(0x2E)
        self.settled(before)

    # The picker

    def picker(self):
        return next((w for w in self.driver.windows() if self.driver.owner(w) == self.ibis.pid and self.driver.title(w) == "Ibis Picker"), None)

    def state(self):
        assert self.ibis.poll() is None, f"Ibis ended with {self.ibis.returncode}"
        window = self.picker()
        if not window:
            front = self.driver.foreground()
            return {"closed": f"{time.strftime('%X')}, in front: {self.driver.title(front)!r} ({self.driver.kind(front)}) of process {self.driver.owner(front)}"}
        try:
            return self.ask(f"Picker {window}")
        except RuntimeError:  # It is being drawn anew.
            return {}

    def first_opening(self):
        """Ibis shows the picker once when it starts. A person closes it and goes to Word."""
        until(lambda: self.picker() and self.driver.foreground() == self.picker() and self.state().get("focused"), "the picker did not show itself", 40)
        self.press(ESCAPE)
        until(lambda: not self.picker(), "Escape did not close the picker")

    def summon(self):
        self.front()
        self.press(CTRL, SHIFT, 0x59)
        until(lambda: self.picker() and self.driver.foreground() == self.picker() and self.state().get("focused"), "the picker did not open")

    def pick(self, cite, queries, early):
        """Summon the picker, find each work with its page, and press Return. `early` presses it right after the last letter."""
        self.ask(f"[Windows.Forms.Clipboard]::SetText({quoted(KEPT)})")
        self.summon()
        for number, ref in enumerate(cite.refs, 1):
            self.type(cite.typed(ref, queries))
            last = number == len(cite.refs)
            if not (early and last):  # A work is added only once it is on screen.
                def found():
                    state = self.state()
                    assert "closed" not in state, f"the picker closed while {TITLES[ref.key]} was looked up: {state['closed']}"
                    return TITLES[ref.key] in (state.get("chosen") or [])
                until(found, lambda: f"{TITLES[ref.key]} was not found: {self.state()}")
            if not last:
                self.press(SHIFT, ENTER)
                until(lambda: self.state().get("query") == "", "Shift+Return added nothing")
        if not early:
            until(lambda: (self.state().get("offer") or "").startswith("Insert"), lambda: f"the picker did not offer to insert: {self.state()}")
        self.press(ENTER)
        if early:
            # Return cites only what was already on screen. Otherwise the picker shows it first, and the next Return cites it.
            def next_step():
                if not self.picker():
                    return "gone"
                state = self.state()
                return (state.get("offer") or "").startswith("Insert") and TITLES[cite.refs[-1].key] in (state.get("chosen") or [])
            time.sleep(1.5)
            if until(next_step, lambda: f"the picker neither cited nor offered to: {self.state()}") != "gone":
                self.press(ENTER)

    def command(self, words, style=None):
        """A command of the picker, by its name. With a style, the picker shows that one first."""
        self.summon()
        if style:
            find = lambda id: (f"$x = $null; foreach ($w in @($a::FromHandle([IntPtr]{self.picker()})) + @($a::RootElement.FindAll([Windows.Automation.TreeScope]::Children, "
                               f"[Windows.Automation.PropertyCondition]::new($a::ProcessIdProperty, {self.ibis.pid})))) {{ if ($x = By '{id}' $w) {{ break }} }}; ")
            self.press(CTRL, SHIFT, 0x46)
            until(lambda: self.ask(find("MenuFilter") + "[bool]($x -and -not $x.Current.IsOffscreen)"), "the list of styles did not open")
            self.type(self.FORMATS[style])
            until(lambda: self.ask(find(f"style-{style}") + "[bool]($x -and $x.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected)"),
                  f"{style} was not found")
            self.picture(f"restyle-{style}")
            self.press(ENTER)
            until(lambda: self.state().get("focused"), "the picker did not come back from its styles")
        self.press(CTRL, 0x4B)
        self.type(words)
        until(lambda: any(words.lower() in name.lower() for name in self.state().get("chosen") or []), lambda: f"no command {words!r}: {self.state()}")
        before = self.everything()
        self.press(ENTER, runs=True)
        self.settled(before)

    def bibliography(self):
        self.end()
        self.press(ENTER)
        self.command("insert bibliography")

    def restyle(self, style):
        self.command("restyle document", style)

    def refresh(self):
        """Update Citations in the pane."""
        self.pane("document.getElementById('tab-document').click()")
        time.sleep(.5)
        self.pane("document.getElementById('dismiss').click(); document.getElementById('refresh').click()")
        time.sleep(1)
        until(lambda: not self.pane("!!document.querySelector('[aria-busy=true]')"), "the pane stayed busy", 60, .3)
        self.settled()
        said = self.pane("document.getElementById('status').hidden ? '' : document.getElementById('status-text').textContent")
        if said:
            print("    the pane says:", said, flush=True)

    # What the test asks

    def count(self):
        if not self.picker() and (text := self.everything()) is not None:
            self.seen = text.count("ZOTERO_ITEM")
        return self.seen

    def lost_clipboard(self):
        return self.ask("[Windows.Forms.Clipboard]::GetText()") != KEPT

    def said(self):
        return self.state()

    def picture(self, name):
        front = self.driver.foreground()
        if self.driver.ours(front):
            capture_window(front, self.driver.owner(front), self.out / f"{name}.png")

    def save(self):
        self.front()
        if self.ask("$d.Saved"):
            return
        before = self.file.stat().st_mtime_ns
        self.press(CTRL, 0x53)
        # Word says that it saved before the file is written.
        until(lambda: self.ask("$d.Saved") and self.file.stat().st_mtime_ns != before and zipfile.is_zipfile(self.file), "Word did not save", 40)

    def compare(self, paper):
        self.save()
        copied = self.home / "copy.docx"
        shutil.copy(self.file, copied)
        return papers.compare(paper, papers.Document(copied))

    def keep(self, name):
        """A copy of the file as it is, beside the report."""
        self.save()
        shutil.copy(self.file, self.out / (name + self.file.suffix))
        self.picture(name)

    def close(self):
        if self.pane:
            self.pane.close()
            self.pane = None
        if self.word_pid in running("WINWORD.EXE"):
            others = self.ask("@($word.Documents).Count") - 1
            self.ask("$d.Saved = $true; $d.Close([ref]0)" + ("" if others else "; $word.Quit([ref]0)") +
                     "; [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($word); $word = $d = $null; [GC]::Collect()")
            until(lambda: self.word_pid not in running("WINWORD.EXE"), "Word stayed open", 30, .5)

    def reopen(self):
        self.save()
        self.close()
        self.open()


def office_program():
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\Winword.exe") as key:
        return winreg.QueryValue(key, None)


def set_up_word(cli, environment, certificate):
    """`ibis word setup` for the test's own profile, with a certificate this account trusts already, so nothing new is trusted."""
    folder = Path(environment["IBIS_CONFIG_DIR"]) / "com.ibiscite.ibis/word"
    shutil.copytree(certificate, folder)
    run = lambda *words, **more: json.loads(subprocess.run([str(cli), "--json", "word", *words], cwd=cli.parent, env=dict(environment, **more), check=True,
                                                          capture_output=True, text=True, timeout=60, **QUIET).stdout)
    status = json.dumps(run("status")).replace(" ", "")
    if '"trusted":true' not in status or '"renew":true' in status:
        raise check.Refused("The certificate is not trusted, or it is due for a new one")
    before = (folder / "localhost.pem").read_bytes()
    # The one change to the person's own Word a test may make: which pane it opens. It is put back at the end.
    run("setup", IBIS_OWN_LIBRARY="1")
    if (folder / "localhost.pem").read_bytes() != before:
        raise check.Refused("Setup made another certificate")
    return folder


@contextmanager
def zotero(environment, program):
    """A Zotero of the test's own, filled by its own import."""
    def ask(path, body=None, **headers):
        return urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:23119" + path, body, {"X-Zotero-Connector-API-Version": "3", **headers}), timeout=60).read()

    def reached():
        try:
            return ask("/connector/ping")
        except OSError:
            return None
    if running("zotero.exe") or reached():
        raise check.Refused("A Zotero is open: it may be the person's own")
    profiles, data = Path(environment["APPDATA"]) / "Zotero/Zotero", Path(environment["HOME"]) / "Zotero"
    (profiles / "Profiles/paper").mkdir(parents=True)
    data.mkdir()
    (profiles / "profiles.ini").write_text("[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default\nIsRelative=1\nPath=Profiles/paper\nDefault=1\n")
    (profiles / "Profiles/paper/prefs.js").write_text("".join(f"user_pref({json.dumps(name)}, {json.dumps(value)});\n" for name, value in {
        "extensions.zotero.dataDir": str(data), "extensions.zotero.useDataDir": True,
        "extensions.zotero.firstRun2": False, "extensions.zotero.firstRunGuidance": False,
        "extensions.zotero.httpServer.localAPI.enabled": True, "extensions.zotero.automaticScraperUpdates": False,
        # Nothing of the person's: no update of their Zotero, and no change to their Word.
        "app.update.enabled": False, "app.update.auto": False, "app.update.staging.enabled": False, "app.update.service.enabled": False,
        "extensions.zoteroWinWordIntegration.skipInstallation": True, "extensions.zoteroOpenOfficeIntegration.skipInstallation": True}.items()))
    process = subprocess.Popen([program, "-profile", str(profiles / "Profiles/paper"), "-no-remote"], env=environment)
    try:
        until(reached, "Zotero did not start", 60, .5)
        # As CSL, because Zotero's own .bib import leaves the citation keys out. Its CSL import leaves out "van der".
        works = [work | {"citation-key": work["id"]} for work in json.loads(papers.TRUTH.read_text(encoding="utf-8"))]
        for name in (name for work in works for name in work.get("author", []) + work.get("editor", [])):
            if "non-dropping-particle" in name:
                name["family"] = name.pop("non-dropping-particle") + " " + name["family"]
        added = json.loads(ask("/connector/import?session=paper", json.dumps(works).encode(), **{"Content-Type": "text/plain"}))
        assert len(added) == len(TITLES), f"Zotero took in {len(added)} of {len(TITLES)}"
        yield
    finally:
        # What was started is only a launcher. Zotero itself is known by the test's own profile, so the person's is never ended.
        ours = subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='zotero.exe'\" | "
                               "Where-Object { $_.CommandLine -and $_.CommandLine.Contains($env:IBIS_PAPER_PROFILE) } | ForEach-Object { $_.ProcessId }"],
                              env=dict(os.environ, IBIS_PAPER_PROFILE=str(profiles)), capture_output=True, text=True, **QUIET).stdout.split()
        for pid in ours:
            subprocess.run(["taskkill", "/pid", pid, "/t", "/f"], capture_output=True, **QUIET)
        until(lambda: process.poll() is not None, "Zotero did not close", 20)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("app", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--source", choices=("bib", "zotero"), default="bib")
    parser.add_argument("--certificate", type=Path, required=True)
    parser.add_argument("--zotero", default=r"C:\Program Files\Zotero\zotero.exe")
    parser.add_argument("--draft", type=Path, help="go on from the first draft another run kept")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app, cli, out = args.app.resolve(), args.app.resolve().with_name("ibis.exe"), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    check.require_picker_closed()
    if running("WINWORD.EXE"):
        raise check.Refused("Close Word first")
    module = check.load_driver()
    driver = module.Windows()
    with check.TestProfile(prefix="ibis-paper-") as root, registry_kept(DEVELOPER, (ADD_IN,)), \
            registry_kept(OPTIONS, ("ShowFieldValues", "VisiForceField", "AutoSpell", "AutoGrammar")):
        environment = check.profile_environment(Path(root).resolve())
        home = Path(environment["HOME"])
        shutil.copy(papers.BIB, home / "Invented.bib")
        for key, value in (("interface_language", "en-US"), ("output", "apa"), ("paste", "true")):
            subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment, check=True, capture_output=True, timeout=30, **QUIET)
        os.environ["IBIS_PAPER_WORD"] = str(set_up_word(cli, environment, args.certificate))
        with zotero(environment, args.zotero) if args.source == "zotero" else nullcontext():
            if args.source == "zotero":
                check.change_settings(cli, environment, operation="choose-zotero")
            else:
                check.save_fixture(cli, home / "Invented.bib", environment)
            with check.open_picker(app, environment, module, driver) as (process, _):
                run = papers.Run(None)
                try:
                    run.app = WordApp(home, out, driver, process, args.draft)
                    run.app.first_opening()
                    run.app.open()
                    run.whole(args.draft)
                except BaseException as error:
                    print("stopped:", type(error).__name__, error, flush=True)
                    if run.app:
                        run.app.picture("stopped")
                        print("the picker says", run.app.said(), flush=True)
                    raise
                finally:
                    (out / "result.json").write_text(json.dumps(dict(steps=run.steps, held=run.held, lost_clipboard=run.lost, seconds=run.took),
                                                                ensure_ascii=False, indent=1), encoding="utf-8")
                    if run.app:
                        run.app.close()
                        run.app.ask.close()
    run.finish()


if __name__ == "__main__":
    main()
