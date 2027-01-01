"""Capture shared picker, Settings, and Welcome review states on a Windows desktop."""
import argparse
from contextlib import contextmanager
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
from tempfile import gettempdir
from time import monotonic, sleep


spec = importlib.util.spec_from_file_location("check_picker", Path(__file__).with_name("check-picker.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
REVIEW = json.loads((check.ROOT / "fixtures/review-scenarios.json").read_text(encoding="utf-8"))
SETTINGS_PAGES = {
    "settings-general": "General",
    "settings-picker": "Ibis Picker",
    "settings-citing": "Citing",
    "settings-shortcuts": "Shortcuts",
    "settings-ai": "AI Apps",
    "settings-about": "About",
}
SUPPORTED = {"preview-link", "empty", "results", "chosen", "citation-details", "format-popover", "palette",
             "missing-library", "no-matches", "welcome", *SETTINGS_PAGES}
DOCUMENT_TITLE = "Ibis Review Document"


def wait(process, condition, description, *, interval=.2):
    deadline = monotonic() + 20
    while monotonic() < deadline:
        if process.poll() is not None:
            crash = Path(gettempdir()) / f"ibis-crash-{process.pid}.txt"  # App.xaml.cs writes it in a test profile.
            why = " | ".join(crash.read_text(encoding="utf-8", errors="replace").split("\n")[:12]) if crash.exists() else ""
            raise AssertionError(f"Ibis exited while waiting for {description} (exit {process.returncode}) {why}".strip())
        if result := condition():
            return result
        sleep(interval)
    raise AssertionError(f"Timed out waiting for {description}")


def show_window(driver, process, title, *, matches=None):
    def visible():
        return next((item for item in driver.windows()
                     if driver.owner(item) == process.pid and
                     (matches(item) if matches else driver.title(item) == title)), None)

    window = wait(process, visible, title)

    def in_front():
        # A window that is just closing can take the front back once.
        return driver.foreground() == window or driver.bring_forward(window)

    wait(process, in_front, f"{title} in the foreground")
    return window


def capture_window(window, owner, picture):
    picture.parent.mkdir(parents=True, exist_ok=True)
    helper = Path(__file__).with_name("capture-window.ps1")
    subprocess.run([str(check.windows_powershell()), "-NoProfile", "-NonInteractive", "-File", str(helper),
                    "-Handle", str(window), "-Owner", str(owner), "-Output", str(picture)],
                   check=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)


@contextmanager
def review_document():
    # Give the picker a known foreground app with no selected text or browser site.
    script = f"""
        Add-Type -AssemblyName System.Windows.Forms
        $form = [Windows.Forms.Form]::new()
        $form.Text = '{DOCUMENT_TITLE}'
        $text = [Windows.Forms.TextBox]::new()
        $text.Multiline = $true
        $text.Dock = 'Fill'
        $form.Controls.Add($text)
        [void]$form.ShowDialog()
    """
    with subprocess.Popen([str(check.windows_powershell()), "-NoProfile", "-NonInteractive", "-STA",
                           "-Command", script], creationflags=subprocess.CREATE_NO_WINDOW) as document:
        try:
            yield document
        finally:
            if document.poll() is None:
                document.terminate()
                document.wait(timeout=5)


def controls(driver, process, read):
    def owns_foreground(window):
        front = driver.foreground()
        # An open menu can have a window of its own; the file dialog is one the window waits for.
        menu = front != window and driver.kind(front) != "#32770" and driver.user32.GetAncestor(front, 3) == window
        return window and (front == window or menu) and driver.owner(window) == process.pid

    def require_foreground(window):
        if not owns_foreground(window):
            front = driver.foreground()
            whose = f"Ibis's {driver.title(front)!r} ({driver.kind(front)}), not {driver.title(window)!r}," if driver.owner(front) == process.pid else driver.kind(front) or "no window"
            raise check.Refused(f"The check stopped before acting on a window outside Ibis: {whose} was in front")

    def press(window, *keys, runs=False):
        require_foreground(window)
        driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)], runs=runs)

    def act(window, action, **options):
        require_foreground(window)
        return read(window, action=action, **options).get("ready")

    def file_dialog():
        candidate = driver.foreground()
        return candidate if owns_foreground(candidate) and driver.kind(candidate) == "#32770" else None

    def file_name(path):
        dialog = wait(process, file_dialog, "the native document picker")
        press(dialog, 0x12, 0x4E)  # Alt+N focuses File name in the English Windows dialog.
        wait(process, lambda: act(dialog, "HomeDocumentDialog"), "the file-name field")
        press(dialog, check.CTRL, 0x41)
        require_foreground(dialog)
        driver.text(str(path))
        press(dialog, check.ENTER)

    return require_foreground, press, act, file_name


