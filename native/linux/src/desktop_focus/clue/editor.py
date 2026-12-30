"""Disposable AT-SPI peer for the picker test. Only invented text."""
import os
import subprocess
import sys
import time

os.environ["GTK_A11Y"] = "atspi"
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk

Gtk.init()
loop = GLib.MainLoop()
windows = []


def command(*_):
    line = sys.stdin.readline()
    if not line:
        loop.quit()
        return False
    action = line.strip()
    if action in ("paper", "password"):
        window = Gtk.Window(title="Invented tide tables", default_width=380, default_height=180)
        windows.append(window)
        if action == "password":
            field = Gtk.PasswordEntry()
            field.set_text("Invented")
            field.select_region(0, -1)
        else:
            field = Gtk.TextView()
            buffer = field.get_buffer()
            buffer.set_text("Marée 2042")
            buffer.select_range(buffer.get_start_iter(), buffer.get_end_iter())
        window.set_child(field)
        window.present()
        field.grab_focus()
        if os.environ.get("GDK_BACKEND") == "x11":
            # The gtk test suite also runs on bare Xvfb, without a window manager.
            gi.require_version("GdkX11", "4.0")
            from gi.repository import GdkX11
            window.get_display().sync()
            xid = GdkX11.X11Surface.get_xid(window.get_surface())
            subprocess.run(["xdotool", "windowfocus", str(xid)], check=True, timeout=2)
    elif action == "change":
        windows[-1].get_child().get_buffer().set_text("Revised")
    elif action == "move":
        buffer = windows[-1].get_child().get_buffer()
        buffer.place_cursor(buffer.get_start_iter())
    elif action == "select":
        buffer = windows[-1].get_child().get_buffer()
        buffer.select_range(buffer.get_start_iter(), buffer.get_end_iter())
    elif action == "close":
        windows.pop().destroy()
    elif action == "late":
        print("ready", flush=True)
        time.sleep(0.6)
    print("done", flush=True)
    return True


GLib.io_add_watch(sys.stdin, GLib.IO_IN | GLib.IO_HUP, command)
print("started", flush=True)
loop.run()
