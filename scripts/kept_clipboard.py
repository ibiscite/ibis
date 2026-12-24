#!/usr/bin/env python3
"""Keep what the person copied while a check uses their clipboard, and give it back.

In a check:        with kept_clipboard(): ...
For any command:   python3 scripts/kept_clipboard.py COMMAND [ARGUMENT...]

A second process holds the clipboard in memory only. It gives it back when the check ends, fails or is killed,
because its input closes then. What it could not give back whole, such as a promised file or a password, it leaves
alone: it waits until something else is copied. Nothing it reads is printed or written to a file."""
from contextlib import contextmanager, suppress
import os
import subprocess
import sys
import threading

WAIT = 600  # Seconds until the person has copied something that can be kept.

# Runs in osascript, so it needs no build. The argument names another pasteboard for a test.
MAC = r"""
ObjC.import('AppKit')
const say = word => $.NSFileHandle.fileHandleWithStandardOutput.writeData($(word + '\n').dataUsingEncoding(4))
function keep(board) {
  const kept = [], items = board.pasteboardItems
  if (items.isNil()) return board.types.isNil() || !board.types.count ? kept : null
  for (let i = 0; i < items.count; i++) {
    const item = items.objectAtIndex(i), copy = $.NSPasteboardItem.alloc.init
    for (let j = 0; j < item.types.count; j++) {
      const type = item.types.objectAtIndex(j)
      if (/promise|nspasteboard\.(Concealed|Transient)/i.test(type.js)) return null
      const data = item.dataForType(type)
      if (data.isNil() || !copy.setDataForType(data, type)) return null
    }
    kept.push(copy)
  }
  return kept
}
function run(names) {
  const board = names.length ? $.NSPasteboard.pasteboardWithName($(names[0])) : $.NSPasteboard.generalPasteboard
  let kept, before
  for (let told = false;; delay(1)) {
    before = board.changeCount
    kept = keep(board)
    if (kept && board.changeCount === before) break
    if (!kept && !told) { say('waiting'); told = true }
  }
  say('kept')
  $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile
  if (board.changeCount !== before) {
    board.clearContents
    if (kept.length && !board.writeObjects($(kept))) { say('failed'); return }
  }
  say('given back')
}
"""


def say(word):
    print(word, flush=True)


def hold_linux():
    """The X11 clipboard, which GNOME shares with its Wayland apps. X11 needs no focus to read it."""
    os.environ["GDK_BACKEND"] = "x11"
    import gi
    gi.require_version("Gdk", "4.0")
    gi.require_version("Gtk", "4.0")
    from gi.repository import Gdk, Gio, GLib, Gtk
    if not Gtk.init_check():
        return say("failed")
    board, loop = Gdk.Display.get_default().get_clipboard(), GLib.MainLoop()
    changes = [0]
    board.connect("changed", lambda *_: changes.__setitem__(0, changes[0] + 1))

    def read(kind):
        found = []

        def spliced(sink, result):
            try:
                sink.splice_finish(result)
                found.append(sink.steal_as_bytes())
            except GLib.Error:
                pass
            loop.quit()

        def opened(_, result):
            try:
                stream, _kind = board.read_finish(result)
            except GLib.Error:
                return loop.quit()
            sink = Gio.MemoryOutputStream.new_resizable()
            sink.splice_async(stream, Gio.OutputStreamSpliceFlags.CLOSE_SOURCE | Gio.OutputStreamSpliceFlags.CLOSE_TARGET,
                              GLib.PRIORITY_DEFAULT, None, spliced)

        stop = Gio.Cancellable()
        timer = GLib.timeout_add_seconds(10, lambda: stop.cancel() or True)
        board.read_async([kind], GLib.PRIORITY_DEFAULT, stop, opened)
        loop.run()
        GLib.source_remove(timer)
        return found[0] if found else None

    def keep():
        kept = []
        for kind in board.get_formats().get_mime_types() or []:
            if kind.startswith("application/vnd.portal.") or kind == "x-kde-passwordManagerHint":
                return None
            data = read(kind)
            if data is None:
                return None
            kept.append(Gdk.ContentProvider.new_for_bytes(kind, data))
        return kept

    def rest(seconds):
        GLib.timeout_add(int(seconds * 1000), loop.quit)
        loop.run()

    told = False
    while True:
        rest(0.5)
        before = changes[0]
        kept = keep()
        if kept is not None and changes[0] == before:
            break
        if kept is None and not told:
            told = say("waiting") or True
    say("kept")
    threading.Thread(target=lambda: (sys.stdin.read(), GLib.idle_add(loop.quit)), daemon=True).start()
    loop.run()
    if changes[0] != before:
        board.set_content(Gdk.ContentProvider.new_union(kept) if kept else None)
        rest(0.2)
    say("given back")
    # On Linux the copied data lives in the app that offers it, so stay until something else is copied.
    while kept and board.is_local():
        rest(1)


