"""Every row of Settings in the real app, from the engine's own description, so a new one can't be left out.

`scripts/dev.sh try settings` runs these steps alone. A system's app gives the hands: `search`, `hits`, `open_hit`,
`landed`, `value`, `turn`, `choose`, `picked`, `restart`; the steps are the same for all of them."""
import json
from pathlib import Path
import subprocess

from native_check import say, until

STEPS = ("settings-search", "settings-switches", "settings-effects", "settings-kept")
# Rows that Settings leaves out in a try, each with its reason. A row that is missing for another cause fails.
ABSENT = {
    "updates": "a build of one's own gets no updates",
    "automatic-updates": "a build of one's own gets no updates",
    "update-channel": "a build of one's own gets no updates",
    "ai-permission": "no AI app is connected",
    "paste-access": "only a Linux desktop that asks before one app types in another has it",
}
# Switches that are not one of Ibis's own settings, and that a try must leave alone.
UNTURNED = {
    "login-item": "it belongs to the desktop, and a test build may not touch the person's own",
}


class Declared:
    """What the engine says Settings holds on one system, in English."""

    def __init__(self, folder, system):
        told = json.loads((Path(folder) / "settings-declarations.json").read_text(encoding="utf-8"))[system]["en-US"]
        self.words = told["words"]
        self.rows = []
        for page in told["pages"]:
            for row in (row for group in page["groups"] for row in group["rows"]):
                control = row["control"]
                self.rows.append(dict(
                    id=row["id"], page=self.words[page["title"]], label=self.words[row["label"]], kind=control["kind"],
                    key=row["settingsKey"], when=(row["enabledWhen"] or {}).get("key"),
                    options=[(option["id"], self.words[option["label"]]) for option in control.get("options", [])]))

    def switches(self):
        """Toggles and choices, those that depend on another one while that one is on."""
        return [row for row in self.rows if row["kind"] in ("toggle", "choice")]


def file_setting(ibis, env, key):
    """The saved value, read by the command line and not by the app that just changed it."""
    said = subprocess.run([str(ibis), "settings", "get", key], env=env, capture_output=True, text=True,
                          encoding="utf-8", timeout=20, check=True).stdout
    return said.strip()


def _next(row, now):
    if row["kind"] == "toggle":
        return "false" if now == "true" else "true"
    ids = [option for option, _ in row["options"]]
    return ids[(ids.index(now) + 1) % len(ids)]


def _shown(row, value):
    """How the app shows a saved value."""
    return value == "true" if row["kind"] == "toggle" else dict(row["options"])[value]


def run(app, step, declared, get):
    """`get(key)` reads a saved setting."""
    with step("settings-search", alone=True) as look:
        found(app, look, declared, get)
    changed = {}
    with step("settings-switches", alone=True) as look:
        switched(app, look, declared, get, changed)
    with step("settings-effects", alone=True) as look:
        effects(app, look, changed)
    with step("settings-kept", alone=True) as look:
        app.restart()
        kept(app, look, get, changed)


def reach(app, row, first=None, seconds=5):
    """Through the search, as a person who doesn't know the page. Gives what went wrong."""
    app.search(row["label"])
    if not until(lambda: (row["label"], row["page"]) in app.hits(), seconds=.5 if row["id"] in ABSENT else seconds):
        return row["id"] not in ABSENT and f"{row['id']}: search for {row['label']!r} offers {app.hits()}"
    app.open_hit(row["label"], row["page"])
    if not until(lambda: app.landed() == ((first or row)["label"], row["page"]), seconds=seconds):
        return f"{row['id']}: search for {row['label']!r} lands on {app.landed()}"
    return None


def found(app, look, declared, get):
    faults = []
    for row in declared.rows:
        # A row that waits for another one is grey. The keyboard is then on the one to turn on first.
        waits = row["when"] and get(row["when"]) != "true"
        faults.append(reach(app, row, next(other for other in declared.rows if other["key"] == row["when"]) if waits else None))
    look()
    assert not any(faults), "\n".join(filter(None, faults))


