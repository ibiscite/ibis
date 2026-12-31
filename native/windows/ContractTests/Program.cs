using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using IbisPicker;
using System.Runtime.InteropServices;
using System.Diagnostics;

#if WINDOWS
if (args is [] or ["--citation-field"])
{
    await CitationFieldTests.Run();
    if (args.Length != 0) return;
}
#endif

if (args is ["--preview"]) { CheckPreviewReplies(); return; }
await CheckPickerMessages();
if (args is ["--picker-messages"]) return;

CheckDesktopQuotes();
if (args is ["--quote-offer"])
    return;

var menuQuery = new HomeLibraryQuery(0, "");
if (menuQuery.IsCurrent(menuQuery with { }) || !menuQuery.IsCurrent(menuQuery))
    throw new Exception("A refreshed list invalidates the open Library menu.");

var cold = await CheckActivation();
if (args is ["--activation"])
    return;

// Run from the checkout root against the real private picker and an invented library.
#if WINDOWS
// Exercise the actual unpackaged entry point before it can touch desktop content.
if (!WindowsLoginItem.HasPackageIdentity())
{
    bool explained = false;
    try { await ScreenSnip.ReadAsync(0, default); }
    catch (ScreenSnip.UnavailableException error) { explained = error.Word == "snipUnavailable"; }
    if (!explained)
        throw new Exception("Unpackaged capture must explain the unavailable capability.");
}
#endif
// Only the matching system result can authorize token redemption.
var snip = new Dictionary<string, object> {
    ["code"] = 200, ["x-request-correlation-id"] = "current", ["file-access-token"] = "image"
};
if (SnipResult.Token(snip, "current") != "image")
    throw new Exception("Matching snip rejected.");
foreach (var (id, code, tokenValue) in new[] { ("late", 200, "image"), ("current", 200, ""), ("current", 408, "image") })
{
    try { SnipResult.Token(new Dictionary<string, object>(snip) { ["code"] = code, ["file-access-token"] = tokenValue }, id); }
    catch (InvalidDataException) { continue; }
    throw new Exception("Invalid snip accepted.");
}
snip["code"] = 499;
if (SnipResult.Token(snip, "current") is not null)
    throw new Exception("Cancelled snip accepted.");
CheckTaggedReplies();
CheckPickerReplies();
CheckHighContrastEvents();
await CheckReaderSave();
if (OperatingSystem.IsWindows()) CheckReplacementConsent();
await CheckReaderShare();
if (args is ["--reader-share"])
    return;
CheckPreviewReplies();
string target = Environment.GetEnvironmentVariable("CARGO_TARGET_DIR") ?? "target";
string binary = Path.GetFullPath(args.FirstOrDefault() ?? Path.Combine(target, "debug", "ibis.exe"));
NativeLibrary.SetDllImportResolver(typeof(PickerEngine).Assembly, (name, _, _) =>
    name == "ibis_native_ffi" ? NativeLibrary.Load(Path.Combine(Path.GetDirectoryName(binary)!, "ibis_native_ffi.dll")) : 0);
