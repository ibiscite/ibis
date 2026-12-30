using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace IbisPicker;

/// <summary>The app in front when the picker opened, as the native library captured it.</summary>
internal sealed record PasteTarget(string App, string? Identity, string? Name, string? Site, CopyReason? Refusal, TextKind? Text = null);

/// <summary>One showing's capture: its generation, and the app to paste into when there was one.</summary>
internal sealed record NativeCapture(ulong Generation, PasteTarget? Target, nint Window, string? Selection = null, string? Browser = null);

// The Win32 effects live in Rust (crates/ibis-native-ffi/src/windows.rs): the
// capture, the checked clipboard write and the one Ctrl+V. The engine decides
// whether a delivery may paste; this only passes its answers through.
internal static class NativePaste
{
    private const string Library = "ibis_native_ffi";

    [DllImport(Library, EntryPoint = "ibis_native_clipboard_message", ExactSpelling = true)]
    internal static extern void ClipboardMessage(nint owner, uint message, uint format, uint reader);

    /// <summary>Remember the app in front before the picker shows. Its target is null when there is none to paste
    /// into; the whole capture is null only when the library's answer could not be read.</summary>
    internal static NativeCapture? Capture(nint picker)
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
            if (!root.TryGetProperty("generation", out var generation) || !generation.TryGetUInt64(out ulong value))
                return null;
            var target = Read("app") is { Length: > 0 } app
                ? new PasteTarget(app, Read("identity"), Read("name"), Read("site"),
                    CopyReasonConverter.Parse(Read("refusal")), TextKindConverter.Parse(Read("text"))) : null;
            nint window = root.TryGetProperty("window", out var handle) && handle.TryGetUInt64(out ulong raw)
                ? unchecked((nint)raw) : 0;
            return new NativeCapture(value, target, window, Read("selection"), Read("browser"));
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>The engine's <c>picker/capture-policy</c> answer for <paramref name="capture"/>; null when it gave
    /// none. The library drops an answer for a capture a later showing replaced.</summary>
    internal static void Choose(NativeCapture capture, PasteChoice? choice) => ibis_native_capture_choice(capture.Generation, choice switch
    {
        null => 0,
        { Enabled: false } => 1,
        { Preference: null } => 2,
        { Preference: AppPaste.CopyOnly } => 3,
        _ => 4,
    });

    /// <summary>The person pressed Return, or a button that delivers. What they copy from here on is never
    /// replaced.</summary>
    internal static void Pressed(nint picker, ulong press) => ibis_native_pressed((nuint)picker, press);

    /// <summary>Freeze the target of the showing the picker opened for and start the native paste deadline.
    /// Returns the request for
    /// <see cref="WriteAsync"/>; a capture a later showing replaced only copies.</summary>
    internal static uint Begin(NativeCapture? openedFor, ulong press) => ibis_native_begin(openedFor?.Generation ?? 0, press);

    /// <summary>Write the granted citation for <paramref name="request"/>, from <see cref="Begin"/>. With
    /// <paramref name="paste"/> the write keeps a ticket for <see cref="Paste"/>, and
    /// what the person had copied comes back after it when the grant says so. Returns the write's receipt, or 0
    /// on failure, or null if the picker changed before the write.</summary>
    internal static async Task<uint?> WriteAsync(uint request, string text, string? html, string? rtf, bool paste,
        bool giveBack, Func<bool> current, CancellationToken token)
    {
        var buffers = new[] { text, html, rtf }
            .Select(value => value is null ? null : Encoding.UTF8.GetBytes(value)).ToArray();
        PeerOpen authorized = _ => !token.IsCancellationRequested && current();
        var pins = buffers.Select(bytes => bytes is null ? default : GCHandle.Alloc(bytes, GCHandleType.Pinned)).ToArray();
        try
        {
            Utf8 Borrow(int index) => buffers[index] is { } bytes
                ? new Utf8(pins[index].AddrOfPinnedObject(), (nuint)bytes.Length)
                : default;
            // Only a busy clipboard leaves the request and its original count unspent.
            while (current())
            {
                token.ThrowIfCancellationRequested();
                uint receipt = ibis_native_write(request, Borrow(0), Borrow(1), Borrow(2), paste ? (byte)1 : (byte)0,
                    paste && giveBack ? (byte)1 : (byte)0, Marshal.GetFunctionPointerForDelegate(authorized));
                if (receipt != uint.MaxValue)
                    return receipt == 0 && !current() ? null : receipt;
                await Task.Delay(10, token);
            }
            return null;
        }
        finally
        {
            GC.KeepAlive(authorized);
            foreach (var pin in pins)
                if (pin.IsAllocated)
                    pin.Free();
        }
    }