def switched(app, look, declared, get, changed):
    def turn(row):
        fault = reach(app, row)
        assert not fault, fault
        was = get(row["key"])
        until(lambda: app.value(row["label"]) == _shown(row, was),
              f"{row['id']}, which is {was}, to show it and not {app.value(row['label'])!r}", seconds=5)
        new = _next(row, was)
        if row["kind"] == "toggle":
            app.turn(row["label"])
        else:
            app.choose(row["label"], [words for _, words in row["options"]], _shown(row, new))
        until(lambda: get(row["key"]) == new, f"{row['key']} to be saved as {new}", seconds=5)
        until(lambda: app.value(row["label"]) == _shown(row, new), f"{row['id']} to show {new}", seconds=5)
        changed[row["id"]] = (row, new)

    faults = []
    rows = [row for row in declared.switches() if row["id"] not in {**ABSENT, **UNTURNED}]
    # One that waits for another is turned while the other is on: before it is turned off, or after it is turned on.
    ready = [row for row in rows if row["when"] and get(row["when"]) == "true"]
    for row in ready + [row for row in rows if not row["when"]] + [row for row in rows if row["when"] and row not in ready]:
        try:
            turn(row)
        except AssertionError as error:
            faults.append(f"{row['id']}: {error}")
    look()
    assert not faults, "\n".join(faults)


def kept(app, look, get, changed):
    faults = []
    for row, new in changed.values():
        app.search(row["label"])
        until(lambda: (row["label"], row["page"]) in app.hits(), f"search to find {row['id']}", seconds=10)
        app.open_hit(row["label"], row["page"])
        if get(row["key"]) != new or not until(lambda: app.value(row["label"]) == _shown(row, new), seconds=5):
            faults.append(f"{row['id']} was {new} and is {get(row['key'])}, shown as {app.value(row['label'])!r}")
    look()
    assert changed and not faults, "\n".join(faults) or "nothing had been changed"


# The one entry of the try's library, and what each switch does with it. A person starts with the other value.
SHELF = """@article{tides, author = {Okoro, Avery}, title = {Lantern tides}, journal = {Invented Harbour Letters},
  year = {2026}, doi = {10.5555/invented.lantern}}
"""
ROW = (("row-authors", False, "Okoro"), ("row-year", False, "2026"), ("row-venue", False, "Harbour"),
       ("row-citekey", True, "tides ·"), ("row-doi", True, "10.5555"))


def effects(app, look, changed):
    """What the picker shows once every switch stands the other way."""
    def turned(id, on):
        return changed.get(id, (None, None))[1] == str(on).lower()

    faults = []
    if turned("search-library", False):
        if (row := app.picked("lantern")[0]):
            faults.append(f"search-library is off, and the picker finds {row!r}")
        app.open()
        row, _ = changed["search-library"]
        fault = reach(app, row)
        assert not fault, fault
        app.turn(row["label"])
        until(lambda: app.value(row["label"]) is True, "search-library to be on again", seconds=5)
        changed["search-library"] = row, "true"
    row, everything = app.picked("lantern")
    look()
    faults += [f"{id} is {on}, and the first result says {row!r}" for id, on, part in ROW
              if turned(id, on) and (part in row) != on]
    if turned("always-add-page", True) and say("picker-add-page") not in everything:
        faults.append("always-add-page is on, and the picker offers no page")
    if turned("preview-panel", True) and "Invented Harbour Letters. https" not in everything:
        faults.append("preview-panel is on, and the picker opens without Peek")
    if turned("commands-in-search", False) and say("app-tray-settings") in app.picked("settings")[1]:
        faults.append("commands-in-search is off, and a search still shows commands")
    if turned("remember-search", True):
        app.picked("lantern")
        app.close_picker()
        if (kept := app.reopened()) != "lantern":
            faults.append(f"remember-search is on, and the next opening shows {kept!r}")
    assert not faults, "\n".join(faults)
