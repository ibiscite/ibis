# Capture the foreground window of the launched test app without reading the desktop.
param(
    [Parameter(Mandatory = $true, Position = 0)][long]$Handle,
    [Parameter(Mandatory = $true, Position = 1)][int]$Owner,
    [Parameter(Mandatory = $true, Position = 2)][string]$Output,
    [switch]$IncludePopups
)

$ErrorActionPreference = 'Stop'
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

public static class IbisWindowCapture
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left, Top, Right, Bottom;
    }

    [DllImport("user32.dll")]
    private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out int owner);

    private delegate bool WindowVisitor(IntPtr window, IntPtr data);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(WindowVisitor visit, IntPtr data);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr window);

    [DllImport("user32.dll")]
    private static extern IntPtr GetAncestor(IntPtr window, uint flags);

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(IntPtr window, out Rect rectangle);

    [DllImport("user32.dll")]
    private static extern bool PrintWindow(IntPtr window, IntPtr graphics, uint flags);
    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(IntPtr window, uint attribute, out Rect bounds, uint size);

    private static void CheckForeground(IntPtr window, int owner)
    {
        int actualOwner;
        if (GetWindowThreadProcessId(window, out actualOwner) == 0 ||
            actualOwner != owner || GetForegroundWindow() != window)
            throw new InvalidOperationException("The test app does not own the foreground window.");
    }

    private static void DrawWindow(IntPtr window, Bitmap bitmap)
    {
        using (var graphics = Graphics.FromImage(bitmap))
        {
            IntPtr dc = graphics.GetHdc();
            try
            {
                const uint renderFullContent = 2;
                if (!PrintWindow(window, dc, renderFullContent))
                    throw new InvalidOperationException("Windows could not render the test window.");
            }
            finally
            {
                graphics.ReleaseHdc(dc);
            }
        }
    }

    private static bool SaveWithPopups(IntPtr window, int owner, Bitmap picker, Rect bounds, string output)
    {
        // WinUI can put a flyout or Peek in a separate HWND. Compose only the
        // visible windows rooted at this picker, including any outside its bounds.
        var popups = new List<KeyValuePair<IntPtr, Rectangle>>();
        var frame = Rectangle.FromLTRB(bounds.Left, bounds.Top, bounds.Right, bounds.Bottom);
        var extent = frame;
        EnumWindows((candidate, data) =>
        {
            int pid;
            Rect rectangle;
            const uint rootOwner = 3;
            if (candidate != window && IsWindowVisible(candidate) &&
                GetWindowThreadProcessId(candidate, out pid) != 0 && pid == owner &&
                GetAncestor(candidate, rootOwner) == window && GetWindowRect(candidate, out rectangle) &&
                rectangle.Right > rectangle.Left && rectangle.Bottom > rectangle.Top)
            {
                var area = Rectangle.FromLTRB(rectangle.Left, rectangle.Top, rectangle.Right, rectangle.Bottom);
                popups.Add(new KeyValuePair<IntPtr, Rectangle>(candidate, area));
                extent = Rectangle.Union(extent, area);
            }
            return true;
        }, IntPtr.Zero);
        if (popups.Count == 0)
            return false;
        using (var combined = new Bitmap(extent.Width, extent.Height))
        using (var graphics = Graphics.FromImage(combined))
        {
            graphics.DrawImageUnscaled(picker, frame.X - extent.X, frame.Y - extent.Y);
            popups.Reverse(); // EnumWindows returns the frontmost window first.
            foreach (var popup in popups)
            {
                int pid;
                if (GetWindowThreadProcessId(popup.Key, out pid) == 0 || pid != owner)
                    continue;
                using (var pixels = new Bitmap(popup.Value.Width, popup.Value.Height, PixelFormat.Format32bppRgb))
                {
                    DrawWindow(popup.Key, pixels);
                    graphics.DrawImageUnscaled(pixels, popup.Value.X - extent.X, popup.Value.Y - extent.Y);
                }
            }
            CheckForeground(window, owner);
            combined.Save(output, ImageFormat.Png);
        }
        return true;
    }

    public static void Save(long handle, int owner, string output, bool includePopups)
    {
        // Query physical bounds on each display, regardless of PowerShell's DPI mode.
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4)); // PER_MONITOR_AWARE_V2
        if (previous == IntPtr.Zero)
            throw new InvalidOperationException("Could not set the capture thread's DPI awareness.");
        try
        {
            var window = new IntPtr(handle);
            CheckForeground(window, owner);
            Rect bounds;
            if (!GetWindowRect(window, out bounds) || bounds.Left >= bounds.Right || bounds.Top >= bounds.Bottom)
                throw new InvalidOperationException("Could not read the test window's bounds.");

            using (var bitmap = new Bitmap(bounds.Right - bounds.Left, bounds.Bottom - bounds.Top, PixelFormat.Format32bppRgb))
            {
                DrawWindow(window, bitmap);
                CheckForeground(window, owner);
                if (includePopups && SaveWithPopups(window, owner, bitmap, bounds, output))
                    return;
                const uint extendedFrameBounds = 9;
                Rect frame;
                if (DwmGetWindowAttribute(window, extendedFrameBounds, out frame, (uint)Marshal.SizeOf(typeof(Rect))) == 0 &&
                    frame.Left >= bounds.Left && frame.Top >= bounds.Top && frame.Right <= bounds.Right &&
                    frame.Bottom <= bounds.Bottom && frame.Right > frame.Left && frame.Bottom > frame.Top)
                {
                    var crop = new Rectangle(frame.Left - bounds.Left, frame.Top - bounds.Top,
                        frame.Right - frame.Left, frame.Bottom - frame.Top);
                    using (var visible = bitmap.Clone(crop, bitmap.PixelFormat))
                        visible.Save(output, ImageFormat.Png);
                }
                else
                {
                    bitmap.Save(output, ImageFormat.Png);
                }
            }
        }
        finally
        {
            SetThreadDpiAwarenessContext(previous);
        }
    }
}
'@

[IbisWindowCapture]::Save($Handle, $Owner, $Output, $IncludePopups.IsPresent)
