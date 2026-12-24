"""Shared evidence and private child environments for real desktop journeys."""
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from time import monotonic, sleep

ROOT = Path(__file__).resolve().parents[1]
LIBRARY = ("library-switch", "library-add", "library-edit", "library-typed", "library-import", "reader-text", "library-collection", "library-trash",
           "library-found", "library-many", "library-large", "matches", "library-left", "library-undo", "picker-typed",
           "picker-drop")
STEPS = ("welcome", "shortcut", "search", "cite", "undo", "home", *LIBRARY, "settings", "quit")
# The rows of the testers' table that steps are about. A step proves only part of its row, unless the row is in WHOLE.
ROWS = {"welcome": "G1", "shortcut": "B1", "search": "B1", "cite": "B1", "undo": "B8", "library-switch": "G1", "library-add": "E1",
        "library-edit": "E1", "library-typed": "E1", "library-found": "E1", "library-import": "E2", "library-collection": "E4",
        "library-trash": "E5", "library-many": "E5", "library-large": "E1", "matches": "B1", "library-left": "E6",
        "library-undo": "E6", "picker-typed": "B1", "picker-drop": "E6", "settings": "G2"}
WHOLE = {"E2", "E4", "E5"}

# The words every app reads, so wording changes cannot strand a check.
_FTL = (ROOT / "locales/en-US.ftl").read_text(encoding="utf-8")
# Terms such as `-commands-name` are spelled out where messages use them.
_TERMS = dict(re.findall(r"^(-[a-z][a-z0-9-]*) = (.+)$", _FTL, re.M))
_CATALOGUE = {
    key: re.sub(r"\{ (-[a-z0-9-]+) \}", lambda match: _TERMS[match[1]], value)
    for key, value in re.findall(r"^([a-z][a-z0-9-]*) = (.+)$", _FTL, re.M)
}


def say(message, **args):
    return re.sub(r"\{ \$(\w+) \}", lambda match: args[match[1]], _CATALOGUE[message])


def say_one(message):
    """What a message with a count says for one."""
    return re.search(rf"^{message} = .+\n *\[one\] (.+)$", _FTL, re.M)[1]


class Unavailable(Exception):
    """An occupied or inaccessible desktop."""


def profile_environment(root, *, shots=False):
    root = Path(root)
    if not root.is_absolute() or not root.is_dir() or root.resolve() != root or any(root.iterdir()):
        raise ValueError("Expected an empty, absolute, unlinked test directory")
    env = {k: v for k, v in os.environ.items() if not k.startswith("IBIS_")}
    env.update(IBIS_TEST_ROOT=str(root), IBIS_TEST_PROFILE="shots" if shots else "1")
    for directory, names in (
        ("home", "HOME USERPROFILE"), ("config", "IBIS_CONFIG_DIR APPDATA XDG_CONFIG_HOME"),
        ("data", "XDG_DATA_HOME"), ("cache", "XDG_CACHE_HOME LOCALAPPDATA"),
        ("run", "XDG_RUNTIME_DIR"), ("tmp", "TMPDIR TMP TEMP"),
    ):
        path = root / directory
        path.mkdir(mode=0o700)
        env.update(dict.fromkeys(names.split(), str(path)))
    if os.name == "nt":
        env.update(HOMEDRIVE=root.drive, HOMEPATH=env["HOME"][len(root.drive):])
    return env


class TestProfile(tempfile.TemporaryDirectory):
    def cleanup(self):
        # Windows may still be releasing the detached engine's file handles.
        deadline = monotonic() + 5
        while True:
            try:
                return super().cleanup()
            except PermissionError as error:
                if getattr(error, "winerror", None) != 32 or monotonic() >= deadline:
                    raise
                sleep(.1)


@contextmanager
def profile(*, shots=False):
    with TestProfile(prefix="ib-") as directory:
        yield profile_environment(Path(directory).resolve(), shots=shots)