var home = Directory.CreateTempSubdirectory("ibis-delivery-");
Environment.SetEnvironmentVariable("IBIS_TEST_PROFILE", "1");
foreach (string variable in new[] { "IBIS_CONFIG_DIR", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP" })
    Environment.SetEnvironmentVariable(variable, home.FullName);
File.Create(Path.Combine(home.FullName, ".ibis-test-profile")).Dispose();
Process StartEngine()
{
    // Only this test knows the fresh profile. Ask for the PID after the handshake
    // so startup cannot race a second engine launched by the first window.
    using var status = Process.Start(new ProcessStartInfo(binary, "__daemon_status")
        { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true })!;
    using var answer = JsonDocument.Parse(status.StandardOutput.ReadToEnd());
    status.WaitForExit();
    return Process.GetProcessById(answer.RootElement.GetProperty("pid").GetInt32());
}
using var daemon = StartEngine();
try
{
    string file = Path.Combine(home.FullName, "invented.bib");
    File.WriteAllText(file, "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026},url={https://example.net/invented}}");
    using var engine = new PickerEngine(binary);
    using var deadline = new CancellationTokenSource(TimeSpan.FromMinutes(1));
    var token = deadline.Token;
    if (await engine.SystemActionAsync(new SystemActionPickerLink(cold.Target), token)
        is not SystemActionResultText { Text: "Invented Book" })
        throw new Exception("The URL did not seed the picker.");
    using var picker = new PickerEngine(binary);
    using var watcher = new PickerEngine(binary);
    await picker.EnsureSubscribedAsync(token);
    await watcher.EnsureSubscribedAsync(token);
    using var cancel = CancellationTokenSource.CreateLinkedTokenSource(token);
    var wait = watcher.SettingsReadAsync(new SettingsReadRequestRead(), cancel.Token);
    var settings = picker.SettingsReadAsync(new SettingsReadRequestRead(), token);
    cancel.Cancel();
    try { await wait; throw new Exception("A read survived cancellation."); }
    catch (OperationCanceledException) { }
    await settings;
    if (!picker.Running || watcher.Running) throw new Exception("Cancellation crossed sessions.");
    using var observer = new PickerEngine(binary);
    observer.SettingsChanged += () => throw new InvalidOperationException("Invented observer failure");
    try { await observer.EnsureSubscribedAsync(token); }
    catch (IOException) { }
    await observer.Disconnected.WaitAsync(token);
    if (observer.Running || !picker.Running) throw new Exception("A failing observer affected another session.");
    picker.Quotes.Update(new(Label: "Show quote", Offer: "invented"));
    picker.Dispose();
    if (picker.Quotes.Current is not null) throw new Exception("A quote survived a disconnected session.");
    var update = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
    engine.SettingsChanged += () => update.TrySetResult();
    await engine.EnsureSubscribedAsync(token);
    await update.Task.WaitAsync(token); // What stands now comes first.
    update = new(TaskCreationOptions.RunContinuationsAsynchronously);
    await CheckEarlyPreviewChange(engine, token);
    await engine.SettingsChangeAsync(new SettingsChangeRequestChooseFile(file), token);
    await update.Task.WaitAsync(token);
    var overview = await engine.HomeOverviewAsync(new(engine.InterfaceLanguage), token);
    if (overview.Path != file)
        throw new Exception("Home did not return the selected library.");
    string draft = Path.Combine(home.FullName, "saved-draft.md");
    File.WriteAllText(draft, "Read [@lantern] and [@invented].\n");
    var draftSaved = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
    engine.DocumentSaved += path => draftSaved.TrySetResult(path);
    async Task<HomeReport> Check(HomeWork work) => (await engine.RunHomeAsync(work, null, token)).Result is HomeResultReport found
        ? found.Report : throw new Exception("The document was not checked.");
    if (!(await Check(new HomeWorkOpenDocument(draft))).Findings.Any(finding => finding.Text.Contains("invented")))
        throw new Exception("A key without a reference was not named.");
    File.WriteAllText(draft, "Read [@lantern].\n");
    string again = await draftSaved.Task.WaitAsync(token);
    if ((await Check(new HomeWorkCheckDocumentLocal(again))).Findings.Any(finding => finding.Text.Contains("invented")))
        throw new Exception("The saved document kept its old finding.");
    var choices = (SystemActionResultSpotlightLibraries)await engine.SystemActionAsync(new SystemActionSpotlightLibraries(), token);
    string desktopLibrary = choices.Libraries.Single().Id;
    await engine.SystemSpotlightChangeAsync(new SpotlightChangeRequest(true, desktopLibrary), token);
    using var provider = new PickerEngine(binary);
    var hits = (SystemActionResultDesktopResults)await provider.SystemActionAsync(new SystemActionDesktopSearch("lantern"), token);
    var resolved = (SystemActionResultText)await engine.SystemActionAsync(new SystemActionSpotlightOpen(hits.Rows.Single().Id), token);
    if (resolved.Text.Length == 0)
        throw new Exception("The desktop result did not open its reference.");
    var page = await engine.HomeBrowseAsync(new(engine.InterfaceLanguage, new HomeLibraryQuery(0, "lantern"), true), token);
    if (page.Rows is not [var row] || page.Selection.Single() != row.Item)
        throw new Exception("The linked reference was not selected in the Library.");
    var selected = await engine.HomeBrowseAsync(new(engine.InterfaceLanguage, page.Query with { Selected = row.Item }), token);
    if (selected.Selected?.Item != row.Item) throw new Exception("The opened reference changed.");
    await CheckQuitWaits(binary, daemon, file, token);

    var account = await engine.SettingsReadAsync(new SettingsReadRequestAct(
        new SettingsActShow(SettingsPageId.Sync, new SettingsDetailTargetZoteroWeb())), token);
    if (account.Screen is not { } accountPage || !accountPage.Body.SelectMany(section => section.Rows).SelectMany(row => row.Parts)
            .OfType<SettingsPartField>().Any(field => field.Typed == SettingsTextKind.Secret))
        throw new Exception("Missing secure account control.");

    var model = await engine.HomeModelAsync(new(engine.InterfaceLanguage), token);
    string manuscript = Path.Combine(home.FullName, "draft.md");
    File.WriteAllText(manuscript, "[@lantern]");
    var packWork = new HomeWorkShareCard(new HomePackSourceDocument(manuscript), Way: HomeShareAs.Pack);
    var reviewPack = await engine.RunHomeAsync(packWork, null, token, libraryFile: file);
    if (reviewPack.Result is not HomeResultCard { Card: var pack })
        throw new Exception($"Missing share card: {reviewPack.Status}");
    int destinations = pack.Rows.Single(row => row.Id == "destination").Choice!.Options.Length;
    for (int place = 0; place < destinations; place++)
    {
        var pick = new HomeWorkCard(new CardActChoose(Option: (ulong)place, Row: "destination"), pack.Revision, []);
        if ((await engine.RunHomeAsync(pick, null, token, libraryFile: file)).Result is not HomeResultCard { Card: var next })
            throw new Exception("A destination could not be chosen.");
        pack = next;
        if (pack.Rows.Single(row => row.Id == "destination").Details is not [{ Length: > 0 }] || pack.Buttons.Any(button => button.Lost != null))
            throw new Exception("A pack could be sent without an account.");
    }
    if ((await engine.RunHomeAsync(new HomeWorkCard(new CardActPress(CardRole.Main), pack.Revision, []), null, token, libraryFile: file)).Result
            is not HomeResultDelivery { Payload: { Files: [var file0], Sends: [] } } || !File.Exists(file0.Path))
        throw new Exception("Missing staged pack.");
    var checkedJob = await engine.RunHomeAsync(new HomeWorkOpenDocument(manuscript), null, token, libraryFile: file);
    if (checkedJob.Result is not HomeResultReport { Report.Tools: { Items: [var cited], Finish: null } tools }
        || !tools.Exports.Select(option => option.Format).SequenceEqual(model.Exports.Select(option => option.Format))
        || checkedJob.OpenedDocument?.Actions is not [{ Target: HomeTargetCheckDocument }, { Target: HomeTargetOpenDocument },
                                                  { Target: HomeTargetReveal }, { Target: HomeTargetWithFile }])
        throw new Exception("Missing document controls.");
    if ((await engine.RunHomeAsync(new HomeWorkOpenReference(cited), tools.Basis, token, libraryFile: file)).Result
        is not HomeResultOpen { Uri: "https://example.net/invented" })
        throw new Exception("Wrong document reference.");
    var choice = tools.Exports.Single(option => option.Format == HomeExportFormat.ReadingListMarkdown);
    string output = Path.Combine(home.FullName, $"{choice.File.Basename}.{choice.File.Extension}");
    if ((await engine.RunHomeAsync(new HomeWorkExportDocument(output, choice.Format, manuscript, Replace: false, Style: "apa"), tools.Basis, token, libraryFile: file)).Result
        is not HomeResultReport { Report.Saved: var saved } || saved != output || !File.Exists(output))
        throw new Exception("Missing reading list.");

    var revisionPath = Path.Combine(home.FullName, "revision.txt");
    var letterPath = Path.Combine(home.FullName, "response.md");
    const string revisedPaper = "Results\n\nWe counted six lanterns.\nThe river froze.\nThe river froze.";
    const string responseText = "Line 1:\n“We counted four lanterns.”\n“The river froze.” (Line 4)";
    File.WriteAllText(revisionPath, revisedPaper);
    File.WriteAllText(letterPath, responseText);
    var openedRevision = await engine.RunHomeAsync(new HomeWorkOpenDocument(revisionPath), null, token, libraryFile: file);
    var chooseFile = openedRevision.OpenedDocument?.Actions.Select(row => row.Target).OfType<HomeTargetWithFile>().Single()
        ?? throw new Exception("Missing file comparison.");
    var comparison = await engine.RunHomeAsync(new HomeWorkAnswered(chooseFile.Offer, [new RecordValue("file", letterPath)]), null, token, libraryFile: file);
    if (comparison.Result is not HomeResultReport { Report.Findings: [
            { Action.Target: HomeTargetCopyText { Text: "“We counted six lanterns.” (Line 3)" } },
            { Action: null }
        ] } || File.ReadAllText(revisionPath) != revisedPaper || File.ReadAllText(letterPath) != responseText)
        throw new Exception("A reviewer reply must offer only the unique replacement and leave both files intact.");

    // Pass the offer in the engine's nested fix, then each reply's own request, straight back.
    string library = Path.Combine(home.FullName, "library.bib");
    string refs = Path.Combine(home.FullName, "refs.bib");
    string document = Path.Combine(home.FullName, "draft.tex");
    File.WriteAllText(library, "@book{lantern2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}}");
    File.WriteAllText(refs, "@book{kept2020, title={Kept}, year={2020}}\n");
    File.WriteAllText(document, @"\cite{vale2026lantern,kept2020}." + "\n" + @"\bibliography{refs}");
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(20));
    var job = await engine.RunHomeAsync(new HomeWorkOpenDocument(document), null, timeout.Token, libraryFile: library);
    if (job.Result is not HomeResultReport { Report: var report }
        || report.Findings.Select(f => f.Action).SingleOrDefault(a => a?.Target is HomeTargetChange)
            is not { Target: HomeTargetChange { Recheck: var recheck, Offer: var fix } } || recheck != document)
        throw new Exception($"Missing Add action in document report: {job.Status}");
    if (await engine.BibRunAsync(new HomeChangeOffered(fix), token) is not HomeChangeResultPreview review
        || await engine.BibRunAsync(review.Apply, token) is not HomeChangeResultApplied { Undo: { } undo }
        || await engine.BibRunAsync(undo, token) is not HomeChangeResultUndone)
        throw new Exception("Expected Preview, Applied and Undone replies.");
    // The Library review and the receipt travel through the generated home jobs.
    string mergeList = Path.Combine(home.FullName, "mine.bib");
    string incomingList = Path.Combine(home.FullName, "other.bib");
    string incomingText = Path.Combine(home.FullName, "their.md");
    const string originalList = "@book{fen,title={Clouds},author={Fen, May},year=2023}";
    File.WriteAllText(mergeList, originalList);
    File.WriteAllText(incomingList, "@book{fen,title={Mist},author={Lee, Eva},year=2025}\n@book{extra,title={Reeds}}");
    File.WriteAllText(incomingText, "[@fen]");
    var mergePage = await engine.HomeOverviewAsync(new(engine.InterfaceLanguage, LibraryFile: mergeList), token);
    async Task<HomeResult?> LibraryJob(HomeLibraryChange change) =>
        (await engine.RunHomeAsync(new HomeWorkLibraryChange(change), mergePage.Basis, token, libraryFile: mergeList)).Result;
    async Task<HomeResult?> CardJob(ulong revision, CardAct act) =>
        (await engine.RunHomeAsync(new HomeWorkCard(act, revision, []), mergePage.Basis, token, libraryFile: mergeList)).Result;
    if (await LibraryJob(new HomeLibraryChangeDropFiles([incomingList])) is not HomeResultCard { Card: var returned }
        || returned.Buttons.All(button => button.Role != CardRole.More))
        throw new Exception("The dropped list did not show what it holds.");
    var extra = returned.Rows.Single(row => row.Title?.Contains("Reeds") == true);
    if (extra is not { Tick.On: true, More: { Lines: null } } || !extra.Title!.Contains("extra")
        || await CardJob(returned.Revision, new CardActOpen(true, extra.Id)) is not HomeResultCard { Card: var expanded }
        || expanded.Rows.Single(row => row.Id == extra.Id).More?.Lines?.Any(text => text.Contains("Reeds")) != true)
        throw new Exception("The new paper must show its fields on request.");
    if (await CardJob(expanded.Revision, new CardActSet(false, extra.Id)) is not HomeResultCard { Card: var chosen }
        || chosen.Rows.Single(row => row.Id == extra.Id).Tick?.On != false
        || await CardJob(chosen.Revision, new CardActPress(CardRole.More, incomingText))
            is not HomeResultCard { Card: var proposal }
        || proposal.Buttons.Single(button => button.Role == CardRole.Main) is not { Enabled: true }
        || proposal.Buttons.All(button => button.Role != CardRole.Back)
        || File.ReadAllText(incomingText) != "[@fen]" || File.ReadAllText(mergeList) != originalList)
        throw new Exception("The text must be previewed before either file changes.");
    if (await CardJob(proposal.Revision, new CardActPress(CardRole.Main))
            is not HomeResultLibraryChanged { Undo: { } mergeUndo }
        || !mergeUndo.Label.Contains("mine.bib")
        || File.ReadAllText(incomingText) != "[@fena]" || File.ReadAllText(mergeList).Contains("Reeds")
        || (await engine.RunHomeAsync(new HomeWorkLibraryChange(new HomeLibraryChangeUndo(mergeUndo.Change)),
            mergePage.Basis, token, libraryFile: library)).Result is not null
        || File.ReadAllText(incomingText) != "[@fena]"
        || await LibraryJob(new HomeLibraryChangeUndo(mergeUndo.Change)) is not HomeResultLibraryChanged
        || File.ReadAllText(incomingText) != "[@fen]" || File.ReadAllText(mergeList) != originalList)
        throw new Exception("The Library receipt must undo the chosen changes.");
    var unfinished = engine.PreviewCompletion(ulong.MaxValue);
    daemon.Kill();
    await daemon.WaitForExitAsync(token);
    await engine.Disconnected.WaitAsync(token);
    if (engine.Running) throw new Exception("A dead engine still allowed a paste.");
    try { await unfinished.WaitAsync(token); throw new Exception("A preview survived its session."); }
    catch (IOException) { }
    using (var replacement = StartEngine())
    {
        try
        {
            using var fresh = new PickerEngine(binary);
            await fresh.EnsureSubscribedAsync(token);
            await fresh.SettingsReadAsync(new SettingsReadRequestRead(), token);
            if (!fresh.Running || engine.Running) throw new Exception("Reopening reused the previous session.");
        }
        finally
        {
            if (!replacement.HasExited) replacement.Kill();
            await replacement.WaitForExitAsync();
        }
    }
    if (File.ReadAllBytes(file0.Path).Length == 0)
        throw new Exception("The delayed recipient lost its staged pack.");
}
finally
{
    if (!daemon.HasExited) daemon.Kill();
    await daemon.WaitForExitAsync();
    for (int attempt = 0; ; attempt++)
    {
        try { home.Delete(recursive: true); break; }
        catch (IOException) when (attempt < 1400) { await Task.Delay(50); }
    }
}

static async Task<PickerLaunch> CheckActivation()
{
    var direct = PickerLaunch.InstanceKey("user", "WindowsApps/Ibis", null);
    if (direct == PickerLaunch.InstanceKey("user", "Portable", null) ||
        direct == PickerLaunch.InstanceKey("user", "WindowsApps/Ibis", "profile") ||
        direct != PickerLaunch.InstanceKey("user", "WINDOWSAPPS/IBIS", null))
        throw new Exception("Only launches of the same installation and profile should meet.");
    string pdf = Path.GetFullPath("Invented \u6587.PDF");
    string manuscript = Path.GetFullPath("Invented \u6587.Docx");
    var reader = PickerLaunch.Parse([pdf]);
    var document = PickerLaunch.Parse([manuscript]);
    if (reader != new PickerLaunch(pdf) ||
        PickerLaunch.Parse(["--preview", pdf, "--page", "3", "--find", "book"]) != new PickerLaunch(pdf, "3", "book"))
        throw new Exception("Open with and explicit PDF previews must both reach the reader.");
    if (document is not { Kind: LaunchKind.File } || document.Target != manuscript ||
        !document.IsDocument(["docx"]) || document.IsDocument(["md"]) ||
        PickerLaunch.Parse(["--startup"]) is not null)
        throw new Exception("Only open files Home accepts as manuscripts.");
    const string pickerLink = "ibis://cite?q=Invented%20Book";
    var token = new string('b', 32);
    var writer = PickerLaunch.Parse(["--writer", token]);
    if (writer != new PickerLaunch(token, Kind: LaunchKind.Writer) ||
        PickerLaunch.Parse(["--writer", manuscript]) is not null)
        throw new Exception("Only an opening token can launch the picker for Writer.");
    var cold = PickerLaunch.Parse([pickerLink]);
    if (cold is not { Kind: LaunchKind.PickerLink, Target: pickerLink }) throw new Exception("Lost the cold picker link.");
    string reference = "id:" + new string('a', 64);
    var launch = PickerLaunch.Parse(["--reference", reference]);
    if (launch != new PickerLaunch(reference, Kind: LaunchKind.Reference))
        throw new Exception("Expected a reference activation.");
    var preview = PickerLaunch.Parse(["--preview", pdf, "--page", "3", "--file", "atlas.bib"]);
    if (preview != new PickerLaunch(pdf, "3", LibraryFile: "atlas.bib"))
        throw new Exception("Lost the Reader's explicit library.");
    var key = PickerLaunch.Parse(["--preview-key", pdf, "--page", "3", "--file", "atlas.bib"]);
    if (key != new PickerLaunch(pdf, "3", Kind: LaunchKind.PreviewKey, LibraryFile: "atlas.bib") ||
        PickerLaunch.Parse(["--preview-key", pdf, "--page"]) is not null ||
        PickerLaunch.Parse(["--preview-key", pdf, "--file", "one", "--file", "two"]) is not null)
        throw new Exception("An explicit key must keep its library and cannot turn into a file.");
    var ticket = "evidence-" + token;
    var evidence = PickerLaunch.Parse(["--evidence", ticket]);
    if (evidence != new PickerLaunch(ticket, Kind: LaunchKind.Evidence) ||
        PickerLaunch.Parse(["--evidence", ticket, "--page", "3"]) is not null)
        throw new Exception("Only an evidence ticket by itself can open a saved row.");
    PickerLaunch?[] requests = [null, reader, document, cold, launch, preview, key, evidence, writer];
    foreach (bool accept in new[] { false, true })
    {
        string pipe = "ibis-invented-" + Guid.NewGuid().ToString("N");
        using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var received = new List<PickerLaunch?>();
        var listener = PickerLaunch.Listen(pipe, item => { received.Add(item); return accept; }, stop.Token);
        // Each real launch blocks its own entry thread. Pooling the callers here can
        // starve the listener while all workers wait for the same pipe on small runners.
        var replies = await Task.WhenAll(requests.Select(item => Task.Factory.StartNew(
            () => PickerLaunch.Forward(pipe, item), CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default)));
        stop.Cancel();
        await listener;
        if (replies.Any(reply => reply != accept) || received.Count != requests.Length ||
            requests.Any(request => !received.Contains(request)))
            throw new Exception("Simultaneous launches must each reach the dispatcher once and report its decision. " +
                $"Expected {accept}, received {received.Count}/{requests.Length}, mismatched replies {replies.Count(reply => reply != accept)}.");
    }
    return cold;
}

static void CheckHighContrastEvents()
{
    var subscribed = false;
    var stop = HighContrastEvents.Subscribe(() => subscribed = true, () => subscribed = false);
    if (!subscribed || stop is null)
        throw new Exception("Could not subscribe for high contrast changes.");
    stop();
    if (subscribed)
        throw new Exception("The high contrast subscription was not removed.");

    const int elementNotFound = unchecked((int)0x80070490);
    var unavailable = HighContrastEvents.Subscribe(
        () => throw new System.Runtime.InteropServices.COMException("Element not found.", elementNotFound),
        () => throw new Exception("Cannot unsubscribe when registration failed."));
    unavailable?.Invoke();

    const int unexpected = unchecked((int)0x80004005);
    try
    {
        HighContrastEvents.Subscribe(
            () => throw new System.Runtime.InteropServices.COMException("Unexpected failure.", unexpected),
            () => { });
        throw new Exception("The high contrast registration swallowed an unexpected error.");
    }
    catch (System.Runtime.InteropServices.COMException error) when (error.HResult == unexpected)
    {
    }
}

// Reader gestures, refusal and replacement are exercised in the engine's screen tests.
static async Task CheckReaderSave()
{
    var folder = Directory.CreateTempSubdirectory("ibis-reader-save-");
    string source = Path.Combine(folder.FullName, "source.pdf");
    string path = Path.Combine(folder.FullName, "copy.pdf");
    Task Save(bool replace) => ReaderShare.SaveCopy(source, path, () => (path, replace), CancellationToken.None);
    async Task Refuse(bool replace)
    {
        try { await Save(replace); }
        catch (Exception error) when (error is UnauthorizedAccessException or IOException) { return; }
        throw new Exception("Reader replaced a protected file.");
    }
    try
    {
        File.WriteAllText(source, "first");
        await Save(false);
        File.WriteAllText(source, "second");
        await ReaderShare.SaveCopy(source, path, () => null, CancellationToken.None);
        await Refuse(false);
        if (OperatingSystem.IsWindows())
        {
            File.SetAttributes(path, FileAttributes.ReadOnly);
            try { await Refuse(true); }
            finally { File.SetAttributes(path, FileAttributes.Normal); }
            using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.None))
                await Refuse(true);
        }
        if (File.ReadAllText(path) != "first" || folder.GetFiles().Length != 2)
            throw new Exception("Failed save damaged the old copy or left a temporary file.");
        var elsewhere = folder.CreateSubdirectory("elsewhere");
        string changed = Path.Combine(elsewhere.FullName, "renamed.pdf");
        int checks = 0;
        await ReaderShare.SaveCopy(source, path, () =>
        {
            checks++;
            return (changed, false);
        }, CancellationToken.None);
        if (checks != 2 || File.ReadAllText(path) != "first" || File.ReadAllText(changed) != "second" ||
            folder.GetFiles().Length != 2 || elsewhere.GetFiles().Length != 1)
            throw new Exception("Reader did not stage and check the new destination.");
        await Save(true);
        if (File.ReadAllText(path) != "second") throw new Exception("Reader copy was not replaced.");
        path = Path.Combine(folder.FullName, "gone", "copy.pdf");
        await Refuse(false);
    }
    finally { folder.Delete(true); }
}

