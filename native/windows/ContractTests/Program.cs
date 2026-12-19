using System.Text.Json;
using IbisPicker;

// Run from the checkout root against the real private picker and an invented library.
string binary = Path.GetFullPath(args.FirstOrDefault() ?? "target/debug/ibis.exe");
var home = Directory.CreateTempSubdirectory("ibis-delivery-");
Environment.SetEnvironmentVariable("IBIS_TEST_PROFILE", "1");
Environment.SetEnvironmentVariable("IBIS_CONFIG_DIR", home.FullName);
try
{
    string file = Path.Combine(home.FullName, "invented.bib");
    File.WriteAllText(file, "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}");
    using var engine = new PickerEngine(binary, useDaemon: false);
    var token = CancellationToken.None;
    var opened = await engine.OpenAsync(file, token, app: "winword.exe", presentation: new PickerPresentation(PasteReady: true));
    if (opened.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Loading)
        await (engine.LibraryChange ?? throw new Exception("Missing library notification.")).WaitAsync(TimeSpan.FromSeconds(30));
    await engine.ActAsync(new PickerIntentUseFormat("apa"), token);
    await engine.ActAsync(new PickerIntentType("lantern"), token);
    var preview = (await engine.ActAsync(new PickerIntentPreview(), token)).Screen.Preview!;
    var events = new List<string>();
    var result = await engine.DeliverAsync(preview, new DeliveryIntentReturn(DeliveryAction.Paste), grant =>
    {
        if (grant.Word is null) throw new Exception("Expected a Word grant.");
        events.Add("grant");
        return PickerEngine.WordHeld;
    }, _ => throw new Exception("Unexpected paste"), token, async (_, cancellation) =>
    {
        // This turn would be read as the acknowledgement if Held had not gone first.
        await engine.ReadSettingsAsync(cancellation);
        string path = Directory.GetFiles(home.FullName, "deliveries.json", SearchOption.AllDirectories).Single();
        using var pending = JsonDocument.Parse(File.ReadAllText(path));
        if (pending.RootElement.GetProperty("entries")[0].GetProperty("effect").GetProperty("outcome").GetString() != "unknown")
            throw new Exception("Word was reported written before insertion");
        events.Add("insert");
        return new DeliveryEffectWordInserted();
    });
    if (result?.Effect is not DeliveryEffectWordInserted) throw new Exception("Missing receipt");
    events.Add("receipt");
    string ledger = Directory.GetFiles(home.FullName, "deliveries.json", SearchOption.AllDirectories).Single();
    using var log = JsonDocument.Parse(File.ReadAllText(ledger));
    if (log.RootElement.GetProperty("entries")[0].GetProperty("effect").GetProperty("outcome").GetString() != "word-inserted"
        || !events.SequenceEqual(new[] { "grant", "insert", "receipt" }))
        throw new Exception("Delivery did not finish exactly once");
}
finally
{
    home.Delete(recursive: true);
}

namespace IbisPicker
{
    // The test process has no WinUI language service.
    internal static class SettingsDeclaration
    {
        internal static string Text(string id) => id;
    }
}
