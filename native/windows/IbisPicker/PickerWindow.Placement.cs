using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Windows.Graphics;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private PointInt32? moveStart;
    private bool openedBesideLine;

    // GetGUIThreadInfo reads the input queue immediately. Never wait for a UI Automation
    // provider here (the separate selection query in paste/windows has a 250 ms budget).
    private static nint FocusedField(nint window)
    {
        uint thread = GetWindowThreadProcessId(window, out _);
        var info = new GuiThreadInfo { Size = (uint)Marshal.SizeOf<GuiThreadInfo>() };
        return thread != 0 && GetForegroundWindow() == window && GetGUIThreadInfo(thread, ref info) &&
            info.Active == window && info.Focus != 0 && IsWindowVisible(info.Focus) &&
            GetAncestor(info.Focus, 2) == window ? info.Focus : 0;
    }

    private static MonitorRect? CaretLine(nint window)
    {
        uint thread = GetWindowThreadProcessId(window, out _);
        var info = new GuiThreadInfo { Size = (uint)Marshal.SizeOf<GuiThreadInfo>() };
        if (thread == 0 || !GetGUIThreadInfo(thread, ref info) || info.Active != window ||
            info.Focus == 0 || info.Caret == 0 || !IsWindowVisible(info.Caret) ||
            GetAncestor(info.Caret, 2) != window) // GA_ROOT: a hidden owner or another dialog is not the editor.
            return null;

        var line = info.Rect;
        uint dpi = GetDpiForWindow(info.Caret);
        if (line.Bottom <= line.Top || dpi == 0 ||
            GetDpiForMonitor(MonitorFromWindow(info.Caret, NearestMonitor), 0, out uint displayDpi, out _) != 0 || displayDpi == 0)
            return null;

        // rcCaret uses the owner's client units. Map both corners together so Windows
        // also handles a mirrored client. Zero displacement is a successful mapping.
        int Offset(int value) => (int)Math.Round(value * (double)displayDpi / dpi);
        line.Left = Offset(line.Left);
        line.Right = Offset(line.Right);
        line.Top = Offset(line.Top);
        line.Bottom = Offset(line.Bottom);
        if (MapWindowPoints(info.Caret, 0, ref line, 2) == 0 && Marshal.GetLastWin32Error() != 0)
            return null;
        if (line.Left > line.Right)
            (line.Left, line.Right) = (line.Right, line.Left);
        return line.Bottom > line.Top ? line : null;
    }

    private sealed record PopupFrame(nint Window, MonitorInfo Display, double Scale, PickerSize Size, PickerPlace Place);

    private async Task<PopupFrame?> OpeningFrame(PickerEngine client, SettingsPreferences preferences, nint window)
    {
        var caret = preferences.PickerPlacement is OpeningPlacement.Sentence or OpeningPlacement.Side
            ? CaretLine(window) : null;
        // An editor can straddle displays. The top left pixel can even be off screen.
        nint monitor = 0;
        if (caret is { } line)
        {
            if (line.Right == line.Left)
                line.Right++;
            monitor = MonitorFromRect(ref line, 0);
        }
        if (monitor == 0)
        {
            caret = null;
            monitor = MonitorFromWindow(window, NearestMonitor);
        }
        var info = new MonitorInfo { Size = (uint)Marshal.SizeOf<MonitorInfo>() };
        if (!GetMonitorInfo(monitor, ref info) || GetDpiForMonitor(monitor, 0, out uint dpi, out _) != 0 || dpi == 0)
            return null;

        double scale = dpi / 96.0;
        var request = PlacementRequest(preferences.PickerPlacement, preferences.PickerSize, info.Work, caret, scale);
        try
        {
            var place = await client.PickerPlaceAsync(request, closing.Token);
            return new PopupFrame(window, info, scale, request.Size, place);
        }
        catch (Exception error) when (IsEngineError(error))
        {
            return null;
        }
    }

    // Keep the work area's physical origin out of scaling, including on a display left of the primary.
    private static PickerPlaceRequest PlacementRequest(OpeningPlacement placement, PickerSize size,
        MonitorRect work, MonitorRect? caret, double scale)
    {
        int Units(int pixels) => (int)Math.Floor(pixels / scale);
        var area = new PickerBox(X: 0, Y: 0, Width: Units(work.Right - work.Left), Height: Units(work.Bottom - work.Top));
        PickerBox? sentence = null;
        if (caret is { } line && line.Bottom > line.Top)
        {
            int x = Units(line.Left - work.Left), y = Units(line.Top - work.Top);
            // The work area rounds down. Its last physical pixel can otherwise land just outside it.
            if (line.Left < work.Right && x == area.Width) x--;
            if (line.Top < work.Bottom && y == area.Height) y--;
            sentence = new PickerBox(X: x, Y: y, Width: (int)Math.Ceiling((line.Right - work.Left) / scale) - x,
                Height: (int)Math.Ceiling((line.Bottom - work.Top) / scale) - y);
        }
        return new PickerPlaceRequest(area, placement, size, Sentence: sentence);
    }

    private static RectInt32 ScreenFrame(PickerBox frame, MonitorRect work, double scale) =>
        new(work.Left + Pixels(frame.X, scale), work.Top + Pixels(frame.Y, scale),
            Pixels(frame.Width, scale), Pixels(frame.Height, scale));

    private void ConfigureMove()
    {
        var source = InputNonClientPointerSource.GetForWindowId(AppWindow.Id);
        RectInt32[] previous = [];
        SearchArea.LayoutUpdated += (_, _) =>
        {
            if (SearchArea.XamlRoot is not { } root || closing.IsCancellationRequested)
                return;
            RectInt32 Bounds(FrameworkElement element)
            {
                var rect = element.TransformToVisual(null).TransformBounds(
                    new Windows.Foundation.Rect(0, 0, element.ActualWidth, element.ActualHeight));
                double scale = root.RasterizationScale;
                int x = (int)Math.Floor(rect.Left * scale);
                int y = (int)Math.Floor(rect.Top * scale);
                return new RectInt32
                {
                    X = x, Y = y, Width = Pixels(rect.Right, scale) - x, Height = Pixels(rect.Bottom, scale) - y,
                };
            }

            RectInt32[] regions = SearchArea.Visibility == Visibility.Visible && SearchArea.ActualWidth > 0
                ? [Bounds(SearchArea), Bounds(Search)]
                : [];
            if (previous.SequenceEqual(regions))
                return;
            previous = regions;
            if (regions.Length == 0)
            {
                source.ClearRegionRects(NonClientRegionKind.Caption);
                source.ClearRegionRects(NonClientRegionKind.Passthrough);
                return;
            }
            source.SetRegionRects(NonClientRegionKind.Caption, [regions[0]]);
            source.SetRegionRects(NonClientRegionKind.Passthrough, regions[1..]);
        };
        source.EnteredMoveSize += (_, args) =>
        {
            if (args.MoveSizeOperation == MoveSizeOperation.Move)
                moveStart = AppWindow.Position;
        };
        AppWindow.Changed += (_, args) =>
        {
            if (args.DidPositionChange && moveStart is not null)
                FollowPeek();
        };
        source.ExitedMoveSize += (_, _) =>
        {
            if (moveStart is not { } start)
                return;
            moveStart = null;
            var end = AppWindow.Position;
            FollowPeek();
            if (end.Equals(start))
                return;
            openingBounds = null;
            // Every move beside a line lasts only for this opening.
            if (openedBesideLine)
                return;
            if (DisplayFor(Handle, out var info) && PositionFile(info) is { } file)
                SavePosition(file, [(end.X - info.Bounds.Left) / DisplayScale, (end.Y - info.Bounds.Top) / DisplayScale]);
        };
    }

    private static bool DisplayFor(nint window, out MonitorInfo info)
    {
        info = new MonitorInfo { Size = (uint)Marshal.SizeOf<MonitorInfo>() };
        return GetMonitorInfo(MonitorFromWindow(window, NearestMonitor), ref info);
    }

    private PointInt32? SavedPosition(MonitorInfo info, double scale, SizeInt32 popup) =>
        PositionFile(info) is { } file && ReadPosition(file) is { } offset ? RestorePosition(info, offset, scale, popup) : null;

    private static PointInt32? RestorePosition(MonitorInfo info, double[] offset, double scale, SizeInt32 popup)
    {
        if (offset.Length != 2)
            return null;
        double x = info.Bounds.Left + Math.Round(offset[0] * scale);
        double y = info.Bounds.Top + Math.Round(offset[1] * scale);
        var work = info.Work;
        return x >= work.Left && x + popup.Width <= work.Right && y >= work.Top && y + popup.Height <= work.Bottom
            ? new PointInt32((int)x, (int)y) : null;
    }

    private static string? PositionFile(MonitorInfo info)
    {
        string? root = Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR");
        if (root is null && !WindowsLoginItem.TestProfile && NativeLanguage.MayTouchOwn)
            root = Environment.GetEnvironmentVariable("LOCALAPPDATA");
        if (string.IsNullOrEmpty(root) || !Path.IsPathFullyQualified(root))
            return null;

        // EDD_GET_DEVICE_INTERFACE_NAME gives the monitor interface path, independent of DISPLAY1/2 ordering.
        var device = new DisplayDevice { Size = (uint)Marshal.SizeOf<DisplayDevice>() };
        if (!EnumDisplayDevicesW(info.Device, 0, ref device, 1) || string.IsNullOrEmpty(device.Id))
            return null;
        string id = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(device.Id)));
        return Path.Combine(root, "com.ibiscite.ibis.nightly", "picker-" + id + ".json");
    }

    private static double[]? ReadPosition(string file)
    {
        try
        {
            return new FileInfo(file) is { Exists: true, Length: <= 128 }
                ? JsonSerializer.Deserialize<double[]>(File.ReadAllText(file)) : null;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
            return null;
        }
    }

    private static void SavePosition(string file, double[]? offset)
    {
        try
        {
            if (offset is null)
                File.Delete(file);
            else
            {
                Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                File.WriteAllText(file, JsonSerializer.Serialize(offset));
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { }
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct DisplayDevice
    {
        public uint Size;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Description;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Id;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key;
    }

    [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern bool EnumDisplayDevicesW(string name, uint index, ref DisplayDevice device, uint flags);

    [StructLayout(LayoutKind.Sequential)]
    private struct GuiThreadInfo
    {
        public uint Size, Flags;
        public nint Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public MonitorRect Rect;
    }

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern bool IsWindowVisible(nint window);

    [DllImport("user32.dll", ExactSpelling = true, SetLastError = true)]
    private static extern int MapWindowPoints(nint from, nint to, ref MonitorRect rect, uint count);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint MonitorFromRect(ref MonitorRect rect, uint flags);

    [DllImport("shcore.dll", ExactSpelling = true)]
    private static extern int GetDpiForMonitor(nint monitor, int type, out uint x, out uint y);
}
