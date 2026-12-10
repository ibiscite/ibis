# Capture the foreground window of the launched test app without reading the desktop.
param(
    [Parameter(Mandatory = $true, Position = 0)][long]$Handle,
    [Parameter(Mandatory = $true, Position = 1)][int]$Owner,
    [Parameter(Mandatory = $true, Position = 2)][string]$Output
)

$ErrorActionPreference = 'Stop'
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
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

    public static void Save(long handle, int owner, string output)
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

                CheckForeground(window, owner);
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

[IbisWindowCapture]::Save($Handle, $Owner, $Output)
