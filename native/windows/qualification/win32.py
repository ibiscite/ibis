"""The few Win32 calls the picker check needs: windows, keys and close."""
import ctypes
from contextlib import contextmanager
from ctypes import wintypes


class Unavailable(RuntimeError):
    """The check cannot run in this session."""

    def __init__(self, message, code):
        super().__init__(message)
        self.code = code


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class INPUT(ctypes.Structure):
    class _Input(ctypes.Union):
        _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]
    _anonymous_ = ("input",)
    _fields_ = [("type", wintypes.DWORD), ("input", _Input)]


@contextmanager
def process_job():
    """Own the app and its detached engine for the lifetime of the check."""
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    handle, boolean = wintypes.HANDLE, wintypes.BOOL
    for function, arguments, result in (
            (kernel32.CreateJobObjectW, [ctypes.c_void_p, wintypes.LPCWSTR], handle),
            (kernel32.OpenProcess, [wintypes.DWORD, boolean, wintypes.DWORD], handle),
            (kernel32.AssignProcessToJobObject, [handle, handle], boolean),
            (kernel32.TerminateJobObject, [handle, wintypes.UINT], boolean),
            (kernel32.CloseHandle, [handle], boolean)):
        function.argtypes, function.restype = arguments, result

    job = kernel32.CreateJobObjectW(None, None)
    if not job:
        raise ctypes.WinError(ctypes.get_last_error())

    def own(pid):
        process = kernel32.OpenProcess(0x0101, False, pid)  # PROCESS_SET_QUOTA | PROCESS_TERMINATE
        if not process:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            if not kernel32.AssignProcessToJobObject(job, process):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            kernel32.CloseHandle(process)

    try:
        yield own
    finally:
        try:
            if not kernel32.TerminateJobObject(job, 1):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            kernel32.CloseHandle(job)


