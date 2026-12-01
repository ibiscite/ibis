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
}
