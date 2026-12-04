using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace IbisPicker;

/// <summary>The app in front when the picker opened, as the native library captured it.</summary>
internal sealed record PasteTarget(string App, string? Identity, string? Name);

/// <summary>What became of a delivery; matches <c>IbisDelivery</c> in ibis-native-ffi.</summary>
internal enum Delivery
{
    Pasted = 0,
    Copied = 1,
    PasteOff = 2,
    NoTarget = 3,
    CopyOnly = 4,
    TargetChanged = 5,
    SecureField = 6,
    PasteUnavailable = 8,
    ClipboardChanged = 12,
    ElevatedApp = 13,
}

// The Win32 effects live in Rust (crates/ibis-native-ffi/src/windows.rs): the
// capture, the checked clipboard write and the one Ctrl+V. The engine decides
// whether a delivery may paste; this only passes its answers through.
internal static class NativePaste
{
    private const string Library = "ibis_native_ffi";

    /// <summary>Remember the app in front before the picker shows. Null when there is none to paste into.</summary>
    internal static PasteTarget? Capture(nint picker)
    {
        var described = new byte[8 * 1024];
        int length = (int)ibis_native_capture((nuint)picker, described, (nuint)described.Length);
        if (length <= 0)
            return null;
        try
        {
            using var json = JsonDocument.Parse(described.AsMemory(0, length));
            var root = json.RootElement;
            string? Read(string name) =>
                root.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;
            return Read("app") is { Length: > 0 } app ? new PasteTarget(app, Read("identity"), Read("name")) : null;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>The engine's <c>picker/capture-policy</c> answer for the latest capture; null when it gave none.</summary>
    internal static void Choose(PasteChoice? choice) => ibis_native_capture_choice(choice switch
    {
        null => 0,
        { Enabled: false } => 1,
        { Preference: null } => 2,
        { Preference: AppPaste.CopyOnly } => 3,
        _ => 4,
    });

    /// <summary>Write the granted citation. With <paramref name="paste"/> the write keeps a ticket for
    /// <see cref="Paste"/>. Returns the write's receipt, or 0 when the clipboard was not written.</summary>
    internal static uint Write(PickerDeliverResult grant, bool paste)
    {
        var buffers = new[] { grant.Text, grant.Html, grant.Rtf }
            .Select(text => text is null ? null : Encoding.UTF8.GetBytes(text)).ToArray();
        var pins = buffers.Select(bytes => bytes is null ? default : GCHandle.Alloc(bytes, GCHandleType.Pinned)).ToArray();
        try
        {
            Utf8 Borrow(int index) => buffers[index] is { } bytes
                ? new Utf8(pins[index].AddrOfPinnedObject(), (nuint)bytes.Length)
                : default;
            return ibis_native_write(Borrow(0), Borrow(1), Borrow(2), paste ? (byte)1 : (byte)0);
        }
        finally
        {
            foreach (var pin in pins)
                if (pin.IsAllocated)
                    pin.Free();
        }
    }

    /// <summary>The picker has hidden: the presentation it was shown for has ended.</summary>
    internal static void Hidden() => ibis_native_hidden();

    /// <summary>After the picker hid: paste into the captured window if every check still holds.
    /// Waits for the app, so call it off the UI thread.</summary>
    internal static Delivery Paste(uint receipt) => (Delivery)ibis_native_paste(receipt);

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct Utf8(nint Data, nuint Length);

    [DllImport(Library, ExactSpelling = true)]
    private static extern nuint ibis_native_capture(nuint picker, [Out] byte[] output, nuint capacity);

    [DllImport(Library, ExactSpelling = true)]
    private static extern void ibis_native_capture_choice(uint choice);

    [DllImport(Library, ExactSpelling = true)]
    private static extern uint ibis_native_write(Utf8 text, Utf8 html, Utf8 rtf, byte paste);

    [DllImport(Library, ExactSpelling = true)]
    private static extern void ibis_native_hidden();

    [DllImport(Library, ExactSpelling = true)]
    private static extern int ibis_native_paste(uint receipt);
}
