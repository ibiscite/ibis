"""Check the unpackaged WinUI picker with the repository's sample library."""
import argparse
import hashlib
import importlib.util
import json
import os
import platform
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic, sleep


ROOT = Path(__file__).resolve().parents[3]
# The picker's keyboard order by AutomationId (the XAML x:Name). Tab walks it
# from search round to search again; Shift+Tab walks it back.
TAB_ORDER = (("Search", "the search field"), ("ActionsButton", "the Actions button"),
             ("ScreenSearchButton", "the Search from screen button"),
             ("OpenSettingsButton", "the Settings button"),
             ("Results", "the highlighted result"), ("FormatChooser", "the Format button"),
             ("CopyCitation", "the Copy Citation button"))
TAB, SHIFT = 0x09, 0x10


class Refused(Exception):
    """The check would have had to send keys to a window that is not Ibis's."""


def load_driver():
    script = Path(__file__).with_name("win32.py")
    spec = importlib.util.spec_from_file_location("ibis_win32", script)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="path to the staged IbisPicker.exe")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI journey runs in an interactive Windows session")

    executable = args.app.resolve()
    if executable.name != "IbisPicker.exe":
        parser.error("pass the staged IbisPicker.exe")
    fixture = executable.with_name("sample.bib")
    if not fixture.is_file() or fixture.read_bytes() != (ROOT / "fixtures/website/sample.bib").read_bytes():
        parser.error("sample.bib must match the repository's invented library")
    for name in ("IbisPicker.exe", "IbisPicker.dll", "ibis.exe", "ibis_native_ffi.dll", "sample.bib"):
        path = executable.with_name(name)
        if not path.is_file():
            parser.error(f"the stage is missing {name}")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"{name} sha256 {digest}", flush=True)

    system = sys.getwindowsversion()
    print(f"Windows {system.major}.{system.minor} build {system.build}, {platform.machine()}", flush=True)
    with tempfile.TemporaryDirectory(prefix="ibis-winui-proof-") as profile:
        environment = dict(os.environ, IBIS_CONFIG_DIR=profile)
        save_fixture(executable.with_name("ibis.exe"), fixture, environment)
        return run_picker(executable, environment)


