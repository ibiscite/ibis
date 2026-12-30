#!/usr/bin/env python3
"""The paper test: one invented paper, what each of its citations must say after every step, and how a saved file is read.

The paper is in fixtures/paper/. A system's hands (native/linux/paper-test.py on GNOME) write it in the real apps and
save it after each step. `Paper` follows the same steps, so it knows every citation, page and place there should be.
What they should look like comes from pandoc's own citation engine, which shares no code with Ibis, and is kept in
fixtures/paper/expected.json so a system without pandoc runs the same test.

  python3 scripts/paper.py expected   write expected.json again, after a change to the paper (pandoc 3.14 or later)"""
from collections import namedtuple
import copy
import hashlib
import itertools
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unicodedata
import zipfile
from xml.etree import ElementTree

import tried

ROOT = Path(__file__).resolve().parents[1]
FOLDER = ROOT / "fixtures/paper"
BIB = FOLDER / "paper.bib"
TRUTH = FOLDER / "sources.json"  # The same works as CSL, checked by hand, so no .bib reader is trusted.
KEPT = FOLDER / "expected.json"
HEADINGS = ("References", "Bibliography", "Works Cited")  # What Ibis may write over the list. The style decides.
LABELS = {"p.": "page", "pp.": "page", "ch.": "chapter"}

Ref = namedtuple("Ref", "key label locator")
Found = namedtuple("Found", "refs text")  # One citation in a file: what it cites, and what it shows.


class Cite:
    """One citation of the paper. Equal only to itself, so the same work cited twice stays two citations."""

    def __init__(self, text):
        self.source = text
        self.refs = []
        for part in text.split(";"):
            key, _, rest = part.strip().partition(" ")
            label, _, locator = rest.partition(" ")
            self.refs.append(Ref(key, LABELS[label] if label else "", locator))

    def typed(self, ref, queries):
        """What a person types to find a reference, with its page."""
        part = next(p.strip() for p in self.source.split(";") if p.split()[0] == ref.key)
        return " ".join([queries[ref.key], *part.split(" ")[1:]])


