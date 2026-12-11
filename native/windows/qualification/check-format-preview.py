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

        def popover(query=None, choice=None, *, action="ReadFormatPreview"):
            require_foreground()
            return read(window, action=action, reviewQuery=dict(query=query, choice=choice))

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
        original = popover()["format"]

        def open_popover():
            wait(process, lambda: popover(action="OpenFormatPreview").get("open"), "the format popover")

        def escape_keeps_format():
            press(check.ESCAPE)
            wait(process, lambda: popover().get("open") is False, "Escape to close the format popover")
            after = popover()["format"]
            after_citation = read(window).get("preview")
            if (after, after_citation) != (original, citation):
                raise AssertionError(f"Escape changed the main citation: {original!r} to {after!r}, {after_citation!r}")
            print(f"Escape kept {after!r} and {after_citation!r}", flush=True)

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

        open_popover()
        preview_choice("APA", "apa", f"{SENTENCE} {APA}.", "References")
        preview_choice("Chicago (author-date)", "chicago-author-date", f"{SENTENCE} (Okafor and Lin 2019).",
                       "References", query=SCENARIO["formatQuery"])
        preview_choice("Chicago (notes)", "chicago-notes-bibliography", f"{SENTENCE}1.", "Bibliography")
        footnote = scroll_to_bottom().get("Note", "")
        if not footnote.startswith("1 Adaeze Okafor and Wei Lin") or ARTICLE.casefold() not in footnote.casefold():
            raise AssertionError(f"Chicago should show the cited article as note 1: {footnote!r}")
        capture("chicago-footnote")
        print(f"Tab and End reached the Chicago footnote: {footnote}", flush=True)
        escape_keeps_format()

        open_popover()
        preview_choice("Pandoc", "pandoc", f"{SENTENCE} {PANDOC}.")

        def empty_filter():
            state = popover("zzznomatchingformat")
            return state if state.get("empty") else None

        empty = wait(process, empty_filter, "the No matching formats heading")
        through = monotonic() + 1

        def assert_empty(state):
            if not state.get("open") or not state.get("empty") or state.get("preview"):
                raise AssertionError(f"The empty format list showed a stale preview: {state}")

        def check_no_preview():
            state = popover()
            if state.get("transient"):
                return False
            assert_empty(state)
            return monotonic() >= through

        assert_empty(empty)
        wait(process, check_no_preview, "the empty list to stay clear of the preview")
        print("No matching formats: no visible preview", flush=True)
        capture("no-matches")

        preview_choice("Pandoc", "pandoc", f"{SENTENCE} {PANDOC}.", shots=False)
        escape_keeps_format()

        wait(process, lambda: read(window).get("focus") == "Search", "search focus after closing the popover")
        press(check.SHIFT, check.ENTER)
        wait(process, lambda: read(window, reviewQuery="").get("reviewQuery"), "the first reference to be chosen")
        require_foreground()
        driver.text("lantern gardens")
        wait(process, lambda: read(window).get("preview") == PAIR, "the two-reference APA citation")
        press(check.SHIFT, check.ENTER)
        wait(process, lambda: read(window).get("references") == "2 chosen", "both references to be chosen")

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
                environment = dict(os.environ, IBIS_CONFIG_DIR=profile)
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
                show_window(driver, document, DOCUMENT_TITLE)
                exercise(app, environment, module, driver, args.shots.resolve() / theme if args.shots else None)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows format preview check failed: {error}")
