using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace IbisPicker;

// The interface language as the engine chooses it. The choice
// lives in Rust (crates/ibis-native-ffi/src/language.rs), shared with the Mac,
// so a Windows region such as zh-TW never gets Simplified Chinese and the
// words shown before the engine starts agree with it.
internal static class NativeLanguage
{
    internal static Language Selected { get; } = Negotiate();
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

    /// <summary>Why this test build may not open the person's own Ibis folder; null when Ibis may start.</summary>
    internal static string? Refusal()
    {
        var output = new byte[512];
        nuint length = ibis_native_refusal(output, (nuint)output.Length);
        return length == 0 ? null : Encoding.UTF8.GetString(output, 0, (int)length);
    }

    /// <summary>Whether this build may change what Windows keeps for the person's own Ibis, such as its start at login.</summary>
    internal static bool MayTouchOwn => ibis_native_may_touch_own();

    /// <summary>The culture for the dates and numbers Ibis shows: the interface language with the
    /// person's own region, so the words agree with the rest of Ibis. .NET writes
    /// Latin digits for every culture.</summary>
    internal static CultureInfo Culture(Language language)
    {
        string tag = LanguageConverter.Wire(language);
        // A tag that names its own region, such as en-US, takes the person's region in its place.
        string bare = tag.Split('-') is [var first, var second] && second.Length == 2 ? first : tag;
        try
        {
            return CultureInfo.GetCultureInfo($"{bare}-{RegionInfo.CurrentRegion.TwoLetterISORegionName}");
        }
        catch (CultureNotFoundException)
        {
            return CultureInfo.GetCultureInfo(tag);
        }
    }

    /// <summary>Whether the interface runs right to left in this language, or in ar-XB in a review build.</summary>
    internal static bool RightToLeft(Language language)
    {
        byte[] tag = Encoding.UTF8.GetBytes(LanguageConverter.Wire(language));
        var pin = GCHandle.Alloc(tag, GCHandleType.Pinned);
        try
        {
            return ibis_native_right_to_left(new Utf8(pin.AddrOfPinnedObject(), (nuint)tag.Length));
        }
        finally
        {
            pin.Free();
        }
    }

    /// <summary>A shell word in the review pseudo-language that IBIS_PSEUDO_LANGUAGE turns on, its
    /// placeholders kept; the word itself when none is on.</summary>
    internal static string Pseudo(string word)
    {
        if (!PseudoOn || word.Length == 0)
            return word;
        byte[] text = Encoding.UTF8.GetBytes(word);
        var output = new byte[text.Length * 8 + 16];
        var pin = GCHandle.Alloc(text, GCHandleType.Pinned);
        nuint length;
        try
        {
            length = ibis_native_pseudo(new Utf8(pin.AddrOfPinnedObject(), (nuint)text.Length), output, (nuint)output.Length);
        }
        finally
        {
            pin.Free();
        }
        return length == 0 ? word : Encoding.UTF8.GetString(output, 0, (int)length);
    }

    private static readonly bool PseudoOn = ibis_native_pseudo_on();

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

    [DllImport(Library, ExactSpelling = true)]
    private static extern nuint ibis_native_refusal([Out] byte[] output, nuint capacity);

    [DllImport(Library, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.U1)]
    private static extern bool ibis_native_may_touch_own();

    [DllImport(Library, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.U1)]
    private static extern bool ibis_native_right_to_left(Utf8 language);

    [DllImport(Library, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.U1)]
    private static extern bool ibis_native_pseudo_on();

    [DllImport(Library, ExactSpelling = true)]
    private static extern nuint ibis_native_pseudo(Utf8 text, [Out] byte[] output, nuint capacity);
}

internal static partial class SettingsDeclaration
{
    /// The language chosen in Settings, else the engine's choice for the user's Windows
    /// languages.
    public static Language Language => NativeLanguage.Selected;

    internal static string Text(string id) => Text(id, Language);

    internal static string Text(string id, Language language) => NativeLanguage.Pseudo(Words[LanguageConverter.Wire(language)][id]);

    internal static string Text(string id, string value) => Text(id).Replace("{IBIS_VALUE}", value);
}
