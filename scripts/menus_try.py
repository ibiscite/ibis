"""Every command of the picker's menu once in the real app. What a menu offers is read from the app itself, so a new
command can't be left out: one that never ran needs its reason in NOT_HERE.

`scripts/dev.sh try menus` runs it alone. A system's app gives the hands: `fresh` for a picker as it opens, `find`,
`press`, `offered` for the menu's commands with the reason a grey one gives, `run`, and `seen` for all that shows."""
from native_check import say, until

STEPS = ("menu-commands", "window-menus")
SHELF = """@article{tides, author = {Okoro, Avery}, title = {Lantern tides}, journal = {Invented Harbour Letters},
  year = {2026}, doi = {10.5555/invented.lantern}, file = {Lantern tides.pdf}}
@article{ledger, author = {Vale, Tim}, title = {Lantern ledger}, journal = {Invented Harbour Letters}, year = {2021}}
"""
# Commands that a try can't run, by the message of their label.
NOT_HERE = {
    "picker-stage-list": "it lists what was cited in one known app, and no other app is open here",
}
# What a command may say although it reads like a failure, because the try has nothing better to give it.
EXPECTED = {
    "picker-native-search-from-screen": "a bare X server has no desktop that takes a screenshot",
    "picker-row-reveal-pdf-linux": "a bare X server has no file manager",
}
# What these show is already as its file is: both pages follow the file by themselves.
QUIET = ("home-refresh", "home-check-document")
FAILED = ("couldn’t", "could not", "went wrong", "failed", "try again")


def found(app):
    app.find("tides")


def gathered(app):
    app.find("tides")
    app.press("shift+Return")
    until(lambda: not app.query(), "the reference to be gathered", seconds=5)


def two(app):
    gathered(app)
    app.find("ledger")
    app.press("shift+Return")
    until(lambda: not app.query(), "the second reference to be gathered", seconds=5)


def after(label, start=gathered):
    def state(app):
        start(app)
        app.run(say(label))
    return state


def cited(app):
    app.find("tides")
    app.press("Return")
    until(app.closed, "the picker to close after citing", seconds=5)
    app.again()


def moved(app):
    app.find("tides")
    app.move()


# Commands that change something only then.
NEEDS = {"picker-native-reset-position": "a moved window", "picker-sort-by-relevance": "after Sort by Year"}
# In this order, each command runs in the first one that offers it.
STATES = (("a result", found), ("one gathered", gathered), ("two gathered", two), ("after Undo", after("picker-undo")),
          ("after Larger Text", after("picker-native-text-larger")), ("after citing", cited), ("a moved window", moved),
          ("after Sort by Year", after("picker-sort-by-year", found)),
          ("a library that is gone", lambda app: app.lose_library()), ("empty", lambda app: None))


def changed(before, now):
    """What is new. Words that only moved to another part of the window are not, but the clipboard is a place of its own."""
    words = {text for _, text in before}
    return {text for kind, text in now - before if kind in ("clipboard", "handed over", "windows", "size", "dialog") or text not in words}


def run(app, step, name="menu-commands", states=STATES, needs=NEEDS):
    with step(name, alone=True) as look:
        ran, grey, faults = {}, {}, []
        quiet = {f"{say('picker-native-main-menu')} › {say(key)}" for key in QUIET}
        needs = {say(key): state for key, state in needs.items()}
        for name, state in states:
            app.fresh()
            state(app)
            offered = app.offered()
            grey.update({label: why for label, (_, why) in offered.items() if why})
            for label in [label for label, (_, why) in offered.items() if not why and label not in ran
                          and needs.get(label, name) == name]:
                app.fresh()
                state(app)
                before, mark = app.seen(), offered[label]
                app.run(label)
                new = until(lambda: changed(before, app.seen()), seconds=1.5)
                if not new and app.mark(label) == mark:
                    new = until(lambda: changed(before, app.seen()), seconds=3)
                chosen = " › " in label and mark[0]  # One of several, and the one that was on.
                if not new and not chosen and label not in quiet and app.mark(label) == mark:
                    faults.append(f"{label}, with {name}: nothing changed")
                said = [text for text in new or () if any(word in text.lower() for word in FAILED)]
                if said and label not in {say(key) for key in EXPECTED}:
                    faults.append(f"{label}, with {name}: {said}")
                assert app.alive(), f"Ibis ended after {label}"
                ran[label] = name
                print(f"{label}, with {name}: {sorted(new or [])[:3]}", flush=True)
        look()
        reasons = {say(key): why for key, why in NOT_HERE.items()}
        faults += [f"{label} was not offered with {state}" for label, state in needs.items() if label not in ran]
        faults += [f"{label} never ran: {why}" for label, why in grey.items() if label not in ran and label not in reasons]
        assert ran and not faults, "\n".join(faults) or "the menu was empty"


def filtered(app):
    app.library()
    app.run(" › ".join(map(say, ("home-local-filter", "picker-row-files", "home-local-with-pdf"))))


WINDOWS = (("the Library", lambda app: app.library()), ("a chosen reference", lambda app: app.choose()),
           ("a filtered Library", filtered), ("a document", lambda app: app.document()), ("a PDF", lambda app: app.reader()),
           ("words chosen in a PDF", lambda app: app.words()))


def run_windows(app, step):
    """The same for every menu of the Library, Documents and PDF windows, the menus inside them too."""
    run(app, step, "window-menus", WINDOWS, {})
