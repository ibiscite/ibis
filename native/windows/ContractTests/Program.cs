using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using IbisPicker;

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
CheckInactiveCopy();
await CheckDeliveryPresses();
await CheckPickerReplies();
CheckHighContrastEvents();
await CheckReaderSelection();
await CheckReaderSave();
if (OperatingSystem.IsWindows()) CheckReplacementConsent();
await CheckReaderShare();
if (args is ["--reader-share"])
    return;
CheckPreviewReplies();
string target = Environment.GetEnvironmentVariable("CARGO_TARGET_DIR") ?? "target";
string binary = Path.GetFullPath(args.FirstOrDefault() ?? Path.Combine(target, "debug", "ibis.exe"));
var home = Directory.CreateTempSubdirectory("ibis-delivery-");
Environment.SetEnvironmentVariable("IBIS_TEST_PROFILE", "1");
foreach (string variable in new[] { "IBIS_CONFIG_DIR", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP" })
    Environment.SetEnvironmentVariable(variable, home.FullName);
try
{
    File.Create(Path.Combine(home.FullName, ".ibis-test-profile")).Dispose();
    string file = Path.Combine(home.FullName, "invented.bib");
    File.WriteAllText(file, "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026},url={https://example.net/invented}}");
    using var engine = new PickerEngine(binary, useDaemon: false);
    using var deadline = new CancellationTokenSource(TimeSpan.FromMinutes(1));
    var token = deadline.Token;
    if (await engine.SystemActionAsync(new SystemActionPickerLink(cold.Target), token)
        is not SystemActionResultText { Text: "Invented Book" })
        throw new Exception("The URL did not seed the picker.");
    using (var daemon = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(binary, "daemon")
           { UseShellExecute = false, CreateNoWindow = true })!)
    {
        try
        {
            using var picker = new PickerEngine(binary, useDaemon: true);
            using var watcher = new PickerEngine(binary, useDaemon: true);
            await picker.EnsureSubscribedAsync(token);
            await watcher.EnsureSubscribedAsync(token);
            using var cancel = CancellationTokenSource.CreateLinkedTokenSource(token);
            var wait = watcher.SettingsReadAsync(new SettingsReadRequestDiscover(), cancel.Token);
            var settings = picker.SettingsReadAsync(new SettingsReadRequestRead(), token);
            cancel.Cancel();
            try { await wait; throw new Exception("A read survived cancellation."); }
            catch (OperationCanceledException) { }
            await settings;
            if (!picker.Running || watcher.Running) throw new Exception("Cancellation crossed channels.");
            picker.Quotes.Update(new(Label: "Show quote", Offer: "invented"));
            picker.Dispose();
            if (picker.Quotes.Current is not null) throw new Exception("A quote survived a disconnected channel.");
        }
        finally
        {
            if (!daemon.HasExited) daemon.Kill();
            await daemon.WaitForExitAsync();
        }
    }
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
    async Task<HomeReport> Check(HomeWork work) => (await engine.RunHomeAsync(work, token)).Result is HomeResultReport found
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
    using var provider = new PickerEngine(binary, useDaemon: false);
    var hits = (SystemActionResultDesktopResults)await provider.SystemActionAsync(new SystemActionDesktopSearch("lantern"), token);
    var resolved = (SystemActionResultText)await engine.SystemActionAsync(new SystemActionSpotlightOpen(hits.Rows.Single().Id), token);
    var opened = await engine.OpenAsync(file, token, app: "winword.exe", presentation: new PickerPresentation(PasteReady: true));
    if (opened.Libraries.Any(library => library.Condition == PickerLibraryCondition.Loading))
        await (engine.LibraryChange ?? throw new Exception("Expected a library change.")).WaitAsync(TimeSpan.FromSeconds(20));
    var offer = await engine.PickerActAsync(new PickerIntentSuggest(PickerSuggestionKind.Clipboard, "lantern"), token);
    if (offer.Suggestion?.Kind != PickerSuggestionKind.Clipboard ||
        (await engine.PickerActAsync(new PickerIntentDismissSuggestion(), token)).Suggestion is not null)
        throw new Exception("Clipboard suggestion did not round-trip.");
    await engine.PickerActAsync(new PickerIntentUseFormat("apa"), token);
    var sample = new TaskCompletionSource<PickerState>(TaskCreationOptions.RunContinuationsAsynchronously);
    void SampleReady(Event change)
    {
        if (change is EventPicker { State: var state } && state.Query == "lantern zzqxv" &&
            state.Screen.Sections.FirstOrDefault()?.Word == "lantern")
            sample.TrySetResult(state);
    }
    engine.Changed += SampleReady;
    var typedMiss = await engine.PickerActAsync(new PickerIntentType("lantern zzqxv"), token);
    if (typedMiss.Screen.Sections.Any(section => section.Word is not null))
        throw new Exception("Typing must return before the word sample.");
    var near = await sample.Task.WaitAsync(token);
    engine.Changed -= SampleReady;
    var paper = near.References.Single();
    if (near.Screen.Sections.First().Word != "lantern" || near.Screen.LookupLine is null ||
        near.Highlight != near.Rows.Single(row => row.Command == PickerActionId.LookupOnline).Id ||
        near.Rows.Last().Command != PickerActionId.LeavePlaceholder || near.Screen.PeekTarget is not null ||
        !paper.Marked(paper.Title).SequenceEqual([("Invented ", false), ("Lantern", true)]))
        throw new Exception("The word heading, marked title and online selection must agree.");
    var chinese = paper with { Title = "𠀀研究中国历史", Marks = [new PickerMark("𠀀研究中国历史", [new PickerRange(5, 3)])] };
    if (!chinese.Marked(chinese.Title).SequenceEqual([("𠀀研究", false), ("中国", true), ("历史", false)]))
        throw new Exception("Draw only the marked range after a supplementary character.");
    var found = await engine.PickerActAsync(new PickerIntentType(resolved.Text), token);
    if (found.References.Single().Title != "Invented Lantern")
        throw new Exception("The desktop result did not open its reference.");
    var page = await engine.HomeBrowseAsync(new(engine.InterfaceLanguage, new HomeLibraryQuery(0, "lantern"), true), token);
    if (page.Rows is not [var row] || page.Selection.Single() != row.Item)
        throw new Exception("The linked reference was not selected in the Library.");
    var selected = await engine.HomeBrowseAsync(new(engine.InterfaceLanguage, page.Query with { Selected = row.Item }), token);
    if (selected.Selected?.Item != row.Item) throw new Exception("The opened reference changed.");
    var rowMenu = found.Screen.RowMenus.Single(menu => menu.Items.Contains(found.Screen.RowMenuTarget!));
    if (!rowMenu.Actions.Any(action => action.Id == PickerActionId.Toggle) || !rowMenu.Groups.Any(group =>
            group.Label is not null && group.Commands.Any(command => command.Id == PickerRowAction.CopyKey)))
        throw new Exception("The reference menu lost its citation action or Copy submenu.");
    var toggle = found.Screen.Actions.Single(action => action.Id == PickerActionId.Toggle);
    if (toggle.Intent is not PickerIntentToggle edit || edit.Item != found.Highlight)
        throw new Exception("The toggle request lost the displayed reference.");
    await engine.PickerActAsync(new PickerIntentOpenPalette(), token);
    var palette = await engine.PickerActAsync(new PickerIntentType("open reference"), token);
    var command = palette.Rows.Single(row => row.Command == PickerActionId.OpenReference);
    var link = await engine.PickerActAsync(new PickerIntentEnter(RunAction: true, Clicked: command.Id), token);
    if (link.Effect is not PickerEffectOpen { Uri: "https://example.net/invented" } || link.Palette is not null)
        throw new Exception("Open Reference did not return the highlighted work's link.");
    var before = await engine.PickerActAsync(new PickerIntentPreview(), token);
    var presses = new DeliveryPresses();
    var attempt = presses.Begin(0, null);
    var press = (await engine.PickerActAsync(new PickerIntentEnter(RunAction: true, Press: attempt.Id, Shown: before.Revision), token)).Deliver;
    if (press is not { Intent: DeliveryIntentReturn } || presses.Answer(press.Press) != attempt)
        throw new Exception("Return on the reference on screen did not deliver.");
    var events = new List<string>();
    string? operation = null;
    var reserved = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
    var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
    var delayed = engine.DeliverAsync(press, null, _ => presses.Current(attempt),
        (_, _) => Task.FromResult<uint?>(PickerEngine.WordHeld),
        _ => throw new Exception("Unexpected paste"), _ => throw new Exception("Unexpected copy"), token, async (_, cancellation) =>
        {
            reserved.SetResult();
            await release.Task.WaitAsync(cancellation);
            if (presses.Current(attempt)) throw new Exception("Word received a retired citation.");
            return null;
        });
    if (await Task.WhenAny(delayed, reserved.Task).WaitAsync(token) == delayed)
        throw new Exception($"No Word reservation. Received {(await delayed)?.Effect}");
    presses.Cancel(); // The summon arrives while Word is finding its document.
    release.SetResult();
    if ((await delayed)?.Effect is not DeliveryEffectStopped)
        throw new Exception("A cancelled Word reservation was reported as a failed write.");
    before = await engine.PickerActAsync(new PickerIntentPreview(), token);
    attempt = presses.Begin(1, null);
    press = (await engine.PickerActAsync(new PickerIntentEnter(RunAction: true, Press: attempt.Id, Shown: before.Revision), token)).Deliver;
    if (press is null || presses.Answer(press.Press) != attempt)
        throw new Exception("The next Return lost its own identity.");
    var result = await engine.DeliverAsync(press, null, _ => presses.Current(attempt), (grant, _) =>
    {
        if (grant.Word is null) throw new Exception("Expected a Word grant.");
        events.Add("grant");
        return Task.FromResult<uint?>(PickerEngine.WordHeld);
    }, _ => throw new Exception("Unexpected paste"), _ => throw new Exception("Unexpected copy"), token, async (_, cancellation) =>
    {
        // This turn would be read as the acknowledgement if Held had not gone first.
        await engine.SettingsReadAsync(new SettingsReadRequestRead(), cancellation);
        string path = Directory.GetFiles(home.FullName, "deliveries.json", SearchOption.AllDirectories).Single();
        using var pending = JsonDocument.Parse(File.ReadAllText(path));
        var outcome = pending.RootElement.GetProperty("entries").EnumerateArray()
            .Select(entry => entry.GetProperty("outcome")).Single(entry => entry.GetProperty("status").GetString() == "unknown");
        operation = outcome.GetProperty("operation").GetString();
        if (outcome.GetProperty("status").GetString() != "unknown")
            throw new Exception("Word was reported written before insertion");
        events.Add("insert");
        presses.Cancel(); // Word already has the citation.
        return new WordInsertionWritten(0);
    });
    if (result?.Effect is not DeliveryEffectWordInserted) throw new Exception("Missing receipt");
    events.Add("receipt");
    using var reader = new PickerEngine(binary, useDaemon: false);
    var recovered = await reader.WriteLookupAsync(new WriteLookup(operation!), token);
    if (recovered.Outcome.Status != WriteStatus.Committed || recovered.Receipt?.Effect is not DeliveryEffectWordInserted
        || !events.SequenceEqual(new[] { "grant", "insert", "receipt" }))
        throw new Exception("Delivery did not finish exactly once");

    var retry = await engine.PickerActAsync(new PickerIntentType("lantern"), token);
    foreach (int replaceAt in new[] { 1, 2 })
    {
        var copy = (await engine.PickerActAsync(new PickerIntentEnter(RunAction: false, Copy: true,
            Shown: retry.Revision), token)).Deliver ?? throw new Exception("Missing copy after clipboard replacement.");
        int checks = 0;
        var failed = await engine.DeliverAsync(copy, null, _ => true, (_, _) => Task.FromResult<uint?>(5),
            _ => throw new Exception("Copy pasted"), receipt => receipt == 5 && ++checks != replaceAt, token);
        if (checks != replaceAt || failed is not { Effect: DeliveryEffectWriteFailed, KeepDraft: true } ||
            failed.Text != "The clipboard changed. Copy the citation again.")
            throw new Exception("A newer clipboard was reported as a successful copy.");
        retry = await engine.PickerActAsync(new PickerIntentPreview(), token);
        if (retry.Screen.Preview is not { } preview || preview.Ticket == copy.Ticket)
            throw new Exception("The picker lost the citation or reused the spent ticket.");
    }

    var account = await engine.SettingsDetailAsync(new SettingsDetailRequest(new SettingsDetailTargetZoteroWeb()), token);
    if (!account.Groups.SelectMany(group => group.Rows).SelectMany(row => row.Controls)
            .OfType<SettingsDetailControlText>().Any(text => text.Typed == SettingsTextKind.Secret))
        throw new Exception("Missing secure account control.");

    var model = await engine.HomeModelAsync(new(engine.InterfaceLanguage), token);
    string manuscript = Path.Combine(home.FullName, "draft.md");
    File.WriteAllText(manuscript, "[@lantern]");
    var packWork = new HomeWorkPrepareShare(new HomeShareChoice(Way: HomeShareAs.Pack), new HomePackSourceDocument(manuscript));
    var reviewPack = await engine.RunHomeAsync(packWork, token, file);
    if (reviewPack.Result is not HomeResultShare { Share.Handoff: { Files: [var file0] } pack } || !File.Exists(file0.Path))
        throw new Exception($"Missing staged pack: {reviewPack.Status}");
    if (pack.Sends.Any(offer => offer.Confirmation != null || offer.Review.Length == 0))
        throw new Exception("A pack could be sent without an account.");
    var checkedJob = await engine.RunHomeAsync(new HomeWorkOpenDocument(manuscript), token, file);
    if (checkedJob.Result is not HomeResultReport { Report.Tools: { Items: [var cited], Finish: null } tools }
        || !tools.Exports.Select(option => option.Format).SequenceEqual(model.Exports.Select(option => option.Format))
        || checkedJob.OpenedDocument?.Actions is not [{ Target: HomeTargetCheckDocument }, { Target: HomeTargetOpenDocument },
                                                  { Target: HomeTargetReveal }, { Target: HomeTargetWithFile }])
        throw new Exception("Missing document controls.");
    if ((await engine.RunHomeAsync(new HomeWorkOpenReference(cited), token, file)).Result
        is not HomeResultOpen { Uri: "https://example.net/invented" })
        throw new Exception("Wrong document reference.");
    var choice = tools.Exports.Single(option => option.Format == HomeExportFormat.ReadingListMarkdown);
    string output = Path.Combine(home.FullName, $"{choice.File.Basename}.{choice.File.Extension}");
    if ((await engine.RunHomeAsync(new HomeWorkExportDocument(output, choice.Format, manuscript, Replace: false, Style: "apa"), token, file)).Result
        is not HomeResultReport { Report.Saved: var saved } || saved != output || !File.Exists(output))
        throw new Exception("Missing reading list.");

    var revisionPath = Path.Combine(home.FullName, "revision.txt");
    var letterPath = Path.Combine(home.FullName, "response.md");
    const string revisedPaper = "Results\n\nWe counted six lanterns.\nThe river froze.\nThe river froze.";
    const string responseText = "Line 1:\n“We counted four lanterns.”\n“The river froze.” (Line 4)";
    File.WriteAllText(revisionPath, revisedPaper);
    File.WriteAllText(letterPath, responseText);
    var openedRevision = await engine.RunHomeAsync(new HomeWorkOpenDocument(revisionPath), token, file);
    var chooseFile = openedRevision.OpenedDocument?.Actions.Select(row => row.Target).OfType<HomeTargetWithFile>().Single()
        ?? throw new Exception("Missing file comparison.");
    var comparison = await engine.RunHomeAsync(new HomeWorkAnswered(chooseFile.Offer, [new RecordValue("file", letterPath)]), token, file);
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
    var job = await engine.RunHomeAsync(new HomeWorkOpenDocument(document), timeout.Token, library);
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
    async Task<HomeResult?> LibraryJob(HomeLibraryChange change) =>
        (await engine.RunHomeAsync(new HomeWorkLibraryChange(change), token, mergeList)).Result;
    async Task<HomeResult?> CardJob(ulong revision, CardAct act) =>
        (await engine.RunHomeAsync(new HomeWorkCard(act, revision, []), token, mergeList)).Result;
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
            token, library)).Result is not null
        || File.ReadAllText(incomingText) != "[@fena]"
        || await LibraryJob(new HomeLibraryChangeUndo(mergeUndo.Change)) is not HomeResultLibraryChanged
        || File.ReadAllText(incomingText) != "[@fen]" || File.ReadAllText(mergeList) != originalList)
        throw new Exception("The Library receipt must undo the chosen changes.");
    await CheckSameDocument(engine, home.FullName, token);
    engine.Dispose();
    if (File.ReadAllBytes(file0.Path).Length == 0)
        throw new Exception("The delayed recipient lost its staged pack.");
}
finally
{
    // PickerEngine.Dispose requests process termination. Windows can still hold
    // the test profile's files until the private engine has actually exited.
    // A background Ibis the picker started itself, before the one above listened,
    // works in there too and ends after its 60 idle seconds.
    for (int attempt = 0; ; attempt++)
    {
        try { home.Delete(recursive: true); break; }
        catch (IOException) when (attempt < 1400) { await Task.Delay(50); }
    }
}