static void CheckReplacementConsent()
{
    var folder = Directory.CreateTempSubdirectory("ibis-replace-");
    string path = Path.Combine(folder.FullName, "copy.pdf");
    string other = Path.Combine(folder.FullName, "other.pdf");
    try
    {
        var token = CancellationToken.None;
        void MustAskAgain(Action change, bool existing = true)
        {
            int dialogs = 0;
            var destination = SaveDestination.Choose((previous, overwrite) =>
            {
                if (++dialogs == 1)
                {
                    if (existing) overwrite(path);
                    return path;
                }
                if (previous != path) throw new Exception("Lost the chosen folder or name.");
                return null;
            });
            change();
            if (destination?.Confirm(token) is not null || dialogs != 2)
                throw new Exception("Consent followed the name to a changed file.");
        }
        if (SaveDestination.Choose((previous, _) => previous is null ? path : null)?.Confirm(token) != (path, false))
            throw new Exception("An absent file allowed replacement.");
        MustAskAgain(() => File.WriteAllText(path, "A"), existing: false);
        File.WriteAllText(other, "B");
        File.SetLastWriteTimeUtc(other, File.GetLastWriteTimeUtc(path));
        MustAskAgain(() => File.Move(other, path, overwrite: true));
        var written = File.GetLastWriteTimeUtc(path);
        MustAskAgain(() => { File.AppendAllText(path, "C"); File.SetLastWriteTimeUtc(path, written); });
        MustAskAgain(() => File.SetLastWriteTimeUtc(path, written.AddMinutes(1)));
        MustAskAgain(() => File.Delete(path));

        // Windows can ask more than once in one dialog, or return a new name after No.
        File.WriteAllText(other, "D");
        var renamed = SaveDestination.Choose((previous, overwrite) =>
        {
            if (previous is not null) return null;
            overwrite(other);
            return path;
        });
        if (renamed?.Confirm(token) != (path, false)) throw new Exception("Consent followed a declined name.");
        File.WriteAllText(path, "E");
        int attempts = 0;
        var retry = SaveDestination.Choose((previous, overwrite) =>
        {
            if (++attempts > 2) throw new Exception("Asked again about an unchanged file.");
            overwrite(path);
            if (previous is null) return path;
            overwrite(other);
            return other;
        });
        File.AppendAllText(path, "F");
        if (retry?.Confirm(token) != (other, true) || attempts != 2)
            throw new Exception("Lost the replacement approved in the reopened dialog.");

        var generation = 0;
        var source = generation;
        var switched = SaveDestination.Choose((previous, overwrite) =>
        {
            if (previous is not null) generation++;
            overwrite(path);
            return path;
        });
        File.AppendAllText(path, "G");
        if (switched?.Confirm(token, () => source == generation) is not null || generation != 1)
            throw new Exception("An export followed a library switch in the reopened dialog.");

        attempts = 0;
        var vanished = SaveDestination.Choose((previous, overwrite) =>
        {
            if (++attempts > 2) return null;
            if (previous is null) overwrite(path);
            return path;
        });
        File.Delete(path);
        if (vanished?.Confirm(token) != (path, false) || attempts != 2)
            throw new Exception("A new dialog inherited an earlier overwrite decision.");
    }
    finally { folder.Delete(true); }
}