@contextmanager
def desktop_lock():
    if os.name == "nt":
        import ctypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.CreateMutexW.restype = ctypes.c_void_p
        handle = kernel.CreateMutexW(None, False, r"Local\IbisDesktopCheck")
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            if ctypes.get_last_error() == 183:  # ERROR_ALREADY_EXISTS
                raise Unavailable()
            yield
        finally:
            kernel.CloseHandle(ctypes.c_void_p(handle))
    else:
        import fcntl
        with (Path(tempfile.gettempdir()) / f"ibis-try-{os.getuid()}.lock").open("a") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                raise Unavailable() from None
            yield


def revision():
    return subprocess.check_output(["git", "describe", "--always", "--dirty", "--exclude=*"], cwd=ROOT, text=True).strip()


def tried(row, result, *note, folder=ROOT / ".local" / "try"):
    """Record a check done by hand in the real app, such as citing in Word. The newest answer stands."""
    if result == "fail" and not note:
        raise SystemExit("Say what went wrong: scripts/dev.sh try ROW fail NOTE")
    system = {"darwin": "mac", "win32": "windows"}.get(sys.platform, "linux")
    file = folder / f"{system}-by-hand.json"
    rows = json.loads(file.read_text(encoding="utf-8")) if file.exists() else {}
    rows[row] = dict(result=result, revision=revision(), date=datetime.now(timezone.utc).isoformat())
    if note:
        rows[row]["reason"] = " ".join(note)
    folder.mkdir(parents=True, exist_ok=True)
    file.write_text(json.dumps(rows, indent=2), encoding="utf-8")
    print(f"{system} {row}: {result} {rows[row]['revision']}")


def passed(report):
    return (report.get("result") == "pass" and
            [(s.get("id"), s.get("result")) for s in report.get("steps", [])] ==
            [(name, "pass") for name in STEPS])