def hold_windows():
    import ctypes
    from ctypes import wintypes as w
    from time import sleep
    user, kernel = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
    gdi = ctypes.WinDLL("gdi32")
    for function, result, *arguments in (
            (gdi.CopyEnhMetaFileW, w.HANDLE, w.HANDLE, w.LPCWSTR),
            (user.OpenClipboard, w.BOOL, w.HWND), (user.CloseClipboard, w.BOOL), (user.EmptyClipboard, w.BOOL),
            (user.EnumClipboardFormats, w.UINT, w.UINT), (user.GetClipboardData, w.HANDLE, w.UINT),
            (user.SetClipboardData, w.HANDLE, w.UINT, w.HANDLE), (user.GetClipboardSequenceNumber, w.DWORD),
            (user.GetClipboardFormatNameW, ctypes.c_int, w.UINT, w.LPWSTR, ctypes.c_int),
            (user.CreateWindowExW, w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int,
             ctypes.c_int, ctypes.c_int, w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID),
            (kernel.GlobalAlloc, w.HGLOBAL, w.UINT, ctypes.c_size_t), (kernel.GlobalLock, w.LPVOID, w.HGLOBAL),
            (kernel.GlobalUnlock, w.BOOL, w.HGLOBAL), (kernel.GlobalSize, ctypes.c_size_t, w.HGLOBAL)):
        function.restype, function.argtypes = result, arguments
    window = user.CreateWindowExW(0, "STATIC", None, 0, 0, 0, 0, 0, w.HWND(-3), None, None, None)  # Message-only.

    # Every kind an app names itself is plain memory, as are these: text, files and pictures.
    memory_kinds, drawing = {1, 7, 8, 13, 15, 16, 17}, 14
    made_again = {2, 3, 9}  # Windows makes these again from the picture or the drawing.
    of_the_owner = {"DataObject", "Ole Private Data"}  # They say who offered it, and hold nothing of it.
    # A promised file, and what a password manager copies.
    refused = {"FileGroupDescriptor", "FileGroupDescriptorW", "FileContents",
               "ExcludeClipboardContentFromMonitorProcessing"}

    @contextmanager
    def clipboard():
        for _ in range(100):
            if user.OpenClipboard(window):
                break
            sleep(0.05)
        else:
            raise OSError("The clipboard stays in use")
        try:
            yield
        finally:
            user.CloseClipboard()

    def keep():
        kept, form = [], 0
        with clipboard():
            while form := user.EnumClipboardFormats(form):
                name = ctypes.create_unicode_buffer(256)
                user.GetClipboardFormatNameW(form, name, 256)
                if form in made_again or name.value in of_the_owner:
                    continue
                if name.value in refused or form < 0xC000 and form not in memory_kinds | {drawing}:
                    return None
                handle = user.GetClipboardData(form)
                if form == drawing and (copy := gdi.CopyEnhMetaFileW(handle, None)):
                    kept.append((form, copy))
                    continue
                start = handle and form != drawing and kernel.GlobalLock(handle)
                if not start:
                    return None
                kept.append((form, ctypes.string_at(start, kernel.GlobalSize(handle))))
                kernel.GlobalUnlock(handle)
        return kept

    told = False
    while True:
        before = user.GetClipboardSequenceNumber()
        kept = keep()
        if kept is not None and user.GetClipboardSequenceNumber() == before:
            break
        if kept is None and not told:
            told = say("waiting") or True
        sleep(1)
    say("kept")
    sys.stdin.read()
    if user.GetClipboardSequenceNumber() != before:
        with clipboard():
            user.EmptyClipboard()
            for form, data in kept:
                if form == drawing:
                    if not user.SetClipboardData(form, data):
                        return say("failed")
                    continue
                memory = kernel.GlobalAlloc(2, max(len(data), 1))  # Movable, as the clipboard asks.
                ctypes.memmove(kernel.GlobalLock(memory), data, len(data))
                kernel.GlobalUnlock(memory)
                if not user.SetClipboardData(form, memory):
                    return say("failed")
    say("given back")


def holder():
    if sys.platform == "darwin":
        return ["osascript", "-l", "JavaScript", "-e", MAC]
    return [sys.executable, __file__, "--hold"]


@contextmanager
def kept_clipboard(wait=WAIT, command=None):
    """`TimeoutError` before the check starts, if what is copied could not be kept in `wait` seconds."""
    # A session of its own: Ctrl-C ends the check, and the clipboard still comes back.
    apart = (dict(creationflags=subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.CREATE_NO_WINDOW)
             if sys.platform == "win32" else dict(start_new_session=True))
    process = subprocess.Popen(command or holder(), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, text=True, **apart)

    def stop():
        process.kill()
        process.communicate()

    late = threading.Timer(wait, process.kill)
    late.start()
    try:
        while (word := process.stdout.readline().strip()) == "waiting":
            print("What is copied now could not be given back afterwards. Copy some text to go on.",
                  file=sys.stderr, flush=True)
    except BaseException:
        stop()
        raise
    finally:
        late.cancel()
    if word != "kept":
        stop()
        raise TimeoutError("The clipboard holds something that could not be kept, so nothing was changed")
    try:
        yield
    finally:
        process.stdin.close()
        word = process.stdout.readline().strip()
        process.stdout.close()
        with suppress(subprocess.TimeoutExpired):
            process.wait(1)  # On Linux it stays, to offer what it gave back.
        if word != "given back":
            raise RuntimeError("What was copied before the check could not be given back")


def main(arguments):
    if arguments == ["--hold"]:
        return hold_windows() if sys.platform == "win32" else hold_linux()
    if not arguments:
        sys.exit(__doc__)
    try:
        with kept_clipboard():
            return subprocess.run(arguments).returncode
    except TimeoutError as error:
        sys.exit(str(error))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