static async Task CheckReaderShare()
{
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    static extern uint GetClipboardSequenceNumber();

    foreach (string choice in new[] { "copy", "save", "cancel", "retry" })
    {
        var events = new List<string>();
        int launches = 0;
        uint sequence = OperatingSystem.IsWindows() ? GetClipboardSequenceNumber() : 0;
        await ReaderShare.Review(failed =>
        {
            if (failed && OperatingSystem.IsWindows() && sequence != GetClipboardSequenceNumber())
                throw new Exception("A failed Share changed the clipboard before the fallback choice.");
            events.Add(failed ? choice : "share");
            return Task.FromResult(!failed || choice == "retry");
        }, () =>
        {
            events.Add("launch");
            return ++launches == 2;
        });
        string[] expected = choice == "retry" ? ["share", "launch", "retry", "launch"] : ["share", "launch", choice];
        if (!events.SequenceEqual(expected))
            throw new Exception($"Share failure did not wait for explicit {choice}.");
    }
}

static async Task CheckPickerMessages()
{
    using var fixture = JsonDocument.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "windows-picker.json")));
    var tasks = new List<PickerTaskNews>();
    var panels = new HashSet<Type>();
    ulong last = 0;
    foreach (var frame in fixture.RootElement.EnumerateArray())
    {
        switch (frame.Deserialize(EngineContractJson.Default.Event))
        {
            case EventScene { Scene: var scene } when scene.Opening == 7 && scene.Number > last:
                last = scene.Number;
                if (scene.Panel is { } panel) panels.Add(panel.GetType());
                break;
            case EventTask { Task: var task } when task.Opening == 7 && task.ClipboardGuard == 33:
                tasks.Add(task);
                break;
            default: throw new Exception("Lost a scene, task or initiating clipboard count.");
        }
    }
    static void AllCases<T>(IEnumerable<Type> read)
    {
        var variants = typeof(T).GetCustomAttributes(typeof(System.Text.Json.Serialization.JsonDerivedTypeAttribute), false)
            .Cast<System.Text.Json.Serialization.JsonDerivedTypeAttribute>().Select(a => a.DerivedType);
        if (!read.ToHashSet().SetEquals(variants)) throw new Exception($"Missing fixture for {typeof(T).Name}.");
    }
    AllCases<PickerPanel>(panels);
    AllCases<PickerTask>(tasks.Select(task => task.Task.GetType()));

    int calls = 0;
    bool fail = false;
    bool Called()
    {
        calls++;
        if (fail) throw new IOException();
        return true;
    }
    void Run() => Called();
    Task<bool> Try() => Task.FromResult(Called());
    var actions = new PickerOperations(
        Deliver: (value, guard) =>
        {
            Called();
            if (guard.Value != 33 || !value.GiveBack) throw new Exception("Lost clipboard protection.");
            return Task.FromResult(new PickerOutcomeDelivered(new DeliveryEffectPasteSent()));
        },
        Copy: (_, guard) => Task.FromResult(guard.Value == 33 && Called()),
        CopyFile: (uri, guard) => uri == "file:///invented.pdf" && guard.Value == 33 ? Try() : Task.FromResult(false),
        ShareFile: uri => uri == "file:///invented.pdf" ? Try() : Task.FromResult(false),
        Drag: drag => Called() && drag is { Provider: "test", Content.Text: "Vale" },
        Capture: (_, _) => { Run(); return Task.FromResult<PickerOutcome>(new PickerOutcomeText("Vale")); },
        QuickLook: preview => preview.Files is [{ Attachment.Length: 64 }] ? Try() : Task.FromResult(false),
        Share: works => works.Length == 1 && Called(),
        Open: _ => Try(), Reveal: _ => Called(), Read: read => read.Attachment?.Length == 64 && Called(),
        ChooseFile: _ => { Run(); return Task.FromResult<string?>(null); },
        SaveFile: _ => Task.FromResult<string?>(Called() ? "test.pdf" : null),
        Settings: _ => Called(), Permission: _ => Try(), Home: _ => Called(), Chosen: _ => Called(),
        ChooseLibrary: Try, CheckDocument: Try, Word: async _ => await Try() ? new PickerOutcomeDone() : new PickerOutcomeFailed(), PracticeComplete: practice => practice.Items is [{ SuppressAuthor: true }] && Called(),
        EnableLogin: Try, RestartUpdate: version => version == "1.2.3" ? Try() : Task.FromResult(false),
        CopyCrashReport: (written, guard) => written == 7 && guard.Value == 33 ? Try() : Task.FromResult(false),
        LocateLibrary: Called, UseOwnLibrary: Called,
        Reload: Try, ResetPosition: Run, Help: Try, Close: Run, Away: Try, Back: Run);

    foreach (var mode in new[] { "success", "failure", "retired" })
    {
        fail = mode == "failure";
        var consumer = new PickerTasks();
        foreach (var news in tasks)
        {
            calls = 0;
            var reply = await consumer.Answer(news, mode != "retired", actions);
            if (news.Task is PickerTaskRestart)
            {
                if (calls != 0 || reply?.Outcome is not PickerOutcomeFailed || reply.Id != news.Id ||
                    await consumer.Answer(news, true, actions) is not null)
                    throw new Exception("A Mac-only task was accepted or retried.");
                continue;
            }
            if (reply?.Id != news.Id || await consumer.Answer(news, true, actions) is not null ||
                calls != (mode == "retired" ? 0 : 1))
                throw new Exception($"Expected one answer to {news.Task.GetType().Name} in {mode}.");
            using var wire = JsonDocument.Parse(PickerEngine.Request(EngineMethods.PickerDone, 1, reply));
            var result = wire.RootElement.GetProperty("params").Deserialize(EngineMethods.PickerDone.Parameters);
            bool correct = (mode, news.Task, result?.Outcome) switch
            {
                ("failure", PickerTaskDeliver, PickerOutcomeDelivered { Effect: DeliveryEffectUnknown }) => true,
                ("retired", PickerTaskDeliver, PickerOutcomeDelivered { Effect: DeliveryEffectStopped }) => true,
                ("success", PickerTaskDeliver, PickerOutcomeDelivered { Effect: DeliveryEffectPasteSent }) => true,
                ("success", PickerTaskCapture, PickerOutcomeText { Text: "Vale" }) => true,
                ("success", PickerTaskChooseFile, PickerOutcomeChosen { Path: null }) => true,
                ("success", PickerTaskSaveFile, PickerOutcomeChosen { Path: "test.pdf" }) => true,
                (_, _, PickerOutcomeFailed) => mode != "success" && news.Task is not PickerTaskDeliver,
                ("success", _, PickerOutcomeDone) => news.Task is not
                    (PickerTaskDeliver or PickerTaskCapture or PickerTaskChooseFile or PickerTaskSaveFile),
                _ => false,
            };
            if (!correct || result?.Id != news.Id) throw new Exception($"Wrong {mode} outcome for {news.Task.GetType().Name}.");
        }
    }
    fail = false;
    calls = 0;
    if (await actions.Perform(new PickerTaskNews("clipboard", 7, new PickerTaskCapture(PickerCapture.ClipboardMatch))) is not PickerOutcomeFailed ||
        await actions.Perform(new PickerTaskNews("image", 7, new PickerTaskCapture(PickerCapture.Screenshot))) is not PickerOutcomeFailed || calls != 0)
        throw new Exception("An unguarded clipboard read reached the app.");
    var refused = actions with { Word = _ => Task.FromResult<PickerOutcome>(new PickerOutcomeFailed()), Reload = () => Task.FromResult(false) };
    foreach (var request in tasks.Where(t => t.Task is PickerTaskWord or PickerTaskReload))
        if (await refused.Perform(request) is not PickerOutcomeFailed)
            throw new Exception("A refused task must not be reported as done.");
    var drag = (PickerTaskDrag)tasks.Single(t => t.Task is PickerTaskDrag).Task;
    var source = new PickerDragSource(content => { Called(); return content == drag.Content; });
    if (source.Supply(drag) || source.Ready.IsCompleted || calls != 0 ||
        !source.Supply(drag with { Provider = source.Provider }) || !await source.Ready ||
        source.Supply(drag with { Provider = source.Provider }) || calls != 1)
        throw new Exception("A late or repeated drag replaced another provider's data.");
    calls = 0;
    var waiting = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
    var once = new PickerTasks();
    var copy = tasks.First(t => t.Task is PickerTaskCopy);
    var pending = once.Answer(copy, true, actions with { Copy = (_, _) => waiting.Task });
    if (pending.IsCompleted || await once.Answer(copy, true, actions) is not null || calls != 0)
        throw new Exception("A duplicate overtook a pending copy.");
    waiting.SetResult(false);
    if (await pending is not { Outcome: PickerOutcomeFailed })
        throw new Exception("A declined copy needs an answer.");
    foreach (var news in tasks.Where(t => t.Task is PickerTaskDeliver or PickerTaskCopy or PickerTaskCopyCrashReport))
        if (await actions.Perform(news with { ClipboardGuard = null }) is not
            (PickerOutcomeDelivered { Effect: DeliveryEffectStopped } or PickerOutcomeFailed) || calls != 0)
            throw new Exception("A missing clipboard count authorized a write.");
    if (PickerGuard.Capture(1, 0) is not null || PickerGuard.Capture(1, 33) is not { } start ||
        !start.Matches(1, 33) || start.Matches(1, 34) || start.Matches(2, 33))
        throw new Exception("A delayed citation borrowed another gesture's clipboard or target.");
}