def library(app, step):
    """What a tester does in the Library, the same on every system.

    `app` is that system's hands. Each verb waits, uses the real control and fails if it cannot:
    menu(button, *entries), filter(shown, *entries) and act(*entries), a command on the chosen reference;
    press(button), typing(field), type(text), fill(field, text, nth) and save(button), or Return, until the form closes;
    pick(file), reviewed(title) and noted(message) in the review; search(words), sort(by), keep_search(name);
    row(title, *details), gone(title), order(*titles), choose(*titles), select_all(), counted(number) chosen,
    edit(title), back() to the list;
    merge(keep, other), restore(), undo(button), said(message), found(words, title) in the picker, and picture(path) of its own window;
    then in the picker: picker() opens it with an empty Search, typed(text), press_down() and press_return(), listed(*titles)
    says which of them are shown, in order, chosen(citation) waits for that row's preview, told(message) for a message, rub_out() takes back a letter, and cited(seconds) is what Return
    delivered in that time, if anything. command(words) runs one of its commands, choose_library(file) answers the dialog,
    offered(*names) says whether one of these buttons is on screen, take(name) presses it, to_library() goes
    back through the picker, and library_again() turns to the Library window that is still open.
    leave_library() closes that window where the picker would otherwise cite into it. engine_held() keeps every answer back,
    and library_file() is where Ibis keeps its own library.
    tool(name) runs a command on the library's own file, from the Library.
    drop(file) drags a file onto the picker, which a system without a way to drag from this check leaves out, and dismiss()
    is Escape until the picker is gone.
    page_text(title) opens a paper's PDF and its Page Text, can_highlight() says whether Save Highlight can be pressed (None
    while it is not there), select_text() selects the text, and leave_reader() closes both.
    """
    title, edited, collection = "Invented lamp survey", "Invented lantern census", "Invented shelf"
    tide, cafe, saved = "Invented tide tables", "Invented café ledger", "Invented harbour search"
    add, collections, searches = say("verify-add"), say("home-local-collections"), say("home-local-saved-searches")
    everything, trash, any_filter = say("home-local-all"), say("home-local-trash"), say("home-local-filter")
    titles, family, given = say("home-local-title"), say("record-family"), say("record-given")

    def changed(action, count=1):
        app.said(f"{say(action)} · {say('home-local-changed', count=str(count))}")

    def switch_to(file):
        app.picker()
        app.command(say("picker-choose-library-menu"))
        app.take(say("choice-library-file"))
        app.choose_library(file)

    with step("library-switch", alone=True) as look:
        # Nothing is saved in Ibis yet, so another file without references leaves the picker empty.
        shelf = app.folder / "Invented empty shelf.bib"
        shelf.write_text("", encoding="utf-8")
        undo_switch = say("picker-undo")
        opens = say("picker-native-open-library"), say("picker-open-named-source", name=shelf.stem)
        switch_to(shelf)
        until(lambda: app.offered(*opens), "Open Library in the empty picker")
        look(app.picture)
        until(lambda: app.offered(undo_switch), "Undo in the picker after switching the library")
        app.take(undo_switch)
        until(lambda: not app.offered(*opens), "the library from before")
    with step("library-add") as look:
        app.to_library()
        app.menu(add, say("home-add-reference"))
        app.typing(titles)  # Nothing is clicked first: the keyboard must already be there.
        app.type(title)
        app.press(say("record-add-person"))
        app.fill(family, "Vale")
        app.fill(given, "Avery")
        app.fill(say("record-date"), "2031")
        app.save(say("picker-online-confirm-save"))
        app.row(title, "Vale", "2031")
        look(app.picture)
    with step("library-edit") as look:
        app.edit(title)
        app.typing(titles)
        app.fill(titles, edited)
        app.press(say("record-add-person"))
        app.fill(family, "Hart", 1)
        app.fill(given, "Mina", 1)
        app.save(say("record-save"))
        app.back()
        app.row(edited, "Vale", "Hart", "2031")
        app.gone(title)
        look(app.picture)
    with step("library-typed", alone=True) as look:
        # Another program has Ibis's library, so the first read fails. The same words then work without typing them again.
        app.menu(add, say("home-paste-to-add"))
        app.fill(say("home-reference-input"), "@book{quay, title = {Invented quay logbook}, year = {2033}}")
        other = sqlite3.connect(app.library_file(), isolation_level=None)
        try:
            other.execute("BEGIN EXCLUSIVE")
            app.press(say("intake-review"))
            sleep(8)  # Ibis waits five seconds for the other program.
        finally:
            other.close()
        look(app.picture)
        app.press(say("intake-review"))
        app.reviewed("Invented quay logbook")
        app.save(say("home-local-save"))
        app.row("Invented quay logbook", "2033")
    with step("library-import") as look:
        # A real file has accents written two ways, a key used twice and an entry somebody broke.
        file = app.folder / "Invented import.bib"
        file.write_text(f"@article{{tide, title = {{{tide}}}, author = {{Okoro, Sam}}, year = {{2030}}, keywords = {{harbour}}, "
                        "file = {tide.pdf}}\n"
                        "@book{cafe, title = {Invented caf{\\'e} ledger}, author = {Ångström, Zo{\\\"e}}, year = {2029}, keywords = {harbour}}\n"
                        "@book{twice, title = {Invented first twin}, year = {2028}}\n"
                        "@book{twice, title = {Invented second twin}, year = {2027}}\n"
                        "@book{broken, title = {Invented gap, year = {2026}\n", encoding="utf-8")
        shutil.copy(ROOT / "fixtures" / "native-macos" / "tidal-notebook.pdf", app.folder / "tide.pdf")
        before = file.read_bytes()
        app.to_library()
        app.menu(add, say("home-local-import"))
        app.pick(file)
        app.reviewed(tide)
        app.reviewed(cafe)
        for twin in ("Invented first twin", "Invented second twin"):
            app.reviewed(twin)
        app.noted(" · ".join((say("intake-new"), say("intake-key"), file.name)))
        app.noted(say("intake-unreadable"))
        app.save(say("home-local-save"))
        app.row(tide, "Okoro", "2030")
        app.row(cafe, "Ångström", "2029")
        app.row("Invented first twin", "2028")
        app.row("Invented second twin", "2027")
        app.gone("Invented gap")
        assert file.read_bytes() == before, "The import changed the person's file"
        look(app.picture)
    with step("reader-text", alone=True) as look:
        app.page_text(tide)
        until(lambda: app.can_highlight() is not None, "Save Highlight in Page Text")
        look(app.picture)
        assert app.can_highlight() is False, "Save Highlight could be pressed with nothing selected"
        app.select_text()
        until(app.can_highlight, "Save Highlight once text is selected")
        app.leave_reader()
    with step("library-collection") as look:
        app.menu(add, say("home-local-new-collection"))
        app.fill(say("home-local-name"), collection)
        app.save()
        changed("home-local-new-collection")
        app.choose(edited)
        app.act(say("home-local-add-to-collection"), collection)
        changed("home-local-add-to-collection")
        app.filter(any_filter, collections, collection)
        app.gone(tide)
        app.row(edited)
        app.filter(collection, collections, everything)
        app.sort(titles)
        app.order(cafe, edited, tide)
        app.sort(say("home-local-author"))
        app.order(cafe, tide, edited)
        app.search("#harbour has:pdf")
        app.gone(cafe)
        app.gone(edited)
        app.keep_search(saved)
        app.search("")
        app.row(edited)
        app.filter(any_filter, searches, saved)
        app.gone(edited)
        app.row(tide)
        look(app.picture)
        app.filter(saved, searches, everything)
        app.row(edited)
    def undo(change):
        return say("home-local-undo", action=say(change))

    with step("library-trash") as look:
        app.choose(edited, cafe)
        app.merge(edited, cafe)
        app.gone(cafe)
        app.undo(undo("local-merge"))
        app.row(cafe)
        app.row(edited)
        app.choose(edited)
        app.act(say("home-local-move-to-trash"))
        app.gone(edited)
        app.undo(undo("home-local-move-to-trash"))
        app.row(edited)
        app.choose(edited, tide)
        app.act(say("home-local-move-to-trash"))
        app.gone(edited)
        app.filter(any_filter, trash)
        app.gone(cafe)
        app.choose(edited)
        app.restore()
        app.gone(edited)
        app.undo(undo("home-local-restore"))
        app.row(edited)
        app.choose(edited)
        app.restore()
        app.gone(edited)
        look(app.picture)
        app.filter(trash, trash)
        app.row(edited)
    with step("library-found") as look:
        file = app.folder / "Invented matches.bib"
        file.write_text("@book{atlas, title = {Quartzite atlas}, author = {Taylor, Avery}, year = {2026}, keywords = {mineral}}\n"
                        "@book{census, title = {A quartz census}, author = {Vale, Mira}, year = {2020}, keywords = {mineral}}\n"
                        "@book{east, title = {Basalt notes, east}, author = {Okoro, Sam}, year = {2021}}\n"
                        "@book{west, title = {Basalt notes, west}, author = {Fen, Oriel}, year = {2021}}\n", encoding="utf-8")
        app.menu(add, say("home-local-import"))
        app.pick(file)
        app.reviewed("A quartz census")
        app.save(say("home-local-save"))
        app.row("A quartz census", "Vale", "2020")
        app.found("lantern census", edited)
        look(app.picture)
    with step("library-many", alone=True) as look:
        # The list first draws 300 references. Select All takes the ones below them too, so a click must let go of those.
        parcels = [f"Invented parcel {n}" for n in range(1000, 1320)]
        app.to_library()
        file = app.folder / "Invented parcels.bib"
        file.write_text("".join(f"@book{{p{n}, title = {{{title}}}, year = {{2025}}}}\n" for n, title in enumerate(parcels)),
                        encoding="utf-8")
        app.menu(add, say("home-local-import"))
        app.pick(file)
        app.reviewed(parcels[0])
        app.save(say("home-local-save"))
        app.said(say("intake-saved", count=str(len(parcels))))
        app.sort(titles)
        app.search("parcel")
        app.gone(edited)
        app.order(*parcels[:3])
        app.select_all()
        app.counted(len(parcels))
        app.choose(parcels[1])
        app.counted(1)
        app.act(say("home-local-move-to-trash"))
        changed("home-local-move-to-trash")
        app.gone(parcels[1])
        app.row(parcels[0])
        look(app.picture)
        # A click while Select All still loads is the newer wish.
        with app.engine_held():
            app.select_all()
            app.choose(parcels[2])
        sleep(3)  # The answer that was held arrives, and must change nothing.
        app.counted(1)
        app.act(say("home-local-move-to-trash"))
        changed("home-local-move-to-trash")
        app.gone(parcels[2])
        app.row(parcels[0])
        app.select_all()
        app.counted(len(parcels) - 2)
        app.act(say("home-local-move-to-trash"))
        changed("home-local-move-to-trash", len(parcels) - 2)
        app.search("")
        app.row("A quartz census")
    with step("library-large", alone=True) as look:
        # A whole library in one file. The review offers all of it, and all of it is saved.
        ledgers = [f"Invented ledger {n}" for n in range(1000, 3600)]
        file = app.folder / "Invented ledgers.bib"
        file.write_text("".join(f"@book{{l{n}, title = {{{title}}}, year = {{2024}}}}\n" for n, title in enumerate(ledgers)),
                        encoding="utf-8")
        app.to_library()
        app.menu(add, say("home-local-import"))
        app.pick(file)
        app.reviewed(ledgers[0])
        look(app.picture)
        app.save(say("home-local-save"))
        app.said(say("intake-saved", count=str(len(ledgers))))
        app.search(ledgers[-1])
        app.row(ledgers[-1])
        app.search("")
    app.leave_library()
    with step("matches", alone=True) as look:
        matches(app, look)
    with step("library-left", alone=True) as look:
        left_library(app, look, switch_to)
    with step("library-undo", alone=True) as look:
        refused_undo(app, look, switch_to)
    with step("picker-typed", alone=True) as look:
        # What is typed before the chosen library has opened is a search in that library.
        shelf = app.folder / "Invented slow shelf.bib"
        shelf.write_text("@book{slow, title = {Invented pebble ledger}, year = {2025}}\n", encoding="utf-8")
        for words in ("pebble", "ledger"):  # The second time there is a search from before, which must go.
            app.picker()
            app.command(say("picker-choose-library-menu"))
            app.take(say("choice-library-file"))
            with app.engine_held():
                app.choose_library(shelf)
                app.typed(words)
            until(lambda: app.listed("Invented pebble ledger"), f"{words}, typed while the library opened")
        look(app.picture)
    if hasattr(app, "drop"):
        with step("picker-drop", alone=True) as look:
            dropped(app, look, switch_to)


