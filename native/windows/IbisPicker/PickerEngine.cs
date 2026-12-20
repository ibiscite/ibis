using System.Buffers;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Threading.Channels;

namespace IbisPicker;

// The contract types are generated in EngineContract.g.cs. The engine owns
// ordering, highlighting and citation text, including the opaque ItemRef.
public sealed partial record PickerScreen
{
    internal PickerAction Action(PickerActionId id) => Actions.First(action => action.Id == id);
}

public sealed partial record PickerState
{
    public PickerRow[] Rows => Screen.Sections.SelectMany(section => section.Rows).ToArray();
}

public sealed partial record PickerRow
{
    public string? Byline => Bylines.FirstOrDefault();

    public override string ToString() => Title;
}

/// <summary>The engine refused a request: its JSON-RPC code and the engine's error, words included.</summary>
internal sealed class PickerRequestException(int code, ShellError error, bool invalidFrame = false) : IOException(error.Text)
{
    public bool ClosesConnection { get; } = invalidFrame || error.Code == ErrorCode.TimedOut;
    public int Code { get; } = code;
    public ShellError Error { get; } = error;
    public CitationError? CitationError => Error.CitationError;
}

// Each process holds an ordered picker connection. The daemon bridge keeps
// peer authentication and the build handshake in Rust on both pipe and socket.
internal sealed class PickerEngine : IDisposable
{
    /// <summary>The receipt for a paste held for Word: nothing was written yet, and the citation goes in as a live
    /// field after delivery.</summary>
    internal const uint WordHeld = uint.MaxValue;

    private readonly Process process;

    /// <summary>The engine process still runs, so a delivery it granted is still held.</summary>
    internal bool Running
    {
        get
        {
            try
            {
                return !process.HasExited;
            }
            catch (InvalidOperationException)
            {
                return false;
            }
        }
    }
    private readonly Stream input;
    private readonly BufferedStream output;
    private readonly Channel<byte[]> replies = Channel.CreateBounded<byte[]>(2);
    private TaskCompletionSource<PickerOpenResult>? loading;
    private readonly object jobLock = new();
    private readonly Dictionary<ulong, TaskCompletionSource<PreviewWireReply>> previewJobs = [];
    private IOException? changeFailure;
    private bool subscribed;
    internal event Action<Change>? Changed;

    internal async Task SubscribeAsync()
    {
        if (subscribed)
            return;
        var snapshot = await CallAsync(EngineMethods.ChangesSubscribe, new Subscribe(), CancellationToken.None);
        foreach (var change in snapshot.Changes)
            PublishChange(change);
        subscribed = true;
    }

    internal Task<PreviewWireReply> PreviewCompletion(ulong job)
    {
        lock (jobLock)
        {
            if (changeFailure is { } error)
                return Task.FromException<PreviewWireReply>(error);
            return Job(job).Task;
        }
    }

    internal void ForgetPreview(ulong job)
    {
        lock (jobLock)
            previewJobs.Remove(job);
    }

    private TaskCompletionSource<PreviewWireReply> Job(ulong job)
    {
        if (!previewJobs.TryGetValue(job, out var result))
        {
            if (previewJobs.Count >= 128)
                throw InvalidResponse("preview-jobs");
            result = new(TaskCreationOptions.RunContinuationsAsynchronously);
            previewJobs.Add(job, result);
        }
        return result;
    }

    internal void PublishChange(Change change)
    {
        if (change.Event is EventPreview preview)
        {
            if (change.Revision != preview.Job)
                return;
            lock (jobLock)
                Job(preview.Job).TrySetResult(preview.Reply);
        }
        else if (change.Event is EventResync)
            throw InvalidResponse("change-resync");
        else
            Changed?.Invoke(change);
    }
    public Task<PickerOpenResult>? LibraryChange => loading?.Task;
    private readonly Language interfaceLanguage;
    private int nextId;
    private Language language = Language.EnUS;
    /// <summary>Whether this connection has named the interface language yet.</summary>
    private bool greeted;