static void CheckPickerReplies()
{
    static T Read<T>(string json) => JsonSerializer.Deserialize(json, (JsonTypeInfo<T>)EngineContractJson.Default.GetTypeInfo(typeof(T))!) ?? throw new JsonException();
    static void Reject<T>(string json)
    {
        try { Read<T>(json); }
        catch (JsonException) { return; }
        throw new Exception($"Accepted a malformed {typeof(T).Name}.");
    }

    const string backup = """
        {"offer":{"text":"Invented backup","saved_at":17,"identity":"source","changes":[],"copy_fingerprint":"copy"},"name":"Test"}
        """;
    if (Read<SettingsBackupFolder>(backup).Offer is not { Identity: "source", CopyFingerprint: "copy" })
        throw new Exception("Lost the backup identity.");
    Reject<SettingsBackupFolder>(backup.Replace("identity", "missing"));

    const string history = """
        {"operation":"set","key":"recent_citations","value":false}
        """;
    if (Read<SettingsChangeRequest>(history) is not SettingsChangeRequestSet
        { Key: SettingsPreference.RecentCitations, Value: PreferenceValueBoolean { Value: false } })
        throw new Exception("Lost the individual citation history choice.");
    Reject<SettingsChangeRequest>(history.Replace("recent_citations", "future"));
    Reject<SettingsChangeRequest>(history.Replace("value", "missing"));

    // Settings reads each saved value by its key.
    var saved = EngineContractJson.Default.SettingsPreferences.Properties.Select(property => property.Name).ToHashSet();
    foreach (var key in Enum.GetValues<SettingsPreference>())
        if (!saved.Contains(SettingsPreferenceConverter.Wire(key)))
            throw new Exception($"No saved value for the {key} setting.");
}