def until(condition, description=None, seconds=15):
    """What `condition` gives once it holds. Without a description, running out of time gives nothing."""
    deadline = monotonic() + seconds
    while not (value := condition()):
        if monotonic() >= deadline:
            if description:
                raise AssertionError(f"Timed out waiting for {description}")
            return None
        sleep(.1)
    return value


def matches(app, look):
    """Return cites the row that is on screen, however fast a person types."""
    atlas, census = "Quartzite atlas", "A quartz census"
    cited = {atlas: "(Taylor, 2026)", census: "(Vale, 2020)", "Basalt notes, east": "(Okoro, 2021)", "Basalt notes, west": "(Fen, 2021)"}
    basalt = [title for title in cited if title.startswith("Basalt")]

    def both(*titles):
        return until(lambda: len(rows := app.listed(*titles)) == 2 and rows, f"both {' and '.join(titles)}")

    # More letters put another work first, and the choice goes with it. The second time, Return follows the last letter.
    for pause in (True, False):
        app.picker()
        app.typed("quar")
        if pause:
            both(atlas, census)
        app.typed("tz")
        if pause:
            until(lambda: app.listed(atlas, census)[:1] == [census], "the whole word first")
            app.chosen(cited[census])
        app.press_return()
        assert (text := app.cited()) == cited[census], f"Return cited {text}, not the first row shown"
    # A row the person moved to stays, while they finish the word and add a page, another work, or both. Then without a pause.
    for start, rest, pause in (("quar", ", p. 23", True), ("quart", "z, p. 23", True), ("quart", "z, p. 23", False),
                               ("quart", "z p. 23", False), ("mineral, quart", "z, p. 23", False),
                               ("quart", "z, p. 23; okoro", False)):
        app.picker()
        app.typed(start)
        _, second = both(atlas, census)
        paged = cited[second].replace(")", ", p. 23)")
        if rest.endswith("okoro"):
            paged = f"(Okoro, 2021; {paged[1:]}"  # By name, whichever was typed first.
        app.press_down()
        if pause:
            app.chosen(cited[second])
        app.typed(rest)
        if pause:
            app.chosen(paged)
            look(app.picture)
        app.press_return()
        assert (text := app.cited()) == paged, f"After {start!r} and {rest!r} Return cited {text}, not the chosen row"
    # The chosen row also stays, with another work typed after it, once its page is corrected or the results are sorted another way.
    app.picker()
    app.typed("quart, p. 23")
    _, second = both(atlas, census)
    app.press_down()
    app.chosen(cited[second].replace(")", ", p. 23)"))
    app.rub_out()
    app.typed("5; okoro")
    app.press_return()
    paged = f"(Okoro, 2021; {cited[second][1:-1]}, p. 25)"
    assert (text := app.cited()) == paged, f"With its page corrected Return cited {text}, not the chosen row"
    for order in ("picker-sort-by-year", "picker-sort-by-relevance"):  # The second time puts back what was there.
        app.picker()
        app.typed("mineral")
        _, second = both(atlas, census)
        app.press_down()
        app.take(say("picker-commands"))
        app.told(say("picker-native-copy-citation"))  # The list of commands is open.
        app.typed(say(order))
        app.told(say(order))
        app.press_return()
        both(atlas, census)
        app.chosen(cited[second])
        app.typed("; okoro")
        app.press_return()
        assert (text := app.cited()) == f"(Okoro, 2021; {cited[second][1:]}", f"After {say(order)} Return cited {text}, not the chosen row"
    # Of two pasted keys Ibis has only one. Choosing a row for that one must not hide that the other is missing.
    app.picker()
    app.typed("@atlas @nobody2020")
    until(lambda: app.listed(atlas), "the reference that was pasted by its key")
    app.press_down()
    app.typed("; okoro")
    app.told(say("picker-native-unmatched-segment", query="\u2068nobody2020\u2069"))  # The marks Fluent puts around a name.
    app.press_return()
    assert not (text := app.cited(1.5)), f"With a key missing Return cited {text}"
    # Of two works that match equally well, Return right after typing cites the first or shows both, never the second.
    app.picker()
    app.typed("basalt")
    first, _ = both(*basalt)
    app.picker()
    app.typed("basalt")
    app.press_return()
    text = app.cited(1.5)
    if not text:
        both(*basalt)
        app.press_return()
        text = app.cited()
    assert text == cited[first], "Return did not cite the first of two equal matches"