    public PickerEngine(string program, bool useDaemon, Language interfaceLanguage = Language.EnUS)
    {
        this.interfaceLanguage = interfaceLanguage;
        var start = new ProcessStartInfo(program)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        start.ArgumentList.Add(useDaemon ? "__picker_daemon" : "__picker_stdio");
        process = Process.Start(start) ?? throw new IOException(SettingsDeclaration.Text("noEngine"));
        input = process.StandardInput.BaseStream;
        output = new BufferedStream(process.StandardOutput.BaseStream);
        _ = Task.Run(ReadFramesAsync);
    }

    /// <summary>This run of the picker app, so the engine keeps what was cited since it started (Reference List).</summary>
    private static readonly string AppRun = Guid.NewGuid().ToString("N");

    /// <summary>Open the library for one showing of the picker, for the app in front when it showed.</summary>
    public Task<PickerOpenResult> OpenAsync(string? file, CancellationToken cancellation, bool reload = false, Language language = Language.EnUS,
        string? app = null, string? identity = null, string? site = null, bool resume = false, bool? summoned = null,
        string? editor = null, PickerPresentation? presentation = null)
    {
        this.language = language;
        return CallAsync(EngineMethods.LibraryOpen, new PickerOpenRequest(Language: language, App: app, AppRun: editor is null ? AppRun : null, Editor: editor, File: file, Identity: identity,
            Presentation: presentation, Reload: reload, Resume: resume, RowsFirst: true, Site: site, Summoned: summoned), cancellation);
    }

    public Task<PickerEditorWaitResult> WaitForEditorAsync(ulong after, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerEditorWait, new PickerEditorWaitRequest(after), cancellation);

    /// <summary>Open the practice over the engine's invented sample references, apart from any library.</summary>
    public Task<PickerPracticeResult> PracticeOpenAsync(Language language, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerPracticeOpen, new PickerPracticeOpenRequest(language), cancellation);

    public Task<PickerPracticeResult> PracticeAsync(PickerPracticeRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerPractice, request, cancellation);

    /// <summary>Whether Settings let Ibis paste into this app.</summary>
    public Task<PasteChoice> CapturePolicyAsync(string app, string? identity, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerCapturePolicy, new PickerCapturePolicyRequest(app, identity), cancellation);

    public Task<PickerState> ActAsync(PickerIntent intent, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerAct, intent, cancellation);

    public Task<PickerFormatMenu> FormatMenuAsync(PickerFormatMenuRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerFormatMenu, request, cancellation);

    /// <summary>The citation and entry in another format for the shown revision.</summary>
    public Task<PickerFormatPreviewResult> PreviewFormatAsync(PickerFormatPreviewRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerFormatPreview, request, cancellation);

    public Task<PickerWhyFormat> WhyFormatAsync(ulong revision, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerWhyFormat, new PickerWhyFormatRequest(revision), cancellation);

    public Task<PickerPeek> PeekAsync(PickerPeekRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerPeek, request, cancellation);

    public Task<PickerDragResult> DragAsync(PickerDragRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerDrag, request, cancellation);

    public Task<FormDetails> FormsAsync(PickerFormsRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerForms, request, cancellation);

    public Task<PickerState> ReadPickerAsync(CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerFormat, new PickerFormatRequest(), cancellation);

    public Task<PickerState> ChangeFormatAsync(PickerChangeFormatRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerChangeFormat, request, cancellation);

    public Task<SettingsResult> ReadSettingsAsync(CancellationToken cancellation, bool discover = false) =>
        CallAsync(EngineMethods.SettingsRead, discover ? new SettingsReadRequestDiscover() : new SettingsReadRequestRead(), cancellation);

    public Task<SettingsWatchResult> WatchSettingsAsync(ulong after, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsWatch, new WatchRequest(after), cancellation);

    public Task<LibraryWatchResult> WatchLibrariesAsync(ulong after, CancellationToken cancellation) =>
        CallAsync(EngineMethods.LibraryWatch, new WatchRequest(after), cancellation);

    public Task<AiAdditionsWatchResult> WatchAiAdditionsAsync(ulong after, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SystemAiAdditionsWatch, new WatchRequest(after), cancellation);

    public Task<SettingsResult> ChangeSettingsAsync(SettingsChangeRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsChange, request, cancellation);