static void CheckDesktopQuotes()
{
    const string frame = """
        {"kind":"quote-offer","label":"Show quote","offer":"invented"}
        """;
    if (JsonSerializer.Deserialize(frame, EngineContractJson.Default.Event) is not EventQuoteOffer offered)
        throw new Exception("Expected a desktop quote offer.");
    var quotes = new DesktopQuotes();
    quotes.Update(offered);
    var first = quotes.Current ?? throw new Exception("The quote action is missing.");
    quotes.Update(offered with { Offer = null });
    if (quotes.Current is not null || quotes.Take(first) is not null)
        throw new Exception("A withdrawn quote was still available.");
    quotes.Update(offered);
    var shown = quotes.Current ?? throw new Exception("The new quote is missing.");
    if (shown.Label != "Show quote" || quotes.Take(first) is not null ||
        quotes.Take(shown) is not { } claim || quotes.Current is not null || quotes.Take(shown) is not null)
        throw new Exception("Only the current quote can be claimed, once.");
    var request = claim.TakeRequest() ?? throw new Exception("The quote was lost before Reader opened.");
    using var json = JsonDocument.Parse(PickerEngine.Request(EngineMethods.PreviewOpen, 1, request));
    var parameters = json.RootElement.GetProperty("params");
    var target = parameters.GetProperty("target");
    if (parameters.EnumerateObject().Count() != 1 || target.EnumerateObject().Count() != 2 ||
        target.GetProperty("kind").GetString() != "quote" || target.GetProperty("offer").GetString() != "invented" ||
        claim.TakeRequest() is not null)
        throw new Exception("Reader must send only the quote target and cannot replay it.");
}