def left_library(app, look, switch_to):
    """The Library stays open while the picker switches to another file. It follows, so nothing changes the file that was left."""
    left, chosen = app.folder / "Invented old shelf.bib", app.folder / "Invented new shelf.bib"
    untidy = "@book{{{}, title = {{Paper {} and DNA}}, author = {{Vale, Iris}}, year = {{2024}}}}\n"
    left.write_text(untidy.format("kites", "kites"), encoding="utf-8")
    chosen.write_text(untidy.format("boats", "boats"), encoding="utf-8")
    before = left.read_bytes()
    switch_to(left)
    app.to_library()
    app.search("DNA")
    app.row("Paper kites and DNA")
    switch_to(chosen)
    app.library_again()
    app.search("DNA")  # The Mac starts another library with an empty Search, and Ibis's own references come first.
    app.row("Paper boats and DNA")
    app.gone("Paper kites and DNA")
    look(app.picture)
    app.tool(say("home-tidy-file"))
    app.press(say_one("bib-change-apply"))
    until(lambda: "{DNA}" in chosen.read_text(encoding="utf-8"), "Apply to tidy the file that was chosen")
    assert left.read_bytes() == before, "Tidy changed the file that was left"


def refused_undo(app, look, switch_to):
    """An Undo that would lose somebody else's edit is refused. Once the file is back, it works after all."""
    file = app.folder / "Invented untidy.bib"
    untidy = "@book{lamps, title = {Paper lanterns and DNA}, author = {Vale, Iris}, year = {2024}}\n"
    file.write_text(untidy, encoding="utf-8")

    def holds(text):
        return until(lambda: file.read_text(encoding="utf-8") == text)

    switch_to(file)
    app.to_library()
    app.search("DNA")
    app.row("Paper lanterns and DNA")
    app.tool(say("home-tidy-file"))
    app.press(say_one("bib-change-apply"))
    assert until(lambda: "{DNA}" in file.read_text(encoding="utf-8")), "Apply did not tidy the file"
    tidied = file.read_text(encoding="utf-8")
    edited_elsewhere = tidied + "@book{coast, title = {Invented coast}}\n"
    file.write_text(edited_elsewhere, encoding="utf-8")
    app.press(say("picker-undo"))
    app.noted(say("reason-addition-changed"))
    look(app.picture)
    assert holds(edited_elsewhere), "Undo lost what somebody else wrote"
    file.write_text(tidied, encoding="utf-8")
    app.press(say("picker-undo"))
    assert holds(untidy), "Undo did not restore the file"