// The engine owns the list and the locators. A synthetic Word receipt exercises
// the real picker protocol without Word, a document or a clipboard write.
static async Task CheckSameDocument(PickerEngine engine, string root, CancellationToken token)
{
    string file = Path.Combine(root, "coast.bib");
    File.WriteAllText(file, "@book{tide,title={Tide Tables},author={Moss, Cy},year={2020}}\n" +
        "@book{atlas,title={Island Atlas},author={Vale, Ann},year={2022}}\n");
    var north = new PickerHistoryDocument(new string('a', 64), "Draft.docx");
    var south = north with { Identity = new string('b', 64) };
    async Task<PickerState> Open(PickerHistoryDocument? document)
    {
        var result = await engine.OpenAsync(file, token, app: "winword.exe", summoned: true,
            presentation: new PickerPresentation(PasteReady: true), historyDocument: document);
        if (result.Libraries.Any(library => library.Condition == PickerLibraryCondition.Loading))
            await (engine.LibraryChange ?? throw new Exception("Missing library change.")).WaitAsync(token);
        return await engine.PickerActAsync(new PickerIntentPreview(), token);
    }
    async Task Insert(PickerState state)
    {
        var entered = await engine.PickerActAsync(new PickerIntentEnter(RunAction: true, Shown: state.Revision), token);
        var delivery = entered.Deliver ?? throw new Exception("Missing Return on a whole citation.");
        var receipt = await engine.DeliverAsync(delivery, null, _ => true,
            (_, _) => Task.FromResult<uint?>(PickerEngine.WordHeld),
            _ => throw new Exception("Unexpected paste"), _ => throw new Exception("Unexpected copy"), token,
            (grant, _) =>
            {
                if (grant.Word?.References is not { Length: 2 } entries ||
                    !entries.Any(entry => entry.Locator is { Term: LocatorTerm.Page, Value: "71" }))
                    throw new Exception("Word lost a reference or its page.");
                return Task.FromResult<WordInsertion?>(new WordInsertionWritten(0));
            });
        if (receipt?.Effect is not DeliveryEffectWordInserted)
            throw new Exception("No receipt for the whole citation.");
    }

    await Open(north);
    await engine.PickerActAsync(new PickerIntentUseFormat("apa"), token);
    await engine.PickerActAsync(new PickerIntentType("moss 71"), token);
    await engine.PickerActAsync(new PickerIntentAdd(), token);
    await engine.PickerActAsync(new PickerIntentType("vale"), token);
    await engine.PickerActAsync(new PickerIntentAdd(), token);
    await Insert(await engine.PickerActAsync(new PickerIntentPreview(), token));
    foreach (var other in new PickerHistoryDocument?[] { south, null })
        if ((await Open(other)).Rows.Any(row => row.Citation is not null))
            throw new Exception("The last citation escaped its document.");
    var again = await Open(north);
    if (again.Rows is not [{ Citation: not null } row] || again.Highlight != row.Id || !row.Title.Contains("71"))
        throw new Exception("The matching document did not offer its whole citation first.");
    await Insert(again);
    await Open(north);
    if ((await engine.PickerActAsync(new PickerIntentType("vale"), token)).Rows.Any(item => item.Citation is not null))
        throw new Exception("Search kept a document citation in the results.");
    await engine.SettingsChangeAsync(new SettingsChangeRequestClearHistory(), token);
    if ((await Open(north)).Rows.Any(item => item.Citation is not null))
        throw new Exception("Clearing history kept a document citation.");
}