class Windows:
    """Visible top-level windows, their owners and titles, and keyboard input."""

    def __init__(self):
        user32 = self.user32 = ctypes.WinDLL("user32", use_last_error=True)
        HWND, UINT = wintypes.HWND, wintypes.UINT
        self.Visitor = ctypes.WINFUNCTYPE(wintypes.BOOL, HWND, wintypes.LPARAM)
        for function, arguments, result in (
                (user32.GetClipboardOwner, [], HWND),
                (user32.FindWindowExW, [HWND, HWND, wintypes.LPCWSTR, wintypes.LPCWSTR], HWND),
                (user32.EnumWindows, [self.Visitor, wintypes.LPARAM], wintypes.BOOL),
                (user32.GetWindowThreadProcessId, [HWND, ctypes.POINTER(wintypes.DWORD)], wintypes.DWORD),
                (user32.GetWindowTextW, [HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
                (user32.GetClassNameW, [HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
                (user32.IsWindowVisible, [HWND], wintypes.BOOL),
                (user32.GetForegroundWindow, [], HWND),
                (user32.SetForegroundWindow, [HWND], wintypes.BOOL),
                (user32.SetWindowPos, [HWND, HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, UINT], wintypes.BOOL),
                (user32.GetWindowRect, [HWND, ctypes.POINTER(wintypes.RECT)], wintypes.BOOL),
                (user32.GetDpiForWindow, [HWND], UINT),
                (user32.SetThreadDpiAwarenessContext, [wintypes.HANDLE], wintypes.HANDLE),
                (user32.GetCursorPos, [ctypes.POINTER(wintypes.POINT)], wintypes.BOOL),
                (user32.SetCursorPos, [ctypes.c_int, ctypes.c_int], wintypes.BOOL),
                (user32.WindowFromPoint, [wintypes.POINT], HWND),
                (user32.GetAncestor, [HWND, UINT], HWND),
                (user32.SendMessageTimeoutW, [HWND, UINT, wintypes.WPARAM, wintypes.LPARAM, UINT, UINT,
                                              ctypes.POINTER(ctypes.c_size_t)], ctypes.c_size_t),
                (user32.SendInput, [UINT, ctypes.c_void_p, ctypes.c_int], UINT),
                (user32.OpenInputDesktop, [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD], wintypes.HANDLE),
                (user32.CloseDesktop, [wintypes.HANDLE], wintypes.BOOL)):
            function.argtypes, function.restype = arguments, result
        # A locked, signed-out or disconnected session (as over ssh) has no
        # desktop to send keys to or bring windows forward on.
        desktop = user32.OpenInputDesktop(0, False, 0x0100)  # DESKTOP_SWITCHDESKTOP
        if not desktop:
            raise Unavailable("Run the check in a signed-in, unlocked Windows session", "native-session")
        user32.CloseDesktop(desktop)

    def windows(self, *, visible=True):
        found = []
        visit = self.Visitor(lambda window, _data: found.append(window) or True)
        self.user32.EnumWindows(visit, 0)
        return [window for window in found if window and (not visible or self.user32.IsWindowVisible(window))]

    def owner(self, window):
        pid = wintypes.DWORD()
        self.user32.GetWindowThreadProcessId(window, ctypes.byref(pid))
        return pid.value

    def title(self, window):
        text = ctypes.create_unicode_buffer(256)
        self.user32.GetWindowTextW(window, text, 256)
        return text.value

    def kind(self, window):
        text = ctypes.create_unicode_buffer(64)
        self.user32.GetClassNameW(window, text, 64)
        return text.value

    def foreground(self):
        return self.user32.GetForegroundWindow()

    def resize(self, window, width):
        previous = self.user32.SetThreadDpiAwarenessContext(wintypes.HANDLE(-4))  # PER_MONITOR_AWARE_V2
        if not previous:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            rect = wintypes.RECT()
            dpi = self.user32.GetDpiForWindow(window)
            if not dpi or not self.user32.GetWindowRect(window, ctypes.byref(rect)):
                raise ctypes.WinError(ctypes.get_last_error())
            flags = 0x0016  # SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER
            if not self.user32.SetWindowPos(window, None, 0, 0, round(width * dpi / 96), rect.bottom - rect.top, flags):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            self.user32.SetThreadDpiAwarenessContext(previous)

    def bring_forward(self, window):
        if self.user32.SetForegroundWindow(window) or self.foreground() == window:
            return

        # The popup may already be visible while Windows refuses programmatic activation.
        # Raise only the owned test window without activating it, then click its visible area.
        flags = 0x0013  # SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE
        if not self.user32.SetWindowPos(window, wintypes.HWND(-1), 0, 0, 0, 0, flags):
            return
        try:
            self._activate_visible_window(window)
        finally:
            self.user32.SetWindowPos(window, wintypes.HWND(-2), 0, 0, 0, 0, flags)

    def _activate_visible_window(self, window):
        rect, cursor = wintypes.RECT(), wintypes.POINT()
        if not self.user32.GetWindowRect(window, ctypes.byref(rect)) or not self.user32.GetCursorPos(ctypes.byref(cursor)):
            return
        point = wintypes.POINT(rect.left + (rect.right - rect.left) // 4, rect.top + 24)
        if self.user32.GetAncestor(self.user32.WindowFromPoint(point), 2) != window:
            return
        if not self.user32.SetCursorPos(point.x, point.y):
            return
        try:
            current = wintypes.POINT()
            if (self.user32.GetCursorPos(ctypes.byref(current)) and (current.x, current.y) == (point.x, point.y) and
                    self.user32.GetAncestor(self.user32.WindowFromPoint(current), 2) == window):
                click = (INPUT * 2)()
                for item, flag in zip(click, (0x0002, 0x0004)):  # LEFTDOWN, LEFTUP
                    item.mi = MOUSEINPUT(0, 0, 0, flag, 0, 0)
                self.user32.SendInput(len(click), click, ctypes.sizeof(INPUT))
        finally:
            if self.user32.GetCursorPos(ctypes.byref(current)) and (current.x, current.y) == (point.x, point.y):
                self.user32.SetCursorPos(cursor.x, cursor.y)

    def message(self, window, message, wparam=0, lparam=0):
        result = ctypes.c_size_t()
        # SMTO_ABORTIFHUNG: a hung window fails the call instead of the run.
        if not self.user32.SendMessageTimeoutW(window, message, wparam, lparam, 0x0002, 5000, ctypes.byref(result)):
            raise RuntimeError("A window did not answer")
        return result.value

    def send(self, keys, unicode=False):
        """Send (virtual key or character, key up) pairs through SendInput."""
        inputs = (INPUT * len(keys))()
        for item, (code, up) in zip(inputs, keys):
            item.type = 1  # INPUT_KEYBOARD
            flags = (0x0002 if up else 0) | (0x0004 if unicode else 0)  # KEYUP, UNICODE
            item.ki = KEYBDINPUT(0 if unicode else code, code if unicode else 0, flags, 0, 0)
        if self.user32.SendInput(len(keys), inputs, ctypes.sizeof(INPUT)) != len(keys):
            raise RuntimeError("Windows refused the check's keys")

    def text(self, text):
        self.send([(ord(character), up) for character in text for up in (False, True)], unicode=True)


class Notepad:
    original = "The orchard lanterns "

    def __init__(self, driver, env):
        from pathlib import Path
        import subprocess
        from shots import wait
        self.driver = driver
        self.path = Path(env["HOME"]) / "IbisOrchard.txt"
        self.path.write_text(self.original)
        self.process = subprocess.Popen([Path(env["SYSTEMROOT"]) / "System32/notepad.exe", self.path], env=env)
        try:
            self.window = wait(self.process, lambda: next((w for w in driver.windows()
                if driver.owner(w) == self.process.pid and driver.kind(w) == "Notepad"
                and self.path.stem in driver.title(w)), None), "owned Notepad document")
            self.edit = driver.user32.FindWindowExW(self.window, None, "Edit", None)
            wait(self.process, self.matches, "original Notepad text")
            self.press(0x11, 0x23)  # Ctrl+End
        except BaseException:
            self.stop()
            raise

    def added(self):
        """What stands after the original text, or None while Notepad is not in front or the original changed."""
        d = self.driver
        if self.process.poll() is not None or d.owner(self.window) != self.process.pid or d.owner(self.edit) != self.process.pid:
            raise RuntimeError("Lost the owned Notepad document")
        if d.foreground() != self.window or self.path.stem not in d.title(self.window):
            return None
        text = ctypes.create_unicode_buffer(512)
        d.message(self.edit, 0x000D, len(text), ctypes.addressof(text))  # WM_GETTEXT
        return text.value.removeprefix(self.original) if text.value.startswith(self.original) else None

    def matches(self, suffix=""):
        return self.added() == suffix

    def press(self, *keys, suffix=""):
        if not self.matches(suffix):
            raise RuntimeError("Notepad lost focus or the text changed")
        self.driver.send([(k, False) for k in keys] + [(k, True) for k in reversed(keys)])

    def close(self):
        # Win10 Notepad still marks the document modified after Undo.
        from shots import wait
        self.press(0x11, 0x53)
        wait(self.process, lambda: self.matches() and not self.driver.message(self.edit, 0xB8),
             "Notepad to clear its modified flag")
        self.driver.message(self.window, 0x0010)
        if self.process.wait(timeout=5) or self.path.read_text() != self.original:
            raise AssertionError("Notepad did not save the original document")

    def stop(self):
        if self.process.poll() is None:
            self.process.terminate()
            self.process.wait(timeout=5)
