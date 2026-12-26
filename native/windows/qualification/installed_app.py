"""UI Automation on the disposable Windows runner. Never send desktop-wide input."""
import ctypes
from ntpath import basename
from pathlib import Path
import re
import subprocess
import sys
import time
import winreg

from PIL import Image
from pywinauto import Desktop
from pywinauto.timings import wait_until
import pywintypes
import win32api
import win32clipboard
import win32con
import win32gui
import win32process
import win32ui

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "scripts"))
from native_check import say, say_variant

PICKER = say("app-window-picker")
LANTERNS = "(Vale & Øster, 2024)"


def registration():
    def value(key, name):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as handle:
                return winreg.QueryValueEx(handle, name)[0]
        except FileNotFoundError:
            return ""

    prefix = "Software\\Microsoft\\Windows\\CurrentVersion\\"
    uninstall = {name: value(prefix + "Uninstall\\Ibis", name)
                 for name in ("DisplayName", "DisplayIcon", "InstallLocation", "UninstallString")}
    return {"Path": value("Environment", "Path"), "Run": value(prefix + "Run", "Ibis"),
            "Uninstall": uninstall if any(uninstall.values()) else None}


def window(pid, title=PICKER):
    spec = Desktop(backend="uia").window(process=pid, title=title)
    spec.wait("ready", timeout=40)
    return spec


def control(parent, **criteria):
    item = parent.child_window(**criteria)
    item.wait("ready", timeout=30)
    return item.wrapper_object()


def capture(spec, path):
    # Render just this HWND, including when the runner desktop is covered.
    time.sleep(.6)
    handle = spec.wrapper_object().handle
    x, y, right, bottom = win32gui.GetWindowRect(handle)
    width, height = right - x, bottom - y
    dc = win32gui.GetWindowDC(handle)
    source = win32ui.CreateDCFromHandle(dc)
    target = source.CreateCompatibleDC()
    bitmap = win32ui.CreateBitmap()
    try:
        bitmap.CreateCompatibleBitmap(source, width, height)
        target.SelectObject(bitmap)
        assert ctypes.windll.user32.PrintWindow(ctypes.c_void_p(handle), ctypes.c_void_p(target.GetSafeHdc()), 2)
        image = Image.frombytes("RGB", (width, height), bitmap.GetBitmapBits(True), "raw", "BGRX", 0, 1)
        image.save(path)
        dark, light = image.convert("L").getextrema()
        assert light - dark > 30, f"Blank window capture: {path.name}"
    finally:
        target.DeleteDC()
        source.DeleteDC()
        win32gui.ReleaseDC(handle, dc)
        win32gui.DeleteObject(bitmap.GetHandle())


def search(pid, query, expected):
    picker = window(pid)
    control(picker, auto_id="Search").iface_value.SetValue(query)
    control(picker, auto_id="CitationPreviewButton", title_re=".*" + re.escape(expected))
    return picker


def welcome(pid, shots):
    guide = window(pid, say("onboarding-title"))

    def next_button(message):
        return control(guide, auto_id="Next", title=say(message), control_type="Button")

    capture(guide, shots / "01-welcome.png")
    next_button("settings-welcome-try-citation").iface_invoke.Invoke()
    next_button("settings-welcome-try-open").iface_invoke.Invoke()
    practice = search(pid, "shannon", "(Shannon, 1948)")
    control(practice, auto_id="CopyCitation", title=say("picker-native-practice-confirm")).iface_invoke.Invoke()
    proceed = next_button("onboarding-next")
    capture(guide, shots / "02-practice.png")
    proceed.iface_invoke.Invoke()
    control(guide, title=say("settings-welcome-writing-google-docs"), control_type="CheckBox")
    next_button("onboarding-next").iface_invoke.Invoke()
    login = guide.child_window(title=say_variant("general-login-label", "windows"),
                               class_name="ToggleSwitch", visible_only=False)
    login.wait("enabled", timeout=30)
    login.wrapper_object().iface_toggle.Toggle()
    # The switch stays enabled while Windows saves the login command.
    wait_until(30, .1, lambda: bool(registration()["Run"]))
    login.wait("enabled", timeout=30)
    # Practice used samples. Until we choose a file, Next returns to the library page.
    next_button("settings-welcome-choose")
    control(guide, auto_id="Alternative", title=say("settings-welcome-finish")).iface_invoke.Invoke()
    guide.wait_not("visible", timeout=20)
    print("Completed Welcome, made a practice citation and enabled login", flush=True)


