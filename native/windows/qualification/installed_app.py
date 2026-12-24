"""UI Automation on the disposable Windows runner. Never send desktop-wide input."""
import ctypes
import subprocess
import time
import winreg

from PIL import Image
from pywinauto import Desktop
import win32clipboard
import win32gui
import win32ui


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


def window(pid, title="Ibis Picker"):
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
    control(picker, auto_id="CitationPreviewButton", title_re=expected)
    return picker


def welcome(pid, shots):
    guide = window(pid, "Welcome to Ibis")
    capture(guide, shots / "01-welcome.png")
    control(guide, auto_id="Next").iface_invoke.Invoke()
    control(guide, title="Try It", control_type="Button").iface_invoke.Invoke()
    practice = search(pid, "shannon", ".*Shannon.*1948.*")
    control(practice, auto_id="CopyCitation").iface_invoke.Invoke()
    control(guide, title="Try Again", control_type="Button")
    capture(guide, shots / "02-practice.png")
    control(guide, auto_id="Next").iface_invoke.Invoke()
    control(guide, title="Google Docs", control_type="CheckBox")
    control(guide, auto_id="Next").iface_invoke.Invoke()
    login = guide.child_window(title="Start Ibis when you sign in", class_name="ToggleSwitch", visible_only=False)
    login.wait("enabled", timeout=30)
    login.wrapper_object().iface_toggle.Toggle()
    login.wait("enabled", timeout=30)
    assert registration()["Run"]
    control(guide, title="Add Your First Paper", control_type="Button").iface_invoke.Invoke()
    guide.wait_not("visible", timeout=20)
    window(pid, "Ibis")
    print("Completed Welcome, made a practice citation and enabled login", flush=True)


def cite(pid, shots, document):
    picker = search(pid, "lantern", ".*[Vv]ale.*2024.*")
    capture(picker, shots / "03-updated.png")
    before = ctypes.windll.user32.GetClipboardSequenceNumber()
    control(picker, auto_id="CopyCitation").iface_invoke.Invoke()
    deadline = time.monotonic() + 20
    while ctypes.windll.user32.GetClipboardSequenceNumber() == before:
        if time.monotonic() >= deadline:
            raise AssertionError("Copy Citation did not reach the clipboard")
        time.sleep(.1)
    win32clipboard.OpenClipboard()
    try:
        citation = win32clipboard.GetClipboardData(win32clipboard.CF_UNICODETEXT)
    finally:
        win32clipboard.CloseClipboard()
    assert "vale" in citation.lower() and "2024" in citation, citation
    document.write_text(f"Lanterns marked the harbour {citation}.\n", encoding="utf-8")
    print("Copied a citation from the installed picker", flush=True)


def recovered(pid, shots):
    capture(search(pid, "harbour", ".*2019.*"), shots / "04-rolled-back.png")


def sign_in(app, root, env, shots):
    # Signing out would end the Actions session. Run Windows' registered command,
    # then summon the hidden copy and require that process to answer.
    command = registration()["Run"]
    assert command == f'"{app / "IbisPicker.exe"}" --startup'
    ready = app / ".ibis-started"
    assert not ready.exists()
    startup = subprocess.Popen(command, cwd=root, env=dict(env, IBIS_CONFIRM_START="1"))
    deadline = time.monotonic() + 40
    while not ready.exists():
        if startup.poll() is not None or time.monotonic() >= deadline:
            raise AssertionError("The registered login command did not start Ibis")
        time.sleep(.2)
    ready.unlink()
    picker = Desktop(backend="uia").window(process=startup.pid, title="Ibis Picker")
    assert startup.poll() is None and not picker.exists(timeout=1)
    subprocess.run([app / "IbisPicker.exe"], cwd=root, env=env, timeout=30, check=True)
    capture(search(startup.pid, "lantern", ".*2024.*"), shots / "05-login.png")
    print("Repair restored Start. The registered login item started hidden and answered a launch.", flush=True)