static void CheckTaggedReplies()
{
    // Exercise the generated reader directly, including an array of findings with its own tag.
    static string Report(string outcome, string fix) => $$$"""
        {"job":{
          "cancellable":false,"id":1,"running":false,"status":"Done","result":{
          "report":{"files":[],"message":"Check","findings":[
            {"kind":"citation","text":"Rename","action":{
              "label":"Use new","label_id":"repair-key-fix-rename","help":"Use new",
              "line":{"before":"old","after":"new"},
              "target":{"clears_report":true,"offer":{"revision":7,"number":2},"command":"{{{fix}}}"}
            }}
          ]},"outcome":"{{{outcome}}}"}},"kind":"job"}
        """;
    var change = JsonSerializer.Deserialize(Report("report", "run"), EngineContractJson.Default.Event);
    if (change is not EventJob { Job.Result: HomeResultReport {
        Report.Findings: [{ Action: { Line.After: "new", Target: HomeTargetRun { Offer: { Revision: 7, Number: 2 } } } }] } })
        throw new Exception("Expected a nested fix with both tags last.");

    // A form keeps its fields, and its answer names only the offer and what was typed.
    var asked = JsonSerializer.Deserialize("""
        {"offer":{"revision":7,"number":2},"submit":"Find","help":"Help","fields":[
          {"id":"since","label":"Since","value":"2026-01-31","control":"date","visible":true,"problem":null}]}
        """, EngineContractJson.Default.HomeForm);
    if (asked is not { Offer: { Revision: 7, Number: 2 }, Fields: [{ Id: "since", Control: RecordControl.Date } since] })
        throw new Exception("Expected a report's form.");
    HomeWork typed = new HomeWorkAnswered(asked.Offer, [new RecordValue(since.Id, since.Value)]);
    var written = JsonSerializer.SerializeToElement(typed, EngineContractJson.Default.HomeWork);
    if (written.GetProperty("action").GetString() != "answered" || written.EnumerateObject().Count() != 3
        || written.GetProperty("values")[0].GetProperty("value").GetString() != "2026-01-31")
        throw new Exception("Expected the form's answer.");

    const string applied = """
        "changes":{"presentation":"inline","file":"a.bib","summary":"","apply":"","destructive":false,"entries":[],"diff":"","confirm":"c"},
        "undo":{"path":"a.bib","token":"t","action":"undo"}
        """;
    foreach (string json in new[] { $$"""{"outcome":"applied",{{applied}}}""", $$"""{{{applied}},"outcome":"applied"}""" })
        if (JsonSerializer.Deserialize(json, EngineMethods.BibRun.Reply)
            is not HomeChangeResultApplied { Undo: HomeChangeUndo { Path: "a.bib" } })
            throw new Exception("The position of the result tag changed the reply.");

    foreach (string invalid in new[] { Report("unknown", "run"), Report("report", "unknown") })
    {
        try { JsonSerializer.Deserialize(invalid, EngineContractJson.Default.Event); }
        catch (JsonException) { continue; }
        throw new Exception("Accepted an unknown reply variant.");
    }
}