class Paper:
    def __init__(self, data=None):
        self.data = data or json.loads((FOLDER / "paper.json").read_text(encoding="utf-8"))
        self.paragraphs = [self.tokens(text) for text in self.data["paragraphs"]]
        self.absent = set()  # Citations not written yet, or taken out, each with the space before it.
        self.bibliography = False
        self.style = self.data["styles"][0]

    @staticmethod
    def tokens(text):
        return [Cite(part) if odd % 2 else part for odd, part in enumerate(re.split(r"{{(.*?)}}", text))]

    def cites(self, paragraph=None):
        """The citations there are now, in order."""
        return [token for tokens in (self.paragraphs if paragraph is None else [self.paragraphs[paragraph]])
                for token in tokens if isinstance(token, Cite) and token not in self.absent]

    def every(self, paragraph, number):
        """A citation by its place in the finished paper, there or not."""
        return [token for token in self.paragraphs[paragraph] if isinstance(token, Cite)][number]

    def move(self, start, end):
        self.paragraphs.insert(end, self.paragraphs.pop(start))

    def as_it_is(self):
        """A copy that later steps don't change."""
        kept = copy.copy(self)
        kept.paragraphs, kept.absent = [list(tokens) for tokens in self.paragraphs], set(self.absent)
        return kept

    def before(self, cite):
        """The words right before a citation, which are nowhere else in the paper."""
        return next(tokens[tokens.index(cite) - 1].rstrip(" ") for tokens in self.paragraphs if cite in tokens)

    def line(self, paragraph, show):
        """A paragraph's text, with each citation as `show` gives it."""
        out = ""
        for token in self.paragraphs[paragraph]:
            if isinstance(token, str):
                out += token
            else:
                out = out.rstrip(" ") if token in self.absent else out + show(token)
        return out

    @property
    def notes(self):
        return "note" in self.style

    @property
    def heading(self):
        """What Ibis writes over the list in this style, and renames with it."""
        return HEADINGS[2] if self.style.startswith("modern-language-association") else HEADINGS[self.notes]

    def markdown(self):
        def show(cite):
            return "[" + "; ".join("@" + " ".join(filter(None, (
                ref.key + ("," if ref.label else ""), {"page": "p.", "chapter": "chapter"}.get(ref.label, ""), ref.locator)))
                for ref in cite.refs) + "]"
        return "\n\n".join(self.line(number, show) for number in range(len(self.paragraphs))) + "\n"

    def ruled(self, want):
        """The few places where pandoc is not the judge, each with its reason in paper.json."""
        rulings = self.data["rulings"]
        for style, before, after in rulings["says"]:
            if style == self.style:
                want = {part: [text.replace(before, after) for text in texts] for part, texts in want.items()}
        for style, first, second in rulings["order"]:
            places = [next((n for n, text in enumerate(want["bibliography"]) if title in text), None) for title in (first, second)]
            if style == self.style and None not in places and places[0] > places[1]:
                want["bibliography"].insert(places[1], want["bibliography"].pop(places[0]))
        return want

    def expected(self, keep=False):
        """What each citation shows, in order, and the bibliography's entries. None where nothing can tell: that step fails."""
        kept = json.loads(KEPT.read_text(encoding="utf-8")) if KEPT.exists() else {}
        text = self.markdown()
        name = self.style + " " + hashlib.sha256((text + TRUTH.read_text(encoding="utf-8")).encode()).hexdigest()[:16]
        if name in kept:
            return kept[name]
        if not judge():
            return None
        want = self.ruled(pandoc(text, self.style))
        if keep:
            kept[name] = want
            KEPT.write_text(json.dumps(kept, ensure_ascii=False, indent=1, sort_keys=True) + "\n", encoding="utf-8")
        return want


def judge():
    """Whether there is a pandoc new enough: older ones read chapters and report numbers wrong."""
    found = shutil.which("pandoc") and subprocess.run(["pandoc", "--version"], capture_output=True, text=True).stdout
    return bool(found) and tuple(map(int, found.split()[1].split(".")[:2])) >= (3, 14)


def pandoc(text, style):
    done = subprocess.run(["pandoc", "--from=markdown-smart", "--to=json", "--citeproc", f"--bibliography={TRUTH}",
                           f"--csl={style_file(style)}", "--metadata=lang:en-US"],
                          input=text, capture_output=True, text=True, check=True)
    if done.stderr.strip():
        raise ValueError(done.stderr)

    def plain(node):
        if isinstance(node, list):
            return "".join(map(plain, node))
        kind, inside = node.get("t"), node.get("c")
        if kind == "Str":
            return inside
        if kind in ("Space", "SoftBreak"):
            return " "
        if kind == "Quoted":
            left, right = ("“", "”") if inside[0]["t"] == "DoubleQuote" else ("‘", "’")
            return left + plain(inside[1]) + right
        if kind in ("Span", "Link", "Div", "Cite"):
            return plain(inside[1])
        return plain(inside) if isinstance(inside, list) else ""

    cites, entries = [], []

    def walk(node):
        if isinstance(node, list):
            for child in node:
                walk(child)
        elif isinstance(node, dict):
            if node.get("t") == "Cite":
                cites.append(plain(node["c"][1]))
                return
            if node.get("t") == "Div" and node["c"][0][0] == "refs":
                entries.extend(plain(entry["c"][1]) for entry in node["c"][1])
                return
            walk(node.get("c"))

    walk(json.loads(done.stdout)["blocks"])
    return {"citations": cites, "bibliography": entries}