def welcome_tour(driver, process, read, welcome, library, capture, *, shortcut=None):
    """Walk the real introduction with an empty profile. Only the new file leaves practice."""
    require, press, _, file_name = controls(driver, process, read)
    say = check.native_check.say
    before = driver.user32.GetClipboardSequenceNumber()

    def find(identifier, *, focus=False):
        return read(welcome, action="HomeReviewControl", reviewQuery={"id": identifier, "focus": focus})

    def button(identifier, message, *, invoke=True):
        def matches():
            item = find(identifier, focus=invoke)
            return item.get("name") == say(message) and (not invoke or item.get("focused"))
        wait(process, matches, message)
        if invoke:
            press(welcome, check.ENTER)

    def sentence(moment, part):
        wait(process, lambda: part in find("Sentence" + moment).get("name", ""), f"{part} on the page")

    button("PlaceWord", "settings-welcome-writing-word", invoke=False)
    wait(process, lambda: find("PlaceWord").get("focused"), "initial Word focus")
    wait(process, lambda: "(Shannon, 1948)" in find("SampleSentence").get("name", ""), "one sample page")
    capture("welcome")
    button("PlaceWord", "settings-welcome-writing-word")
    button("Next", "app-tray-open", invoke=False)
    capture("welcome-practice")
    button("Alternative", "welcome-skip")
    button("Next", "welcome-not-now", invoke=False)
    button("Back", "onboarding-back")

    for moment, query, preview, next_message in (
            ("Cite", "Shannon", "(Shannon, 1948)", "welcome-cite-next"),
            ("Page", "Turing 433", "(Turing, 1950, p. 433)", "onboarding-next")):
        if shortcut:
            # The previous Next returns before the engine has opened the new
            # practice step. Only then does Welcome accept the shortcut.
            button("Next", "app-tray-open", invoke=False)
            press(welcome, *shortcut)
        else:
            button("Next", "app-tray-open")
        picker = show_window(driver, process, "Ibis Picker")
        wait(process, lambda: read(picker).get("focus") == "Search", "practice search")
        require(picker)
        driver.text(query)
        wait(process, lambda: read(picker).get("preview") == preview, "sample preview")
        if shortcut:
            press(picker, check.ENTER, runs=True)
        else:
            wait(process, lambda: read(picker, action="PracticeOnPage", reviewQuery={
                "preview": preview}).get("ready"), "Practice Citation")
        wait(process, lambda: picker not in driver.windows() and driver.foreground() == welcome, "return to Welcome")
        sentence(moment, preview)
        capture("welcome-landed" if moment == "Cite" else "welcome-page")
        button("Next", next_message)

    button("Next", "welcome-set-up", invoke=False)
    wait(process, lambda: find("Reference1").get("name"), "two references")
    capture("welcome-style")
    wait(process, lambda: find("Styles", focus=True).get("focused"), "style selector")
    # The APA references can arrive before the engine finishes formatting IEEE.
    # Open the list so UI Automation can see when that choice becomes enabled.
    press(welcome, 0x20)  # Space
    ieee = say("welcome-style-ieee")
    wait(process, lambda: read(welcome, action="HomeReviewControl", reviewQuery={
        "name": ieee}).get("name") == ieee, "IEEE available")
    press(welcome, 0x28)  # Down to IEEE
    press(welcome, check.ENTER)
    sentence("Cite", "[1]")
    sentence("Page", "[2, p. 433]")
    capture("welcome-ieee")
    if driver.user32.GetClipboardSequenceNumber() != before:
        raise AssertionError("Practice changed the clipboard")
    button("Next", "welcome-set-up")
    button("Next", "welcome-not-now", invoke=False)
    wait(process, lambda: read(welcome, action="HomeReviewControl", reviewQuery={
        "name": say("home-start-references")}).get("name"), "library choices")
    capture("welcome-library")
    wait(process, lambda: read(welcome, action="HomeReviewControl", reviewQuery={
        "name": say("home-start-references"), "focus": True}).get("focused"), "Start a References File in Welcome")
    press(welcome, check.ENTER)
    file_name(library)
    wait(process, library.is_file, "new references file")
    wait(process, lambda: read(welcome, action="HomeReviewControl", reviewQuery={"name": library.stem}).get("name"),
         "the new file as the library")
    button("Next", "onboarding-next", invoke=False)
    capture("welcome-chosen")
    button("Next", "onboarding-next")
    button("Next", "settings-welcome-finish", invoke=False)
    capture("welcome-ready")
    button("Next", "settings-welcome-finish")
    wait(process, lambda: welcome not in driver.windows(), "Done")