    public Task<SettingsAiResult> AiSettingsAsync(SettingsAiChangeRequest? request, CancellationToken cancellation) =>
        request is null
            ? CallAsync(EngineMethods.SettingsAi, new SettingsAiRequest(), cancellation)
            : CallAsync(EngineMethods.SettingsAiChange, request, cancellation);

    /// <summary>The updater: an install downloads the new version, so it may take minutes.</summary>
    public Task<UpdatesResult> UpdatesAsync(UpdatesRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.AppUpdates, request, cancellation);

    public Task<SettingsFile> SettingsFileAsync(CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsFile, new SettingsFileRequest(), cancellation);

    public Task<SettingsSearchResult> SearchSettingsAsync(string query, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsSearch, new SettingsSearchRequest(query), cancellation);

    public Task<SettingsDetailResult> SettingsDetailAsync(SettingsDetailRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsDetail, request, cancellation);

    public Task<SettingsBackupResult> SettingsBackupAsync(string file, bool importing, CancellationToken cancellation) =>
        importing
            ? CallAsync(EngineMethods.SettingsImport, new SettingsBackupRequest(file), cancellation)
            : CallAsync(EngineMethods.SettingsExport, new SettingsBackupRequest(file), cancellation);

    public Task<IntegrationResult> IntegrationAsync(IntegrationAction action) =>
        CallAsync(EngineMethods.SystemIntegration, new IntegrationRequest(action, interfaceLanguage), CancellationToken.None);

    public Task<MaintenanceResult> MaintainAsync(MaintenanceRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SystemMaintenance, request, cancellation);

    public Task<DiagnosticsReport> DiagnosticsAsync(ShellFacts facts, CancellationToken cancellation) =>
        CallAsync(EngineMethods.DiagnosticsReport, new DiagnosticsRequest(facts), cancellation);

    public Task<FeedbackLink> FeedbackAsync(FeedbackRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.AppFeedback, request, cancellation);

    public Task<SystemActionResult> SystemActionAsync(SystemAction action, CancellationToken cancellation, string? file = null) =>
        CallAsync(EngineMethods.SystemAction, new SystemActionRequest(action, interfaceLanguage, file), cancellation);

    public Task<SystemReferenceChanged> ChangeReferenceAsync(SystemReferenceChange change, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SystemReferenceChange, change, cancellation);

    public Task<ProjectUndoResult> UndoProjectAppendAsync(ProjectAppendUndo append, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerProjectUndo, new ProjectUndoRequest(interfaceLanguage, append.Project, append.Token), cancellation);

    public Task<HomeModel> ReadHomeAsync(CancellationToken cancellation) =>
        CallAsync(EngineMethods.HomeModel, new HomeReadRequest(interfaceLanguage), cancellation);

    public Task<HomeLibraryOverview> ReadHomeOverviewAsync(CancellationToken cancellation) =>
        CallAsync(EngineMethods.HomeOverview, new HomeOverviewRequest(interfaceLanguage), cancellation);

    public Task<HomeJobState> StartHomeAsync(HomeWork work, CancellationToken cancellation, string? libraryFile = null) =>
        CallAsync(EngineMethods.HomeStart, new HomeStartRequest(interfaceLanguage, work, libraryFile), cancellation);

    public Task<HomeJobState> PollHomeAsync(ulong id, bool cancel, CancellationToken cancellation) =>
        CallAsync(cancel ? EngineMethods.HomeCancel : EngineMethods.HomePoll, new HomeJobRequest(id), cancellation);

    /// <summary>Check, preview, make or undo a change to a .bib file.</summary>
    public Task<BibResult> BibAsync(BibRequest request, CancellationToken cancellation) =>
        CallAsync(EngineMethods.BibRun, request, cancellation);

    public async Task<bool> CopyAsync(PickerPreviewResult preview, Func<string, bool> write, CancellationToken cancellation) =>
        (await DeliverAsync(preview, new DeliveryIntentCopy(), grant => write(grant.Text) ? 1u : 0u,
            _ => throw new InvalidOperationException("A copy cannot run a paste."), cancellation))?.Effect is DeliveryEffectCopied;

