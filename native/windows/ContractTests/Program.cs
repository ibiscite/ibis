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
    File.WriteAllText(file, "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026},url={https://example.net/invented}}");
    using var engine = new PickerEngine(binary, useDaemon: false);
    var token = CancellationToken.None;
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

namespace IbisPicker
{
    // The test process has no WinUI language service.
    internal static class SettingsDeclaration
    {
        internal static string Text(string id) => id;
    }
}
