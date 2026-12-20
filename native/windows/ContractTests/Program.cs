using System.Text.Json;
using IbisPicker;

// Run from the checkout root against the real private picker and an invented library.
CheckTaggedReplies();
CheckPreviewReplies();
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
    await CheckEarlyPreviewChange(engine, token);
    await engine.ChangeSettingsAsync(new SettingsChangeRequestChooseFile(file), token);
    if ((await engine.ReadHomeOverviewAsync(token)).Path != file)
        throw new Exception("Home did not return the selected library.");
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

    // Pass the engine's nested fix straight back through the generated Bib request.
    string library = Path.Combine(home.FullName, "library.bib");
    string refs = Path.Combine(home.FullName, "refs.bib");
    string document = Path.Combine(home.FullName, "draft.tex");
    File.WriteAllText(library, "@book{lantern2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}}");
    File.WriteAllText(refs, "@book{kept2020, title={Kept}, year={2020}}\n");
    File.WriteAllText(document, @"\cite{vale2026lantern,kept2020}." + "\n" + @"\bibliography{refs}");
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(20));
    var job = await engine.StartHomeAsync(new HomeWorkOpenDocument(document), timeout.Token, library);
    while (job.Running)
    {
        await Task.Delay(50, timeout.Token);
        job = await engine.PollHomeAsync(job.Id, false, timeout.Token);
    }
    if (job.Result is not HomeResultReport { Report: var report }
        || report.Findings.Select(f => f.Fix).OfType<HomeFixAdd>().SingleOrDefault() is not { } add)
        throw new Exception($"Missing Add fix in document report: {job.Status}");
    var request = new BibRequestAdd([new CitedAs(new ItemSelectorId(add.Item), add.Key)], add.File);
    if (await engine.BibAsync(request, token) is not BibResultPreview review
        || await engine.BibAsync(request with { Apply = review.Changes.Confirm }, token) is not BibResultApplied { Undo: { } undo }
        || await engine.BibAsync(new BibRequestUndo(add.File, undo), token) is not BibResultUndone)
        throw new Exception("Expected Preview, Applied and Undone replies.");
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

static void CheckPreviewReplies()
{
    var reply = PickerEngine.Reply(EngineMethods.PreviewOpen, 7, """
        {"jsonrpc":"2.0","id":7,"result":{"job":42,"kind":"started"}}
        """u8.ToArray());
    if (reply is not PreviewWireReplyStarted { Job: 42 })
        throw new Exception("Expected the preview job from an unordered reply.");

    string[] malformedReplies =
    [
        """{"kind":"tile","value":{"path":"tile"}}""",
        """{"kind":"unknown"}""",
        """{"value":{}}""",
    ];
    foreach (string malformed in malformedReplies)
    {
        try
        {
            JsonSerializer.Deserialize(malformed, EngineMethods.PreviewTile.Reply);
        }
        catch (JsonException)
        {
            continue;
        }
        throw new Exception("Accepted a malformed preview result.");
    }

    if (JsonSerializer.Deserialize("""{"kind":"empty"}""", EngineMethods.PreviewClose.Reply) is not PreviewWireReplyEmpty)
        throw new Exception("Expected the explicit empty preview success.");
    try
    {
        PickerEngine.Reply(EngineMethods.PreviewClose, 7, """
            {"jsonrpc":"2.0","id":7,"error":{"code":-32602,"data":{"code":"bad-input","text":"Refused"}}}
            """u8.ToArray());
        throw new Exception("A preview RPC refusal was accepted as an empty success.");
    }
    catch (PickerRequestException refusal) when (refusal.Code == -32602) { }
}

static async Task CheckEarlyPreviewChange(PickerEngine engine, CancellationToken token)
{
    static Change Cancelled(ulong job, ulong sequence) => JsonSerializer.Deserialize($$"""
        {"event":{"job":{{job}},"reply":{"kind":"cancelled"},"kind":"preview"},
         "sequence":{{sequence}},"epoch":1,"revision":{{job}}}
        """, EngineReader.For<Change>()) ?? throw new Exception("Missing preview change.");

    var current = engine.PreviewCompletion(42);
    engine.PublishChange(Cancelled(42, 1) with { Revision = 41 });
    engine.PublishChange(Cancelled(41, 1));
    if (current.IsCompleted)
        throw new Exception("An obsolete preview completion satisfied a newer job.");
    engine.PublishChange(Cancelled(42, 2));
    if (await current.WaitAsync(token) is not PreviewWireReplyCancelled ||
        await engine.PreviewCompletion(41).WaitAsync(token) is not PreviewWireReplyCancelled)
        throw new Exception("A preview completion was lost before the job was registered.");
    engine.ForgetPreview(41);
    engine.ForgetPreview(42);
}

namespace IbisPicker
{
    // The test process has no WinUI language service.
    internal static class SettingsDeclaration
    {
        internal static string Text(string id) => id;
    }
}
