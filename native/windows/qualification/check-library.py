"""Qualify the read-only Check Library flow in the WinUI Cited view."""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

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
            wait(process, lambda: act("HomeSelectCited").get("selected"), "the native Cited item")

            def state():
                return read(home, action="HomeLibraryState")

            def loaded():
                current = state()
                return current.get("history") and current.get("ready") and current

            current = wait(process, loaded, "the Cited history and library source")
            assert not current.get("problem"), current
            if library.suffix.lower() != ".bib":
                assert not current.get("eligible") and not current.get("file"), current
                print("The CSL-JSON source does not offer Check Library.", flush=True)
                return

            assert current["enabled"] and current["file"] == library.name, current
            wait(process, lambda: act("HomeLibraryCheckFocus").get("focused"), "keyboard focus on Check Library")
            press(home, check.ENTER)

            def reviewed():
                current = state()
                return all(current.get(part) for part in ("summary", "offline", "finding", "entry", "before", "after"))

            try:
                wait(process, reviewed, "the summary, invalid DOI finding and before-and-after DOI")
            except AssertionError as error:
                raise AssertionError(f"{error}. Last UIA state {state()}") from error
            if pictures is not None:
                capture_window(home, process.pid, pictures / "home-check-library.png")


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
        with tempfile.TemporaryDirectory(prefix="ibis-winui-library-") as profile:
            environment = dict(os.environ, IBIS_CONFIG_DIR=profile, IBIS_ONLINE_DEFAULT=os.environ.get("IBIS_ONLINE_DEFAULT", "off"))
            environment.pop("IBIS_PSEUDO_LANGUAGE", None)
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
