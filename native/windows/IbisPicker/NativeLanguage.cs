using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace IbisPicker;

// The interface language as the engine chooses it (decision 0080). The choice
// lives in Rust (crates/ibis-native-ffi/src/language.rs), shared with the Mac,
// so a Windows region such as zh-TW never gets Simplified Chinese and the
// words shown before the engine starts agree with it.
internal static class NativeLanguage
{
    private const string Library = "ibis_native_ffi";

    /// <summary>The engine's choice for the user's Windows languages, best first.</summary>
    internal static Language Negotiate() => Negotiate(Preferred());

    /// <summary>The engine's choice for these tags, best first; English when none is close.</summary>
    internal static Language Negotiate(IReadOnlyList<string> preferred)
    {
        byte[] json = JsonSerializer.SerializeToUtf8Bytes(preferred);
        var output = new byte[64];
        var pin = GCHandle.Alloc(json, GCHandleType.Pinned);
        nuint length;
        try
        {
            length = ibis_native_language(new Utf8(pin.AddrOfPinnedObject(), (nuint)json.Length), output, (nuint)output.Length);
        }
        finally
        {
            pin.Free();
        }
        return LanguageConverter.Parse(Encoding.UTF8.GetString(output, 0, (int)length)) ?? Language.EnUS;
    }

    /// <summary>The languages the user lists in Windows Settings, best first, else the display culture.</summary>
    private static IReadOnlyList<string> Preferred()
    {
        var listed = Windows.System.UserProfile.GlobalizationPreferences.Languages;
        return listed.Count > 0 ? [.. listed] : [CultureInfo.CurrentUICulture.Name];
    }

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct Utf8(nint Data, nuint Length);

    [DllImport(Library, ExactSpelling = true)]
    private static extern nuint ibis_native_language(Utf8 preferred, [Out] byte[] output, nuint capacity);
}
