"""Check format highlights and empty format searches in the WinUI picker."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic

from shots import DOCUMENT_TITLE, capture_window, check, review_document, show_window, wait


APA = "(Vale & Øster, 2024)"
PANDOC = "[@vale2024]"


def exercise(app, environment, module, driver, pictures):
    with check.open_picker(app, environment, module, driver) as (process, automation):
        window = show_window(driver, process, "Ibis Picker")
        read = check.picker_snapshot(process, automation)

        def require_foreground():
            if driver.foreground() != window or driver.owner(window) != process.pid:
                raise check.Refused("The format check lost the picker foreground")

        def popover(query=None, *, action="ReadFormatPreview"):
            require_foreground()
            return read(window, action=action, reviewQuery=query)

        wait(process, lambda: read(window).get("focus") == "Search", "picker search focus")
        require_foreground()
        driver.text("lantern")

        def main_citation():
            state = read(window, reviewQuery="lantern")
            if state.get("reviewQuery") and state.get("selected") == ["Lanterns at the Edge of Maps"]:
                return state.get("preview") if state.get("preview") != "unavailable" else None

        citation = wait(process, main_citation, "the fixture selection and main citation")
        if citation not in (APA, PANDOC):
            raise AssertionError(f"Expected the main citation in APA or Pandoc, got {citation!r}")
        original = popover()["format"]
        wait(process, lambda: popover(action="OpenFormatPreview").get("open"), "the format popover")

        # End on the alternative to the main citation so Escape can detect an accidental commit.
        formats = [("APA", APA), ("Pandoc", PANDOC)]
        if citation == PANDOC:
            formats.reverse()

        def preview_choice(name, expected):
            def highlighted():
                state = popover(name)
                if state.get("highlight") == name:
                    return next((text for text in state.get("preview", []) if text.splitlines()[0] == expected), None)

            return wait(process, highlighted, f"the {name} highlight and preview")

        for name, expected in formats:
            preview = preview_choice(name, expected)
            print(f"{name} highlight: {preview!r}", flush=True)
            if pictures is not None:
                capture_window(window, process.pid, pictures / f"preview-{name.lower()}.png")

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
        if pictures is not None:
            capture_window(window, process.pid, pictures / "preview-no-matches.png")

        name, expected = formats[-1]
        preview_choice(name, expected)
        require_foreground()
        driver.send([(check.ESCAPE, False), (check.ESCAPE, True)])
        wait(process, lambda: popover().get("open") is False, "Escape to close the format popover")
        after = popover()["format"]
        after_citation = read(window).get("preview")
        if (after, after_citation) != (original, citation):
            raise AssertionError(f"Escape changed the main citation: {original!r} to {after!r}, {after_citation!r}")
        print(f"Escape kept {after!r} and {after_citation!r}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="capture the popover states in light and dark")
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
                check.save_fixture(cli, check.ROOT / "fixtures/matrix/bibtex.bib", environment)
                show_window(driver, document, DOCUMENT_TITLE)
                exercise(app, environment, module, driver, args.shots.resolve() / theme if args.shots else None)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows format preview check failed: {error}")
