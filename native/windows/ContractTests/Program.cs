using System.Text.Json;
using IbisPicker;

// Run from the checkout root against the real private picker and an invented library.
string binary = Path.GetFullPath(args.FirstOrDefault() ?? "target/debug/ibis.exe");
var home = Directory.CreateTempSubdirectory("ibis-delivery-");
Environment.SetEnvironmentVariable("IBIS_TEST_PROFILE", "1");
foreach (string variable in new[] { "IBIS_CONFIG_DIR", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA" })
    Environment.SetEnvironmentVariable(variable, home.FullName);
try
{
    string file = Path.Combine(home.FullName, "invented.bib");
    File.WriteAllText(file, "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}");
    using var engine = new PickerEngine(binary, useDaemon: false);
    using var deadline = new CancellationTokenSource(TimeSpan.FromMinutes(1));
    var token = deadline.Token;
    await CheckLibraryOverview(engine, home.FullName, file, token);
    var opened = await engine.OpenAsync(file, token, app: "winword.exe", presentation: new PickerPresentation(PasteReady: true));
    if (opened.Libraries.Any(library => library.Condition == PickerLibraryCondition.Loading))
        await (engine.LibraryChange ?? throw new Exception("Expected a library change.")).WaitAsync(TimeSpan.FromSeconds(20));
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

static async Task CheckLibraryOverview(PickerEngine engine, string root, string bib, CancellationToken token)
{
    if (await engine.ReadHomeOverviewAsync(token) is not { Problem: not null, Path: null, Bib: false })
        throw new Exception("An empty profile should explain how to choose a library.");

    string json = Path.Combine(root, "lantern.json");
    File.WriteAllText(json, """[{"id":"lantern","title":"Invented Lantern","type":"book"}]""");
    await engine.ChangeSettingsAsync(new SettingsChangeRequestChooseFile(json), token);
    var before = await engine.ReadHomeOverviewAsync(token);
    if (before.Path != json || before is not { Problem: null, References: "One reference", Bib: false })
        throw new Exception($"Unexpected CSL-JSON overview: {before}");
    var job = await engine.StartHomeAsync(new HomeWorkCheckLibrary(), token);
    while (job.Running)
    {
        await Task.Delay(20, token);
        job = await engine.PollHomeAsync(job.Id, false, token);
    }
    if (job.Result is not HomeResultReport || (await engine.ReadHomeOverviewAsync(token)).Checked != "Checked today")
        throw new Exception($"Check Library failed for CSL-JSON: {job.Status}");

    File.Delete(json);
    if (await engine.ReadHomeOverviewAsync(token) is not { Problem: not null, References: null })
        throw new Exception("A missing source should have a problem instead of a stale count.");
    await engine.ChangeSettingsAsync(new SettingsChangeRequestChooseFile(bib), token);
    if (await engine.ReadHomeOverviewAsync(token) is not { Bib: true, Problem: null, Checked: "Not checked yet" })
        throw new Exception("The selected BibTeX file should offer Tidy and have its own check history.");
}

namespace IbisPicker
{
    // The test process has no WinUI language service.
    internal static class SettingsDeclaration
    {
        internal static string Text(string id) => id;
    }
}
