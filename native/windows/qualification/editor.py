"""A plain text window for the checks to cite into: `editor.py FILE`.

Windows 11's Notepad runs as another program and opens the person's own unsaved tabs, so a check can't use it."""
import ctypes
from ctypes import wintypes
from pathlib import Path
import sys

user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
PROC = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)


class WNDCLASS(ctypes.Structure):
    _fields_ = [("style", wintypes.UINT), ("proc", PROC), ("cls", ctypes.c_int), ("wnd", ctypes.c_int),
                ("instance", wintypes.HINSTANCE), ("icon", wintypes.HANDLE), ("cursor", wintypes.HANDLE),
                ("background", wintypes.HANDLE), ("menu", wintypes.LPCWSTR), ("name", wintypes.LPCWSTR)]


for function, arguments, result in (
        (user32.DefWindowProcW, [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM], ctypes.c_ssize_t),
        (user32.CreateWindowExW, [wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD, *[ctypes.c_int] * 4,
                                  wintypes.HWND, wintypes.HMENU, wintypes.HINSTANCE, wintypes.LPVOID], wintypes.HWND),
        (user32.SetFocus, [wintypes.HWND], wintypes.HWND),
        (user32.MoveWindow, [wintypes.HWND, *[ctypes.c_int] * 4, wintypes.BOOL], wintypes.BOOL),
        (user32.SetForegroundWindow, [wintypes.HWND], wintypes.BOOL),
        (user32.SetWindowTextW, [wintypes.HWND, wintypes.LPCWSTR], wintypes.BOOL),
        (user32.SendMessageW, [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM], ctypes.c_ssize_t),
        (user32.GetMessageW, [ctypes.POINTER(wintypes.MSG), wintypes.HWND, wintypes.UINT, wintypes.UINT], ctypes.c_int),
        (user32.GetKeyState, [ctypes.c_int], ctypes.c_short),
        (user32.GetWindowTextLengthW, [wintypes.HWND], ctypes.c_int),
        (user32.GetWindowTextW, [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
        (kernel32.GetModuleHandleW, [wintypes.LPCWSTR], wintypes.HMODULE)):
    function.argtypes, function.restype = arguments, result


def main(path):
    edit = None

    @PROC
    def proc(window, message, wparam, lparam):
        if message == 0x0007 and edit:  # WM_SETFOCUS
            user32.SetFocus(edit)
        elif message == 0x0005 and edit:  # WM_SIZE
            user32.MoveWindow(edit, 0, 0, lparam & 0xFFFF, lparam >> 16 & 0xFFFF, True)
        elif message == 0x0002:  # WM_DESTROY
            user32.PostQuitMessage(0)
        else:
            return user32.DefWindowProcW(window, message, wparam, lparam)
        return 0

    instance = kernel32.GetModuleHandleW(None)
    window_class = WNDCLASS(proc=proc, instance=instance, background=6, name="IbisCheckEditor")
    if not user32.RegisterClassW(ctypes.byref(window_class)):
        raise ctypes.WinError(ctypes.get_last_error())
    # WS_OVERLAPPEDWINDOW, then a child Edit: visible, scrolls, several lines, keeps its selection shown.
    window = user32.CreateWindowExW(0, window_class.name, f"{path.name} - Ibis check", 0x00CF0000,
                                    120, 120, 700, 400, None, None, instance, None)
    edit = user32.CreateWindowExW(0, "Edit", "", 0x50200000 | 0x0004 | 0x0040 | 0x0100 | 0x1000,
                                  0, 0, 680, 360, window, None, instance, None)
    if not window or not edit:
        raise ctypes.WinError(ctypes.get_last_error())
    user32.SetWindowTextW(edit, path.read_text(encoding="utf-8"))
    user32.ShowWindow(wintypes.HWND(window), 5)
    user32.SetForegroundWindow(window)
    user32.SetFocus(edit)
    message = wintypes.MSG()
    while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
        if message.message == 0x0100 and message.wParam == 0x53 and user32.GetKeyState(0x11) < 0:  # Ctrl+S
            text = ctypes.create_unicode_buffer(user32.GetWindowTextLengthW(edit) + 1)
            user32.GetWindowTextW(edit, text, len(text))
            path.write_text(text.value, encoding="utf-8")
            user32.SendMessageW(edit, 0x00B9, 0, 0)  # EM_SETMODIFY
            continue
        user32.TranslateMessage(ctypes.byref(message))
        user32.DispatchMessageW(ctypes.byref(message))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
