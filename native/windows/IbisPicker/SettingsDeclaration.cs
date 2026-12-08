namespace IbisPicker;

internal static partial class SettingsDeclaration
{
    /// The engine's choice for the user's Windows languages (decision 0080).
    public static Language Language { get; } = NativeLanguage.Negotiate();

    internal static string Text(string id) => Words[LanguageConverter.Wire(Language)][id];

    internal static string Text(string id, string value) => Text(id).Replace("{IBIS_VALUE}", value);
}
