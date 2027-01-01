"""Check the unpackaged WinUI picker with the invented BibTeX matrix library."""
import argparse
from contextlib import contextmanager
import ctypes
import hashlib
import importlib.util
import json
import os
import platform
from pathlib import Path
from queue import Empty, Queue
import subprocess
import sys
from threading import Thread
from time import monotonic, sleep


ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts"))
import native_check
from native_check import TestProfile, profile_environment

# The picker's keyboard order by AutomationId (the XAML x:Name). Tab walks it
# round to search again and adds nothing; Shift+Tab from
# search goes to the citation preview and walks back from there.
TAB_ORDER = (("Search", "the search field"), ("Results", "the highlighted result"),
             ("add-row:0", "the highlighted result's Add button"),
             ("show-paper:0", "the highlighted result's Peek button"),
             ("CitationPreviewButton", "the citation preview button"),
             ("FormatChooser", "the Format button"),
             ("cmd-Actions", "the Actions button"),
             ("MainButton", "the main action"))
TAB, SHIFT, CTRL, ENTER, ESCAPE, BACKSPACE = 0x09, 0x10, 0x11, 0x0D, 0x1B, 0x08
TITLES = ("A Gazetteer of Invented Harbours", "Lanterns at the Edge of Maps")
BIBLIOGRAPHY_ACTION = "Deliver Bibliography Entry"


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
    parser.add_argument("--command-palette", action="store_true", help="check a cold and a forwarded reference open")
    parser.add_argument("--bibliography", action="store_true", help="check bibliography delivery with paste turned off")
    parser.add_argument("--clipboard-handoff", action="store_true", help="replace a citation before Ctrl+V")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the WinUI journey runs in an interactive Windows session")

    executable = args.app.resolve()
    if executable.name != "IbisPicker.exe":
        parser.error("pass the staged IbisPicker.exe")
    fixture = ROOT / "fixtures/matrix/bibtex.bib"
    if not fixture.is_file():
        parser.error("the invented matrix library is missing")
    for name in ("IbisPicker.exe", "IbisPicker.dll", "ibis.exe", "ibis_native_ffi.dll"):
        path = executable.with_name(name)
        if not path.is_file():
            parser.error(f"the stage is missing {name}")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"{name} sha256 {digest}", flush=True)

    system = sys.getwindowsversion()
    print(f"Windows {system.major}.{system.minor} build {system.build}, {platform.machine()}", flush=True)
    require_picker_closed()
    with TestProfile(prefix="ibis-winui-proof-") as profile:
        environment = profile_environment(profile)
        save_fixture(executable.with_name("ibis.exe"), fixture, environment)
        if args.command_palette:
            return run_references(executable, environment)
        if args.bibliography or args.clipboard_handoff:
            value = "true" if args.clipboard_handoff else "false"
            subprocess.run([str(executable.with_name("ibis.exe")), "settings", "set", "paste", value],
                           cwd=executable.parent, env=environment, check=True, capture_output=True,
                           timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
        if args.clipboard_handoff:
            change = [str(executable.with_name("ibis.exe")), "settings", "set", "output", "apa"]
            subprocess.run(change, cwd=executable.parent, env=environment, check=True, capture_output=True,
                           timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
            return clipboard_handoff(executable, environment)
        return run_picker(executable, environment, bibliography=args.bibliography)


def save_fixture(cli, fixture, environment):
    change_settings(cli, environment, operation="choose-file", file=str(fixture))


def change_settings(cli, environment, **params):
    # Use WinUI's private settings request so no CLI daemon outlives the profile.
    if not picker_request(cli, environment, "settings/change", params).get("libraries"):
        raise AssertionError(f"The engine refused the fixture's {params['operation']} request")


def picker_request(cli, environment, method, params):
    request = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode("utf-8")
    saved = subprocess.run([str(cli), "__picker_stdio"], cwd=cli.parent, env=environment,
                           input=f"Content-Length: {len(request)}\r\n\r\n".encode("ascii") + request,
                           capture_output=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    header, _, body = saved.stdout.partition(b"\r\n\r\n")
    if saved.returncode or header != f"Content-Length: {len(body)}".encode("ascii"):
        raise AssertionError(f"The engine did not answer {method} (exit {saved.returncode})")
    try:
        reply = json.loads(body)
    except ValueError:
        raise AssertionError("The engine returned an invalid reply") from None
    if reply.get("id") != 1 or "result" not in reply:
        raise AssertionError(f"The engine refused {method}: {reply.get('error')}")
    return reply["result"]


def clipboard_handoff(executable, environment):
    from shots import show_window, wait
    module = load_driver()
    driver = module.Windows()
    gate = Path(environment["HOME"]) / "handoff"
    gate.touch()
    environment["IBIS_CHECK_HANDOFF"] = str(gate)
    with open_picker(executable, environment, module, driver) as (process, automation):
        read = picker_snapshot(process, automation)
        picker = show_window(driver, process, "Ibis Picker")
        wait(process, lambda: read(picker).get("libraryReady"), "the invented library")
        if driver.foreground() != picker:
            raise Refused("Lost picker focus")
        driver.send([(ESCAPE, False), (ESCAPE, True)])
        wait(process, lambda: picker not in driver.windows(), "picker to hide")
        editor = module.Editor(driver, environment)
        try:
            for replace in (True, False):
                editor.press(CTRL, SHIFT, 0x59)
                show_window(driver, process, "Ibis Picker")
                wait(process, lambda: read(picker).get("focus") == "Search", "Search focus")
                if driver.foreground() != picker:
                    raise Refused("Lost picker focus")
                driver.send([(CTRL, False), (0x41, False), (0x41, True), (CTRL, True)])  # A refused paste keeps its search.
                driver.text("lantern")
                citation = "(Vale & Øster, 2024)"
                wait(process, lambda: read(picker).get("preview") == citation, "the citation")
                if driver.foreground() != picker:
                    raise Refused("Lost picker focus")
                driver.send([(ENTER, False), (ENTER, True)])
                if replace:
                    # A second application copies during the native focus handoff.
                    wait(process, lambda: not driver.user32.IsWindowVisible(picker) and
                         driver.owner(driver.user32.GetClipboardOwner()) == process.pid,
                         "the picker to hide after writing", interval=.001)
                    if driver.owner(editor.edit) != editor.process.pid:
                        raise Refused("Lost the test editor")
                    driver.message(editor.edit, 0xB1, 0, 3)  # EM_SETSEL
                    driver.message(editor.edit, 0x301)  # WM_COPY
                    driver.message(editor.edit, 0xB1, -1, -1)
                    gate.unlink()
                    result = gate.with_suffix(".result")
                    wait(process, lambda: result.exists() and result.stat().st_size, "paste decision")
                    assert json.loads(result.read_text()).get("reason") == "clipboard-changed", "wrong refusal"
                    assert driver.owner(driver.user32.GetClipboardOwner()) == editor.process.pid, "copy did not take"
                    assert editor.matches() and not driver.message(editor.edit, 0xB8), "unexpected paste"
                    editor.press(CTRL, 0x23)  # Ctrl+End
                else:
                    wait(process, lambda: editor.matches(citation), "one paste on the next attempt")
            print("The editor copied during the handoff. Only the next citation was pasted.")
        finally:
            editor.stop()


def run_references(executable, environment):
    require_picker_closed()
    cli = executable.with_name("ibis.exe")

    def action(name, **values):
        return picker_request(cli, environment, "system/action",
                              {"language": "en-US", "action": dict(action=name, **values)})

    def require_private():
        if action("desktop-search", query="invented")["rows"]:
            raise AssertionError("An unshared library appeared in Command Palette")

    require_private()
    library, = action("spotlight-libraries")["libraries"]
    picker_request(cli, environment, "system/spotlight-change", {"library": library["id"], "enabled": True})
    hits = action("desktop-search", query="invented")["rows"]
    ids = {hit["title"]: hit["id"] for hit in hits}
    module = load_driver()
    driver = module.Windows()
    with open_picker(executable, environment, module, driver, "--reference", ids[TITLES[0]]) as (process, automation):
        read = picker_snapshot(process, automation)
        for index, title in enumerate(TITLES):
            if index:
                subprocess.run([executable, "--reference", ids[title]], cwd=executable.parent, env=environment,
                               check=True, timeout=20)
            deadline = monotonic() + 35
            while monotonic() < deadline and process.poll() is None:
                window = next((w for w in driver.windows() if driver.owner(w) == process.pid
                               and driver.title(w) == "Ibis Picker"), None)
                if window and read(window).get("selected") == [title]:
                    break
                sleep(.2)
            else:
                raise AssertionError(f"Expected {title} in picker PID {process.pid}")
    picker_request(cli, environment, "system/spotlight-change", {"library": library["id"], "enabled": False})
    require_private()
    # Stand in for the other copy while it owns Ctrl+Shift+Y. Closing it
    # should let the chosen copy register the shortcut on its next summon.
    if not driver.user32.RegisterHotKey(None, 1, 0x0006, 0x59):
        raise Refused("The opening shortcut is already in use")
    try:
        link = "ibis://cite?q="
        with open_picker(executable, environment, module, driver, link + "lantern") as (process, automation):
            read = picker_snapshot(process, automation)
            for query in ("lantern", "harbour"):
                if query == "harbour":
                    driver.user32.UnregisterHotKey(None, 1)
                    subprocess.run([executable, link + query], env=environment, check=True, timeout=20)
                deadline = monotonic() + 25
                while monotonic() < deadline and process.poll() is None:
                    if any(driver.owner(w) == process.pid and driver.title(w) == "Ibis Picker"
                           and read(w).get("query") == query for w in driver.windows()):
                        break
                    sleep(.2)
                else:
                    raise AssertionError(f"Expected the link query {query} in the chosen picker")
            if driver.user32.RegisterHotKey(None, 1, 0x0006, 0x59):
                raise AssertionError("The picker did not reclaim the released shortcut")
    finally:
        driver.user32.UnregisterHotKey(None, 1)
    print("Verified reference sharing, revocation, cold and forwarded links and shortcut recovery.")
    return 0


def run_picker(executable, environment, *, bibliography=False):
    module = load_driver()
    try:
        driver = module.Windows()
    except module.Unavailable as error:
        print(f"Unavailable ({error.code}): {error}")
        return 2

    # Keep a disposable target behind the picker even when Return only chooses a format.
    from shots import DOCUMENT_TITLE, review_document, show_window
    with review_document() as document:
        show_window(driver, document, DOCUMENT_TITLE)
        with open_picker(executable, environment, module, driver) as (process, automation):
            def reopen():
                second = subprocess.run([str(executable)], cwd=executable.parent, env=environment, timeout=20)
                if second.returncode:
                    raise AssertionError(f"The second launch exited with {second.returncode}")

            return exercise_picker(driver, process, automation, reopen, bibliography=bibliography)


def windows_powershell():
    # Windows PowerShell provides the system UIAutomationClient assembly.
    return Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"


def require_picker_closed(environment=None):
    subprocess.run([str(windows_powershell()), "-NoProfile", "-NonInteractive", "-Command",
                    "if (Get-Process IbisPicker -ErrorAction SilentlyContinue | Where-Object SessionId -eq "
                    "(Get-Process -Id $PID).SessionId) { throw 'Quit Ibis from its tray icon first.' }"],
                   check=True, timeout=60, env=environment, creationflags=subprocess.CREATE_NO_WINDOW)  # A first start is slow.


@contextmanager
def open_picker(executable, environment, module, driver, *arguments):
    with module.process_job() as own:
        process = subprocess.Popen([str(executable), *arguments], cwd=executable.parent, env=environment)
        try:
            own(process.pid)
        except OSError:
            process.kill()
            process.wait(timeout=5)
            raise
        helper = Path(__file__).with_suffix(".ps1")
        with subprocess.Popen([str(windows_powershell()), "-NoProfile", "-NonInteractive", "-File", str(helper)],
                              env=dict(environment, PSModuleAnalysisCachePath="nul"),
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                              encoding="utf-8", creationflags=subprocess.CREATE_NO_WINDOW) as automation:
            try:
                yield process, automation
            finally:
                if process.poll() is None:
                    window = next((item for item in driver.windows(visible=False)
                                   if driver.owner(item) == process.pid and driver.title(item) == "Ibis Picker"), None)
                    if window and driver.owner(window) == process.pid:
                        try:
                            driver.message(window, 0x0010)  # WM_CLOSE for the owned window.
                            process.wait(timeout=5)
                        except (RuntimeError, subprocess.TimeoutExpired):
                            pass
                    if process.poll() is None:
                        process.terminate()
                        process.wait(timeout=5)
                automation.stdin.close()
                try:
                    automation.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    automation.kill()
                    automation.wait(timeout=5)


def picker_snapshot(process, automation):
    replies = Queue()
    patience = 120  # On a computer just started, UI Automation takes its time to load.

    def read_replies():
        for line in automation.stdout:
            replies.put(line)
        replies.put(None)

    Thread(target=read_replies, daemon=True).start()

    def read(handle, **options):
        nonlocal patience
        request = dict(handle=handle, owner=process.pid, **options)
        automation.stdin.write(json.dumps(request) + "\n")
        automation.stdin.flush()
        try:
            response, patience = replies.get(timeout=patience), 25
        except Empty:
            raise AssertionError("Ibis UIA helper timed out") from None
        if response is None:
            raise AssertionError(f"Ibis UIA helper exited (exit {automation.poll()})")
        try:
            state = json.loads(response)
        except ValueError:
            raise AssertionError("Ibis UIA helper returned invalid JSON") from None
        if state.get("error"):
            raise AssertionError(f"Ibis UIA helper failed: {state}")
        return state

    return read


def exercise_picker(driver, process, automation, reopen, *, bibliography=False):
    print(f"Launched IbisPicker.exe, PID {process.pid}", flush=True)
    window = None
    last = None
    read = picker_snapshot(process, automation)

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
        if driver.owner(target) != process.pid:
            raise Refused("The window no longer belongs to the launched picker")
        driver.bring_forward(target)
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

    def press(*keys):
        driver.send([(key, False) for key in keys] + [(key, True) for key in reversed(keys)])

    def press_then_type(keys, word):
        # Start typing immediately. Pace individual keys so a reply can arrive mid-word.
        press(*keys)
        for letter in word:
            send(lambda: driver.text(letter))
            sleep(.01)

    def replace_query(text):
        press(CTRL, 0x41)
        driver.text(text)

    def snapshot(handle=None, settings_page=None, action=None, review_query=None):
        nonlocal last
        if action and not foreground(handle):
            raise Refused("Ibis left the foreground, so the check invoked no controls")
        last = read(handle or window, settingsPage=settings_page, action=action, reviewQuery=review_query)
        return last

    def focused(state, query, control="Search"):
        return (foreground() and state.get("window") and state.get("search") and
                (state.get("focus") == control or control == "Search" and state.get("focus") == "MenuFilter") and state.get("query") == query)

    def send_checked(keys, query, control="Search"):
        if not focused(snapshot(), query, control):
            raise AssertionError(f"Ibis lost keyboard focus before a key: {last}")
        send(keys)

    def name(control):
        return dict(TAB_ORDER).get(control, f"an unexpected control ({(last or {}).get('other', control)})")

    def walk(order, keys, label):
        for control, expected in zip(order, order[1:]):
            send_checked(lambda: driver.send(keys), "invented", control)
            landed = wait(lambda: snapshot().get("focus") not in (control, "outside", None) and
                          foreground() and last["focus"], f"{label} to move keyboard focus from {name(control)}")
            if landed != expected:
                sleep(.5)  # Fail only on where focus settles.
                landed = snapshot().get("focus")
            if landed != expected:
                raise AssertionError(f"{label} from {name(control)} reached {name(landed)}, not {name(expected)}. "
                                     "If the picker's order changed on purpose, update TAB_ORDER, the "
                                     "known ids in check-picker.ps1 and the README")
            if expected in ("Results", "add-row:0", "show-paper:0") and last.get("selected") != [TITLES[0]]:
                raise AssertionError(f"Focusing the results changed the highlighted result: {last}")
        print(f"UIA observed {label}: " + " -> ".join(name(control) for control in order), flush=True)

    def expect_selection(title, citation, heading=None):
        def matches():
            state = snapshot()
            return (focused(state, "invented") and state.get("results") and
                    (heading is None or heading in state.get("headings", [])) and
                    title in state.get("titles", []) and state.get("selected") == [title] and
                    state.get("preview") == citation)
        wait(matches, f"selection {title} and preview {citation}")
        print(f"UIA selection: {title} | preview: {citation}", flush=True)

    def expect_bibliography_copy(activate, label):
        sequence = ctypes.windll.user32.GetClipboardSequenceNumber
        before = sequence()
        activate()
        wait(lambda: sequence() != before, f"{label} to write to the clipboard")
        copied = subprocess.run([str(windows_powershell()), "-NoProfile", "-NonInteractive", "-Command",
                                 "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Clipboard -Raw"],
                                check=True, capture_output=True, encoding="utf-8-sig", timeout=10,
                                creationflags=subprocess.CREATE_NO_WINDOW).stdout.strip()
        if copied != "Müller, J., & Nuñez, I. (2019). A Gazetteer of Invented Harbours. Invented Press.":
            raise AssertionError(f"{label} did not copy the expected APA bibliography entry")
        print(f"Verified {label} copied the APA bibliography entry", flush=True)
        wait(lambda: window not in driver.windows(), f"{label} to close the picker")
        reopen()
        wait(lambda: window in driver.windows(), "the picker to open again")
        bring_forward(window)
        wait(lambda: focused(snapshot(), ""), f"an empty search after {label}")

    first, second = "(Müller & Nuñez, 2019)", "(Vale & Øster, 2024)"
    both = "(Müller & Nuñez, 2019; Vale & Øster, 2024, p. 417)"
    year_only = "(Müller & Nuñez, 2019; 2024, p. 417)"

    def highlight_format(name):
        send(lambda: press(CTRL, SHIFT, 0x46))

        def selected():
            state = snapshot(action="ReadFormatPreview", review_query={"query": name, "choice": name.lower()})
            return state.get("searchFocused") and state.get("highlight") == name

        wait(selected, f"{name} selected through the main search")

    def choose_format(name):
        highlight_format(name)
        send(lambda: press(ENTER))

    def invoke(action):
        wait(lambda: snapshot(action=action).get("chosen"), action)

    def run_button_command(label):
        invoke("cmd-Actions")
        wait(lambda: snapshot().get("focus") == "MenuFilter" and foreground(), "Commands from its button")
        send_checked(lambda: driver.text(label.lower()), "")
        wait(lambda: focused(snapshot(), label.lower()) and last.get("selected") == [label], f"{label} in Commands")
        send_checked(lambda: press(ENTER), label.lower())

    def expect_page(value):
        wait(lambda: snapshot(action="ReadPage", review_query=value).get("chosen"),
             f"the focused page field with {value!r} and Format closed")

    def edit_first(value):
        invoke("CitationPreviewButton")
        invoke("EditFirst")
        expect_page(value)

    def expect_chosen(index):
        wait(lambda: snapshot().get("other") == f"ChosenReference{index} ControlType.Button",
             f"keyboard focus on chosen reference {index + 1}")

    def leave_chosen(count):
        for index in range(count):
            expect_chosen(index)
            send(lambda: press(0x27))  # Right past the last reference returns to Search.
        wait(lambda: focused(snapshot(), ""), "Right to return to Search")

    def clear_page(expected):
        send(lambda: press(CTRL, 0x41))
        send(lambda: press(BACKSPACE))
        wait(lambda: snapshot().get("preview") == expected, "the citation after clearing the page")
        send(lambda: press(ESCAPE))
        wait(lambda: focused(snapshot(), ""), "one Escape to return from the editor to search")

    def expect_first_in_apa(heading=None):
        wait(lambda: focused(snapshot(), "invented") and last.get("selected") == [TITLES[0]] and
             last.get("preview") not in (None, "", "unavailable"), "the first fixture result and its preview")
        if last.get("preview") != first:
            print(f"The picker showed preview {last['preview']!r}. Choosing APA in the Format menu", flush=True)
            choose_format("APA")
        expect_selection(TITLES[0], first, heading=heading)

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

        # Inspect screen search without capturing the desktop. Opening the
        # library menu does not choose a source or start a file dialog.
        def ready_actions():
            actions = snapshot(action="SearchActions")
            return (set((actions.get("library") or "").split("+")) == {"Ctrl", "Shift", "O"} and
                    set((actions.get("screen") or "").split("+")) == {"Ctrl", "Shift", "S"} and
                    actions.get("screenName") == "Search from Screen" and actions.get("close") == "Esc")

        wait(ready_actions, "library, screen search and close actions with their keyboard shortcuts")
        invoke("LibraryButton")
        wait(lambda: snapshot(action="LibraryMenu").get("chosen"), "the library source menu")
        send(lambda: press(ESCAPE))
        wait(lambda: focused(snapshot(), ""), "the library menu to return to search")

        send_checked(lambda: driver.text("invented"), "")
        expect_first_in_apa()
        if bibliography:
            expect_bibliography_copy(
                lambda: run_button_command(BIBLIOGRAPHY_ACTION),
                "the Commands button",
            )
            send_checked(lambda: driver.text("invented"), "")
            expect_first_in_apa()
            send_checked(lambda: press(CTRL, 0x4B), "invented")
            wait(lambda: focused(snapshot(), ""), "the keyboard command palette")
            send(lambda: driver.text("deliver bibliography entry"))
            wait(lambda: snapshot(action="ReadBibliographyPalette").get("chosen"), "the bibliography command in the palette")
            expect_bibliography_copy(lambda: send(lambda: press(ENTER)), "the keyboard command palette")
            return 0

        send_checked(lambda: press(0x28), "invented")
        expect_selection(TITLES[1], second)
        send_checked(lambda: press(0x26), "invented")
        expect_selection(TITLES[0], first)
        print("UIA verified Up and Down move through the matches", flush=True)

        # Shift+F10 belongs to the focused control. Search has its own text menu.
        send_checked(lambda: press(TAB), "invented")
        wait(lambda: focused(snapshot(), "invented", "Results"), "Tab to the selected result")
        send_checked(lambda: press(SHIFT, 0x79), "invented", "Results")
        invoke("ReadReferenceMenu")
        send(lambda: press(ESCAPE))
        wait(lambda: focused(snapshot(), "invented"), "one Escape to close Reference Actions")
        run_button_command("Edit Page or Locator")
        expect_page("")
        send(lambda: press(ESCAPE))
        expect_selection(TITLES[0], first)

        around = [control for control, _ in TAB_ORDER] + [TAB_ORDER[0][0]]
        # Shift+Tab jumps to the preview, then follows the row controls in reverse.
        walk(["Search", "CitationPreviewButton", "show-paper:0", "add-row:0", "Results", "Search"],
             [(SHIFT, False), (TAB, False), (TAB, True), (SHIFT, True)], "Shift+Tab")
        walk(around + around[1:], [(TAB, False), (TAB, True)], "Tab")
        expect_selection(TITLES[0], first)

        send_checked(lambda: press(CTRL, 0xBC), "invented")
        settings = wait(lambda: next((candidate for candidate in driver.windows()
                                      if driver.owner(candidate) == process.pid and
                                      driver.title(candidate) == "Ibis Settings"), None),
                        "the Settings window")
        for page in ("General", "Libraries", "Ibis Picker", "Citing"):
            wait(lambda: snapshot(settings, settings_page=page).get("settings"), f"the {page} control in Settings")
        if not foreground(settings):
            bring_forward(settings)
        send(lambda: press(ESCAPE), settings)
        wait(lambda: settings not in driver.windows(), "Settings to close")
        wait(lambda: focused(snapshot(), "invented"), "Settings to return to the picker's search")
        print("UIA verified Settings showed the opening shortcut, library, picker size and paste setting, "
              "and returned focus to the picker search", flush=True)

        highlight_format("Pandoc")
        for label in ("Unpin Format", "Pin Format"):
            invoke("pin")
            wait(lambda: snapshot(action="HomeReviewControl", review_query={"id": "pin"}).get("name", "") ==
                 f"{label} · Pandoc", f"{label} for the highlighted format")
            # Read without a query so the probe cannot restore a lost filter.
            def unchanged_style():
                state = snapshot(action="ReadFormatPreview", review_query={"choice": "pandoc"})
                return state.get("query") == "Pandoc" and state.get("highlight") == "Pandoc"

            wait(unchanged_style, "pinning to keep the filter and highlighted style")
        invoke("references")
        wait(lambda: focused(snapshot(), "invented") and last.get("preview") == first,
             "Back to References to preserve the search and original citation")
        choose_format("Pandoc")
        wait(lambda: focused(snapshot(), "invented") and last.get("preview") == "[@muller2019]",
             "the Pandoc citation preview")
        send_checked(lambda: replace_query("harbour"), "invented")
        wait(lambda: focused(snapshot(), "harbour") and last.get("selected") == [TITLES[0]] and
             last.get("preview") == "[@muller2019]", "the harbour match ready to add")
        send_checked(lambda: press(SHIFT, ENTER), "harbour")
        wait(lambda: focused(snapshot(), "") and last.get("preview") == "[@muller2019]",
             "Shift+Enter to add the reference and clear the search")
        send_checked(lambda: driver.text("harbour"), "")
        wait(lambda: focused(snapshot(review_query="harbour"), "harbour") and
             last.get("selected") == [TITLES[0]] and last.get("inCitation"), "the added reference found again")
        # The engine leaves a duplicate's query in place so the user can refine it.
        send_checked(lambda: press(SHIFT, ENTER), "harbour")
        wait(lambda: focused(snapshot(review_query="harbour"), "harbour") and last.get("inCitation")
             and last.get("preview") == "[@muller2019]", "a duplicate to keep the reference and search")
        send_checked(lambda: replace_query("lantern"), "harbour")
        wait(lambda: focused(snapshot(), "lantern") and last.get("preview") == "[@muller2019; @vale2024]",
             "the next match alongside the added reference")
        choose_format("APA")
        wait(lambda: focused(snapshot(), "lantern") and last.get("preview") == "(Müller & Nuñez, 2019; Vale & Øster, 2024)",
             "the APA preview of both references")
        send_checked(lambda: replace_query("vale 417"), "lantern")
        wait(lambda: focused(snapshot(), "vale 417") and last.get("references") == 2 and
             last.get("preview") == both, "the second reference and its Page 417 shorthand")
        send_checked(lambda: press(SHIFT, ENTER), "vale 417")
        wait(lambda: focused(snapshot(), "") and last.get("references") == 2 and
             last.get("preview") == both, "the two confirmed references")
        print("UIA verified two added references and the Page 417 hint", flush=True)

        # Escape closes the editor. The page stays with this occurrence.
        edit_first("")
        send(lambda: driver.text("93"))
        expect_page("93")
        send(lambda: press(ESCAPE))
        expect_chosen(0)
        send(lambda: press(CTRL, 0x4C))
        expect_page("93")
        send(lambda: press(CTRL, 0x41))
        send(lambda: driver.text("17"))
        expect_page("17")
        invoke("EditSecond")
        expect_page("417")
        send(lambda: press(ESCAPE))
        expect_chosen(1)
        send(lambda: press(CTRL, 0x4C))
        expect_page("417")
        invoke("EditFirst")
        expect_page("17")
        invoke("DetailsClose")
        leave_chosen(2)
        edited = both.replace("2019", "2019, p. 17")
        wait(lambda: focused(snapshot(), "") and last.get("preview") == edited, "the first page edit")
        send_checked(lambda: press(CTRL, 0x5A), "")
        wait(lambda: focused(snapshot(), "") and last.get("preview") == first.replace("2019", "2019, p. 17"),
             "Undo to remove only the second reference and keep the first page edit")
        send_checked(lambda: press(CTRL, 0x4C), "")
        expect_page("17")
        invoke("DetailsClose")
        wait(lambda: focused(snapshot(), ""), "closing the page edit to return to Search")
        send_checked(lambda: press(CTRL, 0x59), "")
        wait(lambda: focused(snapshot(), "") and last.get("preview") == edited,
             "Redo to close the editor and restore both pages")
        edit_first("17")
        send(lambda: press(CTRL, 0x41))
        send(lambda: press(BACKSPACE))
        expect_page("")
        invoke("DetailsClose")
        leave_chosen(2)
        wait(lambda: focused(snapshot(), "") and last.get("preview") == both, "clearing just the first page")

        send_checked(lambda: press(CTRL, 0x4C), "")
        wait(lambda: snapshot(action="ChooseYearOnly").get("chosen"), "Year only in Citation Details")
        wait(lambda: snapshot().get("preview") == year_only, "the updated citation form")
        if not focused(snapshot(), ""):
            send(lambda: press(ESCAPE))
        wait(lambda: focused(snapshot(), ""), "Citation Details to return to search")
        print("UIA switched the second reference to Year only", flush=True)

        # Typing dismisses the receipt. Check its lifetime separately from
        # the fast typing path, which must still preserve the undo history.
        send_checked(lambda: press(BACKSPACE), "")
        wait(lambda: focused(snapshot(), "") and last.get("undo"), "the removal message to offer Undo")
        citation = last["previewTop"]
        wait(lambda: not snapshot().get("undo") and last.get("previewTop") == citation,
             "the message to leave without moving the citation")
        send_checked(lambda: press(CTRL, 0x5A), "")
        wait(lambda: focused(snapshot(), "") and last.get("preview") == year_only,
             "Undo after the message expires")
        send_checked(lambda: press_then_type((BACKSPACE,), "harbour"), "")
        wait(lambda: focused(snapshot(review_query="harbour"), "harbour") and last.get("inCitation") and
             not last.get("references") and last.get("preview") == first,
             "the whole word 'harbour' after Backspace removed the last reference")
        send_checked(lambda: press(ESCAPE), "harbour")
        wait(lambda: focused(snapshot(), "") and not last.get("undo"), "typing to dismiss the removal message")
        send_checked(lambda: press_then_type((CTRL, 0x5A), "muller"), "")
        wait(lambda: focused(snapshot(), "muller") and last.get("references") == 2 and
             last.get("preview") == year_only, "the whole word 'muller' after Ctrl+Z restored the reference, form and locator")
        send_checked(lambda: press(ESCAPE), "muller")
        wait(lambda: focused(snapshot(), ""), "search to clear after Undo")

        send_checked(lambda: press_then_type((CTRL, 0x59), "harbour"), "")
        wait(lambda: focused(snapshot(review_query="harbour"), "harbour") and last.get("inCitation") and
             not last.get("references") and last.get("preview") == first,
             "the whole word 'harbour' after Ctrl+Y removed the restored reference again")
        send_checked(lambda: press(ESCAPE), "harbour")
        wait(lambda: focused(snapshot(), ""), "search to clear after Redo")
        send_checked(lambda: press(CTRL, 0x5A), "")
        wait(lambda: focused(snapshot(), "") and last.get("references") == 2 and
             last.get("preview") == year_only, "Ctrl+Z to restore the reference, form and locator after Redo")
        print("UIA verified duplicate handling and typing after Backspace, Ctrl+Z and Ctrl+Y", flush=True)

        wait(lambda: snapshot(action="EnableKeepOrder").get("chosen"), "Keep My Order in the references menu")
        wait(lambda: snapshot(action="ReadKeepOrder").get("chosen"), "Keep My Order checked in the footer")
        wait(lambda: focused(snapshot(), "", "order") and last.get("references") == 2 and last.get("preview") == year_only,
             "Keep My Order to retain focus, both references and their locator")
        print("UIA verified that Keep My Order preserved the citation and kept keyboard focus", flush=True)

        # Give focus to the same disposable document used by the other desktop journeys.
        from shots import DOCUMENT_TITLE, review_document, show_window
        with review_document() as document:
            show_window(driver, document, DOCUMENT_TITLE)
            wait(lambda: window not in driver.windows(), "foreground loss to hide the picker")
            reopen()
            wait(lambda: window in driver.windows(), "the second launch to reopen the owned picker")
            if not foreground():
                bring_forward(window)
            wait(lambda: focused(snapshot(), "") and last.get("references") == 2, "the resumed citation")
        if last.get("resumed"):
            print("UIA verified the resumed-session line", flush=True)
        send_checked(lambda: press(ESCAPE), "")
        wait(lambda: window not in driver.windows(), "Escape to hide the picker")
        reopen()
        wait(lambda: window in driver.windows(), "the picker to reopen after Escape")
        if not foreground():
            bring_forward(window)
        wait(lambda: focused(snapshot(), "") and last.get("references") == 2, "Escape to keep the citation")

        def start_over():
            run_button_command("Start Over")
            wait(lambda: focused(snapshot(), "") and not last.get("references") and last.get("preview") == "unavailable",
                 "Start Over clearing the restored citation")

        start_over()
        send_checked(lambda: press(CTRL, 0x5A), "")
        wait(lambda: focused(snapshot(), "") and last.get("references") == 2, "Ctrl+Z to bring back what Start Over cleared")
        start_over()
        print("UIA verified that Escape keeps the citation, Start Over clears it and Undo brings it back", flush=True)

        send_checked(lambda: driver.text("harbour"), "")
        wait(lambda: focused(snapshot(), "harbour") and last.get("selected") == [TITLES[0]], "the harbour match")
        choose_format("Pandoc")
        wait(lambda: focused(snapshot(), "harbour") and last.get("preview") == "[@muller2019]", "Pandoc before adding")
        send_checked(lambda: press(SHIFT, ENTER), "harbour")
        wait(lambda: focused(snapshot(), "") and last.get("selected") == [] and
             last.get("preview") == "[@muller2019]", "Shift+Enter to keep only the shelf citation active")
        send_checked(lambda: press(CTRL, 0x4B), "")
        wait(lambda: focused(snapshot(), "") and last.get("preview") == "unavailable", "Commands over the shelf")
        send_checked(lambda: driver.text("edit page or locator"), "")
        wait(lambda: focused(snapshot(), "edit page or locator") and last.get("selected") == ["Edit Page or Locator"],
             "the shelf reference's locator action in Commands")
        send_checked(lambda: press(ENTER), "edit page or locator")
        expect_page("")
        send(lambda: press(ESCAPE))
        wait(lambda: focused(snapshot(), ""), "closing the locator to return to Search")
        edit_first("")
        invalid = "17 [appendix]"
        send(lambda: driver.text(invalid))
        expect_page(invalid)
        # Pandoc can escape brackets in a locator by itself. A suffix makes the boundary ambiguous.
        wait(lambda: snapshot(action="SetAfter", review_query="and compare").get("chosen"), "entering a citation suffix")
        invoke("DetailsClose")
        leave_chosen(1)
        highlight_format("APA")
        invoke("RecoverPage")
        expect_page(invalid)
        clear_page("[@muller2019, {}and compare]")
        send_checked(lambda: press(ESCAPE), "")
        wait(lambda: window not in driver.windows(), "Escape to hide the picker")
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
