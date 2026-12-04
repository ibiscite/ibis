"""Drive the GTK picker over X11 and read its accessible state and clipboard."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

import pyatspi
from gi.repository import GLib


ROOT = Path(__file__).resolve().parents[2]
# The picker's words, from the catalogue it reads, so wording changes cannot strand the check.
CATALOGUE = dict(re.findall(r"^([a-z][a-z0-9-]*) = (.+)$", "\n".join(path.read_text() for path in sorted((ROOT / "locales/en-US").glob("*.ftl"))), re.M))


def say(message, **args):
    return re.sub(r"\{ \$(\w+) \}", lambda match: args[match[1]], CATALOGUE[message])


def output(*command, **kwargs):
    return subprocess.check_output(command, text=True, timeout=10, **kwargs).rstrip("\n")


def wait(check, description):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        try:
            if result := check():
                return result
        except (GLib.Error, subprocess.CalledProcessError, IndexError):
            pass
        time.sleep(0.05)
    raise AssertionError(description)


def walk(node):
    yield node
    for child in node:
        if child is not None:
            yield from walk(child)


def named(root, name, role=None):
    return next((node for node in walk(root) if node.name == name and (role is None or node.getRole() == role)), None)


def selected(root, title):
    return any(
        row.getState().contains(pyatspi.STATE_SELECTED) and named(row, title) is not None
        for row in walk(root)
    )


def key(*keys):
    output("xdotool", "key", "--clearmodifiers", "--delay", "0", *keys)


def type_text(text):
    output("xdotool", "type", "--clearmodifiers", "--delay", "0", text)


def clipboard():
    return subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], timeout=10)


def seed_clipboard():
    subprocess.run(
        ["xclip", "-selection", "clipboard", "-in"], input="clipboard sentinel", text=True, check=True,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5,
    )


def engine_child(app):
    return Path(f"/proc/{app.pid}/task/{app.pid}/children").read_text().split()


def exercise(binary, fixture, drive, close_key):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-check-") as profile:
        runtime = Path(profile) / "run"
        runtime.mkdir(mode=0o700)
        environment = dict(
            os.environ,
            IBIS_CONFIG_DIR=profile,
            XDG_RUNTIME_DIR=str(runtime),
            GDK_BACKEND="x11",
            GSK_RENDERER="cairo",
            LANGUAGE="en",
            PATH="/usr/bin:/bin",
        )
        fixture = ROOT / "fixtures" / fixture
        with subprocess.Popen([binary, fixture], env=environment) as app:
            try:
                window = wait(
                    lambda: output("xdotool", "search", "--all", "--onlyvisible", "--pid", str(app.pid), "--name", "^Ibis$"),
                    "the Ibis window did not open",
                ).splitlines()[0]
                output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                frame = wait(lambda: named(desktop, "Ibis", pyatspi.ROLE_FRAME), "Ibis was absent from AT-SPI")
                wait(
                    lambda: (entry := named(frame, say("picker-search-label")))
                    and entry.getState().contains(pyatspi.STATE_FOCUSED),
                    "the search field did not receive initial keyboard focus",
                )
                child, = wait(lambda: engine_child(app), "the adjacent picker engine did not start")
                subprocess.run([binary], env=environment, check=True, timeout=5)
                windows = output("xdotool", "search", "--onlyvisible", "--name", "^Ibis$").splitlines()
                assert windows == [window], "a second launch opened another Ibis window"
                assert engine_child(app) == [child], "a second launch started another picker engine"

                def citation(citekey, *format_args):
                    return output(binary.with_name("ibis"), "cite", citekey, "--file", str(fixture),
                                  *(format_args or ("--style", "apa")), env=environment)

                drive(frame, citation)
                key(close_key)
                assert app.wait(timeout=5) == 0
                wait(lambda: not Path(f"/proc/{child}").exists(), "closing the window left the picker engine running")
            finally:
                if app.poll() is None:
                    app.terminate()
                    app.wait(timeout=5)


def single_result(frame, citation):
    expected = citation("Example2026")
    type_text("Synthetic signals")
    wait(lambda: selected(frame, "Synthetic signals"), "Synthetic signals was not selected")
    wait(lambda: named(frame, expected), "the engine citation preview was not visible")

    key("ctrl+a")
    type_text("zz-no-such-reference")
    key("Return")
    no_matches = say("picker-native-no-matches-in", name="citation-review.bib")
    wait(lambda: named(frame, no_matches), "the empty result state was not visible")
    assert clipboard() == b"clipboard sentinel", "Return copied the preceding query's citation"

    key("ctrl+a")
    type_text("Synthetic signals")
    copy = wait(
        lambda: (button := named(frame, "Copy Citation", pyatspi.ROLE_PUSH_BUTTON))
        and button.getState().contains(pyatspi.STATE_SENSITIVE)
        and button,
        "Copy Citation did not become available",
    )
    assert copy.queryAction().doAction(0)
    wait(lambda: clipboard() == expected.encode(), "the Copy Citation button did not copy the engine citation")
    print(f"Copy button and preview matched the engine: {expected}")


def move_then_copy(frame, citation):
    type_text("Vale")
    first = "Lantern gardens and the rhythm of imaginary cities"
    second = "Maps of islands that drift"
    wait(lambda: named(frame, first) is not None and named(frame, second) is not None, "both Vale results were not shown")
    rank = [node.name for node in walk(frame) if node.name in (first, second)]
    assert len(rank) == 2, "both Vale results were not listed once each"
    wait(lambda: selected(frame, rank[0]), "the first ranked result was not selected")
    expected = citation("reed2025maps" if rank[1] == second else "vale2024lanterns")
    key("Down", "Return")
    wait(lambda: clipboard() == expected.encode(), "Down then Return did not copy the next result")
    print(f"Down then Return copied the next result: {expected}")


def open_format_control(control):
    for _ in range(12):
        if any(node.getState().contains(pyatspi.STATE_FOCUSED) for node in walk(control)):
            key("space")
            return
        key("Tab")
        time.sleep(0.05)
    raise AssertionError("Tab did not reach the format control")


def use_pandoc(frame, format_button):
    open_format_control(format_button)
    choice = wait(
        lambda: next(
            (node for node in walk(frame)
             if node.name == "Pandoc" and node.getState().contains(pyatspi.STATE_FOCUSABLE)),
            None,
        ),
        "Pandoc is absent from the engine's format menu",
    )
    open_format_control(choice)


def select_maps(frame):
    title = "Maps of islands that drift"
    alternatives = (title, "Lantern gardens and the rhythm of imaginary cities")
    def ranked_selection():
        order = list(dict.fromkeys(node.name for node in walk(frame) if node.name in alternatives))
        return order if len(order) == 2 and any(selected(frame, label) for label in order) else None

    order = wait(ranked_selection, "the Vale results were not shown")
    if not selected(frame, title):
        key("Down" if order[-1] == title else "Up")
    wait(lambda: selected(frame, title), "keyboard did not select Maps")


def format_once(frame, citation, search_label, key_formats, unbracketed):
    title = "Maps of islands that drift"
    apa = citation("reed2025maps")
    pandoc = citation("reed2025maps", "--format", "pandoc")
    assert (apa, pandoc) == ("(Reed & Vale, 2025)", "[@reed2025maps]")
    search = named(frame, search_label)
    focused = lambda: search.getState().contains(pyatspi.STATE_FOCUSED)

    type_text("vale")
    select_maps(frame)
    wait(lambda: selected(frame, title) and named(frame, apa), "Maps was not selected with its APA preview")
    format_button = wait(lambda: named(frame, "Format, APA"), "the native format button is absent")
    open_format_control(format_button)
    wait(lambda: named(frame, key_formats) and named(frame, unbracketed), "format menu labels are missing")
    key("Escape")
    wait(focused, "Escape did not return focus to Search")
    assert selected(frame, title) and named(frame, apa), "Escape changed the citation"

    use_pandoc(frame, format_button)
    wait(lambda: named(frame, "Format, Pandoc") and named(frame, pandoc) and focused(),
         "the picker did not confirm the Pandoc preview and return focus to Search")
    assert selected(frame, title), "the format choice changed the reference"
    key("Return")
    wait(lambda: clipboard() == pandoc.encode(), "Return did not copy exact Pandoc bytes")
    wait(lambda: search.queryText().getText(0, -1) == "" and focused(), "delivery did not clear and refocus Search")
    type_text("maps of islands")
    wait(lambda: selected(frame, title) and named(frame, "Format, APA") and named(frame, apa),
         "the next citation did not return to APA")
    print(f"{key_formats} / {unbracketed}: Escape restored Search, {apa} became {pandoc}, and exact copy returned to APA.")


def choose_doi_source(frame, citation):
    title = "Invented marsh lanterns"
    choose = say("picker-native-choose-library")
    keys = ["vale2021", "ValeMarsh21"]
    exact = [citation(key, "--format", "pandoc") for key in keys]
    before = clipboard()
    search = named(frame, say("picker-search-label"))
    type_text("marsh lanterns")
    wait(lambda: selected(frame, title), "the DOI group was not selected")
    assert sum(node.name == title and node.getRole() == pyatspi.ROLE_LABEL for node in walk(frame)) == 1

    mark = wait(lambda: named(frame, "marsh.bib", pyatspi.ROLE_PUSH_BUTTON), "the source mark is absent")
    assert mark.queryAction().doAction(0)
    apa_outputs = [citation(key) for key in keys]
    wait(lambda: all(named(frame, text) for text in apa_outputs), "both APA choices were not shown")
    key("Down")
    chosen_apa = wait(lambda: next((text for text in apa_outputs if selected(frame, text)), None),
                      "Down did not select an APA choice")
    key("Return")
    wait(lambda: selected(frame, title) and named(frame, chosen_apa), "the mark did not update the preview")
    assert clipboard() == before, "the source mark copied before delivery was requested"

    format_button = wait(lambda: named(frame, "Format, APA"), "the format button is absent")
    use_pandoc(frame, format_button)
    wait(lambda: named(frame, choose, pyatspi.ROLE_PUSH_BUTTON), "the footer did not ask to choose a library")

    key("Return")
    wait(lambda: all(named(frame, text) for text in exact), "Return did not display both exact Pandoc choices")
    assert not any(selected(frame, text) for text in exact), "a library was preselected"
    key("Return")
    assert clipboard() == before, "Return copied without a choice"
    key("Down", "Escape")
    wait(lambda: selected(frame, title), "Escape did not return to the grouped results")
    assert clipboard() == before, "Escape copied a citation"
    key("Return")
    wait(lambda: all(named(frame, text) for text in exact), "the chooser did not reopen")
    assert not any(selected(frame, text) for text in exact), "the cancelled selection was retained"
    key("Down", "Down")
    chosen = wait(lambda: next((text for text in exact if selected(frame, text)), None), "Down did not pick a source")
    key("Return")
    wait(lambda: clipboard() == chosen.encode(), "the chooser did not copy the selected output")
    wait(lambda: search.queryText().getText(0, -1) == "", "copy did not clear Search")
    type_text("marsh lanterns")
    wait(lambda: selected(frame, title) and named(frame, "Format, APA"), "the next citation kept the temporary format")
    assert clipboard() == chosen.encode()
    print(f"Source mark changed the preview, Escape restored the results, and Return copied {chosen}.")


if __name__ == "__main__":
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        raise SystemExit("Run under xvfb-run and dbus-run-session.")
    build = Path(sys.argv[1]).resolve()
    with subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm:
        try:
            wait(lambda: "window id #" in output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"), "Openbox did not start")
            seed_clipboard()
            exercise(build, "formatted/citation-review.bib", single_result, "Alt+F4")
            exercise(build, "website/sample.bib", move_then_copy, "ctrl+q")
            exercise(
                build, "website/sample.bib",
                lambda frame, citation: format_once(
                    frame, citation, say("picker-search-label"), say("picker-key-formats"), say("output-name-pandoc-bare"),
                ),
                "Escape",
            )
            seed_clipboard()
            with tempfile.TemporaryDirectory(prefix="ibis-gtk-choices-") as directory:
                fixture = Path(directory) / "marsh.bib"
                fixture.write_text(
                    "@book{vale2021, title={Invented marsh lanterns}, author={Vale, Imani}, year={2021}, doi={10.1234/marsh}}\n"
                    "@book{ValeMarsh21, title={Invented marsh lanterns}, author={Marsh, Ada}, year={2021}, doi={10.1234/marsh}}\n"
                )
                exercise(build, fixture, choose_doi_source, "Escape")
            print("No stale clipboard write. A second launch reused each window and engine. Both engines exited.")
        finally:
            wm.terminate()
            wm.wait(timeout=5)
