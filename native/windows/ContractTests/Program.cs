using System.Text.Json;
using IbisPicker;

// Run from the checkout root against the real private picker and an invented library.
CheckTaggedReplies();
string reference = "id:" + new string('a', 64);
var launch = PickerLaunch.Parse(["--reference", reference]);
if (launch != new PickerLaunch(reference, Reference: true))
    throw new Exception("Expected a reference activation.");
foreach (PickerLaunch? request in new PickerLaunch?[] { null, new("invented-\u6587.pdf", "3"), launch })
foreach (bool accept in new[] { false, true })
{
    string pipe = "ibis-invented-" + Guid.NewGuid().ToString("N");
    using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(8));
    var listener = PickerLaunch.Listen(pipe, item => accept && item == request, stop.Token);
    if (await Task.Run(() => PickerLaunch.Forward(pipe, request)) != accept)
        throw new Exception("Activation forwarding must report the receiving dispatcher's decision.");
    stop.Cancel();
    await listener;
}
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
    foreach (string header in new[] { "Content-Length: 16777217", "Content-Length: 3", "Content-Length: -1" })
    {
        try { await PickerEngine.ReadFrameAsync(new MemoryStream(System.Text.Encoding.ASCII.GetBytes(header + "\r\n\r\n{}"))); }
        catch (IOException) { continue; }
        throw new Exception("Accepted an invalid or truncated response.");
    }
    using (var daemon = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(binary, "daemon")
           { UseShellExecute = false, CreateNoWindow = true })!)
    {
        try
        {
            using var picker = new PickerEngine(binary, useDaemon: true);
            using var editor = new PickerEngine(binary, useDaemon: true);
            await picker.SubscribeAsync(null, token);
            var initial = await editor.WaitForEditorAsync(0, token);
            using var cancel = CancellationTokenSource.CreateLinkedTokenSource(token);
            var wait = editor.WaitForEditorAsync(initial.Generation, cancel.Token);
            var settings = picker.ReadSettingsAsync(token);
            cancel.Cancel();
            try { await wait; throw new Exception("The editor wait survived cancellation."); }
            catch (OperationCanceledException) { }
            await settings;
            if (!picker.Running || editor.Running) throw new Exception("Cancellation crossed channels.");
        }
        finally
        {
            if (!daemon.HasExited) daemon.Kill();
            await daemon.WaitForExitAsync();
        }
    }
    var snapshot = await engine.SubscribeAsync(null, token);
    if (snapshot.Session is null || snapshot.Changes is not [{ Event: EventSettings }])
        throw new Exception("Expected the initial picker settings.");
    var update = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
    engine.SettingsChanged += () => update.TrySetResult();
    await engine.ChangeSettingsAsync(new SettingsChangeRequestChooseFile(file), token);
    await update.Task.WaitAsync(token);
    if ((await engine.ReadHomeOverviewAsync(token)).Path != file)
        throw new Exception("Home did not return the selected library.");
    var choices = (SystemActionResultSpotlightLibraries)await engine.SystemActionAsync(new SystemActionSpotlightLibraries(), token);
    string desktopLibrary = choices.Libraries.Single().Id;
    await engine.CallAsync(EngineMethods.SystemSpotlightChange, new SpotlightChangeRequest(true, desktopLibrary), token);
    using var provider = new PickerEngine(binary, useDaemon: false);
    var hits = (SystemActionResultReferences)await provider.SystemActionAsync(new SystemActionDesktopSearch("lantern"), token);
    var resolved = (SystemActionResultText)await engine.SystemActionAsync(new SystemActionSpotlightOpen(hits.References.Single().Id), token);
    var opened = await engine.OpenAsync(file, token, app: "winword.exe", presentation: new PickerPresentation(PasteReady: true));
    if (opened.Libraries.Any(library => library.Condition == PickerLibraryCondition.Loading))
        await (engine.LibraryChange ?? throw new Exception("Expected a library change.")).WaitAsync(TimeSpan.FromSeconds(20));
    await engine.ActAsync(new PickerIntentUseFormat("apa"), token);
    var selected = await engine.ActAsync(new PickerIntentType(resolved.Text), token);
    if (selected.Rows.Single().Title != "Invented Lantern")
        throw new Exception("The desktop result did not open its reference.");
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
    var job = await engine.RunHomeAsync(new HomeWorkOpenDocument(document), timeout.Token, library);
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
        {"epoch":1,"session":"home","sequence":7,"revision":1,"event":{"job":{
          "cancellable":false,"id":1,"running":false,"status":"Done","result":{
          "report":{"files":[],"message":"Check","findings":[
            {"document":"draft.tex","kind":"citation","text":"Rename","fix":{
              "after":"new","before":"old","from":"old","label":"Rename","line":1,"to":"new","fix":"{{{fix}}}"}}
          ]},"outcome":"{{{outcome}}}"}},"kind":"job"}}
        """;
    var change = JsonSerializer.Deserialize(Report("report", "rename"), EngineReader.For<Change>());
    if (change?.Event is not EventJob { Job.Result: HomeResultReport {
        Report.Findings: [{ Fix: HomeFixRename { From: "old", To: "new" } }] } })
        throw new Exception("Expected a nested rename with both tags last.");

    foreach (string json in new[] { """{"outcome":"checked","findings":[]}""", """{"findings":[],"outcome":"checked"}""" })
        if (JsonSerializer.Deserialize(json, EngineMethods.BibRun.Reply) is not BibResultChecked { Findings: [] })
            throw new Exception("The position of the result tag changed the reply.");

    foreach (string invalid in new[] { Report("unknown", "rename"), Report("report", "unknown") })
    {
        try { JsonSerializer.Deserialize(invalid, EngineReader.For<Change>()); }
        catch (JsonException) { continue; }
        throw new Exception("Accepted an unknown reply variant.");
    }
}

namespace IbisPicker
{
    // The test process has no WinUI language service.
    internal static class SettingsDeclaration
    {
        internal static string Text(string id) => id;
    }
}
