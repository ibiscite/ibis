using System.Globalization;

namespace IbisPicker;

internal static partial class SettingsDeclaration
{
    /// The catalogue that matches the system's language, else English. A
    /// property, not a field: Words is set in the generated part of this class.
    public static string Language => Words.Keys.FirstOrDefault(tag =>
        tag.Split('-')[0] == CultureInfo.CurrentUICulture.TwoLetterISOLanguageName) ?? "en-US";

    internal static string Text(string id) => Words[Language][id];
}