def style_file(style):
    """The style as Ibis bundles it, taken from the same release of the CSL project."""
    folder = ROOT / ".local/paper-styles"
    file = folder / f"{style}.csl"
    if not file.exists():
        import urllib.request
        commit = json.loads((ROOT / "crates/ibis-csl/vendor/csl-bundle.json").read_text())["releases"]["styles"]["commit"]
        folder.mkdir(parents=True, exist_ok=True)
        file.write_bytes(urllib.request.urlopen(
            f"https://raw.githubusercontent.com/citation-style-language/styles/{commit}/{style}.csl", timeout=30).read())
    return file


def titles():
    """Each work's title, as letters only, to its key: a citation carries the title, whatever its source."""
    return {letters(work["title"]): work["id"] for work in json.loads(TRUTH.read_text(encoding="utf-8"))}


def letters(text):
    return "".join(c for c in unicodedata.normalize("NFKD", text).casefold() if c.isalnum())


KNOWN = titles()


def refs_of(code):
    """What a citation's own code says it cites."""
    data = json.JSONDecoder().raw_decode(code, code.index("{"))[0]
    return [Ref(KNOWN.get(letters(re.sub(r"<[^>]+>", "", item["itemData"].get("title", ""))), "?"),
                (item.get("label") or "page") if item.get("locator") else "", item.get("locator", ""))
            for item in data["citationItems"]]


NOTE = "\u2060"  # Stands for a note's number in a paragraph's text.


class Document:
    """A saved document: its paragraphs' text, citations in order, and bibliography. A citation in a note counts where
    its number stands."""

    def __init__(self, file):
        self.paragraphs, self.citations, self.bibliography, self.outside = [], [], [], []
        with zipfile.ZipFile(file) as archive:
            getattr(self, "read_" + Path(file).suffix[1:])(archive)

    def read_odt(self, archive):
        text_ns = "{urn:oasis:names:tc:opendocument:xmlns:text:1.0}"
        body = ElementTree.fromstring(archive.read("content.xml")).find(
            ".//{urn:oasis:names:tc:opendocument:xmlns:office:1.0}text")
        open_marks = {}

        def add(out, text):
            out.append(text or "")
            for held in open_marks.values():
                held.append(text or "")

        def inline(node, out):
            add(out, node.text)
            for child in node:
                tag = child.tag.removeprefix(text_ns)
                name = child.get(text_ns + "name", "")
                if tag == "reference-mark-start" and "CSL_CITATION" in name:
                    open_marks[name] = []
                    self.citations.append((name, open_marks[name]))
                elif tag == "reference-mark-end":
                    open_marks.pop(name, None)
                elif tag == "note":
                    add(out, NOTE)
                    note, before = [], len(self.citations)
                    for paragraph in child.find(text_ns + "note-body"):
                        inline(paragraph, note)
                    self.outside.append((len(self.citations) - before, "".join(note)))
                elif tag == "s":
                    add(out, " " * int(child.get(text_ns + "c", 1)))
                elif tag in ("tab", "line-break"):
                    add(out, "\t" if tag == "tab" else "\n")
                elif tag not in ("soft-page-break", "bookmark", "bookmark-start", "bookmark-end"):
                    inline(child, out)
                add(out, child.tail)

        def block(node, bibliography=False):
            for child in node:
                tag = child.tag.removeprefix(text_ns)
                if tag in ("p", "h"):
                    out = []
                    inline(child, out)
                    (self.bibliography if bibliography else self.paragraphs).append("".join(out))
                elif tag == "section":
                    block(child, child.get(text_ns + "name", "").startswith("ZOTERO_BIBL"))

        block(body)
        self.citations = [Found(refs_of(name), "".join(text)) for name, text in self.citations]

    def read_docx(self, archive):
        w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
        notes = {}
        if "word/footnotes.xml" in archive.namelist():
            notes = {note.get(w + "id"): note for note in ElementTree.fromstring(archive.read("word/footnotes.xml"))}
        fields = []  # The open fields, inmost last: [code, shown text or None before the separator].

        def inline(node, out):
            for child in node.iter():
                tag = child.tag.removeprefix(w)
                if tag == "fldChar":
                    kind = child.get(w + "fldCharType")
                    if kind == "begin":
                        fields.append(["", None])
                    elif kind == "separate":
                        fields[-1][1] = []
                        if "CSL_CITATION" in fields[-1][0]:
                            self.citations.append(tuple(fields[-1]))
                    elif fields:
                        fields.pop()
                elif tag == "instrText" and fields:
                    fields[-1][0] += child.text or ""
                elif tag == "footnoteReference":
                    out.append(NOTE)
                    note, before, held = [], len(self.citations), fields[:]
                    fields.clear()
                    inline(notes[child.get(w + "id")], note)
                    fields.extend(held)
                    self.outside.append((len(self.citations) - before, "".join(note).strip()))
                elif tag in ("t", "tab", "noBreakHyphen"):
                    text = {"t": child.text or "", "tab": "\t", "noBreakHyphen": "\u2011"}[tag]
                    out.append(text)
                    for field in fields:
                        if field[1] is not None:
                            field[1].append(text)

        for paragraph in ElementTree.fromstring(archive.read("word/document.xml")).iter(w + "p"):
            out = []
            within = any("CSL_BIBLIOGRAPHY" in code for code, _ in fields)
            inline(paragraph, out)
            starts = any("CSL_BIBLIOGRAPHY" in (code.text or "") for code in paragraph.iter(w + "instrText"))
            if "".join(out) or not (within or starts):
                (self.bibliography if within or starts else self.paragraphs).append("".join(out))
        self.citations = [Found(refs_of(code), "".join(text)) for code, text in self.citations]