    /// <summary>
    /// Ask the engine for the citation, let the shell write it (<paramref name="write"/> returns a receipt, 0 when
    /// nothing was written), and run a granted paste before the acknowledgement: the engine and the relay hold the
    /// delivery until then. Return the engine's receipt for a native delivery.
    /// </summary>
    /// <remarks>Held frees the RPC turn while the relay keeps the restart fence until the receipt.</remarks>
    public async Task<DeliveryReceipt?> DeliverAsync(PickerPreviewResult preview, DeliveryIntent intent, Func<PickerDeliverResult, uint> write,
        Func<uint, Task<DeliveryEffect>> pasteWritten, CancellationToken cancellation,
        Func<PickerDeliverResult, CancellationToken, Task<DeliveryEffect>>? wordHeld = null, long? started = null)
    {
        started ??= TimingStart();
        await GreetAsync(cancellation);
        var request = new PickerDeliverRequest(ContentHash: preview.ContentHash, Delivery: Guid.NewGuid().ToString("N"),
            Intent: intent, Ticket: preview.Ticket);
        DeliveryEffect effect = new DeliveryEffectWriteFailed();
        bool held = false;
        bool sent = false;
        long heldAt = 0;
        long? effectAt = null;
        async Task<PickerDeliverResult> GrantAsync(CancellationToken token)
        {
            var result = await ExchangeAsync(EngineMethods.PickerDeliver, request, token);
            Timing("return-to-grant", started, result.Word is not null);
            bool pasting = result.Plan.Action == DeliveryAction.Paste;
            uint receipt = 0;
            token.ThrowIfCancellationRequested();
            if ((!pasting || intent is DeliveryIntentReturn { Shown: DeliveryAction.Paste, Refusal: null }
                    or DeliveryIntentReturnBibliography { Shown: DeliveryAction.Paste, Refusal: null }) &&
                !string.IsNullOrEmpty(result.Text) && !result.Text.Contains('\0'))
                receipt = write(result);

            held = receipt == WordHeld;
            if (held && (result.Word is null || result.Editor is not null || wordHeld is null))
                throw InvalidResponse("word-grant");
            if (receipt != 0 && !held)
                effect = pasting ? await pasteWritten(receipt) : new DeliveryEffectCopied(result.Plan.Reason);
            if (result.DestinationSend is { } destinationSend)
            {
                sent = true;
                effect = new DeliveryEffectDestinationSent(Copied: receipt != 0, Send: destinationSend);
            }
            if (!held) effectAt = TimingStart();
            var ack = held ? DeliveryAck.Held : receipt == 0 ? DeliveryAck.Declined : DeliveryAck.Written;
            if (held) heldAt = Stopwatch.GetTimestamp();
            await WriteFrameAsync(JsonSerializer.SerializeToUtf8Bytes(ack, EngineContractJson.Default.DeliveryAck), token);
            if (result.Editor is not null)
            {
                using var response = JsonDocument.Parse(await ReadReplyAsync(token));
                if (ReplyResult(response.RootElement, nextId).ValueKind != JsonValueKind.True)
                    throw new IOException(SettingsDeclaration.Text("editorDeliveryUnconfirmed"));
            }
            return result;
        }

        PickerDeliverResult grant;
        try
        {
            grant = await WithinAsync(EngineMethods.PickerDeliver.DeadlineMs, cancellation, GrantAsync);
        }
        catch (IOException) when (sent && effect is DeliveryEffectDestinationSent destination)
        {
            return SentReceipt(destination);
        }
        catch (IOException) when (held && !cancellation.IsCancellationRequested)
        {
            // The picker closed, but the failed acknowledgement prevented insertion.
            return new DeliveryReceipt(false, new DeliveryEffectWriteFailed(), Show: true,
                Text: SettingsDeclaration.Text("wordInsertFailed"));
        }
        if (grant.Editor is not null)
            return null;

        try
        {
            return await WithinAsync(EngineMethods.PickerDeliveryReceipt.DeadlineMs, cancellation, async token =>
            {
                if (held)
                {
                    effect = new DeliveryEffectUnknown(PasteUncertainty.WordField);
                    effect = await wordHeld!(grant, token);
                    effectAt = TimingStart();
                    token.ThrowIfCancellationRequested();
                }
                var receipt = await ExchangeAsync(EngineMethods.PickerDeliveryReceipt, new PickerDeliveryReceiptRequest(
                    AttemptedPaste: grant.Plan.Action == DeliveryAction.Paste, Delivery: request.Delivery, Effect: effect,
                    Language: language, TargetLabel: grant.Plan.TargetLabel,
                    WordRefused: held && effect is DeliveryEffectWriteFailed), token);
                Timing("effect-to-receipt", effectAt, held);
                return receipt;
            }, held ? heldAt : null);
        }
        catch (IOException) when (sent && effect is DeliveryEffectDestinationSent destination)
        {
            return SentReceipt(destination);
        }
        catch (IOException) when (!cancellation.IsCancellationRequested && (held || effect is DeliveryEffectUnknown))
        {
            var word = effect switch
            {
                DeliveryEffectUnknown { Uncertainty: PasteUncertainty.CtrlHeld } => "deliveryCtrlHeld",
                DeliveryEffectUnknown { Uncertainty: PasteUncertainty.VHeld } => "deliveryVHeld",
                DeliveryEffectUnknown { Uncertainty: PasteUncertainty.CtrlAndVHeld } => "deliveryCtrlAndVHeld",
                DeliveryEffectUnknown { Uncertainty: PasteUncertainty.WordField } => "wordFieldUnconfirmed",
                DeliveryEffectUnknown => "deliveryPartialInput",
                DeliveryEffectWordInserted => "wordInserted",
                _ => "wordInsertFailed",
            };
            return new DeliveryReceipt(false, effect, Show: true, Text: SettingsDeclaration.Text(word));
        }
    }