def process_name(handle):
    try:
        _, pid = win32process.GetWindowThreadProcessId(handle)
        process = win32api.OpenProcess(win32con.PROCESS_QUERY_INFORMATION | win32con.PROCESS_VM_READ, False, pid)
        try:
            return basename(win32process.GetModuleFileNameEx(process, 0))
        finally:
            process.Close()
    except win32api.error:
        return "unknown"


def foreground(picker):
    try:
        handle = win32gui.GetForegroundWindow()
        if not handle:
            return "none picker=False"
        name = win32gui.GetClassName(handle)
    except win32api.error:
        return "unknown picker=unknown"
    return f"{name} {process_name(handle)} picker={handle == picker}"


def copy_failure(picker, handle, shots, front, moved, holders):
    now = foreground(handle)
    visible = bool(win32gui.IsWindowVisible(handle))
    notice = []
    shot = ""
    if visible:
        try:
            for name in ("PickerNotice", "Status"):
                item = picker.child_window(auto_id=name, visible_only=False)
                if item.exists(timeout=0) and item.is_visible():
                    bar = item.wrapper_object()
                    notice.extend(part.window_text() for part in [bar, *bar.descendants(control_type="Text")])
        except Exception:
            notice.append("unavailable")
        try:
            capture(picker, shots / "03-copy-failed.png")
        except Exception:
            shot = ", capture failed"
    words = " ".join(dict.fromkeys(filter(None, notice)))
    return AssertionError(f"Copy Citation did not reach the clipboard. Before press: {front}, now: {now}, "
                          f"visible={visible}, notice={words or 'none'}, sequence moved={moved}, "
                          f"open by={', '.join(sorted(holders)) or 'none seen'}{shot}")


def copied_text(before, holders):
    # Windows advances the sequence while the writer still has the clipboard open.
    user = ctypes.windll.user32
    user.GetOpenClipboardWindow.restype = ctypes.c_void_p
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        if opener := user.GetOpenClipboardWindow():
            holders.add(process_name(opener))
        if user.GetClipboardSequenceNumber() != before:
            try:
                win32clipboard.OpenClipboard()
                try:
                    if win32clipboard.IsClipboardFormatAvailable(win32clipboard.CF_UNICODETEXT):
                        return win32clipboard.GetClipboardData(win32clipboard.CF_UNICODETEXT)
                finally:
                    win32clipboard.CloseClipboard()
            except pywintypes.error:
                pass
        time.sleep(.1)
    return None


def cite(pid, shots, document):
    picker = search(pid, "lantern", LANTERNS)
    capture(picker, shots / "03-updated.png")
    handle = picker.wrapper_object().handle
    # Paste is off. Only a paste gives the previous clipboard back.
    copy = control(picker, auto_id="CopyCitation", title=say("picker-native-copy-citation"))
    before = ctypes.windll.user32.GetClipboardSequenceNumber()
    front, holders = foreground(handle), set()
    copy.iface_invoke.Invoke()
    citation = copied_text(before, holders)
    if citation != LANTERNS:
        moved = ctypes.windll.user32.GetClipboardSequenceNumber() != before
        raise copy_failure(picker, handle, shots, front, moved, holders)
    document.write_text(f"Lanterns marked the harbour {citation}.\n", encoding="utf-8")
    print("Copied a citation from the installed picker", flush=True)


def recovered(pid, shots):
    capture(search(pid, "harbour", "(Müller & Nuñez, 2019)"), shots / "04-rolled-back.png")


def sign_in(app, root, env, shots):
    # Signing out would end the Actions session. Run Windows' registered command,
    # then summon the hidden copy and require that process to answer.
    command = registration()["Run"]
    assert command == f'"{app / "IbisPicker.exe"}" --startup'
    ready = app / ".ibis-started"
    assert not ready.exists()
    startup = subprocess.Popen(command, cwd=root, env=dict(env, IBIS_CONFIRM_START="1"))
    deadline = time.monotonic() + 60  # Same startup confirmation as the updater.
    while not ready.exists():
        if startup.poll() is not None or time.monotonic() >= deadline:
            raise AssertionError("The registered login command did not start Ibis")
        time.sleep(.2)
    ready.unlink()
    picker = Desktop(backend="uia").window(process=startup.pid, title=PICKER)
    assert startup.poll() is None and not picker.exists(timeout=1)
    subprocess.run([app / "IbisPicker.exe"], cwd=root, env=env, timeout=30, check=True)
    capture(search(startup.pid, "lantern", LANTERNS), shots / "05-login.png")
    print("Repair restored Start. The registered login item started hidden and answered a launch.", flush=True)
