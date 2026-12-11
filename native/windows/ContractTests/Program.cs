using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization.Metadata;
using IbisPicker;

// Every shell turn the daemon tests capture into target/shell-replies decodes
// through the client's own reply decoder, every value it holds survives
// decoding, and the client writes each request frame from generated records
// alone. Capture them first: cargo test -p ibis --locked --test daemon shell_replies
var failures = new List<string>();
string corpus = Path.GetFullPath(Path.Combine(Here(), "../../../target/shell-replies"));
var turns = Directory.Exists(corpus) ? Turns(corpus) : new List<Turn>();
if (turns.Count == 0)
    failures.Add($"no captured shell replies in {corpus}; run cargo test -p ibis --locked --test daemon shell_replies");

var decoders = new Dictionary<string, Func<Turn, (object Value, JsonTypeInfo Info)>>
{
    [EngineMethods.PickerHello.Name] = turn => Decode(EngineMethods.PickerHello, turn),
    [EngineMethods.PickerCapturePolicy.Name] = turn => Decode(EngineMethods.PickerCapturePolicy, turn),
    [EngineMethods.PickerOpen.Name] = turn => Decode(EngineMethods.PickerOpen, turn),
    [EngineMethods.PickerEditorWait.Name] = turn => Decode(EngineMethods.PickerEditorWait, turn),
    [EngineMethods.PickerWaitLibrary.Name] = turn => Decode(EngineMethods.PickerWaitLibrary, turn),
    [EngineMethods.PickerPracticeOpen.Name] = turn => Decode(EngineMethods.PickerPracticeOpen, turn),
    [EngineMethods.PickerPractice.Name] = turn => Decode(EngineMethods.PickerPractice, turn),
    [EngineMethods.PickerAct.Name] = turn => Decode(EngineMethods.PickerAct, turn),
    [EngineMethods.PickerFormat.Name] = turn => Decode(EngineMethods.PickerFormat, turn),
    [EngineMethods.PickerFormatMenu.Name] = turn => Decode(EngineMethods.PickerFormatMenu, turn),
    [EngineMethods.PickerFormatPreview.Name] = turn => Decode(EngineMethods.PickerFormatPreview, turn),
    [EngineMethods.PickerWhyFormat.Name] = turn => Decode(EngineMethods.PickerWhyFormat, turn),
    [EngineMethods.PickerPeek.Name] = turn => Decode(EngineMethods.PickerPeek, turn),
    [EngineMethods.PickerPdfPlace.Name] = turn => Decode(EngineMethods.PickerPdfPlace, turn),
    [EngineMethods.PickerChangeFormat.Name] = turn => Decode(EngineMethods.PickerChangeFormat, turn),
    [EngineMethods.PickerForms.Name] = turn => Decode(EngineMethods.PickerForms, turn),
    [EngineMethods.PickerDeliver.Name] = turn => Decode(EngineMethods.PickerDeliver, turn),
    [EngineMethods.PickerDeliveryReceipt.Name] = turn => Decode(EngineMethods.PickerDeliveryReceipt, turn),
    [EngineMethods.BibRun.Name] = turn => Decode(EngineMethods.BibRun, turn),
    [EngineMethods.PickerProjectUndo.Name] = turn => Decode(EngineMethods.PickerProjectUndo, turn),
    [EngineMethods.SettingsRead.Name] = turn => Decode(EngineMethods.SettingsRead, turn),
    [EngineMethods.SettingsChange.Name] = turn => Decode(EngineMethods.SettingsChange, turn),
    [EngineMethods.SettingsAi.Name] = turn => Decode(EngineMethods.SettingsAi, turn),
    [EngineMethods.SettingsAiChange.Name] = turn => Decode(EngineMethods.SettingsAiChange, turn),
    [EngineMethods.SystemAction.Name] = turn => Decode(EngineMethods.SystemAction, turn),
    [EngineMethods.SystemReferenceChange.Name] = turn => Decode(EngineMethods.SystemReferenceChange, turn),
    [EngineMethods.SystemSpotlightChange.Name] = turn => Decode(EngineMethods.SystemSpotlightChange, turn),
    [EngineMethods.SettingsSearch.Name] = turn => Decode(EngineMethods.SettingsSearch, turn),
    [EngineMethods.SettingsFile.Name] = turn => Decode(EngineMethods.SettingsFile, turn),
    [EngineMethods.SettingsCatalogue.Name] = turn => Decode(EngineMethods.SettingsCatalogue, turn),
    [EngineMethods.SettingsDetail.Name] = turn => Decode(EngineMethods.SettingsDetail, turn),
    [EngineMethods.SettingsLicences.Name] = turn => Decode(EngineMethods.SettingsLicences, turn),
    [EngineMethods.SettingsImport.Name] = turn => Decode(EngineMethods.SettingsImport, turn),
    [EngineMethods.SettingsExport.Name] = turn => Decode(EngineMethods.SettingsExport, turn),
    [EngineMethods.WelcomeLookup.Name] = turn => Decode(EngineMethods.WelcomeLookup, turn),
    [EngineMethods.DiagnosticsReport.Name] = turn => Decode(EngineMethods.DiagnosticsReport, turn),
    [EngineMethods.HomeModel.Name] = turn => Decode(EngineMethods.HomeModel, turn),
    [EngineMethods.HomeStart.Name] = turn => Decode(EngineMethods.HomeStart, turn),
    [EngineMethods.HomePoll.Name] = turn => Decode(EngineMethods.HomePoll, turn),
    [EngineMethods.HomeCancel.Name] = turn => Decode(EngineMethods.HomeCancel, turn),
};
foreach (string method in EngineMethods.Names.Where(method => !decoders.ContainsKey(method)))
    failures.Add($"{method}: the test decodes no generated method of this name");