    [DllImport(Library, EntryPoint = "ibis_native_copy_current", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static extern bool CopyCurrent(uint receipt);

    /// <summary>The opening shortcut came while the picker is open: whether it stands behind another app and must
    /// open anew for the window in front.</summary>
    internal static bool PressTakesTarget() => ibis_native_press_takes_target() != 0;

    /// <summary>As the picker hides for a paste, while it still has the keyboard: give it to the captured window.</summary>
    internal static void ReturnFocus() => ibis_native_return_focus();

    /// <summary>The picker has hidden: the presentation it was shown for has ended.</summary>
    internal static void Hidden() => ibis_native_hidden();

    /// <summary>After the picker hid: paste into the captured window if every check still holds and
    /// <paramref name="engineHoldsGrant"/> says the engine still holds the delivery, both when the paste decides and
    /// as the keys go out. Waits for the app, so call it off the UI thread.</summary>
    internal static DeliveryEffect Paste(uint receipt, Func<bool> engineHoldsGrant)
    {
        PeerOpen open = _ => engineHoldsGrant();
        try
        {
#if DEBUG
            // The qualification editor must be able to replace the clipboard
            // after focus returns but before the real native check runs.
            string? gate = WindowsLoginItem.TestProfile ? Environment.GetEnvironmentVariable("IBIS_CHECK_HANDOFF") : null;
            if (gate != null)
                SpinWait.SpinUntil(() => !File.Exists(gate), 750);
#endif
            var output = new byte[256];
            int length = (int)ibis_native_paste(receipt, Marshal.GetFunctionPointerForDelegate(open), 0, output, (nuint)output.Length);
            var effect = output.AsSpan(0, length);
#if DEBUG
            if (gate != null)
                File.WriteAllText(gate + ".result", Encoding.UTF8.GetString(effect));
#endif
            return JsonSerializer.Deserialize(effect, EngineContractJson.Default.DeliveryEffect)!;
        }
        catch (JsonException)
        {
            // An unread answer may follow a sent paste, so never call it a copy.
            return new DeliveryEffectUnknown(PasteUncertainty.NoAnswer);
        }
        finally
        {
            GC.KeepAlive(open);
        }
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.U1)]
    private delegate bool PeerOpen(nuint context);

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct Utf8(nint Data, nuint Length);

    [DllImport(Library, ExactSpelling = true)]
    private static extern nuint ibis_native_capture(nuint picker, [Out] byte[] output, nuint capacity);

    [DllImport(Library, ExactSpelling = true)]
    private static extern void ibis_native_capture_choice(ulong generation, uint choice);

    [DllImport(Library, ExactSpelling = true)]
    private static extern void ibis_native_pressed(nuint picker, ulong press);

    [DllImport(Library, ExactSpelling = true)]
    private static extern uint ibis_native_begin(ulong generation, ulong press);

    [DllImport(Library, ExactSpelling = true)]
    private static extern uint ibis_native_write(uint request, Utf8 text, Utf8 html, Utf8 rtf, byte paste,
        byte giveBack, nint authorized);

    [DllImport(Library, ExactSpelling = true)]
    private static extern void ibis_native_return_focus();

    [DllImport(Library, ExactSpelling = true)]
    private static extern byte ibis_native_press_takes_target();

    [DllImport(Library, ExactSpelling = true)]
    private static extern void ibis_native_hidden();

    [DllImport(Library, ExactSpelling = true)]
    private static extern nuint ibis_native_paste(uint receipt, nint peerOpen, nuint context, [Out] byte[] output, nuint capacity);
}
