using System.Text.Json;
using IbisPicker;

// Run from the checkout root against the real private picker and an invented library.
CheckTaggedReplies();
string target = Environment.GetEnvironmentVariable("CARGO_TARGET_DIR") ?? "target";
string binary = Path.GetFullPath(args.FirstOrDefault() ?? Path.Combine(target, "debug", "ibis.exe"));
var home = Directory.CreateTempSubdirectory("ibis-delivery-");
Environment.SetEnvironmentVariable("IBIS_TEST_PROFILE", "1");
foreach (string variable in new[] { "IBIS_CONFIG_DIR", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA" })
    Environment.SetEnvironmentVariable(variable, home.FullName);
try
{
    string file = Path.Combine(home.FullName, "invented.bib");
    File.WriteAllText(file, "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026},url={https://example.net/invented}}");
    using var engine = new PickerEngine(binary, useDaemon: false);
    using var deadline = new CancellationTokenSource(TimeSpan.FromMinutes(1));
    var token = deadline.Token;
    await CheckLibraryOverview(engine, home.FullName, file, token);
    var opened = await engine.OpenAsync(file, token, app: "winword.exe", presentation: new PickerPresentation(PasteReady: true));
    if (opened.Libraries.Any(library => library.Condition == PickerLibraryCondition.Loading))
        await (engine.LibraryChange ?? throw new Exception("Expected a library change.")).WaitAsync(TimeSpan.FromSeconds(20));
    await engine.ActAsync(new PickerIntentUseFormat("apa"), token);
    await engine.ActAsync(new PickerIntentType("lantern"), token);
    await engine.ActAsync(new PickerIntentOpenPalette(), token);
    var palette = await engine.ActAsync(new PickerIntentType("open reference"), token);
    var command = palette.Rows.Single(row => row.Command == PickerActionId.OpenReference);
    var link = await engine.ActAsync(new PickerIntentRunPalette(command.Id), token);
    if (link.Effect is not PickerEffectOpen { Uri: "https://example.net/invented" } || link.Palette is not null)
        throw new Exception("Open Reference did not return the highlighted work's link.");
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

    // A document's missing key has both an individual fix and a reviewable addition.
    string library = Path.Combine(home.FullName, "library.bib");
    string refs = Path.Combine(home.FullName, "refs.bib");
    string document = Path.Combine(home.FullName, "draft.tex");
    File.WriteAllText(library, "@book{lantern2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}}");
    const string existing = "@book{kept2020, title={Kept}, year={2020}}\n";
    File.WriteAllText(refs, existing);
    File.WriteAllText(document, @"\cite{vale2026lantern,kept2020}." + "\n" + @"\bibliography{refs}");
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(20));
    var job = await engine.StartHomeAsync(new HomeWorkOpenDocument(document), timeout.Token, library);
    while (job.Running)
    {
        await Task.Delay(50, timeout.Token);
        job = await engine.PollHomeAsync(job.Id, false, timeout.Token);
    }
    if (job.Result is not HomeResultReport { Report: var report }
        || report.Additions is not { Batch: false, Entries: [var entry] } additions
        || additions.File != refs || entry.Key != "vale2026lantern"
        || !report.Findings.Any(f => f.Fix is HomeFixAdd add && add.File == refs && add.Item == entry.Item && add.Key == entry.Key))
        throw new Exception($"Missing reference was not offered on its finding: {job.Status}");
    var request = new BibRequestAdd([new CitedAs(new ItemSelectorId(entry.Item), entry.Key)], additions.File);
    if (await engine.BibAsync(request, token) is not BibResultPreview review
        || review.Changes.Presentation != ChangePresentation.Inline
        || review.Changes.Entries is not [var change] || change.DisplayKey != entry.Key
        || !change.Fields.Any(field => field.Field == "title" && field.Comparison.Contains("Lantern"))
        || File.ReadAllText(refs) != existing)
        throw new Exception("Expected an inline preview of the addition with the bibliography unchanged.");
    if (await engine.BibAsync(request with { Apply = review.Changes.Confirm }, token) is not BibResultApplied { Undo: { } undo }
        || !File.ReadAllText(refs).Contains(entry.Key))
        throw new Exception("Applying the reviewed addition failed.");
    if (await engine.BibAsync(new BibRequestUndo(refs, undo), token) is not BibResultUndone || File.ReadAllText(refs) != existing)
        throw new Exception("Undo did not restore the original bibliography.");
}
finally
{
    home.Delete(recursive: true);
}

static void CheckTaggedReplies()
{
    // Exercise the generated reader directly, including an array of findings with its own tag.
    static string Report(string outcome, string fix) => $$$"""
        {"cancellable":false,"id":1,"running":false,"status":"Done","result":{
          "report":{"files":[],"message":"Check","findings":[
            {"document":"draft.tex","kind":"citation","text":"Rename","fix":{
              "after":"new","before":"old","from":"old","label":"Rename","line":1,"to":"new","fix":"{{{fix}}}"}}
          ]},"outcome":"{{{outcome}}}"}}
        """;
    var job = JsonSerializer.Deserialize(Report("report", "rename"), EngineMethods.HomePoll.Reply);
    if (job?.Result is not HomeResultReport { Report.Findings: [{ Fix: HomeFixRename { From: "old", To: "new" } }] })
        throw new Exception("Expected a nested rename with both tags last.");

    foreach (string json in new[] { """{"outcome":"checked","findings":[]}""", """{"findings":[],"outcome":"checked"}""" })
        if (JsonSerializer.Deserialize(json, EngineMethods.BibRun.Reply) is not BibResultChecked { Findings: [] })
            throw new Exception("The position of the result tag changed the reply.");

    foreach (string invalid in new[] { Report("unknown", "rename"), Report("report", "unknown") })
    {
        try { JsonSerializer.Deserialize(invalid, EngineMethods.HomePoll.Reply); }
        catch (JsonException) { continue; }
        throw new Exception("Accepted an unknown reply variant.");
    }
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
