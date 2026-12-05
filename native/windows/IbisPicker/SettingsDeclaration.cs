using System.Globalization;

namespace IbisPicker;

internal static partial class SettingsDeclaration
{
    /// The contract language that matches the system's, else English. Follows
    /// the generated Language, so a catalogue added there is offered here.
    public static Language Language { get; } = Enum.GetValues<Language>().FirstOrDefault(language =>
        LanguageConverter.Wire(language).Split('-')[0] == CultureInfo.CurrentUICulture.TwoLetterISOLanguageName, Language.EnUS);

    internal static string Text(string id) => Words[LanguageConverter.Wire(Language)][id];

    internal static string Text(string id, string value) => Text(id).Replace("{IBIS_VALUE}", value);
}
