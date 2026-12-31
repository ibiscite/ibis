"""Welcome from start to end as someone new to it: with the keyboard alone, no reference manager and no internet.

`scripts/dev.sh try welcome` runs it alone. A system's app gives the hands: `shows` and `press` for Welcome,
`practice` for the picker it opens, `style`, `choose_library`, and `picked` for the picker of every day."""
from contextlib import contextmanager
import socket
import threading

from native_check import say, until
from settings_try import SHELF

STEPS = ("welcome-keyboard",)


@contextmanager
def no_internet():
    """The environment of a computer whose every way out is closed, and the hosts that were asked for all the same."""
    asked = []
    with socket.create_server(("127.0.0.1", 0)) as door:
        def refuse():
            while True:
                try:
                    caller, _ = door.accept()
                except OSError:
                    return
                with caller:
                    caller.settimeout(2)
                    try:
                        asked.append(caller.recv(300).split(b"\r\n")[0].decode("ascii", "replace"))
                    except OSError:
                        asked.append("something")
        threading.Thread(target=refuse, daemon=True).start()
        way = f"http://127.0.0.1:{door.getsockname()[1]}"
        names = ("http_proxy", "https_proxy", "all_proxy")
        # 0: Ibis may go online as it does for a person, and finds no way.
        yield {**{name: way for name in names}, **{name.upper(): way for name in names},
               "NO_PROXY": "", "no_proxy": "", "IBIS_TEST_PROFILE": "0"}, asked


def run(app, step, asked):
    with step("welcome-keyboard", alone=True) as look:
        shelf = app.folder / "Invented shelf.bib"
        shelf.write_text(SHELF, encoding="utf-8")

        def shows(words):
            until(lambda: app.shows(words), f"Welcome to say {words!r}")

        shows(say("settings-welcome-writing-title"))
        app.press(say("settings-welcome-writing-word"))
        app.press(say("app-tray-open"))
        app.practice("Shannon")
        shows("Shannon, 1948")
        app.press(say("welcome-cite-next"))
        shows(say("welcome-page-title"))
        app.press(say("app-tray-open"))
        app.practice("Turing 433")
        shows("433")
        app.press(say("onboarding-next"))
        shows(say("welcome-style-title"))
        app.style(say("welcome-style-ieee"))
        shows("[1]")
        app.press(say("welcome-set-up"))
        shows(say("settings-welcome-choices-title"))
        assert not app.shows(say("choice-zotero-found-line")), "Welcome found a Zotero that is not there"
        app.choose_library(shelf)
        shows("Invented shelf")
        app.press(say("onboarding-next"))
        shows(say("welcome-ready-title"))
        look()
        app.press(say("settings-welcome-finish"))
        until(app.closed, "Welcome to close")
        assert app.picked("lantern")[0].startswith("Lantern tides"), "the chosen library is not the one that is searched"
        assert not asked, f"Welcome asked the internet for {asked}"
