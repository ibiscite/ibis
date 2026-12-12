"""Capture shared picker, Settings, Welcome, and Home review states on a Windows desktop."""
import argparse
from contextlib import contextmanager
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from time import monotonic, sleep


def load_check(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


check = load_check("check-picker")
REVIEW = json.loads((check.ROOT / "fixtures/review-scenarios.json").read_text(encoding="utf-8"))
EXTRA = (
    "settings-picker", "settings-shortcuts", "settings-backup-folder", "settings-updates",
    "settings-obsidian", "settings-citation-history", "home", "home-cited", "home-tidy",
)
SCENARIOS = [*REVIEW["scenarios"], *(dict(id=identifier, library="ready") for identifier in EXTRA)]
SUPPORTED = {scenario["id"] for scenario in SCENARIOS}
DOCUMENT_TITLE = "Ibis Review Document"
CITED_TITLE = "Lantern gardens and the rhythm of imaginary cities"
DOWN = 0x28


def wait(process, condition, description, *, interval=.2):
    deadline = monotonic() + 20
    while monotonic() < deadline:
        if process.poll() is not None:
            raise AssertionError(f"Ibis exited while waiting for {description} (exit {process.returncode})")
        if result := condition():
            return result
        sleep(interval)
    raise AssertionError(f"Timed out waiting for {description}")


def show_window(driver, process, title):
    def visible():
        return next((item for item in driver.windows()
                     if driver.owner(item) == process.pid and driver.title(item) == title), None)

    window = wait(process, visible, title)
    if driver.foreground() != window:
        driver.bring_forward(window)
    wait(process, lambda: driver.foreground() == window, f"{title} in the foreground")
    return window


def capture_window(window, owner, picture, *, include_popups=False):
    picture.parent.mkdir(parents=True, exist_ok=True)
    helper = Path(__file__).with_name("capture-window.ps1")
    options = ["-IncludePopups"] if include_popups else []
    subprocess.run([str(check.windows_powershell()), "-NoProfile", "-NonInteractive", "-File", str(helper),
                    "-Handle", str(window), "-Owner", str(owner), "-Output", str(picture), *options],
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


def set_options(cli, environment, options):
    for key, value in options:
        subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                       check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)


def prepare_profile(cli, scenario, theme, profile, environment):
    set_options(cli, environment, (("appearance", theme), ("output", REVIEW["format"]),
                                    ("interface_language", "en-US"), ("paste", "false")))
    identifier = scenario["id"]
    fixture = check.ROOT / REVIEW["fixture"]
    if identifier == "home":
        manuscript = check.ROOT / "fixtures/manuscripts"
        shutil.copyfile(manuscript / "lanterns.qmd", profile / "lanterns.qmd")
        fixture = profile / "References.bib"
        shutil.copyfile(manuscript / "lanterns.bib", fixture)
        set_options(cli, environment, (("online_actions", "true"), ("online_services", "[]")))
    elif identifier == "home-tidy":
        fixture = profile / "Invented.bib"
        shutil.copyfile(check.ROOT / "fixtures/manuscripts/untidy.bib", fixture)

    if scenario["library"] == "ready":
        check.save_fixture(cli, fixture, environment)
    elif scenario["library"] == "missing":
        moved = profile / "Moved library.csljson"
        shutil.copyfile(fixture, moved)
        check.save_fixture(cli, moved, environment)
        moved.unlink()

    if identifier in ("home-cited", "settings-citation-history"):
        set_options(cli, environment, (("recent_citations", "true"),))
        load_check("check-cited").seed_history(cli, environment, "notepad.exe", "lantern gardens", "lindqvist2018")
    elif identifier == "settings-backup-folder":
        folder = profile / "Cloud" / "Ibis"
        folder.mkdir(parents=True)
        other = dict(environment, IBIS_CONFIG_DIR=str(profile / "other"))
        set_options(cli, other, (("backup_folder", str(folder)), ("show_tips", "false"), ("row_year", "false")))
        set_options(cli, environment, (("backup_folder", str(folder)),))
    elif identifier == "settings-obsidian":
        vaults = {}
        for number, name in enumerate(("Field Notes", "Thesis"), 1):
            folder = profile / "Vaults" / name
            (folder / ".obsidian").mkdir(parents=True)
            vaults[f"v{number}"] = {"path": str(folder), "ts": number}
        obsidian = Path(environment["APPDATA"]) / "obsidian"
        obsidian.mkdir(parents=True)
        (obsidian / "obsidian.json").write_text(json.dumps({"vaults": vaults}), encoding="utf-8")


def capture(executable, scenario, theme, output, module, driver, document):
    identifier = scenario["id"]
    cli = executable.with_name("ibis.exe")
    with tempfile.TemporaryDirectory(prefix="ibis-winui-shots-") as profile:
        profile = Path(profile)
        environment = dict(os.environ, IBIS_CONFIG_DIR=str(profile), APPDATA=str(profile / "Roaming"),
                           LOCALAPPDATA=str(profile / "Local"), USERPROFILE=str(profile),
                           IBIS_TEST_PROFILE="shots")
        environment.pop("IBIS_PSEUDO_LANGUAGE", None)
        prepare_profile(cli, scenario, theme, profile, environment)

        show_window(driver, document, DOCUMENT_TITLE)
        with check.open_picker(executable, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            def send(keys):
                if driver.foreground() != window or driver.owner(window) != process.pid:
                    raise check.Refused("Ibis left the foreground, so the screenshot run sent no more keys")
                return keys()

            def press(*keys):
                send(lambda: driver.send([(key, False) for key in keys] +
                                         [(key, True) for key in reversed(keys)]))

            def search_is(query, *, ready=False, stale=None, empty=False, chosen=None):
                state = read(window, reviewQuery=query)
                if state.get("focus") != "Search" or not state.get("reviewQuery"):
                    return False
                if ready and state.get("preview") in (None, "", "unavailable", stale):
                    return False
                if empty and (not state.get("empty") or state.get("preview") != "unavailable"):
                    return False
                if chosen == 1 and not state.get("inCitation"):
                    return False
                if chosen is not None and chosen > 1 and state.get("references") != chosen:
                    return False
                return True

            def search(query):
                press(check.CTRL, 0x41)
                send(lambda: driver.text(query))

            def controls(**options):
                return read(window, action="ReviewControls", reviewQuery=options)

            def visible(*names, ids=(), text=""):
                wait(process, lambda: all(controls(names=names, ids=ids, text=text).values()),
                     ", ".join(item for item in (*names, *ids, text) if item))

            def focus_and_press(control):
                wait(process, lambda: send(lambda: controls(focus=control).get("focused")), f"focus on {control}")
                press(check.ENTER)

            def settings_search(label):
                def state(**options):
                    return read(window, action="SettingsSearch", reviewQuery=options)

                for _ in range(18):
                    if state().get("searchFocused"):
                        break
                    press(check.TAB)
                else:
                    raise AssertionError("Tab did not reach Search Settings")
                search(label)
                wait(process, lambda: state(suggestion=label).get("suggestion"), f"the {label} settings result")
                press(DOWN)
                press(check.ENTER)

            if identifier == "welcome":
                window = show_window(driver, process, "Welcome to Ibis")
            else:
                window = show_window(driver, process, "Ibis Picker")
                if identifier != "missing-library":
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
                    sleep(1)
                if identifier == "format-popover":
                    press(check.CTRL, check.SHIFT, 0x46)

                    def popover():
                        return read(window, action="ReadFormatPreview", reviewQuery={"choice": "chicago-author-date"})

                    wait(process, lambda: popover().get("searchFocused"), "format search focus")
                    search(scenario["formatQuery"])

                    def chicago():
                        state = popover()
                        return (state.get("highlight") == "Chicago (author-date)"
                                and "(Okafor and Lin 2019)" in state.get("preview", {}).get("Sentence", ""))

                    wait(process, chicago, "the Chicago author-date preview")
                elif identifier == "palette":
                    press(check.CTRL, 0x4B)
                    visible("Search commands")
                elif identifier == "peek":
                    press(check.CTRL, 0x49)
                    visible("Rendered in APA", "Bibliography")
                elif identifier == "missing-library":
                    visible("Find File…", text="Moved library")
                elif identifier.startswith("settings-"):
                    press(check.CTRL, 0xBC)  # Ctrl+comma
                    window = show_window(driver, process, "Ibis Settings")
                    page = "Picker" if identifier == "settings-picker" else "General"
                    wait(process, lambda: read(window, settingsPage=page).get("settings"), f"{page} settings")
                    if identifier == "settings-shortcuts":
                        settings_search("Why This Format?")
                        visible("Why This Format?")
                    elif identifier == "settings-backup-folder":
                        settings_search("Backup folder")
                        # Advanced shows the folder and the waiting copy; focusing Apply scrolls the offer into view.
                        wait(process, lambda: send(lambda: controls(focus="Apply · Use these settings here?").get("focused")),
                             "focus on Apply")
                        visible("Apply · Use these settings here?")
                    elif identifier == "settings-obsidian":
                        settings_search("Obsidian")
                        wait(process, lambda: read(window, action="SettingsSearch").get("focus") == "Open Details",
                             "focus on Obsidian's Open Details")
                        press(check.ENTER)
                        visible("Thesis", "Field Notes")
                    elif identifier == "settings-citation-history":
                        settings_search("Clear citation history")
                        # Focus scrolls the row on Privacy and Permissions into view.
                        wait(process, lambda: send(lambda: controls(focus="Clear · Clear citation history").get("focused")),
                             "focus on Clear citation history")
                        visible("Clear · Clear citation history")
                    elif identifier == "settings-updates":
                        settings_search("Check for updates")
                        # The search result lands on General with Updates still folded under More options.
                        focus_and_press("More options")
                        focus_and_press("Check Now")
                        visible("Couldn’t check. Ibis tries again later.")
                elif identifier.startswith("home"):
                    press(check.CTRL, check.SHIFT, 0x4C)
                    window = show_window(driver, process, "Ibis")
                    if identifier == "home":
                        send(lambda: wait(process, lambda: read(window, action="HomeChooseDocument").get("ready"),
                                          "the Choose Document control"))
                        press(check.ENTER)
                        home = window

                        def file_dialog():
                            candidate = driver.foreground()
                            if driver.owner(candidate) == process.pid and driver.kind(candidate) == "#32770":
                                return candidate

                        window = wait(process, file_dialog, "the native document picker")
                        press(0x12, 0x4E)  # Alt+N focuses File name.
                        wait(process, lambda: read(window, action="HomeDocumentDialog").get("ready"), "the file-name field")
                        search(str(profile / "lanterns.qmd"))
                        press(check.ENTER)
                        window = home
                        visible("lanterns.qmd", ids=("ReportNote",), text="clouds2052")
                    else:
                        send(lambda: wait(process, lambda: read(window, action="HomeSelectCited").get("selected"),
                                          "the Cited page"))
                        if identifier == "home-cited":
                            visible(CITED_TITLE, "Export References", ids=("CitedBibliographyText",))
                        else:
                            focus_and_press("TidyFile")
                            visible("Review Changes", text="{DNA}")

            picture = output / theme / f"{identifier}.png"
            # A window can lose the foreground while its page loads; bring it back to capture it.
            if driver.foreground() != window:
                driver.bring_forward(window)
                wait(process, lambda: driver.foreground() == window, f"{identifier} back in the foreground")
            capture_window(window, process.pid, picture, include_popups=identifier in ("format-popover", "peek"))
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
        for scenario in SCENARIOS:
            if not args.only or scenario["id"] in args.only:
                for theme in ("light", "dark"):
                    capture(executable, scenario, theme, args.out.resolve(), module, driver, document)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows review capture failed: {error}")
