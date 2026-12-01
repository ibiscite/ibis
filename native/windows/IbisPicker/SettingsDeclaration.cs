using System.Globalization;
using System.Text.Json;

namespace IbisPicker;

internal sealed record SettingsOption(string Id, string Label);

internal sealed record SettingsChoice(string Label, string Help, string DefaultId, SettingsOption[] Options)
{
    public string PickerValue(string saved) => Options.Any(option => option.Id == saved) ? saved : DefaultId;
}

internal static class SettingsDeclaration
{
    public static string Language { get; } = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName switch
    {
        "de" => "de",
        "ar" => "ar",
        _ => "en-US",
    };

    public static SettingsChoice SearchGlyph { get; } = Choice(nameof(SettingsPatch.SearchGlyph));

    private static SettingsChoice Choice(string setting)
    {
        using var stream = typeof(SettingsDeclaration).Assembly.GetManifestResourceStream("SettingsDeclaration.json")!;
        using var declaration = JsonDocument.Parse(stream);
        var root = declaration.RootElement;
        var words = root.GetProperty("words").GetProperty(Language);
        string Text(JsonElement item, string key) => words.GetProperty(item.GetProperty(key).GetString()!).GetString()!;
        var key = JsonNamingPolicy.SnakeCaseLower.ConvertName(setting);
        var row = root.GetProperty("pages").EnumerateArray()
            .SelectMany(page => page.GetProperty("groups").EnumerateArray())
            .SelectMany(group => group.GetProperty("rows").EnumerateArray())
            .Single(row =>
            {
                var binding = row.GetProperty("binding");
                return binding.GetProperty("kind").GetString() == "preference" && binding.GetProperty("key").GetString() == key;
            });
        var control = row.GetProperty("control");
        var options = control.GetProperty("options").EnumerateArray()
            .Select(option => new SettingsOption(option.GetProperty("id").GetString()!, Text(option, "label")))
            .ToArray();
        return new SettingsChoice(Text(row, "label"), Text(row, "help"), control.GetProperty("default").GetString()!, options);
    }
}
