using System.Globalization;

namespace IbisPicker;

internal static partial class SettingsDeclaration
{
    public static Language Language { get; } = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName switch
    {
        "de" => Language.De,
        "ar" => Language.Ar,
        _ => Language.EnUS,
    };

    internal static string Text(string id) => Words[LanguageConverter.Wire(Language)][id];
}
