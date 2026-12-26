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

            // The tools can disappear without changing the size of the search row.
            FrameworkElement[] controls = SearchTools.Visibility == Visibility.Visible
                ? [Search, ClipboardTool, ScreenSearchTool, LibraryTool] : [Search];
            RectInt32[] regions = SearchArea.Visibility == Visibility.Visible && SearchArea.ActualWidth > 0
                ? [Bounds(SearchArea), .. controls.Where(control => control.IsHitTestVisible).Select(Bounds)]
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
            if (DisplayFor(Handle, out var info) && PositionFile(info) is { } file)
                SavePosition(file, [(end.X - info.Bounds.Left) / DisplayScale, (end.Y - info.Bounds.Top) / DisplayScale]);
        };
    }

    private static bool DisplayFor(nint window, out MonitorInfo info)
    {
        info = new MonitorInfo { Size = (uint)Marshal.SizeOf<MonitorInfo>() };
        return GetMonitorInfo(MonitorFromWindow(window, NearestMonitor), ref info);
    }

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
}