def dropped(app, look, switch_to):
    """A library file dropped on the picker opens. Escape before it has opened takes the drop back."""
    kept, given = app.folder / "Invented kept shelf.bib", app.folder / "Invented given shelf.bib"
    kept.write_text("@book{kept, title = {Invented pebble chart}, year = {2025}}\n", encoding="utf-8")
    given.write_text("@book{given, title = {Invented pebble atlas}, year = {2025}}\n", encoding="utf-8")

    def holds(title):
        return until(lambda: app.listed("Invented pebble chart", "Invented pebble atlas") == [title])

    switch_to(kept)
    app.typed("pebble")
    assert holds("Invented pebble chart"), "The picker did not switch before the drop"
    app.picker()  # With an empty Search, one Escape closes it.
    with app.engine_held():
        app.drop(given)
        app.dismiss()
    sleep(3)  # Long enough for a drop that still counts to change the library.
    app.picker()
    app.typed("pebble")
    look(app.picture)
    assert holds("Invented pebble chart"), "Escape did not take the dropped file back"
    app.drop(given)
    app.picker()
    app.typed("pebble")
    assert holds("Invented pebble atlas"), "The dropped file did not open"


class Try:
    """What one system did, step by step: `.local/try/SYSTEM.json`, with a picture of a step in
    `.local/try/SYSTEM/STEP.png`. `scripts/dev.sh compare` puts the systems side by side."""

    def __init__(self, system, backend, *, output=None, screen=None):
        """`screen(path)` takes a picture of a desktop that only the check uses. It also shows how a step failed."""
        self.screen = screen
        self.output = output or ROOT / ".local" / "try" / f"{system}.json"
        self.pictures = self.output.with_suffix("")
        self.start = monotonic()
        self.steps = []
        self.running = None
        self.look = lambda take=None: None
        self.report = dict(system=system, backend=backend, steps=self.steps, result="fail",
                           reason="interrupted", date=datetime.now(timezone.utc).isoformat())
        self.output.parent.mkdir(parents=True, exist_ok=True)

    def begin(self):
        """The last pass is invalidated before build, even on an uncatchable interruption."""
        for name in STEPS:
            (self.pictures / f"{name}.png").unlink(missing_ok=True)
        self.save()
        # A container has no Git, so its caller says which code this is.
        self.report["revision"] = os.environ.get("IBIS_REVISION") or revision()

    def save(self):
        self.report["seconds"] = round(monotonic() - self.start, 3)
        with tempfile.NamedTemporaryFile("w", dir=self.output.parent, delete=False) as file:
            json.dump(self.report, file, indent=2)
        os.replace(file.name, self.output)

    @contextmanager
    def step(self, name, *, alone=False):
        """One step. If the ones after it do not need it, it is `alone`: they still run after it failed. It gives
        `look(take)`, for the moment worth seeing. On a person's desktop `take(path)` saves Ibis's own window
        alone. A step passes without its picture too."""
        row = dict(id=name, result="fail", reason="interrupted")
        self.steps.append(row)
        self.save()
        then = monotonic()

        picture = self.pictures / f"{name}.png"

        def look(take=self.screen):
            self.pictures.mkdir(exist_ok=True)
            try:
                take(picture)
            except (OSError, subprocess.SubprocessError) as error:
                print(f"{self.report['system']} {name}: no picture ({type(error).__name__})", file=sys.stderr)

        self.look = look
        try:
            yield look
            row.update(result="pass")
            del row["reason"]
        except Exception as error:
            print(f"{self.report['system']} {name}: {type(error).__name__}: {error}", file=sys.stderr)
            if not alone or isinstance(error, Unavailable):
                raise
            row["reason"] = "check-failed" if isinstance(error, AssertionError) else "error"
        finally:
            row["seconds"] = round(monotonic() - then, 3)
            if self.screen and row["result"] != "pass":
                look()

    def next(self, name=None):
        """For a check written as one long run: the step before this one passed, and `name` starts."""
        if self.running:
            self.running.__exit__(None, None, None)
        self.running = self.step(name) if name else None
        return self.running and self.running.__enter__()

    def end(self, error=None):
        """Record how it ended, and return the exit code."""
        if error is None and any(step["result"] != "pass" for step in self.steps):
            self.report["reason"] = "check-failed"
        elif error is None:
            self.report["result"] = "pass"
            self.report.pop("reason", None)
        else:
            status = "unavailable" if isinstance(error, Unavailable) else "fail"
            reason = ("desktop" if status == "unavailable" else
                      "missing-tool" if isinstance(error, FileNotFoundError) else
                      "interrupted" if isinstance(error, KeyboardInterrupt) else "check-failed")
            self.report.update(result=status, reason=reason)
            if self.steps and self.steps[-1]["result"] != "pass":
                self.steps[-1].update(result=status, reason=reason)
            print(f"{self.report['system']} {self.steps[-1]['id'] if self.steps else 'setup'}: {reason}", file=sys.stderr)
        self.save()
        return {"pass": 0, "fail": 1, "unavailable": 2}[self.report["result"]]


