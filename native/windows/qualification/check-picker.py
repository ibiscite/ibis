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


def load_driver():
    script = ROOT / "scripts" / "smoke-native.py"
    spec = importlib.util.spec_from_file_location("smoke_native", script)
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
    for name in ("IbisPicker.exe", "IbisPicker.dll", "ibis.exe", "sample.bib"):
        path = executable.with_name(name)
        if not path.is_file():
            parser.error(f"the stage is missing {name}")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"{name} sha256 {digest}", flush=True)

    system = sys.getwindowsversion()
    print(f"Windows {system.major}.{system.minor} build {system.build}, {platform.machine()}", flush=True)
    with tempfile.TemporaryDirectory(prefix="ibis-winui-proof-") as profile:
        return run_picker(executable, profile)


def run_picker(executable, profile):
    module = load_driver()
    try:
        driver = module.Windows(executable.parent)
    except module.Unavailable as error:
        print(f"Unavailable ({error.code}): {error}")
        return 2

    # Windows PowerShell has the system UIAutomationClient assembly.
    powershell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    helper = Path(__file__).with_suffix(".ps1")
    process = subprocess.Popen([str(executable)], cwd=executable.parent,
                               env=dict(os.environ, IBIS_CONFIG_DIR=profile))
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

    def foreground():
        return driver.foreground() == window and driver.owner(window) == process.pid

    def snapshot(handle=None, settings=False):
        nonlocal last
        observed = subprocess.run(
            [str(powershell), "-NoProfile", "-NonInteractive", "-File", str(helper), str(handle or window), str(process.pid)] + (["-Settings"] if settings else []),
            capture_output=True, check=False, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        try:
            last = json.loads(observed.stdout.decode("utf-8"))
        except ValueError:
            raise AssertionError(f"Ibis UIA helper returned no JSON (exit {observed.returncode})") from None
        if observed.returncode:
            raise AssertionError(f"Ibis UIA helper failed: {last}")
        return last

    def focused(state, query, control="search"):
        return (foreground() and state.get("window") and state.get("search") and
                state.get("focus") == control and state.get("query") == query)

    def send_checked(keys, query):
        if not focused(snapshot(), query) or not foreground():
            raise AssertionError(f"Owned Ibis search lost keyboard focus: {last}")
        keys()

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
            driver.activate(window)
        wait(lambda: focused(snapshot(), ""), "foreground window and its empty search with UIA keyboard focus")
        print("UIA verified the picker opened ready to type", flush=True)

        send_checked(lambda: driver.text("vale"), "")
        expect_selection(titles[0], "(Reed & Vale, 2025)")
        send_checked(lambda: driver.send([(0x28, False), (0x28, True)]), "vale")
        expect_selection(titles[1], "(Vale, 2024)")
        send_checked(lambda: driver.send([(0x26, False), (0x26, True)]), "vale")
        expect_selection(titles[0], "(Reed & Vale, 2025)")

        send_checked(lambda: driver.send([(0x09, False), (0x09, True)]), "vale")
        wait(lambda: focused(snapshot(), "vale", "results"), "Tab to put keyboard focus inside search results")
        print("UIA observed Tab from search into results", flush=True)
        if not focused(snapshot(), "vale", "results") or not foreground():
            raise AssertionError("The owned results lost keyboard focus before Shift+Tab")
        driver.send([(0x10, False), (0x09, False), (0x09, True), (0x10, True)])
        wait(lambda: focused(snapshot(), "vale"), "Shift+Tab to return to the search field")
        print("UIA observed Shift+Tab from results back to search", flush=True)

        send_checked(lambda: driver.send([(0x11, False), (0xBC, False), (0xBC, True), (0x11, True)]), "vale")
        settings = wait(lambda: next((candidate for candidate in driver.windows()
                                      if driver.owner(candidate) == process.pid and
                                      driver.title(candidate) == "Ibis Settings"), None),
                        "the Settings window")
        wait(lambda: snapshot(settings, settings=True).get("settings"),
             "the opening shortcut, library action, and search symbol in Settings")
        driver.activate(settings)
        if driver.foreground() != settings or driver.owner(settings) != process.pid:
            raise AssertionError("The Settings window lost focus before Escape")
        driver.send([(0x1B, False), (0x1B, True)])
        wait(lambda: settings not in driver.windows(), "Settings to close")
        print("UIA verified Settings built all declared rows", flush=True)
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
    except AssertionError as error:
        print(f"WinUI check failed: {error}", file=sys.stderr)
    except subprocess.TimeoutExpired:
        print("A WinUI check process timed out.", file=sys.stderr)
    except OSError as error:
        code = getattr(error, "winerror", None) or error.errno
        print(f"WinUI check could not run: {type(error).__name__} ({code})", file=sys.stderr)
    sys.exit(1)