LATEX = re.compile(r"\\(?:auto|paren|text|foot)?cites?((?:(?:\[[^][]*\])*\{[^{}]*\})+)")


class Manuscript:
    """A .tex file: the paragraphs between \\maketitle and the bibliography, and the citation commands in them."""

    def __init__(self, file, keys=None):
        source = Path(file).read_text(encoding="utf-8")
        body = source.split("\\maketitle", 1)[1].split("\\printbibliography", 1)[0]
        self.paragraphs = [line for line in body.split("\n") if line.strip()]
        self.citations, self.keys = [], keys or {}
        self.text = []
        for line in self.paragraphs:
            # Several \\cite with only a comma between them are one citation, each work with its own page.
            joined = re.sub(r"(\\cite(?:\[[^][]*\])?\{[^{}]*\}), (?=\\cite)", "\\1\0", line)
            self.text.append(re.sub(rf"(?:{UNGROUPED}\0?)+", self.take, joined))

    def take(self, run):
        refs = []
        for groups in LATEX.findall(run[0]):
            for notes, keys in re.findall(r"((?:\[[^][]*\])*)\{([^{}]*)\}", groups):
                post = re.findall(r"\[([^][]*)\]", notes)[-1:]
                label, locator = self.page(post[0]) if post and post[0] else ("", "")
                keys = [self.keys.get(key.strip(), key.strip()) for key in keys.split(",")]
                refs += [Ref(key, "", "") for key in keys[:-1]] + [Ref(keys[-1], label, locator)]
        self.citations.append(Found(refs, run[0].replace("\0", ", ")))
        return NOTE

    @staticmethod
    def page(note):
        word, _, value = note.replace("~", " ").replace("--", "-").rpartition(" ")
        return {"": "page", "p.": "page", "pp.": "page", "ch.": "chapter", "chap.": "chapter"}.get(word, word), value


UNGROUPED = LATEX.pattern.replace("cites?((?:", "cites?(?:(?:")
ONE = rf"{UNGROUPED}(?:, {UNGROUPED})*"  # A whole citation, as it stands in the file.