foreach (var turn in turns)
{
    if (!decoders.TryGetValue(turn.Method, out var decode))
    {
        failures.Add($"{turn.Name}: no generated reply type for {turn.Method}");
        continue;
    }
    if (turn.Reply["error"] is JsonObject error)
    {
        int? code = Refusal(() => decode(turn));
        if (code != (int?)error["code"])
            failures.Add($"{turn.Name}: expected refusal {error["code"]}, received {code?.ToString() ?? "a reply"}");
        continue;
    }
    try
    {
        var (value, info) = decode(turn);
        string written = Canonical(JsonSerializer.SerializeToNode(value, info));
        string expected = Canonical(turn.Reply["result"]);
        if (written != expected)
            failures.Add($"{turn.Name}: re-encoded reply differs\n  expected {expected}\n  written  {written}");
    }
    catch (Exception thrown) when (thrown is JsonException or IOException or InvalidOperationException)
    {
        failures.Add($"{turn.Name}: {thrown.GetType().Name}: {thrown.Message}");
    }
}
foreach (string method in EngineMethods.Names.Where(method => turns.All(turn => turn.Method != method)))
    failures.Add($"{method}: no captured turn replies to this method");

var turnsByName = turns.ToDictionary(turn => turn.Name);

// The capture splits one picker session across several files.
(string Ticket, string ContentHash) RecordedPreview(string turnName)
{
    var preview = turnsByName[turnName].Reply["result"]?["screen"]?["preview"];
    if (preview?["ticket"]?.GetValue<string>() is not string ticket ||
        preview?["content_hash"]?.GetValue<string>() is not string contentHash)
        throw new InvalidDataException($"{turnName}: expected a preview with a ticket and content hash");
    return (ticket, contentHash);
}

var lanternPreview = RecordedPreview("picker-act.json turn 0");
var bridgePreview = RecordedPreview("picker-act.type-more.json turn 0");
var afterDeliveryPreview = RecordedPreview("picker-deliver.json turn 1");
var projectPreview = RecordedPreview("picker-open.project-append.json turn 1");
var projectDeliveryTurn = turnsByName["picker-open.project-append.json turn 2"];
var projectAppend = PickerEngine.Reply(EngineMethods.PickerDeliver, projectDeliveryTurn.Id, projectDeliveryTurn.Frame).ProjectAppend
    ?? throw new InvalidDataException("Expected the project delivery to return an undo token.");

byte[] UndoProjectAppend(long id) =>
    Request(EngineMethods.PickerProjectUndo, id, new ProjectUndoRequest(Language.EnUS, projectAppend.Project, projectAppend.Token));

byte[] ChangeAi(long id, JsonObject sent, SettingsAiOperation operation) =>
    Request(EngineMethods.SettingsAiChange, id,
        new SettingsAiChangeRequest("codex", operation, (string)sent["revision"]!));