static void CheckPreviewReplies()
{
    var queue = new PreviewOpenQueue<string>();
    queue.Enqueue("first", true, null);
    int first = queue.Revision;
    var prompt = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
    if (queue.Take() != "first")
        throw new Exception("The first handoff must start before the second arrives.");
    queue.Enqueue("second", true, () => prompt.TrySetResult(null));
    if (!prompt.Task.IsCompletedSuccessfully || prompt.Task.Result is not null || first == queue.Revision ||
        queue.Take() != "second" || queue.Take() is not null)
        throw new Exception("A new handoff must cancel the active prompt immediately and run once.");

    var zoom = new PreviewScale();
    if (!zoom.FitsWidth)
        throw new Exception("A page must fit its window from the start.");
    if (zoom.FitWidth(432, 800) != 0.5f || zoom.FitWidth(1500, 425) != 2f || zoom.FitWidth(100, 800) != 0.25f)
        throw new Exception("Fit Width must leave a margin and stop at the largest page.");
    zoom.FitWidth(832, 800);
    zoom.ObserveZoom(0.4f, settled: false);
    zoom.ObserveZoom(1, settled: true);
    if (!zoom.FitsWidth || zoom.Arriving)
        throw new Exception("A size on the way to the fitted one is nobody's zoom.");
    zoom.ObserveZoom(1, settled: true);
    if (!zoom.FitsWidth)
        throw new Exception("Scrolling at the fitted zoom must keep Fit Width active.");
    zoom.ObserveZoom(2, settled: false);
    if (zoom.FitsWidth)
        throw new Exception("A pinch must stop Fit Width.");
    zoom.FitWidth(600, 800);
    zoom.ManualZoom();
    if (zoom.FitsWidth)
        throw new Exception("A zoom button must stop Fit Width.");

    // A PDF inch spans 96 logical pixels at any raster resolution.
    foreach (uint scale in new uint[] { 1000, 2000 })
        if (Math.Abs(72 * scale / 1000 * PreviewScale.DipPerPixel(scale) - 96) > 0.001)
            throw new Exception("PDF tiles do not cover the same page as the search highlights.");

    using var opened = JsonDocument.Parse("""
        {"jsonrpc":"2.0","id":7,"result":{"job":42,"kind":"started"}}
        """);
    var reply = PickerEngine.ReplyResult(opened.RootElement, 7).Deserialize(EngineMethods.PreviewOpen.Reply);
    if (reply is not PreviewWireReplyStarted { Job: 42 })
        throw new Exception("Expected the preview job from an unordered reply.");

    const string proposal = """
        {"value":{"doc":4,"turn":2,"title":"Link","search_label":"Search","query":"tide","count_label":"1 result",
          "rows":[{"title":"Invented Tides","byline":"B. Reed","source":"Atlas","reason":"Matching title"}],
          "chosen":0,"create_enabled":true,"create_selected":false,"create_label":"Create",
          "confirm_label":"Link","confirm_enabled":true,"cancel_label":"Cancel"},"kind":"link"}
        """;
    if (JsonSerializer.Deserialize(proposal, EngineMethods.PreviewAct.Reply) is not PreviewWireReplyLink
        { Value: { Doc: 4, Turn: 2, Chosen: 0, Rows: [{ Title: "Invented Tides" }], ConfirmEnabled: true } } shown)
        throw new Exception("Expected a selected Reader proposal.");
    const string linked = """
        {"kind":"linked","doc":4,"reference":{"key":"tides","library":"atlas"},
         "title":"Invented Tides","authors":"B. Reed","year":"2026","resume":true}
        """;
    if (JsonSerializer.Deserialize(linked, EngineMethods.PreviewLink.Reply) is not PreviewWireReplyLinked
        { Doc: 4, Reference.Key: "tides", Authors: "B. Reed", Year: "2026", Resume: true } binding)
        throw new Exception("Expected the linked reference on the same Reader document.");

    var rows = shown.Value;
    if (rows.Confirmation("tide", 2, running: true, composing: false) is not null ||
        rows.Confirmation("tide", 2, running: false, composing: true) is not null ||
        rows.Confirmation("tides", 2, false, false) is not null ||
        rows.Confirmation("tide", 3, false, false) is not null ||
        rows.Confirmation("tide", 2, false, false) is not { Doc: 4, Turn: 2, Command: PreviewWireLinkCommandConfirm })
        throw new Exception("Only idle, displayed results may be confirmed.");

    var rendering = new WinPreviewDoc(new object(), 4, "pdf", "loose", "tides.pdf", null, null, 1, null,
        null, null, new(new(1, 0), "revision"), "Link");
    var updated = rendering.Linked(binding);
    var reader = new PickerReaderPage("pdf", binding.Reference, 1, "revision", "41");
    var screen = new PreviewWireScreen(false, [], true, 1, "41", false, false, "", 1,
        new(1, 0), false, false, 0, false, PreviewWireAction.Cite, Reader: reader);
    PreviewWireReply drawing = new PreviewWireReplyScreen(screen);
    var encoded = JsonSerializer.Serialize(drawing);
    if (JsonSerializer.Deserialize<PreviewWireReply>(encoded) is not PreviewWireReplyScreen current ||
        current.Value.Reader != reader || current.Value.Place.Page != reader.Page)
        throw new Exception("A reader page lost its binding in transit.");
    if (updated.Identity != rendering.Identity || updated.HandleKey != rendering.HandleKey ||
        updated.LinkLabel is not null || updated.Title != "Invented Tides" || !rendering.SameHandle(updated) ||
        rendering.SameHandle(updated with { Doc = 5 }) || rendering.SameHandle(updated with { Connection = new object() }))
        throw new Exception("An in-flight tile belongs to the open handle across reference changes.");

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
            PickerEngine.Read(JsonDocument.Parse(malformed).RootElement, EngineMethods.PreviewTile.Reply);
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
        using var denied = JsonDocument.Parse("""
            {"jsonrpc":"2.0","id":7,"error":{"code":-32602,"data":{"code":"bad-input","text":"Refused"}}}
            """);
        PickerEngine.ReplyResult(denied.RootElement, 7).Deserialize(EngineMethods.PreviewClose.Reply);
        throw new Exception("A preview RPC refusal was accepted as an empty success.");
    }
    catch (PickerRequestException refusal) when (refusal.Code == -32602) { }
}

// Ibis quits only when no save is on its way: also the first request of a
// window, while the background process has not answered anything yet.
static async Task CheckQuitWaits(string binary, Process daemon, string file, CancellationToken token)
{
    [DllImport("ntdll.dll")] static extern int NtSuspendProcess(nint process);
    [DllImport("ntdll.dll")] static extern int NtResumeProcess(nint process);

    using var window = new PickerEngine(binary);
    var read = window.SettingsReadAsync(new SettingsReadRequestRead(), token);
    if (PickerEngine.Saving) throw new Exception("Quit waits for a read.");
    await read;
    var draft = new RecordDraft((await window.HomeRecordAsync(new(window.InterfaceLanguage), token)).ItemType, [], [new RecordValue("title", "Invented Quay")]);
    var library = await window.HomeOverviewAsync(new(window.InterfaceLanguage), token);
    bool held = OperatingSystem.IsWindows();
    if (held) _ = NtSuspendProcess(daemon.Handle);
    Task<HomeJobState> save;
    try
    {
        save = window.RunHomeAsync(new HomeWorkLibraryChange(new HomeLibraryChangeSave(draft, library.Destination)), library.Basis, token);
        await Task.Delay(500, token);
        if (held && (save.IsCompleted || !PickerEngine.Saving)) throw new Exception("Ibis would quit during a save.");
    }
    finally { if (held) _ = NtResumeProcess(daemon.Handle); }
    var done = await save;
    if (done.Result is not HomeResultLibraryChanged || !File.ReadAllText(file).Contains("Invented Quay"))
        throw new Exception($"The held reference was not saved: {done.Result}");
    if (PickerEngine.Saving) throw new Exception("Quit still waits after the save.");

    // A request that fails counts as not saved, so Ibis stays open.
    int failed = PickerEngine.FailedSaves;
    using var gone = new PickerEngine(binary);
    gone.Dispose();
    try { await gone.SettingsChangeAsync(new SettingsChangeRequestChooseFile(file), token); }
    catch (Exception error) when (error is IOException or ObjectDisposedException) { }
    if (PickerEngine.FailedSaves != failed + 1 || PickerEngine.Saving) throw new Exception("A failed save was forgotten.");
}

static async Task CheckEarlyPreviewChange(PickerEngine engine, CancellationToken token)
{
    static Event Cancelled(ulong job) => JsonSerializer.Deserialize($$"""
        {"job":{{job}},"reply":{"kind":"cancelled"},"kind":"preview"}
        """, EngineContractJson.Default.Event) ?? throw new Exception("Missing preview change.");

    var current = engine.PreviewCompletion(42);
    engine.PublishChange(Cancelled(41));
    if (current.IsCompleted)
        throw new Exception("An obsolete preview completion satisfied a newer job.");
    engine.PublishChange(Cancelled(42));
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

    // Never change what Windows keeps for the installed app.
    internal static class NativeLanguage
    {
        internal static bool MayTouchOwn => false;
    }
}
