"""Qualify the WinUI source tools and inline review on the Library page."""
import argparse
from hashlib import sha256
from pathlib import Path
import shutil
import subprocess
import sys

from shots import DOCUMENT_TITLE, capture_window, check, review_document, show_window, wait


def exercise(app, environment, library, module, driver, pictures):
    with review_document() as foreground:
        show_window(driver, foreground, DOCUMENT_TITLE)
        with check.open_picker(app, environment, module, driver) as (process, automation):
            read = check.picker_snapshot(process, automation)

            def require_foreground(window):
                if driver.foreground() != window or driver.owner(window) != process.pid:
                    raise check.Refused("The check stopped before acting on a window outside Ibis")

            def press(window, *keys):
                require_foreground(window)
                driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])

            def act(action):
                require_foreground(home)
                return read(home, action=action)

            picker = show_window(driver, process, "Ibis Picker")
            wait(process, lambda: read(picker).get("focus") == "Search", "the picker's search focus")
            press(picker, check.CTRL, check.SHIFT, 0x4C)
            home = show_window(driver, process, "Ibis")

            def state():
                return read(home, action="HomeLibraryState")

            # Tab through the native browser so the source tools scroll into view.
            wait(process, lambda: state().get("references") and state().get("start"), "the Library source")
            press(home, check.CTRL, 0x23)
            for _ in range(48):
                if state().get("enabled"):
                    break
                press(home, check.TAB)
            current = state()
            assert current["enabled"] and current["file"] == library.stem, current
            assert current["checked"] == "Not checked yet" and current["references"], current
            assert current["tidy"] == (library.suffix.lower() == ".bib"), current

            def check_library():
                wait(process, lambda: act("HomeLibraryCheckFocus").get("focused"), "keyboard focus on Check Library")
                press(home, check.ENTER)
                wait(process, lambda: state().get("checked") == "Checked today", "the refreshed last check")

            check_library()
            if library.suffix.lower() != ".bib":
                assert not state()["tidy"]
                return

            def shows(*parts):
                def shown():
                    current = state()
                    return all(current.get(part) for part in parts)

                try:
                    wait(process, shown, f"the {', '.join(parts)}")
                except AssertionError as error:
                    raise AssertionError(f"{error}. Last UIA state {state()}") from error

            shows("summary", "offline", "finding", "entry")
            wait(process, lambda: read(home, action="HomeReviewControl",
                                       reviewQuery={"id": "home-review-changes", "focus": True}).get("focused"),
                 "Review Changes beside the DOI to correct")
            press(home, check.ENTER)
            shows("comparison")
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-check-library.png")
            press(home, 0x1B)
            wait(process, lambda: read(home, action="HomeReviewControl",
                                       reviewQuery={"id": "home-tidy-file", "focus": True}).get("focused"),
                 "Tidy References File")
            press(home, check.ENTER)
            wait(process, lambda: read(home, action="HomeReviewControl", reviewQuery={"name": "No changes."}),
                 "the unchanged Tidy preview")
            press(home, 0x1B)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="save Check Library in light and dark")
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
    fixture = check.ROOT / "fixtures/check-library.bib"
    trials = [(theme, fixture) for theme in ("light", "dark")] if args.shots else [(None, fixture)]
    trials.append((None, check.ROOT / "fixtures/matrix/same-doi.json"))
    for theme, source in trials:
        with check.TestProfile(prefix="ibis-winui-library-") as profile:
            environment = check.profile_environment(profile)
            settings = [("interface_language", "en-US"), ("recent_citations", "true"), ("online_actions", "false")]
            if theme:
                settings.append(("appearance", theme))
            for key, value in settings:
                subprocess.run([str(cli), "settings", "set", key, value], cwd=cli.parent, env=environment,
                               check=True, capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            library = Path(profile) / (source.stem + source.suffix.upper() if theme == "dark" else source.name)
            shutil.copyfile(source, library)
            initial = sha256(library.read_bytes()).hexdigest()
            check.save_fixture(cli, library, environment)
            pictures = args.shots.resolve() / theme if theme else None
            exercise(app, environment, library, module, driver, pictures)
            assert sha256(library.read_bytes()).hexdigest() == initial, "The source library changed"
            if source == fixture:
                print(f"WinUI Check Library ({theme or 'system'}): report and DOI preview verified. "
                      f"Source SHA-256 before and after: {initial}", flush=True)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Check Library failed: {error}")