static async Task CheckDeliveryPresses()
{
    var presses = new DeliveryPresses();
    long input = 4;
    var first = presses.Begin(input, null);
    presses.Cancel();
    var second = presses.Begin(input, null);
    if (presses.Answer(first.Id) is not null || presses.Answer(second.Id) != second)
        throw new Exception("An Escape followed by Copy revived the cancelled Return.");

    input++;
    presses.Deactivated(ownWindow: true, handingOff: false);
    presses.Deactivated(ownWindow: false, handingOff: true);
    if (input == second.Input || !presses.Current(second))
        throw new Exception("Typing, Preview or handoff cancelled the press.");
    presses.Deactivated(ownWindow: false, handingOff: false);
    if (presses.Current(second)) throw new Exception("Leaving kept a delivery alive.");

    if (PickerRowAction.QuickLookPdf.Copies())
        throw new Exception("Quick Look replaced a delivery.");
    foreach (var action in new[]
    {
        PickerRowAction.CopyCitation, PickerRowAction.CopyEntry,
        PickerRowAction.CopyAtTimestamp, PickerRowAction.CopySelection
    })
    {
        if (!action.Copies()) throw new Exception($"Missing protection for {action}.");
        var press = presses.Begin(input, null);
        int calls = 0;
        // A changed sequence ends the native request. Never try again with a newer count.
        var changed = await DeliveryPresses.WriteAsync(() => presses.Current(press), () =>
        {
            if (++calls != 1) throw new Exception($"Retried {action} over a newer copy.");
            return 0;
        }, default);
        if (changed != 0 || calls != 1) throw new Exception($"Ignored a changed clipboard for {action}.");

        press = presses.Begin(input, null);
        calls = 0;
        var receipt = await DeliveryPresses.WriteAsync(() => presses.Current(press), () =>
        {
            if (++calls != 1) throw new Exception($"Retried {action} after Escape.");
            presses.Cancel();
            return uint.MaxValue;
        }, default);
        if (receipt is not null || calls != 1) throw new Exception($"Lost cancellation of {action}.");

        press = presses.Begin(input, null);
        var stopped = await DeliveryPresses.WriteAsync(() => presses.Current(press), () =>
        {
            presses.Cancel(); // The native check refused publication after saving the old clipboard.
            return 0;
        }, default);
        if (stopped is not null) throw new Exception($"Reported a cancelled {action} as a write failure.");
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
    var ticket = "evidence-" + token;
    var evidence = PickerLaunch.Parse(["--evidence", ticket]);
    if (evidence != new PickerLaunch(ticket, Kind: LaunchKind.Evidence) ||
        PickerLaunch.Parse(["--evidence", ticket, "--page", "3"]) is not null)
        throw new Exception("Only an evidence ticket by itself can open a saved row.");
    PickerLaunch?[] requests = [null, reader, document, cold, launch, preview, evidence, writer];
    foreach (bool accept in new[] { false, true })
    {
        string pipe = "ibis-invented-" + Guid.NewGuid().ToString("N");
        using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var received = new List<PickerLaunch?>();
        var listener = PickerLaunch.Listen(pipe, item => { received.Add(item); return accept; }, stop.Token);
        var replies = await Task.WhenAll(requests.Select(item => Task.Run(() => PickerLaunch.Forward(pipe, item))));
        stop.Cancel();
        await listener;
        if (replies.Any(reply => reply != accept) || received.Count != requests.Length ||
            requests.Any(request => !received.Contains(request)))
            throw new Exception("Simultaneous launches must each reach the dispatcher once and report its decision.");
    }
    return cold;
}

static void CheckInactiveCopy()
{
    var presses = new DeliveryPresses();
    var unknown = presses.Begin(0, null, 0);
    var shown = new DeliveryIntentReturn(DeliveryAction.Copy);
    var grant = new PickerDeliverResult(false, new DeliveryPlan(DeliveryAction.Copy, "Copy", "Copy Citation"), "Vale");
    if (presses.AllowsInactiveCopy(unknown, 0, shown, grant))
        throw new Exception("An unknown foreground cannot authorize Copy.");
    var press = presses.Begin(0, null, 42);
    if (!presses.AllowsInactiveCopy(press, 42, shown, grant) || !presses.AllowsInactiveCopy(press, 42, new DeliveryIntentCopy(), grant))
        throw new Exception("A visible Copy button must work without activation.");
    if (presses.AllowsInactiveCopy(press, 43, shown, grant))
        throw new Exception("A copy waiting for the clipboard must stop when the person moves on.");
    if (presses.AllowsInactiveCopy(press, 42, new DeliveryIntentReturn(DeliveryAction.Paste), grant) ||
        presses.AllowsInactiveCopy(press, 42, shown, grant with { Plan = grant.Plan with { Action = DeliveryAction.Paste } }) ||
        presses.AllowsInactiveCopy(press, 42, shown, grant with { Editor = new PickerEditorDelivery(true) }) ||
        presses.AllowsInactiveCopy(press, 42, shown, grant with { DestinationSend = DestinationSend.Confirmed }))
        throw new Exception("Only a plain copy can proceed without activation.");
    if (presses.AllowsInactiveCopy(press, 42, shown, grant with { AuthorizeSend = true }))
        throw new Exception("An inactive copy authorized a direct send.");
    presses.Cancel();
    if (presses.AllowsInactiveCopy(press, 42, shown, grant))
        throw new Exception("A cancelled copy revived in the same foreground window.");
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

static async Task CheckReaderSelection()
{
    var passage = new ReaderSelection();
    var point = new WinPreviewPoint(1, 0, 0);
    var end = point with { X = 4000 };
    var words = new WinPreviewSelection(7, "Lantern", [], "1");
    foreach (var mode in new[] { PreviewWireSelectionMode.Text, PreviewWireSelectionMode.Word, PreviewWireSelectionMode.Line })
    {
        var to = mode == PreviewWireSelectionMode.Text ? end : point;
        var read = new TaskCompletionSource<WinPreviewSelection?>();
        passage.Start(point, to, mode, () => read.Task);
        var share = passage.ForAction();
        if (passage.Kind != PreviewWirePassage.Text)
            throw new Exception($"Commands unavailable while reading {mode}.");
        if (share.IsCompleted) throw new Exception($"Share did not wait for {mode}.");
        read.SetResult(null);
        if ((await share).Ready || (await passage.ForAction()).Ready || passage.Kind != PreviewWirePassage.Refused)
            throw new Exception($"An empty {mode} became the PDF.");
        passage.Start(point, to, mode, () => Task.FromResult<WinPreviewSelection?>(words with { Text = " " }));
        if ((await passage.ForAction()).Ready) throw new Exception($"Shared blank {mode}.");
        read = new TaskCompletionSource<WinPreviewSelection?>();
        passage.Start(point, to, mode, () => read.Task);
        share = passage.ForAction();
        read.SetResult(words);
        if (await share != (true, words.Id)) throw new Exception($"Lost {mode}.");
    }
    foreach (bool clear in new[] { false, true })
    {
        var old = new TaskCompletionSource<WinPreviewSelection?>();
        passage.Start(point, end, PreviewWireSelectionMode.Text, () => old.Task);
        var share = passage.ForAction();
        passage.Start(point, clear ? point : end, PreviewWireSelectionMode.Text,
            () => Task.FromResult<WinPreviewSelection?>(words with { Id = 8 }));
        old.SetResult(words);
        if ((await share).Ready || await passage.ForAction() != (true, clear ? (ulong?)null : 8UL))
            throw new Exception("A late selection displaced the current one.");
    }
    var failed = new TaskCompletionSource<WinPreviewSelection?>();
    passage.Start(point, end, PreviewWireSelectionMode.Text, () => failed.Task);
    var stale = passage.ForAction();
    passage.Clear();
    failed.SetResult(null);
    if ((await stale).Ready || await passage.ForAction() != (true, (ulong?)null))
        throw new Exception("A late failure displaced the cleared selection.");

    var pending = new TaskCompletionSource<WinPreviewSelection?>();
    passage.Start(point with { Page = 3 }, end with { Page = 3 }, PreviewWireSelectionMode.Text, () => pending.Task);
    var waiting = passage.ForAction();
    if (!passage.OnPage(3) || passage.OnPage(9)) throw new Exception("Wrong page for Cite.");
    pending.SetResult(words);
    if (await waiting != (true, words.Id) || await passage.ForAction() != (true, words.Id))
        throw new Exception("A page turn lost the passage.");
    var review = passage.ReviewToken;
    var confirm = new TaskCompletionSource<bool>();
    var sharing = ReaderShare.Review(_ => confirm.Task, () => throw new Exception("Shared a stale passage."), review);
    passage.Start(point, end, PreviewWireSelectionMode.Region,
        () => Task.FromResult<WinPreviewSelection?>(words with { Text = "" }));
    confirm.SetResult(true);
    try { await sharing; }
    catch (OperationCanceledException) when (review.IsCancellationRequested) { }
    if (!review.IsCancellationRequested || passage.Kind != PreviewWirePassage.Area)
        throw new Exception("A replacement region kept the previous review or text commands.");
    if (await passage.ForAction() != (true, words.Id)) throw new Exception("Lost an image region.");
    review = passage.ReviewToken;
    passage.Clear();
    if (!review.IsCancellationRequested || passage.Kind != PreviewWirePassage.None) throw new Exception("Review survived clear.");
}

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

static async Task CheckPickerReplies()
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

    const string receipt = """
        {"copied_text":"Vale, p. 7","text":"Copied","show":true,"effect":{"reason":null,"outcome":"copied"},"counts_for_login":true,"keep_draft":false,"needs_attention":false,"say_outside":false}
        """;
    if (Read<DeliveryReceipt>(receipt) is not { CopiedText: "Vale, p. 7", CountsForLogin: true, NeedsAttention: false, Effect: DeliveryEffectCopied })
        throw new Exception("Lost copied text or login eligibility.");
    Reject<DeliveryReceipt>(receipt.Replace("copied", "future"));
    Reject<DeliveryReceipt>(receipt.Replace("counts_for_login", "missing"));
    Reject<DeliveryReceipt>(receipt.Replace("keep_draft", "missing"));
    Reject<DeliveryReceipt>(receipt.Replace("needs_attention", "missing"));
    Reject<DeliveryReceipt>(receipt.Replace("say_outside", "missing"));
    Reject<DeliveryReceipt>(receipt[..^1]);
    if (DeliveryReceipt.Disconnected(new DeliveryEffectUnknown(PasteUncertainty.CtrlHeld), false)
        is not { Text: "deliveryCtrlHeld", CopiedText: null, Fix: null, Show: true, NeedsAttention: true, SayOutside: true, CountsForLogin: false, KeepDraft: false }
        || DeliveryReceipt.Disconnected(new DeliveryEffectWriteFailed(), true) is not { Text: "wordInsertFailed", KeepDraft: true })
        throw new Exception("Lost the private receipt after a disconnected paste or Word grant.");

    foreach (string frame in new[] { "Content-Len", "Content-Length: 16777217\r\n\r\n", "Content-Length: 3\r\n\r\n{}", "Content-Length: -1\r\n\r\n" })
    {
        try { await PickerEngine.ReadFrameAsync(new MemoryStream(System.Text.Encoding.ASCII.GetBytes(frame))); }
        catch (IOException) { continue; }
        throw new Exception("Accepted an invalid or truncated response.");
    }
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
              "label":"Use new","label_id":"home-fix-rename","help":"Use new",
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
         "title":"Invented Tides","authors":"B. Reed","year":"2026","menu":[],"resume":true}
        """;
    if (JsonSerializer.Deserialize(linked, EngineMethods.PreviewLink.Reply) is not PreviewWireReplyLinked
        { Doc: 4, Reference.Key: "tides", Authors: "B. Reed", Year: "2026", Menu: [], Resume: true } binding)
        throw new Exception("Expected the linked reference on the same Reader document.");

    var rows = shown.Value;
    if (rows.Confirmation("tide", 2, running: true, composing: false) is not null ||
        rows.Confirmation("tide", 2, running: false, composing: true) is not null ||
        rows.Confirmation("tides", 2, false, false) is not null ||
        rows.Confirmation("tide", 3, false, false) is not null ||
        rows.Confirmation("tide", 2, false, false) is not { Doc: 4, Turn: 2, Command: PreviewWireLinkCommandConfirm })
        throw new Exception("Only idle, displayed results may be confirmed.");

    var rendering = new WinPreviewDoc(new object(), 4, "pdf", "loose", "tides.pdf", null, null, 1, null,
        null, null, new(new(1, 0), "revision"), null, [], "Link");
    var updated = rendering.Linked(binding);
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

    // Nor the native library, and it never changes what Windows keeps for a person's own Ibis.
    internal static class NativeLanguage
    {
        internal static bool MayTouchOwn => false;
    }
}