def capture(executable, scenario, theme, output, module, driver, document):
    identifier = scenario["id"]
    cli = executable.with_name("ibis.exe")
    with check.TestProfile(prefix="ibis-winui-shots-") as profile:
        environment = check.profile_environment(profile, shots=True)
        for key, value in (("appearance", theme), ("output", REVIEW["format"]),
                           ("interface_language", "en-US"), ("paste", "false")):
            subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                           check=True, capture_output=True, timeout=20,
                           creationflags=subprocess.CREATE_NO_WINDOW)
        if identifier == "preview-link":
            # The gallery's usual Tidal Notebook.bib already attaches the PDF.
            library = Path(profile) / "Unlinked.bib"
            library.write_text("@book{tidal,title={The Tidal Notebook},author={Lee, Ada},year={2026}}", encoding="utf-8")
            check.save_fixture(cli, library, environment)
            pdf = check.ROOT / "fixtures/native-macos/tidal-notebook.pdf"
            with check.open_picker(executable, environment, module, driver, "--preview", str(pdf)) as (process, automation):
                read = check.picker_snapshot(process, automation)
                require, press, act, _ = controls(driver, process, read)

                # The title changes as the document loads. Bring the owned Reader
                # forward before expecting its viewport to have keyboard focus.
                def viewport(handle):
                    return read(handle, action="HomeReviewControl", reviewQuery={"id": "Viewport", "windowOnly": True})

                window = show_window(driver, process, "Preview", matches=lambda handle: "focused" in viewport(handle))
                wait(process, lambda: driver.foreground() == window and viewport(window).get("focused"),
                     "keyboard focus on the PDF in the foreground Reader")
                press(window, check.CTRL, 0x46)
                wait(process, lambda: read(window, action="HomeReviewControl", reviewQuery={
                    "id": "FindField", "windowOnly": True}).get("focused"), "Ctrl+F to focus Find in the Reader")
                press(window, check.ESCAPE)
                wait(process, lambda: viewport(window).get("focused"), "Escape to return focus to the PDF")
                for button in ("MoreButton", "PreviewLink"):
                    wait(process, lambda: read(window, action="HomeReviewControl", reviewQuery={
                        "id": button, "focus": True, "windowOnly": button == "MoreButton"}).get("focused"), button)
                    press(window, check.ENTER)
                wait(process, lambda: act(window, "SearchReaderLink"), "Tidal Notebook proposal")
                require(window)
                capture_window(window, process.pid, output / theme / "preview-link.png")
            return
        if scenario["library"] == "ready":
            check.save_fixture(cli, check.ROOT / REVIEW["fixture"], environment)
        elif scenario["library"] == "missing":
            moved = Path(profile) / "Moved library.csljson"
            moved.write_bytes((check.ROOT / REVIEW["fixture"]).read_bytes())
            check.save_fixture(cli, moved, environment)
            moved.unlink()

        show_window(driver, document, DOCUMENT_TITLE)
        with check.open_picker(executable, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            def send(keys):
                if driver.foreground() != window or driver.owner(window) != process.pid:
                    raise check.Refused("Ibis left the foreground, so the screenshot run sent no more keys")
                keys()

            def press(*keys):
                send(lambda: driver.send([(key, False) for key in keys] +
                                         [(key, True) for key in reversed(keys)]))

            def search_is(query, *, ready=False, stale=None, empty=False, chosen=None):
                state = read(window, reviewQuery=query)
                if state.get("focus") != "Search" or not state.get("reviewQuery"):
                    return False
                if (ready or chosen) and state.get("preview") in (None, "", "unavailable", stale):
                    return False
                if empty and (not state.get("EmptyPrimary") or not state.get("EmptySecondary")
                              or state.get("preview") != "unavailable"):
                    return False
                # Shift+Enter clears the search. The shelf gains a count badge only with the second item.
                if chosen is not None and chosen > 1 and state.get("references") != chosen:
                    return False
                return True

            def search(query):
                press(check.CTRL, 0x41)
                send(lambda: driver.text(query))

            if identifier == "welcome":
                window = show_window(driver, process, "Welcome to Ibis")

                def picture(name):
                    if driver.owner(window) != process.pid:
                        raise check.Refused("Welcome closed before capture")
                    capture_window(window, process.pid, output / theme / f"{name}.png")
                    original = driver.resize(window, 560, 460)
                    capture_window(window, process.pid, output / theme / f"{name}-small.png")
                    if name == "welcome":
                        press(0x25)
                        wait(process, lambda: read(window, action="HomeReviewControl", reviewQuery={
                            "id": "PlaceGoogleDocs"}).get("focused"), "Google Docs to the left of Word")
                        press(0x28)  # Down moves to the first button on the second row.
                        wait(process, lambda: read(window, action="HomeReviewControl", reviewQuery={
                            "id": "PlaceMarkdown"}).get("focused"), "Markdown below Google Docs")
                        wait(process, lambda: "[@shannon1948]" in read(window, action="HomeReviewControl",
                            reviewQuery={"id": "SampleSentence"}).get("name", ""), "Markdown sample")
                    if name in ("welcome-style", "welcome-ieee"):
                        wait(process, lambda: read(window, action="WelcomeReferences").get("ready"), "reference list")
                        capture_window(window, process.pid, output / theme / f"{name}-scrolled.png")
                    driver.resize(window, *original)

                welcome_tour(driver, process, read, window, Path(environment["HOME"]) / "Lanterns.bib", picture)
                return
            elif identifier == "missing-library":
                window = show_window(driver, process, "Ibis Picker")
                for action in ("fix-picker-native-locate-file", "repair-ChooseLibrary"):
                    wait(process, lambda: read(window, action="HomeReviewControl", reviewQuery={
                        "id": action, "windowOnly": True}).get("name"), action)
                wait(process, lambda: read(window).get("focus") == "Search", "recovery to leave Search ready")
            else:
                window = show_window(driver, process, "Ibis Picker")
                wait(process, lambda: search_is(""), "the picker's empty search")
                for count, term in enumerate(scenario.get("add", []), 1):
                    previous = read(window).get("preview") if count > 1 else None
                    search(term)
                    wait(process, lambda: search_is(term, ready=True, stale=previous), f"the citation preview for {term}")
                    press(check.SHIFT, check.ENTER)
                    wait(process, lambda: search_is("", chosen=count), f"{count} chosen references")
                for term in scenario.get("queries", [scenario.get("query", "")]):
                    if term:
                        search(term)
                        no_matches = identifier == "no-matches" and term == scenario["queries"][-1]
                        wait(process, lambda: search_is(term, ready=not no_matches, empty=no_matches),
                             f"search results for {term}")
                if identifier == "chosen":
                    if read(window).get("chosenOpen"):
                        raise AssertionError("Adding a paper opened the citation shelf")
                    capture_window(window, process.pid, output / theme / "folded.png")
                    if not read(window, action="CitationPreviewButton").get("chosen"):
                        raise check.Refused("The shelf could not be opened")
                    wait(process, lambda: read(window).get("chosenOpen"), "the chosen references")
                if scenario.get("openCitation"):
                    # The shelf button expands the list. Ctrl+L opens the citation editor directly.
                    if not search_is(scenario["query"], ready=True):
                        raise check.Refused("Search lost focus before opening Citation Details")
                    press(check.CTRL, 0x4C)
                    wait(process, lambda: read(window).get("details"), "Citation Details")
                if "formatQuery" in scenario:
                    press(check.CTRL, check.SHIFT, 0x46)

                    def format_state():
                        return read(window, action="ReadFormatPreview", reviewQuery={"choice": "chicago-author-date"})

                    wait(process, lambda: format_state().get("searchFocused"), "format search focus")
                    press(check.CTRL, 0x41)
                    send(lambda: driver.text(scenario["formatQuery"]))
                    wait(process, lambda: (state := format_state()).get("query") == scenario["formatQuery"]
                         and state.get("highlight") and state.get("preview", {}).get("Sentence") and state.get("beside"),
                         "the Chicago sample beside the format list")
                if "actionQuery" in scenario:
                    def commands_ready(query):
                        state = read(window, reviewQuery=query)
                        return state.get("focus") == "MenuFilter" and state.get("reviewQuery") and state.get("results")

                    press(check.CTRL, 0x4B)
                    wait(process, lambda: commands_ready(""), "the Commands search")
                    if scenario["actionQuery"]:
                        search(scenario["actionQuery"])
                    wait(process, lambda: commands_ready(scenario["actionQuery"]), "the Commands list")
                if page := SETTINGS_PAGES.get(identifier):
                    press(check.CTRL, 0xBC)  # Ctrl+comma
                    window = show_window(driver, process, "Ibis Settings")

                    def settings_page():
                        if driver.foreground() != window or driver.owner(window) != process.pid:
                            raise check.Refused("Settings left the foreground before page selection")
                        return read(window, settingsPage=page).get("settings")

                    wait(process, settings_page, f"{page} settings")

            picture = output / theme / f"{identifier}.png"
            # A window can lose the foreground while its page loads; bring it back to capture it.
            if driver.foreground() != window:
                driver.bring_forward(window)
                wait(process, lambda: driver.foreground() == window, f"{identifier} back in the foreground")
            capture_window(window, process.pid, picture)
            print(f"{theme}/{identifier}.png", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("out", type=Path, help="directory for light and dark PNGs")
    parser.add_argument("--only", nargs="+", choices=sorted(SUPPORTED), metavar="ID")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI gallery runs on a Windows desktop")
    executable = args.app.resolve()
    if executable.name != "IbisPicker.exe" or not executable.is_file() or not executable.with_name("ibis.exe").is_file():
        parser.error("pass the staged IbisPicker.exe with its engine beside it")
    check.require_picker_closed()
    module = check.load_driver()
    driver = module.Windows()
    with check.native_check.desktop_lock(), review_document() as document:
        for scenario in [*REVIEW["scenarios"], {"id": "preview-link"}]:
            if scenario["id"] in SUPPORTED and (not args.only or scenario["id"] in args.only):
                for theme in ("light", "dark"):
                    capture(executable, scenario, theme, args.out.resolve(), module, driver, document)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows review capture failed: {error}")