def compare_latex(paper, manuscript):
    """As `compare`, for keys: each command names the right works and pages in the right sentence."""
    faults, right, cites = [], 0, paper.cites()
    if len(manuscript.citations) != len(cites):
        faults.append(f"{len(manuscript.citations)} citations, not {len(cites)}")
    for number, (found, cite) in enumerate(zip(manuscript.citations, cites), 1):
        if found.refs == cite.refs:
            right += 1
        else:
            faults.append(f"citation {number}: {found.text} cites {shown(found.refs)}, not {shown(cite.refs)}")
    faults += differ("paragraph", manuscript.text, [paper.line(number, lambda _: NOTE) for number in range(len(paper.paragraphs))])
    return right, faults


def printed(file, bib, keys=None):
    """What LaTeX makes of a manuscript: the text of its PDF, one paragraph, note or entry to a line."""
    with tempfile.TemporaryDirectory(prefix="ibis-paper-tex-") as folder:
        folder = Path(folder)
        source = Path(file).read_text(encoding="utf-8")
        for theirs, ours in (keys or {}).items():
            source = re.sub(rf"(?<=[{{,]){re.escape(theirs)}(?=[}},])", ours, source)
        # A page so wide that nothing breaks, so the text can be read back.
        source = source.replace("\\begin{document}", "\\usepackage[paperwidth=250cm,paperheight=90cm,margin=3cm]{geometry}\n"
                                "\\usepackage[none]{hyphenat}\\pagestyle{empty}\\makeatletter\\def\\@makefnmark{\\hbox{«\\@thefnmark»}}\\makeatother"
                                "\\begin{document}", 1).replace("\\printbibliography", "\\clearpage\\printbibliography")
        (folder / "paper.tex").write_text(source, encoding="utf-8")
        shutil.copy(bib, folder / re.search(r"\\addbibresource\{(.*?)\}", source)[1])
        done = subprocess.run(["latexmk", "-norc", "-lualatex", "-interaction=nonstopmode", "-halt-on-error", "paper.tex"], cwd=folder,
                              capture_output=True, text=True, errors="replace", timeout=120)
        log = "".join(kept.read_text(errors="replace") for name in ("paper.log", "paper.blg") if (kept := folder / name).exists())
        faults = re.findall(r"(?:LaTeX|Package biblatex) Warning: .*(?:undefined|not found).*|^! .*|WARN .*|ERROR .*", log, re.M)
        if done.returncode or faults:
            return [], ["LaTeX: " + fault for fault in faults or [done.stdout[-300:]]]
        text = subprocess.run(["pdftotext", "-raw", "paper.pdf", "-"], cwd=folder, capture_output=True, text=True, check=True).stdout
        text = re.sub(r"([.,])(«\d+»)", r"\2\1", unicodedata.normalize("NFC", text).replace("\f", "\n"))
        return text.splitlines(), []