def run(system, backend, artifacts, journey, *, output=None, build=None):
    """Every step of STEPS in order, or it did not pass."""
    attempt = Try(system, backend, output=output)
    report, steps = attempt.report, attempt.steps

    def step(name, **options):
        if len(steps) >= len(STEPS) or name != STEPS[len(steps)]:
            raise ValueError("Missing or out-of-order step")
        return attempt.step(name, **options)

    try:
        with desktop_lock():
            try:
                attempt.begin()
                if not artifacts:
                    raise FileNotFoundError()
                if build:
                    subprocess.run(build, cwd=ROOT, check=True)
                digest = hashlib.sha256()
                for artifact in artifacts:
                    with artifact.open("rb") as stream:
                        digest.update(hashlib.file_digest(stream, "sha256").digest())
                report["build"] = digest.hexdigest()
                with profile() as env:
                    journey(env, step)
                if [row["id"] for row in steps] != list(STEPS):
                    raise ValueError("Incomplete journey")
                code = attempt.end()
                print(f"{system} {backend}: {report['result']} in {report['seconds']}s")
                return code
            except (Exception, KeyboardInterrupt) as error:
                return attempt.end(error)
    except Unavailable:
        print("Desktop in use", file=sys.stderr)
        return 2


if __name__ == "__main__":
    tried(*sys.argv[1:])