    private static DeliveryReceipt SentReceipt(DeliveryEffectDestinationSent destination)
    {
        string word = (destination.Send, destination.Copied) switch
        {
            (DestinationSend.Confirmed, true) => "deliveryAppConfirmedGeneric",
            (DestinationSend.Confirmed, false) => "deliverySentCopyFailed",
            (DestinationSend.Unconfirmed, true) => "deliveryAppUnconfirmedGeneric",
            (DestinationSend.Unconfirmed, false) => "deliveryAppUnconfirmedCopyFailed",
            _ => throw InvalidResponse("destination-send"),
        };
        return new DeliveryReceipt(false, destination, Show: true, Text: SettingsDeclaration.Text(word));
    }

    private static readonly bool TimingEnabled = Environment.GetEnvironmentVariable("IBIS_PICKER_TIMING") == "1";

    internal static long? TimingStart() => TimingEnabled ? Stopwatch.GetTimestamp() : null;

    internal static void Timing(string phase, long? start, bool word)
    {
        if (start is not long timestamp) return;
        var lane = word ? "word" : "standard";
        var elapsed = (long)Stopwatch.GetElapsedTime(timestamp).TotalMilliseconds;
        Console.Error.WriteLine($"ibis-picker-timing {lane} {phase} {elapsed}");
    }

    private async Task GreetAsync(CancellationToken cancellation)
    {
        if (greeted || interfaceLanguage == Language.EnUS)
            return;
        await WithinAsync(EngineMethods.PickerHello.DeadlineMs, cancellation,
            token => ExchangeAsync(EngineMethods.PickerHello, new PickerHelloRequest(interfaceLanguage), token));
        greeted = true;
    }

    internal async Task<TReply> CallAsync<TParams, TReply>(EngineMethod<TParams, TReply> method, TParams parameters,
        CancellationToken cancellation)
    {
        await GreetAsync(cancellation);
        return await WithinAsync(method.DeadlineMs, cancellation, token => ExchangeAsync(method, parameters, token));
    }

    private async Task<T> WithinAsync<T>(int milliseconds, CancellationToken cancellation,
        Func<CancellationToken, Task<T>> work, long? start = null)
    {
        long started = start ?? Stopwatch.GetTimestamp();
        var budget = TimeSpan.FromMilliseconds(milliseconds);
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        using var abort = deadline.Token.Register(Stop);
        try
        {
            var left = budget - Stopwatch.GetElapsedTime(started);
            if (left <= TimeSpan.Zero) deadline.Cancel();
            else deadline.CancelAfter(left);
            deadline.Token.ThrowIfCancellationRequested();
            var result = await work(deadline.Token).WaitAsync(deadline.Token);
            if (Stopwatch.GetElapsedTime(started) >= budget) deadline.Cancel();
            deadline.Token.ThrowIfCancellationRequested();
            return result;
        }
        catch (Exception) when (deadline.IsCancellationRequested && !cancellation.IsCancellationRequested)
        {
            Stop();
            throw new PickerRequestException(-32007, new ShellError(ErrorCode.TimedOut, SettingsDeclaration.Text("timedOut")));
        }
        catch (PickerRequestException error) when (!error.ClosesConnection)
        {
            throw;
        }
        catch
        {
            Stop();
            throw;
        }
    }