def compare_printed(paper, lines):
    """Whether each citation in the PDF leads to the right work and page, and the bibliography has each work once."""
    works = {work["id"]: work for work in json.loads(TRUTH.read_text(encoding="utf-8"))}
    name = lambda key: next(iter(works[key].get("author", works[key].get("editor", [{"family": works[key]["title"]}])))).get("family") \
        or works[key]["author"][0]["literal"]
    start = next(number for number, line in enumerate(lines) if line.strip() == "References")
    notes = {int(found[1]): found[2] for line in lines if (found := re.match(r"«(\d+)»\s*(.+)", line))}
    entries = [line for line in lines[start + 1:] if any(letters(work["title"]) in letters(line) for work in works.values())]
    faults, cited, marks = [], {ref.key for cite in paper.cites() for ref in cite.refs}, {}
    for key in works:
        own = [entry for entry in entries if letters(works[key]["title"]) in letters(entry) and (letters(name(key)) in letters(entry) or entry.startswith("—"))]
        if len(own) != (key in cited):
            faults.append(f"bibliography: {key} is there {len(own)} times")
        elif own:
            year = str(works[key]["issued"]["date-parts"][0][0])
            marks[key] = (re.match(r"\[(\d+)\]", own[0]) or re.search(rf"\(({year}[a-z]?)\)", own[0]) or [None, None])[1]
    number, right = 0, 0
    for at, tokens in enumerate(paper.paragraphs):
        pattern = "".join(re.escape(token) if isinstance(token, str) else "(.+?)" for token in tokens if token not in paper.absent)
        pattern = re.sub(r"\\ (?=\(\.\+\?\))", " ?", re.sub(r"(\\ )+(?=\\\.|,)", "", pattern))
        line = next((found for text in lines[:start] if (found := re.fullmatch(pattern, text))), None)
        if not line:
            faults.append(f"paragraph {at + 1} is not in the PDF as written")
            continue
        for cite, text in zip([token for token in tokens if isinstance(token, Cite) and token not in paper.absent], line.groups()):
            number += 1
            text = notes.get(int(text[1:-1]), "") if re.fullmatch(r"«\d+»", text) else text
            place, wrong, before = 0, [], None
            for ref in cite.refs:
                locator = ref.locator.replace("-", "–")
                want = [marks.get(ref.key)] if text.startswith("[") else [None if name(ref.key) == before else name(ref.key), marks.get(ref.key)] \
                    if text.startswith("(") else [name(ref.key) if "author" in works[ref.key] or "editor" in works[ref.key] else None, works[ref.key]["title"].split(":")[0]]
                for part in filter(None, [*want, locator]):
                    found = re.compile(rf"(?<!\w){re.escape(part)}(?!\w)", re.I).search(text, place)
                    if not found:
                        wrong.append(part)
                    else:
                        place = found.end()
                before = name(ref.key)
            right += not wrong
            if wrong:
                faults.append(f"citation {number} in the PDF, {text!r}, lacks {', '.join(wrong)} for {cite.source}")
    return right, faults


def shown(refs):
    return "; ".join(" ".join(filter(None, ref)) for ref in refs) or "nothing"


def compare(paper, document, heading=None):
    """(how many citations are right, every fault). A citation is right when it cites the same works and pages at its
    place, and shows what it should."""
    want = paper.expected()
    if not want:
        return 0, ["nothing says what this step should look like: run `python3 scripts/paper.py expected`, or install pandoc 3.14"]
    faults, right, cites = [], 0, paper.cites()
    if len(document.citations) != len(cites):
        faults.append(f"{len(document.citations)} live citations, not {len(cites)}")
    for number, cite in enumerate(cites):
        found = document.citations[number] if number < len(document.citations) else Found([], "")
        wrong = []
        # A style may put the works of one citation in its own order, so only what is cited counts here.
        if sorted(found.refs) != sorted(cite.refs):
            wrong.append(f"cites {shown(found.refs)}, not {shown(cite.refs)}")
        if found.text != want["citations"][number]:
            wrong.append(f"shows {found.text!r}, not {want['citations'][number]!r}")
        faults += [f"citation {number + 1}: {fault}" for fault in wrong]
        right += not wrong
    # The words around them: nothing lost, doubled or left behind, and each citation in its own sentence.
    texts = iter([NOTE] * len(cites) if paper.notes else want["citations"])
    body = [paper.line(number, lambda _: next(texts)) for number in range(len(paper.paragraphs))]
    if paper.notes:  # A note's number stands where the citation did, without the space.
        body = [line.replace(f" {NOTE}", NOTE) for line in body]
    if paper.bibliography:
        body.append(heading or paper.heading)
        faults += differ("bibliography", document.bibliography, want["bibliography"])
    elif document.bibliography:
        faults.append("a bibliography nobody asked for")
    faults += differ("paragraph", [text for text in document.paragraphs if text.strip()], body)
    if paper.notes:
        faults += [f"note {number + 1} holds {count} citations and says {text!r}"
                   for number, (count, text) in enumerate(document.outside) if count != 1]
    return right, faults


def differ(what, found, want):
    for number, pair in enumerate(itertools.zip_longest(found, want), 1):
        if pair[0] is None or pair[1] is None or pair[0].replace("\t", " ") != pair[1]:
            yield f"{what} {number}: {pair[0]!r}, not {pair[1]!r}"


