"""The few Win32 calls the picker check needs: windows, keys and close."""
import ctypes
from ctypes import wintypes


class Unavailable(RuntimeError):
    """The check cannot run in this session."""

    def __init__(self, message, code):
        super().__init__(message)
        self.code = code


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class MOUSEINPUT(ctypes.Structure):  # Only so the union has SendInput's size.
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class INPUT(ctypes.Structure):
    class _Input(ctypes.Union):
        _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]
    _anonymous_ = ("input",)
    _fields_ = [("type", wintypes.DWORD), ("input", _Input)]


class Windows:
    """Visible top-level windows, their owners and titles, and keyboard input."""

    def __init__(self):
        user32 = self.user32 = ctypes.WinDLL("user32", use_last_error=True)
        HWND, UINT = wintypes.HWND, wintypes.UINT
        self.Visitor = ctypes.WINFUNCTYPE(wintypes.BOOL, HWND, wintypes.LPARAM)
        for function, arguments, result in (
                (user32.EnumWindows, [self.Visitor, wintypes.LPARAM], wintypes.BOOL),
                (user32.GetWindowThreadProcessId, [HWND, ctypes.POINTER(wintypes.DWORD)], wintypes.DWORD),
                (user32.GetWindowTextW, [HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
                (user32.GetClassNameW, [HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
                (user32.IsWindowVisible, [HWND], wintypes.BOOL),
                (user32.GetForegroundWindow, [], HWND),
                (user32.SetForegroundWindow, [HWND], wintypes.BOOL),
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

    def windows(self):
        found = []
        visit = self.Visitor(lambda window, _data: found.append(window) or True)
        self.user32.EnumWindows(visit, 0)
        return [window for window in found if window and self.user32.IsWindowVisible(window)]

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
