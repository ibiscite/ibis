"""Something to drag a file from: a small square in the corner of the screen that never takes the keyboard.

It says `ready` once it can be dragged, `over` once the window below would take the file (or `ignored`
when none did for a while), and then `taken` or `refused` for the drop.
"""
import ctypes
import os
import sys

import gi

# Importing Gtk can already open a display. The drag source needs an X11
# surface for xdotool even when the desktop running this check uses Wayland.
os.environ["GDK_BACKEND"] = "x11"
gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
gi.require_version("GdkX11", "4.0")
from gi.repository import Gdk, GdkX11, Gio, GLib, Gtk  # noqa: E402

Gtk.init()
loop = GLib.MainLoop()
window = Gtk.Window(decorated=False, default_width=40, default_height=40, child=Gtk.Box())
drag = Gtk.DragSource(actions=Gdk.DragAction.COPY, content=Gdk.ContentProvider.new_for_value(
    Gdk.FileList.new_from_list([Gio.File.new_for_path(sys.argv[1])])))


def say(word):
    print(word, flush=True)


def ended(*_):
    say("taken")
    loop.quit()


def refused(*_):
    say("refused")
    return False


def begun(_, dragged):
    """A drop before the window has answered is refused, however soon it would have answered."""
    waiting = GLib.timeout_add_seconds(15, say, "ignored")

    def answered(*_):
        nonlocal waiting
        if waiting and dragged.get_selected_action():
            GLib.source_remove(waiting)
            waiting = None
            say("over")

    dragged.connect("notify::selected-action", answered)


drag.connect("drag-begin", begun)
drag.connect("drag-end", ended)
drag.connect("drag-cancel", refused)
window.add_controller(drag)
window.realize()


class Attributes(ctypes.Structure):
    _fields_ = [("before", ctypes.c_ulong * 8), ("save_under", ctypes.c_int), ("masks", ctypes.c_long * 2),
                ("override_redirect", ctypes.c_int), ("after", ctypes.c_ulong * 2)]


# The window manager leaves such a window alone, so a press on it does not take the keyboard from the picker.
x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XChangeWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_void_p]
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
display = x11.XOpenDisplay(None)
x11.XChangeWindowAttributes(display, GdkX11.X11Surface.get_xid(window.get_surface()), 1 << 9,
                            ctypes.byref(Attributes(override_redirect=1)))
x11.XSync(display, 0)
window.present()
GLib.timeout_add(500, lambda: say("ready"))
loop.run()