// Each request the shells send, built from the generated records, writes the captured frame.
// Library paths are the run's own, taken from the frame.
var requests = new Dictionary<string, Func<long, JsonObject, byte[]>>
{
    ["bib-run.json turn 0"] = (id, sent) => Request(EngineMethods.BibRun, id,
        new BibRequestFix(Path: (string)sent["path"]!, Sort: true)),
    ["home-model.document.json turn 0"] = (id, _) => Request(EngineMethods.HomeModel, id, new HomeReadRequest(Language.EnUS)),
    ["home-model.document.json turn 1"] = (id, sent) => Request(EngineMethods.HomeStart, id,
        new HomeStartRequest(Language: Language.EnUS, LibraryFile: (string)sent["library_file"]!,
            Work: new HomeWorkOpenDocument((string)sent["work"]!["path"]!))),
    ["home-model.document.json turn 2"] = (id, sent) => Request(EngineMethods.HomePoll, id, new HomeJobRequest((ulong)sent["id"]!)),
    ["home-model.document.json turn 3"] = (id, sent) => Request(EngineMethods.HomeCancel, id, new HomeJobRequest((ulong)sent["id"]!)),
    ["home-model.document.json turn 4"] = (id, _) => Request(EngineMethods.HomePoll, id, new HomeJobRequest(0)),
    ["diagnostics-report.json turn 0"] = (id, _) => Request(EngineMethods.DiagnosticsReport, id, new DiagnosticsRequest(
        new ShellFacts(AppBuild: "1.1-invented", AppVersion: "0.0.1-invented", OsVersion: "26.1", System: ShellSystem.Macos,
            Deliveries: [new DeliveryFact("com.example.writer", DeliveryOutcome.Pasted, AppVersion: "14.2"),
                new DeliveryFact("com.example.notes", DeliveryOutcome.SecureInput)],
            LastConnectionError: "no-engine", PastePermission: true, SecureInput: false, ShortcutRegistered: true,
            Updates: new UpdateFacts(Staged: false, LastGrantCheck: new UpdateGrantCheck(
                After: true, AtMs: 1764000000000, FromBuild: "1.0-invented", ToBuild: "1.1-invented", Before: true))))),
    ["picker-act.add.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentAdd()),
    ["picker-act.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentType("lantern")),
    ["picker-act.palette.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentType(">clear search")),
    ["picker-act.palette.json turn 1"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentRunPalette()),
    ["picker-act.refused-in-practice.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentDismiss()),
    ["picker-act.suggestions.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentType("a:")),
    ["picker-act.type-more.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentType("bridge")),
    ["picker-hello.json turn 0"] = (id, _) => Request(EngineMethods.PickerHello, id, new PickerHelloRequest(Language.EnUS)),
    ["picker-capture-policy.json turn 0"] = (id, _) => Request(EngineMethods.PickerCapturePolicy, id,
        new PickerCapturePolicyRequest(App: "com.example.writer")),
    ["picker-deliver.json turn 0"] = (id, _) => Request(EngineMethods.PickerDeliver, id, new PickerDeliverRequest(
        ContentHash: bridgePreview.ContentHash,
        Delivery: "0123456789abcdef0123456789abcdef", Intent: new DeliveryIntentCopy(), Ticket: bridgePreview.Ticket)),
    ["picker-deliver.json turn 1"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentType("lantern")),
    ["picker-deliver.refused.json turn 0"] = (id, _) => Request(EngineMethods.PickerDeliver, id, new PickerDeliverRequest(
        ContentHash: afterDeliveryPreview.ContentHash,
        Delivery: "0123456789abcdef0123456789abcdef", Intent: new DeliveryIntentCopy(), Ticket: afterDeliveryPreview.Ticket)),
    ["picker-delivery-receipt.json turn 0"] = (id, _) => Request(EngineMethods.PickerDeliveryReceipt, id,
        new PickerDeliveryReceiptRequest(AttemptedPaste: true, Effect: new DeliveryEffectPasteSent(),
            Language: Language.EnUS, TargetLabel: "Invented Writer")),
    ["picker-format.json turn 0"] = (id, _) => Request(EngineMethods.PickerFormat, id, new PickerFormatRequest()),
    ["picker-change-format.json turn 0"] = (id, sent) => Request(EngineMethods.PickerChangeFormat, id,
        new PickerChangeFormatRequestRemember(
            Expected: sent["expected"].Deserialize(EngineContractJson.Default.PickerFormatScope)!,
            Format: (string)sent["format"]!)),
    ["picker-format-menu.json turn 0"] = (id, sent) => Request(EngineMethods.PickerFormatMenu, id,
        new PickerFormatMenuRequest(Query: (string)sent["query"]!, Revision: (ulong)sent["revision"]!)),
    ["picker-format-preview.json turn 0"] = (id, sent) => Request(EngineMethods.PickerFormatPreview, id,
        new PickerFormatPreviewRequest((string)sent["id"]!, (ulong)sent["revision"]!)),
    ["picker-why-format.json turn 0"] = (id, sent) => Request(EngineMethods.PickerWhyFormat, id,
        new PickerWhyFormatRequest((ulong)sent["revision"]!)),
    ["picker-peek.json turn 0"] = (id, sent) => Request(EngineMethods.PickerPeek, id,
        new PickerPeekRequest(sent["item"].Deserialize(EngineContractJson.Default.ItemRef)!, (ulong)sent["revision"]!)),
    ["picker-pdf-place.json turn 0"] = (id, sent) => Request(EngineMethods.PickerPdfPlace, id,
        new PickerPdfPlaceRequest((string)sent["key"]!, (ulong)sent["page"]!,
            new PickerPrintedPage((string)sent["printed"]!["label"]!, (ulong)sent["printed"]!["page"]!))),
    ["picker-forms.json turn 0"] = (id, _) => Request(EngineMethods.PickerForms, id, new PickerFormsRequest(
        ContentHash: lanternPreview.ContentHash, Item: 0, Ticket: lanternPreview.Ticket)),
    ["picker-forms.refused.json turn 0"] = (id, _) => Request(EngineMethods.PickerForms, id, new PickerFormsRequest(
        ContentHash: lanternPreview.ContentHash, Item: 0, Ticket: "unknown")),
    ["picker-open.json turn 0"] = (id, _) => Request(EngineMethods.PickerOpen, id,
        new PickerOpenRequest(Language: Language.EnUS, App: "com.example.writer")),
    ["picker-open.project-append.json turn 0"] = (id, sent) => Request(EngineMethods.PickerOpen, id,
        new PickerOpenRequest(Language: Language.EnUS, App: "com.invented.writer", File: (string)sent["file"]!)),
    ["picker-open.project-append.json turn 1"] = (id, _) => Request(EngineMethods.PickerAct, id, new PickerIntentType("lantern")),
    ["picker-open.project-append.json turn 2"] = (id, _) => Request(EngineMethods.PickerDeliver, id, new PickerDeliverRequest(
        ContentHash: projectPreview.ContentHash, Delivery: "0123456789abcdef0123456789abcdef",
        Intent: new DeliveryIntentCopy(), Ticket: projectPreview.Ticket)),
    ["picker-open.project-append.json turn 3"] = (id, _) => UndoProjectAppend(id),
    ["picker-open.project-append.json turn 4"] = (id, _) => UndoProjectAppend(id),
    ["picker-editor-wait.json turn 0"] = (id, sent) => Request(EngineMethods.PickerEditorWait, id,
        new PickerEditorWaitRequest((ulong)sent["after"]!)),
    ["picker-wait-library.json turn 0"] = (id, sent) => Request(EngineMethods.PickerWaitLibrary, id,
        new PickerWaitLibraryRequest((ulong)sent["revision"]!)),
    ["picker-practice.complete.json turn 0"] = (id, _) => Request(EngineMethods.PickerPractice, id, new PickerPracticeRequestComplete()),
    ["picker-practice-open.json turn 0"] = (id, _) => Request(EngineMethods.PickerPracticeOpen, id, new PickerPracticeOpenRequest(Language.EnUS)),
    ["picker-practice.refused.json turn 0"] = (id, _) => Request(EngineMethods.PickerPractice, id, new PickerPracticeRequestComplete()),
    ["picker-practice.type.json turn 0"] = (id, _) => Request(EngineMethods.PickerPractice, id, new PickerPracticeRequestType("shannon")),
    ["settings-change.choose-file.json turn 0"] = (id, sent) => Request(EngineMethods.SettingsChange, id,
        new SettingsChangeRequestChooseFile((string)sent["file"]!)),
    ["settings-change.json turn 0"] = (id, _) => Request(EngineMethods.SettingsChange, id, new SettingsChangeRequestSet(
        SettingsPreference.Appearance, new PreferenceValueString("dark"))),
    ["settings-change.refused.json turn 0"] = (id, sent) => Request(EngineMethods.SettingsChange, id,
        new SettingsChangeRequestChooseFile((string)sent["file"]!)),
    ["settings-change.not-a-library.json turn 0"] = (id, sent) => Request(EngineMethods.SettingsChange, id,
        new SettingsChangeRequestChooseFile((string)sent["file"]!)),
    ["settings-change.set-key.json turn 0"] = (id, _) => Request(EngineMethods.SettingsChange, id,
        new SettingsChangeRequestSetKey(PickerActionId.Peek, "F8")),
    ["settings-change.reset-all.json turn 0"] = (id, _) => Request(EngineMethods.SettingsChange, id,
        new SettingsChangeRequestResetAll()),
    ["settings-change.undo-reset.json turn 0"] = (id, sent) => Request(EngineMethods.SettingsChange, id,
        new SettingsChangeRequestUndoReset((ulong)sent["token"]!)),
    ["picker-act.input-used.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id,
        new PickerIntentInputUsed(Mouse: true, Action: PickerActionId.Actions)),
    ["picker-act.input-used-again.json turn 0"] = (id, _) => Request(EngineMethods.PickerAct, id,
        new PickerIntentInputUsed(Mouse: true, Action: PickerActionId.Actions)),
    ["picker-act.notice-shown.json turn 0"] = (id, sent) => Request(EngineMethods.PickerAct, id,
        new PickerIntentNoticeFeedback(NoticeFeedback.Shown, (ulong)sent["opening"]!, NoticePrompt.ActionsTip)),
    ["settings-read.json turn 0"] = (id, _) => Request(EngineMethods.SettingsRead, id, new SettingsReadRequestRead()),
    ["settings-ai.connections.json turn 0"] = (id, _) => Request(EngineMethods.SettingsAi, id, new SettingsAiRequest()),
    ["settings-ai.connections.json turn 1"] = (id, sent) => ChangeAi(id, sent, SettingsAiOperation.Connect),
    ["settings-ai.connections.json turn 2"] = (id, sent) => ChangeAi(id, sent, SettingsAiOperation.Connect),
    ["settings-ai.connections.json turn 3"] = (id, sent) => ChangeAi(id, sent, SettingsAiOperation.Remove),
    ["system-action.json turn 0"] = (id, _) => Request(EngineMethods.SystemAction, id,
        new SystemActionRequest(new SystemActionSearch("lantern"), Language.EnUS)),
    ["system-action.ai-additions.json turn 0"] = (id, _) => Request(EngineMethods.SystemAction, id,
        new SystemActionRequest(new SystemActionAiAdditions(), Language.EnUS)),
    ["system-action.verify-citations.json turn 0"] = (id, _) => Request(EngineMethods.SystemAction, id,
        new SystemActionRequest(new SystemActionVerifyCitations("Read [@lantern] and [@missing]."), Language.EnUS)),
    ["system-reference-change.json turn 0"] = (id, _) => Request(EngineMethods.SystemReferenceChange, id,
        new SystemReferenceChangeReviewAiAddition(new AiAdditionDecisionKeepAll())),
    ["system-spotlight-change.json turn 0"] = (id, sent) => Request(EngineMethods.SystemSpotlightChange, id,
        new SpotlightChangeRequest(true, (string)sent["library"]!)),
    ["settings-file.json turn 0"] = (id, _) => Request(EngineMethods.SettingsFile, id, new SettingsFileRequest()),
    ["settings-catalogue.json turn 0"] = (id, _) => Request(EngineMethods.SettingsCatalogue, id, new SettingsCatalogueRequestStyles()),
    ["settings-detail.json turn 0"] = (id, _) => Request(EngineMethods.SettingsDetail, id, new SettingsDetailRequest(new SettingsDetailTargetPinnedStyles(), "apa")),
    ["settings-detail.key-format.json turn 0"] = (id, _) => Request(EngineMethods.SettingsDetail, id,
        new SettingsDetailRequest(new SettingsDetailTargetDefaultKeyFormat(), "typst")),
    ["settings-licences.json turn 0"] = (id, _) => Request(EngineMethods.SettingsLicences, id, new SettingsLicencesRequestList()),
    ["settings-import.json turn 0"] = (id, sent) => Request(EngineMethods.SettingsImport, id, new SettingsBackupRequest((string)sent["file"]!)),
    ["settings-export.json turn 0"] = (id, sent) => Request(EngineMethods.SettingsExport, id, new SettingsBackupRequest((string)sent["file"]!)),
    ["welcome-lookup.json turn 0"] = (id, sent) => Request(EngineMethods.WelcomeLookup, id, new WelcomeLookupRequest((string)sent["doi"]!)),
    ["settings-search.json turn 0"] = (id, _) => Request(EngineMethods.SettingsSearch, id, new SettingsSearchRequest("library")),
};
foreach (var turn in turns)
{
    if (!requests.TryGetValue(turn.Name, out var request))
    {
        failures.Add($"{turn.Name}: the test builds no request for this turn");
        continue;
    }
    string written = Canonical(JsonNode.Parse(request(turn.Id, turn.Request["params"]!.AsObject())));
    string expected = Canonical(turn.Request);
    if (written != expected)
        failures.Add($"{turn.Name}: request differs\n  expected {expected}\n  written  {written}");
}

try
{
    CheckInventedLibrary(turnsByName, failures);
}
catch (Exception thrown) when (thrown is JsonException or IOException or KeyNotFoundException or InvalidOperationException)
{
    failures.Add($"named values: {thrown.GetType().Name}: {thrown.Message}");
}

CheckBadReply("string error code", """{"id":1,"error":{"code":"-32602"}}"""u8.ToArray());
CheckBadReply("fractional error code", """{"id":1,"error":{"code":-32602.5}}"""u8.ToArray());
CheckBadReply("trailing reply bytes", """{"id":1,"error":{"code":-32602}}{}"""u8.ToArray());

try
{
    PickerEngine.Reply(EngineMethods.PickerDeliver, 1,
        """{"id":1,"error":{"code":-32004,"data":{"code":"not-found","citation_error":"changed-item","text":"Invented refusal."}}}"""u8.ToArray());
    failures.Add("changed bibliography: delivery should be refused");
}
catch (PickerRequestException refusal)
{
    if (refusal.CitationError != CitationError.ChangedItem || refusal.Message != "Invented refusal.")
        failures.Add("changed bibliography: lost the typed delivery refusal or its words");
}

foreach (string failure in failures)
    Console.Error.WriteLine(failure);
Console.WriteLine(failures.Count == 0
    ? $"Decoded and re-encoded {turns.Count} shell turns with the generated contract."
    : $"{failures.Count} shell reply checks failed.");
return failures.Count == 0 ? 0 : 1;

void CheckBadReply(string name, byte[] frame)
{
    try
    {
        PickerEngine.Reply(EngineMethods.PickerOpen, 1, frame);
        failures.Add($"{name}: accepted a malformed reply");
    }
    catch (Exception thrown) when (thrown is JsonException || thrown.GetType() == typeof(IOException))
    {
        // The picker reconnects on either of these exceptions.
    }
    catch (Exception thrown)
    {
        failures.Add($"{name}: expected a connection failure, received {thrown.GetType().Name}");
    }
}

static void CheckInventedLibrary(Dictionary<string, Turn> turns, List<string> failures)
{
    TReply Reply<TParams, TReply>(EngineMethod<TParams, TReply> method, string file, int turn = 0)
    {
        var found = turns[$"{file} turn {turn}"];
        return PickerEngine.Reply(method, found.Id, found.Frame);
    }
    void Expect(bool holds, string what)
    {
        if (!holds)
            failures.Add($"named values: {what}");
    }

    var settings = Reply(EngineMethods.SettingsChange, "settings-change.choose-file.json");
    Expect(settings.Libraries.FirstOrDefault()?.File?.EndsWith("invented.bib") == true, "the chosen library file");
    Expect(!string.IsNullOrEmpty(settings.Version), "the engine version");
    var opened = Reply(EngineMethods.PickerOpen, "picker-open.json");
    Expect(opened.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready, "the opened library is ready");
    var both = Reply(EngineMethods.PickerAct, "picker-act.type-more.json");
    Expect(both.Citation.Length == 2, "two added references");
    Expect(both.Citation.FirstOrDefault()?.Row.Title == "Invented Lantern", "the first added title");
    Expect(both.Highlight is not null && both.Rows.Count(row => row.Id == both.Highlight) == 1,
        "the highlight names exactly one row by value");
    var delivered = Reply(EngineMethods.PickerDeliver, "picker-deliver.json");
    // The fixture's suggested format for its invented editor depends on the engine host.
    Expect(delivered.Text is "[@lantern; @bridge]" or "(Fen & Oro, 2024; Vale, 2026)", "the delivered text");
    Expect(delivered.Plan.Action == DeliveryAction.Copy, "the delivery copies");
    var receipt = Reply(EngineMethods.PickerDeliveryReceipt, "picker-delivery-receipt.json");
    // The engine isolates the app name for bidirectional display.
    Expect(receipt.Effect is DeliveryEffectPasteSent && receipt.Text == "Paste sent to \u2068Invented Writer\u2069.",
        "the paste receipt");
    var after = Reply(EngineMethods.PickerAct, "picker-deliver.json", turn: 1);
    Expect(after.Citation.Length == 1, "one reference after delivery");
    var practice = Reply(EngineMethods.PickerPractice, "picker-practice.complete.json");
    Expect(practice.Completed == "(Shannon, 1948) [Sample]", "the completed practice citation");
    Expect(Refusal(() => Reply(EngineMethods.PickerPractice, "picker-practice.refused.json")) == -32602, "practice refusal");
    Expect(Refusal(() => Reply(EngineMethods.PickerAct, "picker-act.refused-in-practice.json")) == -32601, "practice gate refusal");
    Expect(Refusal(() => Reply(EngineMethods.SettingsChange, "settings-change.refused.json")) == -32005, "settings refusal");
    Expect(Refusal(() => Reply(EngineMethods.PickerDeliver, "picker-deliver.refused.json")) == -32800, "delivery refusal");
    Expect(Refusal(() => Reply(EngineMethods.PickerForms, "picker-forms.refused.json")) == -32800, "forms refusal");
}

static byte[] Request<TParams, TReply>(EngineMethod<TParams, TReply> method, long id, TParams parameters) =>
    PickerEngine.Request(method, checked((int)id), parameters);

static (object Value, JsonTypeInfo Info) Decode<TParams, TReply>(EngineMethod<TParams, TReply> method, Turn turn) =>
    (PickerEngine.Reply(method, turn.Id, turn.Frame) ?? throw new InvalidOperationException("null reply"), method.Reply);

static int? Refusal(Action call)
{
    try
    {
        call();
        return null;
    }
    catch (PickerRequestException refused)
    {
        return refused.Code;
    }
}

/// One request and the engine's reply, from a transcript of the frames in wire order.
static List<Turn> Turns(string folder)
{
    var turns = new List<Turn>();
    foreach (string path in Directory.GetFiles(folder, "*.json").Order(StringComparer.Ordinal))
    {
        string file = Path.GetFileName(path);
        var frames = new Queue<JsonNode?>(JsonNode.Parse(File.ReadAllText(path))!["transcript"]!.AsArray());
        int index = 0;
        while (frames.TryDequeue(out var shell))
        {
            var request = shell!["shell"]!.AsObject();
            var reply = frames.Dequeue()!["engine"]!.AsObject();
            string method = (string)request["method"]!;
            if (method == EngineMethods.PickerDeliver.Name && reply["result"] is not null)
            {
                // The shell acknowledges a grant once its write is done, as CopyAsync sends it.
                if (frames.Dequeue()?["shell"]?.GetValueKind() != JsonValueKind.True)
                    throw new InvalidDataException($"{file}: a grant without the shell's acknowledgement");
            }
            turns.Add(new Turn(file, index++, method, (long)request["id"]!, request, Encoding.UTF8.GetBytes(reply.ToJsonString()), reply));
        }
    }
    return turns;
}

/// Sorted JSON without null members: the client leaves an absent optional out.
static string Canonical(JsonNode? node)
{
    static JsonNode? Strip(JsonNode? node) => node switch
    {
        JsonObject value => new JsonObject(value.Where(member => member.Value is not null)
            .OrderBy(member => member.Key, StringComparer.Ordinal)
            .Select(member => KeyValuePair.Create(member.Key, Strip(member.Value)))),
        JsonArray value => new JsonArray(value.Select(Strip).ToArray()),
        _ => node?.DeepClone(),
    };
    return Strip(node)?.ToJsonString() ?? "null";
}

static string Here([CallerFilePath] string path = "") => Path.GetDirectoryName(path)!;

internal sealed record Turn(string File, int Index, string Method, long Id, JsonObject Request, byte[] Frame, JsonObject Reply)
{
    public string Name => $"{File} turn {Index}";
}
