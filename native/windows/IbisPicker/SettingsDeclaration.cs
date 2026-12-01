using System.Globalization;

namespace IbisPicker;

internal static partial class SettingsDeclaration
{
    public static string Language { get; } = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName switch
    {
        "de" => "de",
        "ar" => "ar",
        _ => "en-US",
    };

    internal static string Text(string id) => Words[Language][id];

    internal static string PickerValue(string saved) => SearchGlyph.Control is SettingsControl.Choice choice &&
        choice.Options.All(option => option.Id != saved) ? choice.Default : saved;
}
