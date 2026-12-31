"""Check WinUI Settings search with the keyboard in both navigation layouts."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
from time import monotonic, sleep

from shots import DOCUMENT_TITLE, REVIEW, capture_window, check, review_document, show_window, wait


DOWN, SPACE = 0x28, 0x20
AUTHORS = "Show authors"
EMAIL = "Email for Unpaywall"
WORD_FIELDS = "Editable citations in Word"
KEY_FORMAT = "Default key format"
PLACEMENT = "Where Ibis opens"
NO_MATCH = "zzibisqualificationzz"
TIPS = "Show tips"
COPY_CONFIRMATION = "Show copy confirmation"
COPIED_TEXT = "Show copied text"


def setting(cli, env, *args):
    return subprocess.run([str(cli), "settings", *args], cwd=cli.parent, env=env, check=True,
                          capture_output=True, text=True, timeout=10,
                          creationflags=subprocess.CREATE_NO_WINDOW).stdout.strip()


def exercise(app, env, module, driver, pictures):
    with check.open_picker(app, env, module, driver) as (process, automation):
        read = check.picker_snapshot(process, automation)
        window = show_window(driver, process, "Ibis Picker")

        def require_foreground():
            if driver.foreground() != window or driver.owner(window) != process.pid:
                raise check.Refused(f"Ibis lost the foreground during {phase}")

        def press(*keys):
            require_foreground()
            driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])

        def state(**options):
            if options.get("page") or options.get("back"):
                require_foreground()
            return read(window, action="SettingsSearch", reviewQuery=options)

        def tab_to(predicate, description):
            seen = []
            for _ in range(18):
                current = state()
                if predicate(current):
                    return
                seen.append((current.get("focusId"), current.get("focus")))
                # From a category, go back to search instead of walking every
                # control on the selected page (Libraries alone has over 18).
                if (current.get("focusId") or "").startswith("SettingsPage") and current.get("searchVisible"):
                    press(check.SHIFT, check.TAB)
                else:
                    press(check.TAB)
                sleep(.03)
            raise AssertionError(f"Tab could not reach {description}; saw {seen}")

        def focus_search():
            if layout == "narrow" and not state().get("searchVisible"):
                tab_to(lambda s: s.get("paneFocused"), "the navigation toggle")
                press(check.ENTER)
            tab_to(lambda s: s.get("searchFocused"), "Search Settings")

        def type_query(query):
            press(check.CTRL, 0x41)
            require_foreground()
            start = monotonic()
            driver.text(query)
            return start

        def no_match(query):
            focus_search()
            type_query(query)
            suggestion = f"No settings match ‘\u2068{query}\u2069’"
            wait(process, lambda: state(suggestion=suggestion).get("suggestion"), f"no Windows Settings result for {query}")
            press(check.ENTER)
            wait(process, lambda: not state(suggestion=suggestion).get("suggestion"), "no-match list to close")

        def search_for(label, query=None):
            focus_search()
            # An earlier result list can contain the same label below its first
            # entry. Let it close before using Down on the new query.
            press(check.CTRL, 0x41)
            press(check.BACKSPACE)
            wait(process, lambda: not state(suggestion=label).get("suggestion"), "old search to clear")
            started = type_query(query or label.lower())
            wait(process, lambda: state(suggestion=label).get("suggestion"), label, interval=.01)
            return (monotonic() - started) * 1000

        def find_hit(label, query=None):
            results_ms = search_for(label, query)
            started = monotonic()
            press(DOWN)
            press(check.ENTER)
            return results_ms, started

        def submit_query(label):
            search_for(label)
            press(check.ENTER)

        def stays_on_page(page, suggestion):
            wait(process, lambda: state().get("page") == page, page, interval=.01)
            until = monotonic() + 1.4
            while monotonic() < until:
                current = state(suggestion=suggestion)
                if current.get("transient"):
                    continue
                if current.get("page") != page or current.get("suggestion"):
                    raise AssertionError(f"Expected {page} with search dismissed; observed {current}")
                sleep(.02)

        def picker_switch(label, current):
            find_hit(label)
            wait(process, lambda: (s := state(target=label)).get("page") == "Citing"
                 and s.get("targetFocused") and s.get("toggle") == current,
                 f"Citing with {label} focused and {current}")

        def change_switch(key, on):
            press(SPACE)
            wait(process, lambda: setting(cli, env, "get", key) == str(on).lower(),
                 f"{key} to persist as {on}")

        def copy_dependency(enabled):
            wait(process, lambda: (s := state(targetControl=COPIED_TEXT)).get("targetPresent")
                 and s.get("targetEnabled") == enabled,
                 f"{COPIED_TEXT} to be {'enabled' if enabled else 'disabled'}")

        cli = app.with_name("ibis.exe")
        for layout in ("wide", "narrow"):
            phase = f"opening {layout} Settings"
            wait(process, lambda: read(window).get("focus") == "Search", "picker search focus")
            press(check.CTRL, 0xBC)  # Ctrl+comma
            window = show_window(driver, process, "Ibis Settings")
            # Navigation.Loaded sizes the window. A resize before then gets overwritten.
            opened = wait(process, lambda: (s if (s := state()).get("page") and
                                            s.get("searchVisible") and not s.get("paneToggle") else None),
                          "Settings to open with expanded navigation")
            if layout == "narrow":
                driver.resize(window, 600)
                wait(process, lambda: (s := state()).get("paneToggle") and not s.get("searchVisible"),
                     "compact navigation with the search pane closed")
            if pictures:
                capture_window(window, process.pid, pictures / f"{layout}.png")

            no_match(NO_MATCH)
            if state().get("page") != opened["page"]:
                raise AssertionError("Submitting a query with no matches changed the Settings page")

            before = monotonic()
            state(suggestion=AUTHORS, target=AUTHORS)
            uia_ms = (monotonic() - before) * 1000
            results_ms, started = find_hit(AUTHORS)
            hit = wait(process, lambda: (s if (s := state(target=AUTHORS)).get("page") == "Ibis Picker" and
                                         s.get("targetFocused") else None),
                       "exact Show authors toggle focus on Ibis Picker", interval=.01)
            focus_ms = (monotonic() - started) * 1000
            if layout == "narrow":
                previous = driver.resize(window, 360, 420)
                try:
                    wait(process, lambda: state(target=AUTHORS, checkRow=True).get("rowVisible"),
                         "the focused switch and its entire card after shrinking Settings")
                    if pictures:
                        capture_window(window, process.pid, pictures / "compact-focus.png")
                    for keys, label in (((check.TAB,), "Show year"), ((check.SHIFT, check.TAB), AUTHORS)):
                        press(*keys)
                        wait(process, lambda: state(target=label, checkRow=True).get("rowVisible"),
                             f"the whole {label} card after keyboard navigation")
                finally:
                    driver.resize(window, *previous)
            print(f"{layout}: no matches kept {opened['page']}; Show authors focused its toggle; "
                  f"typing to result {results_ms:.0f} ms, Down/Enter to focus {focus_ms:.0f} ms, "
                  f"one UIA snapshot {uia_ms:.0f} ms", flush=True)

            if layout == "wide":
                phase = "selecting Libraries after submitting search"
                submit_query(EMAIL)
                if not state(page="Libraries").get("selected"):
                    raise AssertionError("WinUI did not select Libraries")
                stays_on_page("Libraries", EMAIL)

                phase = "saving the Unpaywall email"
                find_hit(EMAIL)
                wait(process, lambda: state().get("focus") == EMAIL, "email editor focus")
                press(check.CTRL, 0x41)
                driver.text("reader@example.org")
                press(check.ENTER)
                wait(process, lambda: setting(cli, env, "get", "unpaywall_email") == "reader@example.org",
                     "email submitted to Settings")

                phase = "searching for Editable citations in Word"
                find_hit(WORD_FIELDS)
                wait(process, lambda: state(target=WORD_FIELDS).get("targetFocused") and
                     state().get("page") == "Editors", "Word option on Editors")
                state(page="General")
            else:
                phase = "saving Show authors"
                if hit["toggle"] != "On":
                    raise AssertionError(f"Unexpected initial Show authors state: {hit}")
                press(SPACE)
                wait(process, lambda: setting(cli, env, "get", "row_authors") == "false",
                     "Show authors to persist as false in the disposable profile")
                print("Keyboard toggled Show authors off and the engine read back false", flush=True)

            phase = f"opening the {layout} citation key format detail"
            find_hit(KEY_FORMAT)

            def key_format_focused():
                current = state()
                return current.get("page") == "Citing" and current.get("focusId") == "SettingsLinkDefaultKeyFormat"

            wait(process, key_format_focused, "Citing with the key format row focused")
            press(check.ENTER)
            wait(process, lambda: state().get("page") == KEY_FORMAT, KEY_FORMAT)
            detail = None

            def choice_visible():
                nonlocal detail
                detail = state(detailChoice="Suggested format")
                return detail.get("detailChoiceVisible")

            try:
                wait(process, choice_visible, "the Suggested format row in the detail viewport")
            except AssertionError as error:
                raise AssertionError(f"{error}; last row and viewport: {detail}") from error
            print(f"{layout}: the key format detail's Suggested format row is fully visible", flush=True)

            phase = f"returning from the {layout} citation key format detail"
            wait(process, lambda: state(back=True).get("backFocused"), "keyboard focus on Back")
            press(check.ENTER)
            wait(process, key_format_focused, "Back to return focus to the key format row on Citing")

            phase = f"checking {layout} Picker controls and their dependency"
            picker_switch(TIPS, "On")
            change_switch("show_tips", False)
            picker_switch(TIPS, "Off")
            change_switch("show_tips", True)

            picker_switch(COPIED_TEXT, "On")
            change_switch("show_copied_text", False)
            picker_switch(COPY_CONFIRMATION, "On")
            change_switch("show_copy_receipt", False)
            copy_dependency(False)
            find_hit(COPIED_TEXT)
            copy_dependency(False)
            picker_switch(COPY_CONFIRMATION, "Off")
            change_switch("show_copy_receipt", True)
            copy_dependency(True)
            picker_switch(COPIED_TEXT, "Off")
            change_switch("show_copied_text", True)

            phase = f"checking {layout} platform-specific settings"
            find_hit(PLACEMENT, "picker_placement")
            wait(process, lambda: (s := state()).get("page") == "General" and s.get("focus") == PLACEMENT,
                 f"General with {PLACEMENT} focused")
            no_match("monochrome_menu_bar")

            phase = f"closing {layout} Settings"
            if layout == "narrow" and state().get("searchVisible"):
                press(check.ESCAPE)
                wait(process, lambda: not state().get("searchVisible"), "the navigation pane to close")
            press(check.ESCAPE)
            wait(process, lambda: window not in driver.windows(), "Settings to close")
            window = show_window(driver, process, "Ibis Picker")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    parser.add_argument("--shots", type=Path, help="save wide and narrow Settings in light and dark")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI journey runs in an interactive Windows session")
    app = args.app.resolve()
    cli = app.with_name("ibis.exe")
    if app.name != "IbisPicker.exe" or not app.is_file() or not cli.is_file():
        parser.error("pass the staged IbisPicker.exe with its engine beside it")

    system = sys.getwindowsversion()
    print(f"Windows {system.major}.{system.minor} build {system.build}", flush=True)
    for path in (app, app.with_suffix(".dll"), cli):
        print(f"{path.name} sha256 {hashlib.sha256(path.read_bytes()).hexdigest()}", flush=True)
    check.require_picker_closed()
    module = check.load_driver()
    driver = module.Windows()
    with review_document() as document:
        for theme in ("light", "dark") if args.shots else ("light",):
            print(f"{theme} Settings search", flush=True)
            with check.TestProfile(prefix="ibis-winui-settings-search-") as profile:
                env = check.profile_environment(profile)
                for key, value in (("appearance", theme), ("interface_language", "en-US"),
                                   ("paste", "false"), ("row_authors", "true"), ("online_actions", "true")):
                    setting(cli, env, "set", key, value)
                check.save_fixture(cli, check.ROOT / REVIEW["fixture"], env)
                show_window(driver, document, DOCUMENT_TITLE)
                exercise(app, env, module, driver, args.shots.resolve() / theme if args.shots else None)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, check.Refused, RuntimeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Windows Settings search check failed: {error}")