def save_fixture(cli, fixture, environment):
    # Send the same settings request as Choose Library in WinUI.
    request = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "settings/change",
                          "params": {"operation": "choose-file", "file": str(fixture)}}).encode("utf-8")
    saved = subprocess.run([str(cli), "__picker_stdio"], cwd=cli.parent, env=environment,
                           input=f"Content-Length: {len(request)}\r\n\r\n".encode("ascii") + request,
                           capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    header, _, body = saved.stdout.partition(b"\r\n\r\n")
    if saved.returncode or header != f"Content-Length: {len(body)}".encode("ascii"):
        raise AssertionError(f"The engine did not return a library selection reply (exit {saved.returncode})")
    try:
        reply = json.loads(body)
    except ValueError:
        raise AssertionError("The engine returned an invalid library selection reply") from None
    if reply.get("id") != 1 or not reply.get("result", {}).get("libraries"):
        raise AssertionError("The engine did not save the invented library")


def run_picker(executable, environment):
    module = load_driver()
    try:
        driver = module.Windows()
    except module.Unavailable as error:
        print(f"Unavailable ({error.code}): {error}")
        return 2

    # Windows PowerShell has the system UIAutomationClient assembly.
    powershell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    helper = Path(__file__).with_suffix(".ps1")
    process = subprocess.Popen([str(executable)], cwd=executable.parent, env=environment)
    print(f"Launched IbisPicker.exe, PID {process.pid}", flush=True)
    window = None
    last = None

    def live():
        if process.poll() is not None:
            raise AssertionError(f"WinUI process exited before proof: 0x{process.returncode & 0xffffffff:08X}")

    def wait(check, description, timeout=32):
        deadline = monotonic() + timeout
        while monotonic() < deadline:
            live()
            value = check()
            if value:
                return value
            sleep(.2)
        raise AssertionError(f"Timed out waiting for {description}. Last Ibis UIA result: {last}")

    def foreground(target=None):
        front = driver.foreground()
        return bool(front) and front == (target or window) and driver.owner(front) == process.pid

    def bring_forward(target):
        """Ask Windows to bring an Ibis window forward without sending any key,
        which would reach whatever app is in front instead."""
        driver.user32.SetForegroundWindow(target)
        deadline = monotonic() + 5
        while not foreground(target) and monotonic() < deadline:
            live()
            sleep(.2)
        if not foreground(target):
            raise Refused(f"{driver.title(target)} did not come to the front, so the check sent no keys. "
                          "Run it on an unlocked desktop that nothing else is using")

    def send(keys, target=None):
        """Send keys only while the given Ibis window, else the picker, is in front."""
        if not foreground(target):
            raise Refused("Ibis left the foreground, so the check sent no more keys")
        keys()

    def snapshot(handle=None, settings_page=None, choose_apa=False):
        nonlocal last
        arguments = [str(powershell), "-NoProfile", "-NonInteractive", "-File", str(helper),
                     str(handle or window), str(process.pid)]
        if settings_page:
            arguments.extend(["-SettingsPage", settings_page])
        if choose_apa:
            arguments.append("-ChooseApa")
        observed = subprocess.run(
            arguments,
            capture_output=True, check=False, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        try:
            last = json.loads(observed.stdout.decode("utf-8"))
        except ValueError:
            raise AssertionError(f"Ibis UIA helper returned no JSON (exit {observed.returncode})") from None
        if observed.returncode:
            raise AssertionError(f"Ibis UIA helper failed: {last}")
        return last

    def focused(state, query, control="Search"):
        return (foreground() and state.get("window") and state.get("search") and
                state.get("focus") == control and state.get("query") == query)

    def send_checked(keys, query, control="Search"):
        if not focused(snapshot(), query, control):
            raise AssertionError(f"Ibis lost keyboard focus before a key: {last}")
        send(keys)

    def name(control):
        return dict(TAB_ORDER).get(control, f"an unexpected control ({(last or {}).get('other', control)})")

    def walk(order, keys, label):
        for control, expected in zip(order, order[1:]):
            send_checked(lambda: driver.send(keys), "vale", control)
            landed = wait(lambda: snapshot().get("focus") not in (control, "outside", None) and
                          foreground() and last["focus"], f"{label} to move keyboard focus from {name(control)}")
            if landed != expected:
                sleep(.5)  # Fail only on where focus settles.
                landed = snapshot().get("focus")
            if landed != expected:
                raise AssertionError(f"{label} from {name(control)} reached {name(landed)}, not {name(expected)}. "
                                     "If the picker's order changed on purpose, update TAB_ORDER, the "
                                     "known ids in check-picker.ps1 and the README")
            if expected == "Results" and last.get("selected") != [titles[0]]:
                raise AssertionError(f"Focusing the results changed the highlighted result: {last}")
        print(f"UIA observed {label}: " + " -> ".join(name(control) for control in order), flush=True)

    def expect_selection(title, citation):
        def matches():
            state = snapshot()
            return (focused(state, "vale") and state.get("results") and
                    set(state.get("titles", [])) == set(titles) and state.get("selected") == [title] and
                    state.get("preview") == citation)
        wait(matches, f"selection {title} and preview {citation}")
        print(f"UIA selection: {title} | preview: {citation}", flush=True)

    titles = ("Maps of islands that drift", "Lantern gardens and the rhythm of imaginary cities")
    try:
        window = wait(lambda: next((candidate for candidate in driver.windows()
                                    if driver.owner(candidate) == process.pid and
                                    driver.title(candidate) == "Ibis Picker"), None),
                      "a visible HWND owned by the launched picker")
        print(f"Win32 visible HWND {window:#x}, owner PID {driver.owner(window)}, class {driver.kind(window)}", flush=True)
        front = foreground()
        print(f"Foreground at the first visible observation: {front}", flush=True)
        if not front:
            bring_forward(window)
        wait(lambda: focused(snapshot(), ""), "foreground window and its empty search with UIA keyboard focus")
        print("UIA verified the picker opened ready to type", flush=True)

        send_checked(lambda: driver.text("vale"), "")
        wait(lambda: focused(snapshot(), "vale") and last.get("selected") == [titles[0]],
             "the first fixture result")
        if last.get("preview") != "(Reed & Vale, 2025)":
            wait(lambda: foreground() and snapshot(choose_apa=True).get("chosen"),
                 "APA in the picker's Format menu")
        expect_selection(titles[0], "(Reed & Vale, 2025)")
        send_checked(lambda: driver.send([(0x28, False), (0x28, True)]), "vale")
        expect_selection(titles[1], "(Vale, 2024)")
        send_checked(lambda: driver.send([(0x26, False), (0x26, True)]), "vale")
        expect_selection(titles[0], "(Reed & Vale, 2025)")

        around = [control for control, _ in TAB_ORDER] + [TAB_ORDER[0][0]]
        walk(around, [(TAB, False), (TAB, True)], "Tab")
        walk(around[::-1], [(SHIFT, False), (TAB, False), (TAB, True), (SHIFT, True)], "Shift+Tab")
        expect_selection(titles[0], "(Reed & Vale, 2025)")

        send_checked(lambda: driver.send([(0x11, False), (0xBC, False), (0xBC, True), (0x11, True)]), "vale")
        settings = wait(lambda: next((candidate for candidate in driver.windows()
                                      if driver.owner(candidate) == process.pid and
                                      driver.title(candidate) == "Ibis Settings"), None),
                        "the Settings window")
        for page in ("Shortcuts", "Libraries", "Appearance"):
            wait(lambda: snapshot(settings, settings_page=page).get("settings"), f"the {page} control in Settings")
        if not foreground(settings):
            bring_forward(settings)
        send(lambda: driver.send([(0x1B, False), (0x1B, True)]), settings)
        wait(lambda: settings not in driver.windows(), "Settings to close")
        wait(lambda: focused(snapshot(), "vale"), "Settings to return to the picker's search")
        print("UIA verified Settings showed the opening shortcut, Replace Library, and Show authors, "
              "then returned focus to the picker search", flush=True)
        return 0
    finally:
        if process.poll() is None and window and driver.owner(window) == process.pid:
            try:
                driver.message(window, 0x0010)  # WM_CLOSE for the owned window.
                process.wait(timeout=5)
            except (RuntimeError, subprocess.TimeoutExpired):
                pass
        if process.poll() is None:
            process.kill()
            process.wait(timeout=5)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Refused as error:
        print(f"WinUI check refused: {error}.", file=sys.stderr)
        sys.exit(2)
    except AssertionError as error:
        print(f"WinUI check failed: {error}", file=sys.stderr)
    except subprocess.TimeoutExpired:
        print("A WinUI check process timed out.", file=sys.stderr)
    except OSError as error:
        code = getattr(error, "winerror", None) or error.errno
        print(f"WinUI check could not run: {type(error).__name__} ({code})", file=sys.stderr)
    sys.exit(1)