class Run:
    """Writes the paper the same way on every system, and compares it after every step.

    `app` is the hands of one app: open and typed in like a person does. self.app.write(text), new_paragraph(), start() and
    end() put the cursor where the first words go and behind the last paragraph, after(words) right behind words that
    are there once. pick(cite, queries, early) finds each work with its page and presses Return, count() is how many
    citations there are, settled() waits for the app. makes_notes says whether a note style makes real notes there. undo(), move(start, end) cuts and pastes a paragraph,
    leave_note() goes back to the text behind a new note, delete(number, notes) takes a citation with the space before it, bibliography(), refresh() and restyle(style) are the
    commands of Ibis, lost_clipboard() says whether the person's own copy is gone, reopen() saves, closes and opens. compare(paper) reads what a saved file holds, picture(name)
    shows the screen and said() what the picker says."""

    def __init__(self, app):
        self.app, self.paper, self.steps, self.held = app, Paper(), [], []
        self.lost = []  # Citations after which the clipboard held something else than before.
        self.took = []  # Seconds from the shortcut to a citation at rest.

    def check(self, step):
        self.note(step, *self.app.compare(self.paper), self.paper)

    def cite(self, cite, early=False):
        """One citation at the cursor. It must arrive by itself, once."""
        before, started = self.app.count(), time.monotonic()
        self.app.pick(cite, self.paper.data["queries"], early)
        while self.app.count() <= before:
            if time.monotonic() - started > 25:
                self.held.append(dict(cite=cite.source, early=early, said=self.app.said()))
                self.app.picture(f"held-{len(self.held)}")
                assert len(self.held) < 4, "too many citations were held back to go on"
                print("    held back:", cite.source, self.app.said(), flush=True)
                return
            time.sleep(.05)
        self.app.settled()
        if self.paper.notes:
            self.app.leave_note()
        self.paper.absent.discard(cite)
        if len(self.took) % 5 == 0 and self.app.lost_clipboard():
            self.lost.append(cite.source)
            print("    the clipboard was not given back after", cite.source, flush=True)
        self.took.append(round(time.monotonic() - started, 1))

    def writing(self):
        """The first draft, from top to bottom, a few citations left for later."""
        data, paper = self.paper.data, self.paper
        late = [paper.every(*place) for place in data["late"]]
        early = [paper.every(*place) for place in data["early"]]
        undone = [paper.every(*place) for place in data["undo_after"]]
        paper.absent.update(paper.cites())
        self.app.start()
        for number, tokens in enumerate(paper.paragraphs):
            if number:
                self.app.new_paragraph()
            pending = ""
            for token in tokens:
                if isinstance(token, str):
                    pending += token
                elif token in late:
                    pending = pending.rstrip(" ")
                else:
                    self.app.write(pending)
                    pending = ""
                    self.cite(token, token in early)
                    if token in undone:
                        count = self.app.count()
                        self.app.undo()
                        time.sleep(.5)
                        assert self.app.count() < count, "Undo left the citation"
                        self.cite(token)
            self.app.write(pending)
        self.check("first draft")
        for cite in late:
            self.app.after(paper.before(cite))
            self.app.write(" ")
            self.cite(cite)
        self.check("citations put in between")


    def append(self, text):
        """One more paragraph, behind the last."""
        self.app.end()
        self.app.new_paragraph()
        tokens = self.paper.tokens(text)
        self.paper.paragraphs.append(tokens)
        self.paper.absent.update(token for token in tokens if isinstance(token, Cite))
        for token in tokens:
            if isinstance(token, str):
                self.app.write(token.rstrip(" ") if self.close_notes and token is not tokens[-1] else token)
            else:
                self.cite(token)

    @property
    def close_notes(self):
        """Whether a person types no space before a citation, because it becomes a note's number."""
        return self.paper.notes and self.app.makes_notes

    def back(self, cite):
        """Cites again what was deleted, at the same place."""
        self.app.after(self.paper.before(cite))
        if not self.close_notes:
            self.app.write(" ")
        self.cite(cite)

    def restyle(self, style):
        self.app.restyle(style)
        self.paper.style = style
        self.check(f"style changed to {style}")
        self.app.keep(style)

    def revised(self, step):
        self.app.refresh()
        self.check(step)

    def move(self, number):
        start, end = self.paper.data["moves"][number]
        self.app.move(start, end)
        self.paper.move(start, end)
        self.revised(f"paragraph {start + 1} moved to {end + 1}")

    def delete(self, cite):
        self.app.delete(self.paper.cites().index(cite), self.paper.notes)
        self.paper.absent.add(cite)

    def delete_and_undo(self, cite):
        self.delete(cite)
        self.app.undo()
        self.paper.absent.discard(cite)
        self.revised("a citation deleted, then undone")

    def revising(self):
        """What happens to a paper after its first draft."""
        app, paper = self.app, self.paper
        deleted = [paper.every(*place) for place in paper.data["deletes"]]
        author_date, numbered, notes = paper.data["styles"]
        app.bibliography()
        paper.bibliography = True
        self.check("bibliography added")
        self.move(0)
        self.delete_and_undo(deleted[0])
        self.delete(deleted[0])
        self.delete(deleted[1])
        self.revised("two citations deleted")
        self.restyle(numbered)
        self.move(1)
        self.delete_and_undo(deleted[2])
        self.restyle(notes)
        self.delete_and_undo(deleted[2])
        self.delete(deleted[2])
        self.revised("a third citation deleted")
        app.reopen()
        self.check("saved, closed and reopened")
        self.append(paper.data["added"])
        self.back(deleted[0])
        self.check("four more citations")
        self.restyle(author_date)
        app.undo()
        paper.style = notes
        self.check("the change of style undone")
        self.restyle(numbered)
        self.back(deleted[1])
        self.back(deleted[2])
        self.check("all 30 citations")
        self.restyle(author_date)
        app.reopen()
        self.check("finished, saved, closed and reopened")

    def note(self, step, right, faults, paper):
        """Takes down how a step came out."""
        total = len(paper.cites())
        self.steps.append(dict(step=step, style=paper.style, right=right, of=total, faults=faults))
        print(f"{step}: {right} of {total} right", *faults[:5], *[f"and {len(faults) - 5} more"] * (len(faults) > 5), sep="\n    ", flush=True)

    def whole(self, written=False):
        """`written` goes on from a saved first draft."""
        if not written:
            self.writing()
            self.app.keep("draft")
        self.revising()

    def finish(self):
        """Once all is closed: anything wrong fails the test, and a whole paper with nothing wrong counts as a try in the real app."""
        wrong = [step["step"] for step in self.steps if step["faults"]]
        wrong += [f"held back: {held['cite']}" for held in self.held] + [f"clipboard not given back: {cite}" for cite in self.lost]
        if wrong:
            raise SystemExit("\n    ".join(["The paper test failed:", *wrong]))
        if self.steps[0]["step"] == "first draft":
            tried.passed(self.app.tried)


class Dry:
    """No app at all: keeps what every step should look like, for the systems without pandoc."""

    makes_notes = True

    def __init__(self):
        self.citations = 0

    def count(self):
        return self.citations

    def pick(self, *_):
        self.citations += 1

    def undo(self):
        self.citations -= 1

    def compare(self, paper):
        paper.expected(keep=True)
        return len(paper.cites()), []

    def lost_clipboard(self):
        return False

    def __getattr__(self, _):
        return lambda *_: None


if __name__ == "__main__":
    if sys.argv[1:] != ["expected"]:
        raise SystemExit(__doc__)
    KEPT.unlink(missing_ok=True)
    Run(Dry()).whole()
