using Microsoft.Win32.SafeHandles;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace IbisPicker;

internal sealed class SaveDestination
{
    // All fields come from the same open file, even if its name changes during the read.
    [StructLayout(LayoutKind.Sequential)]
    private struct FileInformation
    {
        public uint Attributes;
        public System.Runtime.InteropServices.ComTypes.FILETIME Created, Accessed, Written;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetFileInformationByHandle(SafeFileHandle file, out FileInformation information);

    private sealed record Stamp(uint Volume, ulong Id, ulong Length, long Written);

    private static Stamp? Inspect(string path)
    {
        try
        {
            using var handle = File.OpenHandle(path, share: FileShare.ReadWrite | FileShare.Delete);
            if (!GetFileInformationByHandle(handle, out var info))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return new(info.Volume, ((ulong)info.IndexHigh << 32) | info.IndexLow,
                ((ulong)info.SizeHigh << 32) | info.SizeLow,
                ((long)info.Written.dwHighDateTime << 32) | (uint)info.Written.dwLowDateTime);
        }
        catch (FileNotFoundException) { return null; }
    }

    internal delegate string? ShowDialog(string? previous, Action<string> onOverwrite);

    private readonly ShowDialog show;
    private Stamp? expected;
    internal string Path { get; private set; } = "";

    private SaveDestination(ShowDialog show) => this.show = show;

    internal static SaveDestination? Choose(ShowDialog show)
    {
        var destination = new SaveDestination(show);
        return destination.Pick(null) ? destination : null;
    }

    private bool Pick(string? previous)
    {
        string? asked = null;
        Stamp? seen = null;
        void OnOverwrite(string name)
        {
            asked = name;
            seen = Inspect(name);
        }

        if (show(previous, OnOverwrite) is not { } path) return false;
        // No leaves the dialog open. Only the last question about the returned name counts.
        expected = asked == path ? seen : null;
        Path = path;
        return true;
    }

    // False means create exclusively, even if a file appears after this check.
    internal (string Path, bool Replace)? Confirm(CancellationToken token, Func<bool>? isCurrent = null)
    {
        while (!token.IsCancellationRequested && isCurrent?.Invoke() != false)
        {
            if (Inspect(Path) == expected) return (Path, expected is not null);
            if (!Pick(Path)) return null;
        }
        return null;
    }
}
