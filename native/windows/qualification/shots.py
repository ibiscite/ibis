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


def show_window(driver, process, title):
    def visible():
        return next((item for item in driver.windows()
                     if driver.owner(item) == process.pid and driver.title(item) == title), None)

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
            folder = check.ROOT / "fixtures/native-macos"
            check.save_fixture(cli, folder / "Tidal Notebook.bib", environment)
            with check.open_picker(executable, environment, module, driver,
                                   "--preview", str(folder / "tidal-notebook.pdf")) as (process, automation):
                read = check.picker_snapshot(process, automation)
                window = show_window(driver, process, "Preview")
                wait(process, lambda: read(window, action="OpenReaderLink").get("ready"), "Reader link button")
                wait(process, lambda: read(window, action="SearchReaderLink").get("ready"), "Tidal Notebook proposal")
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
                def welcome_shot(name, page, practiced=False):
                    def ready():
                        state = read(window, action="ReadWelcome")
                        return (state.get("page") == page and state.get("primary")
                                and state.get("practiced") == practiced)
                    wait(process, ready, name)
                    capture_window(window, process.pid, output / theme / f"{name}.png")
                    print(f"{theme}/{name}.png", flush=True)

                welcome_shot("welcome", 1)
                press(check.ENTER)
                welcome_shot("welcome-2", 2)
                press(check.ENTER)
                window = show_window(driver, process, "Ibis Picker")
                wait(process, lambda: search_is(""), "practice search")
                send(lambda: driver.text("Shannon"))
                wait(process, lambda: read(window).get("preview") == "(Shannon, 1948)", "practice preview")
                press(check.ENTER)
                wait(process, lambda: window not in driver.windows(), "practice to close")
                window = show_window(driver, process, "Welcome to Ibis")
                welcome_shot("welcome-landed", 2, practiced=True)
                return
            elif identifier == "missing-library":
                window = show_window(driver, process, "Ibis Picker")
                wait(process, lambda: read(window).get("focus") == "EmptyPrimary", "the library recovery action")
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
                if scenario.get("openCitation"):
                    # Shift+Tab reaches the citation shelf; Return opens it under Search with its list.
                    press(check.SHIFT, check.TAB)
                    press(check.ENTER)
                    wait(process, lambda: read(window).get("details"), "the open citation card")
                if "formatQuery" in scenario:
                    press(check.CTRL, check.SHIFT, 0x46)

                    def format_state():
                        return read(window, action="ReadFormatPreview", reviewQuery={"choice": "chicago-author-date"})

                    wait(process, lambda: format_state().get("searchFocused"), "format search focus")
                    press(check.CTRL, 0x41)
                    send(lambda: driver.text(scenario["formatQuery"]))
                    wait(process, lambda: (state := format_state()).get("query") == scenario["formatQuery"]
                         and state.get("highlight") and state.get("preview", {}).get("Sentence"),
                         "the Chicago sample")
                if "actionQuery" in scenario:
                    press(check.CTRL, 0x4B)
                    wait(process, lambda: search_is(""), "the Commands search")
                    if scenario["actionQuery"]:
                        search(scenario["actionQuery"])
                    wait(process, lambda: search_is(scenario["actionQuery"]) and read(window).get("results"),
                         "the Commands list")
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
    with review_document() as document:
        for scenario in [*REVIEW["scenarios"], {"id": "preview-link"}]:
            if scenario["id"] in SUPPORTED and (not args.only or scenario["id"] in args.only):
                for theme in ("light", "dark"):
                    capture(executable, scenario, theme, args.out.resolve(), module, driver, document)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows review capture failed: {error}")
