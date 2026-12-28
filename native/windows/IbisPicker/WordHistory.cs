using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;

namespace IbisPicker;

/// The running copy of Word can name the saved file in the captured window.
/// No Office reference, launch, title parsing, file access or document text.
internal static class WordHistory
{
    internal static bool CanRead(NativeCapture? capture, nint window, bool enabled, string? editor) =>
        enabled && editor is null && window != 0 && capture is { Target: { Refusal: null, Identity.Length: > 0 } target } &&
        capture.Window == window &&
        target.App.Equals("winword.exe", StringComparison.OrdinalIgnoreCase);

    internal sealed record Saved(PickerHistoryDocument History, string? Url);

    // History gets just the leaf and a digest. Keep
    // case: different files can have names differing only in case on Windows.
    internal static PickerHistoryDocument? Identify(nint expected, int actual, string? fullName)
    {
        if (expected == 0 || unchecked((int)expected) != actual || fullName is not { Length: > 3 } ||
            !char.IsAsciiLetter(fullName[0]) || fullName[1] != ':' || fullName[2] != '\\' ||
            fullName.AsSpan(2).Contains(':') || fullName.Contains('/') || fullName.Any(char.IsControl))
            return null;

        string name = Path.GetFileName(fullName);
        if (string.IsNullOrWhiteSpace(name) || name is "." or "..")
            return null;
        string identity = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(fullName)));
        return new PickerHistoryDocument(identity, name);
    }

    internal static Saved? SavedFile(nint expected, int actual, string path)
    {
        if (Identify(expected, actual, path) is not { } history)
            return null;
        var url = Uri.TryCreate(path, UriKind.Absolute, out var file) && file.IsFile && !file.IsUnc && file.LocalPath == path
            ? file.AbsoluteUri : null;
        return new Saved(history, url);
    }

    // A modal or unresponsive Word must not block the picker or pile up COM calls.
    private static int reading;

    internal static async Task<PickerHistoryDocument?> ReadAsync(nint expected) =>
        (await CaptureAsync(expected))?.History;

    internal static async Task<Saved?> CaptureAsync(nint expected)
    {
        if (Interlocked.Exchange(ref reading, 1) != 0)
            return null;
        try
        {
            return await Task.Run(() =>
            {
                try { return Read(expected); }
                finally { Volatile.Write(ref reading, 0); }
            }).WaitAsync(TimeSpan.FromMilliseconds(150));
        }
        catch (TimeoutException) { return null; }
    }

    private static Saved? Read(nint expected)
    {
        object? app = null, window = null, document = null;
        try
        {
            Guid word = new("000209FF-0000-0000-C000-000000000046");
            if (GetActiveObject(in word, 0, out app) != 0 || app is null)
                return null;
            window = Property(app, "ActiveWindow");
            if (window is null || Property(window, "Hwnd") is not int hwnd || hwnd != unchecked((int)expected))
                return null;
            document = Property(window, "Document");
            if (document is null || Property(document, "FullName") is not string path)
                return null;
            return SavedFile(expected, hwnd, path);
        }
        catch (Exception error) when (error is COMException or TargetInvocationException or MissingMemberException
            or InvalidComObjectException or ArgumentException or NotSupportedException)
        {
            return null;
        }
        finally
        {
            Release(document);
            Release(window);
            Release(app);
        }
    }

    private static object? Property(object owner, string name) =>
        owner.GetType().InvokeMember(name, BindingFlags.GetProperty, null, owner, null);

    private static void Release(object? value)
    {
        if (value is not null && Marshal.IsComObject(value))
            Marshal.ReleaseComObject(value);
    }

    [DllImport("oleaut32.dll", ExactSpelling = true)]
    private static extern int GetActiveObject(in Guid clsid, nint reserved, [MarshalAs(UnmanagedType.IUnknown)] out object? value);
}