    private async Task<TReply> ExchangeAsync<TParams, TReply>(EngineMethod<TParams, TReply> method, TParams parameters,
        CancellationToken token)
    {
        int id = ++nextId;
        await WriteFrameAsync(Request(method, id, parameters), token);
        return Reply(method, id, await ReadReplyAsync(token));
    }

    internal static byte[] Request<TParams, TReply>(EngineMethod<TParams, TReply> method, int id, TParams parameters)
    {
        var body = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(body))
        {
            writer.WriteStartObject();
            writer.WriteString("jsonrpc", "2.0");
            writer.WriteNumber("id", id);
            writer.WriteString("method", method.Name);
            writer.WritePropertyName("params");
            JsonSerializer.Serialize(writer, parameters, method.Parameters);
            writer.WriteEndObject();
        }
        return body.WrittenSpan.ToArray();
    }

    /// <summary>The reply to turn <paramref name="id"/>, decoded as the method's generated reply type.</summary>
    internal static TReply Reply<TParams, TReply>(EngineMethod<TParams, TReply> method, long id, ReadOnlyMemory<byte> frame)
    {
        using var response = JsonDocument.Parse(frame);
        return ReplyResult(response.RootElement, id).Deserialize(method.Reply)
            ?? throw InvalidResponse("empty-result");
    }

    private static JsonElement ReplyResult(JsonElement response, long id)
    {
        if (response.ValueKind != JsonValueKind.Object || !response.TryGetProperty("jsonrpc", out var version) ||
            version.ValueKind != JsonValueKind.String || version.GetString() != "2.0" ||
            !response.TryGetProperty("id", out var replyId) ||
            replyId.ValueKind != JsonValueKind.Number || !replyId.TryGetInt64(out long receivedId) || receivedId != id)
            throw InvalidResponse("reply-id");
        if (response.TryGetProperty("error", out var error))
        {
            if (error.ValueKind != JsonValueKind.Object || !error.TryGetProperty("code", out var code) ||
                code.ValueKind != JsonValueKind.Number || !code.TryGetInt32(out int number))
                throw InvalidResponse("refusal-code");
            var refusal = error.TryGetProperty("data", out var data)
                ? data.Deserialize(EngineReader.For<ShellError>())
                : null;
            throw new PickerRequestException(number,
                refusal ?? throw InvalidResponse("missing-refusal"));
        }
        if (!response.TryGetProperty("result", out var result))
            throw InvalidResponse("missing-result");

        return result;
    }

    private async Task WriteFrameAsync(byte[] body, CancellationToken cancellation)
    {
        byte[] header = Encoding.ASCII.GetBytes(FormattableString.Invariant($"Content-Length: {body.Length}\r\n\r\n"));
        await input.WriteAsync(header, cancellation);
        await input.WriteAsync(body, cancellation);
        await input.FlushAsync(cancellation);
    }

    // One pipe reader, including between requests. Publish the subscription before
    // the opening reply, so even a completion in the same pipe buffer is retained.
    private async Task ReadFramesAsync()
    {
        ulong epoch = 0, sequence = 0;
        string? session = null;
        try
        {
            while (true)
            {
                byte[] frame = await ReadFrameAsync(CancellationToken.None);
                using var document = JsonDocument.Parse(frame);
                var root = document.RootElement;
                if (!root.TryGetProperty("id", out _) && root.TryGetProperty("method", out var method)
                    && method.GetString() == "ibis/libraryChanged")
                {
                    var opened = root.GetProperty("params").Deserialize(EngineMethods.LibraryOpen.Reply)
                        ?? throw InvalidResponse("library-change");
                    loading?.TrySetResult(opened);
                    continue;
                }
                if (!root.TryGetProperty("id", out _) && root.TryGetProperty("method", out var notification)
                    && notification.GetString() == "ibis/changed")
                {
                    if (!root.TryGetProperty("jsonrpc", out var version) || version.GetString() != "2.0")
                        throw InvalidResponse("change-version");
                    var change = root.GetProperty("params").Deserialize(EngineReader.For<Change>())
                        ?? throw InvalidResponse("change");
                    if (session is null || change.Epoch != epoch || change.Sequence <= sequence)
                        continue;
                    sequence = change.Sequence;
                    if (change.Session == session || change.Event is EventResync)
                        PublishChange(change);
                    continue;
                }
                if (root.TryGetProperty("result", out var result) && result.ValueKind == JsonValueKind.Object
                    && result.TryGetProperty("libraries", out var libraries) && result.TryGetProperty("revision", out _))
                {
                    loading?.TrySetCanceled();
                    loading = libraries.GetArrayLength() > 0 && libraries[0].GetProperty("condition").GetString() == "loading"
                        ? new TaskCompletionSource<PickerOpenResult>(TaskCreationOptions.RunContinuationsAsynchronously)
                        : null;
                }
                if (result.ValueKind == JsonValueKind.Object && result.TryGetProperty("epoch", out var generation)
                    && result.TryGetProperty("sequence", out var cursor) && result.TryGetProperty("session", out var scope))
                {
                    epoch = generation.GetUInt64();
                    sequence = cursor.GetUInt64();
                    session = scope.GetString();
                }
                if (!replies.Writer.TryWrite(frame))
                    throw InvalidResponse("unexpected-reply");
            }
        }
        catch (Exception error) when (error is IOException or JsonException or InvalidOperationException or KeyNotFoundException)
        {
            var lost = new IOException(SettingsDeclaration.Text("disconnected"), error);
            loading?.TrySetException(lost);
            lock (jobLock)
            {
                changeFailure = lost;
                foreach (var completion in previewJobs.Values)
                    completion.TrySetException(lost);
            }
            replies.Writer.TryComplete(error);
            Stop();
        }
    }

    private async Task<byte[]> ReadReplyAsync(CancellationToken cancellation)
    {
        try { return await replies.Reader.ReadAsync(cancellation); }
        catch (ChannelClosedException error) { throw new IOException(SettingsDeclaration.Text("disconnected"), error); }
    }

    private async Task<byte[]> ReadFrameAsync(CancellationToken cancellation)
    {
        const string prefix = "Content-Length: ";
        const int maxResponse = 16 * 1024 * 1024;
        var header = new byte[64];
        for (int i = 0; i < header.Length; i++)
        {
            await output.ReadExactlyAsync(header.AsMemory(i, 1), cancellation);
            if (i < 3 || header[i - 3] != '\r' || header[i - 2] != '\n' || header[i - 1] != '\r' || header[i] != '\n')
                continue;

            string line = Encoding.ASCII.GetString(header, 0, i - 3);
            if (!line.StartsWith(prefix, StringComparison.Ordinal) ||
                !int.TryParse(line.AsSpan(prefix.Length), NumberStyles.None, CultureInfo.InvariantCulture, out int length) ||
                length is <= 0 or > maxResponse)
                break;

            var body = new byte[length];
            await output.ReadExactlyAsync(body, cancellation);
            return body;
        }

        throw InvalidResponse("frame-header");
    }

    // Keep the protocol failure available for diagnostics without exposing reply contents.
    private static IOException InvalidResponse(string reason)
    {
        var error = new PickerRequestException(-32600,
            new ShellError(ErrorCode.BadInput, SettingsDeclaration.Text("invalidFrame")), invalidFrame: true);
        error.Data["reason"] = reason;
        return error;
    }

    private void Stop()
    {
        try
        {
            if (!process.HasExited)
                process.Kill();
        }
        catch (Exception error) when (error is InvalidOperationException or Win32Exception)
        {
            // Closing and the deadline may both observe the child exiting.
        }
    }

    public void Dispose()
    {
        Stop();
        input.Dispose();
        output.Dispose();
        process.Dispose();
    }
}
