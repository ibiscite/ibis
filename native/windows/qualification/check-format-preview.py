"""Check the WinUI format popover's sample pages, highlights, and dismissal."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic

from shots import DOCUMENT_TITLE, REVIEW, capture_window, check, review_document, show_window, wait


APA = "(Okafor & Lin, 2019)"
CHICAGO = "(Okafor and Lin 2019)"
CHICAGO_EDITION = "Chicago Manual of Style 16th edition (author-date)"
CHICAGO_EDITION_ID = "chicago-author-date-16th-edition"
CHICAGO_ARCHIVE = "Chicago Manual of Style 18th edition (author-date, archival references with place first"
CHICAGO_VARIANTS = (
    ("chicago-author-date-archive-place-first", f"{CHICAGO_ARCHIVE})"),
    ("chicago-author-date-archive-place-first-no-url", f"{CHICAGO_ARCHIVE}, without URLs)"),
)
KEY = "okafor2019"
PANDOC = f"[@{KEY}]"
PAIR = "(Lindqvist, 2018; Okafor & Lin, 2019)"
SENTENCE = "Harbor towns kept their own tide tables long after printed almanacs arrived"
ARTICLE = "Shorelines in motion: sediment, memory and the invented coast"
JOURNAL = "Journal of Imaginary Coasts"
SECOND_TITLE = "Lantern gardens and the rhythm of imaginary cities"
SCENARIO = next(scenario for scenario in REVIEW["scenarios"] if scenario["id"] == "format-popover")


def exercise(app, environment, module, driver, pictures):
    with check.open_picker(app, environment, module, driver) as (process, automation):
        window = show_window(driver, process, "Ibis Picker")
        read = check.picker_snapshot(process, automation)

        def require_foreground():
            if driver.foreground() != window or driver.owner(window) != process.pid:
                raise check.Refused("The format check lost the picker foreground")

        def popover(query=None, choice=None):
            require_foreground()
            return read(window, action="ReadFormatPreview", reviewQuery=dict(query=query, choice=choice))

        def press(*keys):
            require_foreground()
            driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])

        wait(process, lambda: read(window).get("focus") == "Search", "picker search focus")
        require_foreground()
        driver.text(SCENARIO["query"])

        def main_citation():
            state = read(window, reviewQuery=SCENARIO["query"])
            if state.get("reviewQuery") and state.get("preview") == APA:
                return state["preview"]

        citation = wait(process, main_citation, "the fixture selection and main citation")
        print(f"Picker search had keyboard focus and received {SCENARIO['query']!r}: {citation}", flush=True)
        original = popover()["format"]

        def open_popover():
            press(check.CTRL, check.SHIFT, 0x46)
            wait(process, lambda: popover().get("open"), "the format chooser")

        def escape_keeps_format(expected_format=original, expected_citation=citation):
            press(check.ESCAPE)
            wait(process, lambda: popover().get("open") is False, "Escape to close the format popover")
            after = popover()["format"]
            after_citation = read(window).get("preview")
            if (after, after_citation) != (expected_format, expected_citation):
                raise AssertionError(f"Escape changed the main citation: {expected_format!r} to {after!r}, {after_citation!r}")
            wait(process, lambda: read(window).get("focus") == "Search", "picker search focus after Escape")
            print(f"Escape returned focus to picker search and kept {after!r} and {after_citation!r}", flush=True)

        def scroll_to_bottom():
            for _ in range(8):
                if popover().get("pageFocused"):
                    break
                press(check.TAB)
            else:
                raise AssertionError("Tab did not reach the scrollable format preview")
            press(0x23)  # End

            def bottom():
                state = popover()
                if state.get("scrollPercent") is not None and state["scrollPercent"] >= 100:
                    return state["preview"]

            return wait(process, bottom, "End to reach the bottom of the sample")

        def capture(state):
            if pictures is not None:
                capture_window(window, process.pid, pictures / f"preview-{state}.png")

        def preview_choice(name, format_id, expected_sentence, heading=None, *, query=None, shots=True):
            state = {}

            def highlighted():
                nonlocal state
                state = popover(query or name, format_id)
                preview = state.get("preview", {})
                if state.get("highlight") == name and preview.get("Sentence") == expected_sentence:
                    return preview

            try:
                preview = wait(process, highlighted, f"the {name} highlight and sample sentence")
            except AssertionError as error:
                raise AssertionError(f"{error}. Last popover state: {state}") from None
            if shots:
                capture(format_id)
            if heading:
                entry = preview.get("Bibliography", "")
                if preview.get("Heading") != heading or ARTICLE.casefold() not in entry.casefold() or JOURNAL not in entry:
                    raise AssertionError(f"{name} should show {heading} and the journal article: {preview}")
            elif "Heading" in preview or "Bibliography" in preview:
                raise AssertionError(f"{name} should have no bibliography block: {preview}")
            if format_id != "chicago-notes-bibliography" and "Note" in preview:
                raise AssertionError(f"{name} should have no footnote: {preview}")
            print(f"{name}: {preview}", flush=True)
            return preview

        def highlight_with_down(name, format_id):
            for _ in range(12):
                if popover(choice=format_id).get("highlight") == name:
                    return
                press(0x28)  # Down in the search field moves the list highlight.
            raise AssertionError(f"Down did not reach {name} from the chicago search")

        def format_action(action, **options):
            require_foreground()
            return read(window, action=action, reviewQuery=options).get("chosen")

        def choose_option(menu, choice, query=""):
            open_popover()
            if query:
                wait(process, lambda: popover(query).get("query") == query, f"format filter {query}")
            wait(process, lambda: format_action("FormatOption", menu=menu, choice=choice), choice)
            wait(process, lambda: read(window).get("focus") == "Search" and popover().get("ready"),
                 f"back to references after {choice}")

        settings, = Path(environment["IBIS_CONFIG_DIR"]).glob("*/settings.json")
        choose_option("Project Name", "Field Guide")
        wait(process, lambda: read(window).get("preview") == PANDOC, "the project's Pandoc format")
        choose_option("Project Name", "No Project")
        wait(process, lambda: main_citation() == APA, "APA after clearing the project")
        for choice, expected in (("Français (France)", "fr-FR"), ("Use the style’s language", None)):
            choose_option("Citation language", choice, "fr-FR")
            wait(process, lambda: json.loads(settings.read_text(encoding="utf-8")).get("citation_locale") == expected,
                 f"{choice} saved in the test profile")

        # A directory in place of the settings side file blocks writes but leaves the saved menu readable.
        open_popover()
        wait(process, lambda: popover("APA", "apa").get("highlight") == "APA", "APA ready to pin")
        if popover().get("saveError"):
            raise AssertionError("Unexpected save error before pinning")
        blocked = settings.with_suffix(".json.tmp")
        blocked.mkdir()
        try:
            wait(process, lambda: format_action("PinAPA"), "pin APA")
            wait(process, lambda: popover().get("saveError") and popover(choice="apa").get("highlight") == "APA",
                 "a visible pin refusal inside the refreshed chooser")
        finally:
            blocked.rmdir()
        escape_keeps_format()

        open_popover()
        preview_choice("APA", "apa", f"{SENTENCE} {APA}.", "References")
        wait(process, lambda: popover().get("searchFocused"), "format search focus")
        press(check.CTRL, 0x41)  # Ctrl+A
        require_foreground()
        driver.text(SCENARIO["formatQuery"])
        wait(process, lambda: popover().get("query") == SCENARIO["formatQuery"], "the typed Chicago format query")
        print(f"Format search had keyboard focus and received {SCENARIO['formatQuery']!r}", flush=True)
        preview_choice("Chicago (author-date)", "chicago-author-date", f"{SENTENCE} {CHICAGO}.",
                       "References", query=SCENARIO["formatQuery"])
        for format_id, name in CHICAGO_VARIANTS:
            highlight_with_down(name, format_id)
            preview_choice(name, format_id, f"{SENTENCE} {CHICAGO}.", "References", query=SCENARIO["formatQuery"])
        preview_choice("Chicago (notes)", "chicago-notes-bibliography", f"{SENTENCE}1.", "Bibliography")
        footnote = scroll_to_bottom().get("Note", "")
        if not footnote.startswith("1 Adaeze Okafor and Wei Lin") or ARTICLE.casefold() not in footnote.casefold():
            raise AssertionError(f"Chicago should show the cited article as note 1: {footnote!r}")
        capture("chicago-footnote")
        print(f"Tab and End reached the Chicago footnote: {footnote}", flush=True)
        escape_keeps_format()

        open_popover()
        preview_choice("Pandoc", "pandoc", f"{SENTENCE} {PANDOC}.")

        def assert_empty(state):
            if not state.get("open") or not state.get("empty") or state.get("preview"):
                raise AssertionError(f"The empty format list showed a stale preview: {state}")

        def no_formats():
            def empty_filter():
                state = popover("zzznomatchingformat")
                return state if state.get("empty") else None

            assert_empty(wait(process, empty_filter, "the No matching formats heading"))
            through = monotonic() + 1

            def check_no_preview():
                state = popover()
                if state.get("transient"):
                    return False
                assert_empty(state)
                return monotonic() >= through

            wait(process, check_no_preview, "the empty list to stay clear of the preview")
            print("No matching formats: no visible preview", flush=True)

        no_formats()
        capture("no-matches")

        too_long = "x" * 4097

        def format_search_refused():
            state = popover(too_long)
            if not state.get("searchError"):
                return False
            if state.get("empty") or state.get("preview"):
                raise AssertionError(f"A refused search showed results or the empty state: {state}")
            return True

        wait(process, format_search_refused, "the format search refusal inside the popover")

        preview_choice("Pandoc", "pandoc", f"{SENTENCE} {PANDOC}.", shots=False)
        escape_keeps_format()

        open_popover()
        wait(process, lambda: popover().get("searchFocused"), "format search focus after reopening")
        require_foreground()
        driver.text(SCENARIO["formatQuery"])
        wait(process, lambda: popover(choice="chicago-author-date").get("highlight"), "the Chicago search results")
        highlight_with_down(CHICAGO_EDITION, CHICAGO_EDITION_ID)
        press(0x26)  # Up should leave the bundled row, and Down should return to it.
        if popover(choice=CHICAGO_EDITION_ID).get("highlight"):
            raise AssertionError(f"Up did not move away from {CHICAGO_EDITION}")
        press(0x28)
        preview_choice(CHICAGO_EDITION, CHICAGO_EDITION_ID, f"{SENTENCE} {CHICAGO}.",
                       "References", query=SCENARIO["formatQuery"], shots=False)
        preview_choice(CHICAGO_EDITION, CHICAGO_EDITION_ID, f"{SENTENCE} {CHICAGO}.",
                       "References", query="chicag", shots=False)
        press(check.ENTER)  # Enter uses the highlighted format once.

        def applied_edition():
            state = popover()
            if not state.get("open") and CHICAGO_EDITION in state.get("format", "") and read(window).get("preview") == CHICAGO:
                return state["format"]

        applied = wait(process, applied_edition, "Enter to use the bundled edition once")
        print(f"Down, Up and Down highlighted {CHICAGO_EDITION}; Enter used it once: {CHICAGO}", flush=True)
        open_popover()
        preview_choice(CHICAGO_EDITION, CHICAGO_EDITION_ID, f"{SENTENCE} {CHICAGO}.", "References", shots=False)
        if popover(choice=CHICAGO_EDITION_ID).get("choiceStatus") != "In citation":
            raise AssertionError(f"The current format was not marked on {CHICAGO_EDITION}")
        no_formats()
        escape_keeps_format(applied, CHICAGO)

        open_popover()
        preview_choice("APA", "apa", f"{SENTENCE} {APA}.", "References", shots=False)
        press(check.ENTER)
        wait(process, lambda: read(window).get("preview") == APA, "APA restored for the two-reference preview")
        wait(process, lambda: read(window).get("focus") == "Search", "search focus after closing the popover")
        press(check.SHIFT, check.ENTER)
        wait(process, lambda: read(window, reviewQuery="").get("reviewQuery"), "the first reference to be chosen")
        require_foreground()
        driver.text("lantern gardens")
        wait(process, lambda: read(window).get("preview") == PAIR, "the two-reference APA citation")
        press(check.SHIFT, check.ENTER)
        wait(process, lambda: read(window).get("references") == 2, "both references to be chosen")

        open_popover()
        preview = preview_choice("APA", "apa", f"{SENTENCE} {PAIR}.", "References", shots=False)
        entries = preview["Bibliography"].splitlines()
        if (len(entries) != 2 or SECOND_TITLE.casefold() not in entries[0].casefold() or
                ARTICLE.casefold() not in entries[1].casefold()):
            raise AssertionError(f"APA should show a separate bibliography paragraph for each reference: {entries}")
        capture("apa-two-references")
        percent = popover().get("scrollPercent")
        if percent is not None and percent >= 0:
            scroll_to_bottom()
            capture("apa-two-references-bottom")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="capture light and dark popovers for review of italics and layout")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI journey runs in an interactive Windows session")
    app = args.app.resolve()
    cli = app.with_name("ibis.exe")
    if app.name != "IbisPicker.exe" or not app.is_file() or not cli.is_file():
        parser.error("pass the staged IbisPicker.exe with its engine beside it")

    check.require_picker_closed()
    module = check.load_driver()
    driver = module.Windows()
    with review_document() as document:
        for theme in ("light", "dark") if args.shots else ("light",):
            print(f"{theme} format popover", flush=True)
            with tempfile.TemporaryDirectory(prefix="ibis-winui-format-preview-") as profile:
                environment = dict(os.environ, IBIS_CONFIG_DIR=profile, IBIS_TEST_PROFILE=os.environ.get("IBIS_TEST_PROFILE", "1"))
                environment.pop("IBIS_PSEUDO_LANGUAGE", None)
                for key, value in (("interface_language", "en-US"), ("output", "apa"),
                                   ("appearance", theme), ("paste", "false")):
                    subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                                   check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
                # Keep the gallery's article and give the test copy a Pandoc citation key.
                records = json.loads((check.ROOT / REVIEW["fixture"]).read_text(encoding="utf-8"))
                next(record for record in records if record["id"] == KEY)["citation-key"] = KEY
                fixture = Path(profile) / "format-preview.csljson"
                fixture.write_text(json.dumps(records), encoding="utf-8")
                check.save_fixture(cli, fixture, environment)
                subprocess.run([str(cli), "projects", "create", "Field Guide", "--format", "pandoc"],
                               cwd=cli.parent, env=environment, check=True, capture_output=True, timeout=20,
                               creationflags=subprocess.CREATE_NO_WINDOW)
                show_window(driver, document, DOCUMENT_TITLE)
                exercise(app, environment, module, driver, args.shots.resolve() / theme if args.shots else None)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows format preview check failed: {error}")
