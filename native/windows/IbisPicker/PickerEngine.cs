using System.Buffers;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using System.Threading.Channels;

namespace IbisPicker;

public sealed partial record HomeLibraryQuery
{
    // A selection change also replaces the query, even between two multiple selections.
    internal bool IsCurrent(HomeLibraryQuery current) => ReferenceEquals(this, current);

    // Filtering replaces the query even when the last change is still the same.
    // Undo targets that change. Selection commands still need the original query.
    internal bool AllowsCommand(HomeLibraryQuery current, HomeLibraryUndo? requested, HomeLibraryUndo? offered) =>
        requested is null ? IsCurrent(current) : requested.Change == offered?.Change;
}

// The contract types are generated in EngineContract.g.cs. The engine owns
// ordering, highlighting and citation text, including the opaque ItemRef.
public sealed partial record PickerScreen
{
    internal PickerAction Action(PickerActionId id) => Actions.First(action => action.Id == id);
}

public sealed partial record PickerState
{
    public PickerRow[] Rows => Screen.Sections.SelectMany(section => section.Rows).ToArray();
    internal IEnumerable<PickerRow> References => Rows.Where(row => row.IsReference);
}

public sealed partial record PickerRow
{
    internal bool IsReference => Command is null && Citation is null;
    public string? Byline => Bylines.FirstOrDefault();

    internal IEnumerable<(string Text, bool Found)> Marked(string text)
    {
        var mark = Marks?.FirstOrDefault(candidate => candidate.Line == text);
        int offset = 0;
        if (mark is null && Byline is { } byline && text.IndexOf($"\u2068{byline}\u2069", StringComparison.Ordinal) is >= 0 and var at)
        {
            mark = Marks?.FirstOrDefault(candidate => candidate.Line == byline);
            offset = at + 1;
        }
        int from = 0;
        if (mark is not null)
        {
            var indices = new List<int> { offset };
            foreach (var rune in mark.Line.EnumerateRunes())
                indices.Add(indices[^1] + rune.Utf16SequenceLength);
            foreach (var range in mark.Ranges)
            {
                int start = indices[(int)range.Start], end = indices[(int)range.End];
                if (start > from)
                    yield return (text[from..start], false);
                yield return (text[start..end], true);
                from = end;
            }
        }
        if (from < text.Length)
            yield return (text[from..], false);
    }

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

// The relay can replace or withdraw a quote while Explorer is tracking a menu.
// Only the label and a fresh object identity go into the menu's snapshot.
internal sealed class DesktopQuotes
{
    internal sealed class Choice(string label)
    {
        internal string Label { get; } = label;
    }

    internal sealed class Claim(string label, string offer)
    {
        internal Choice Choice { get; } = new(label);
        private PreviewWireOpenRequest? request = new(new PreviewWireTargetRequestQuote(offer));
        internal PreviewWireOpenRequest? TakeRequest() => Interlocked.Exchange(ref request, null);
    }

    private Claim? pending;
    internal Choice? Current => Volatile.Read(ref pending)?.Choice;

    internal void Update(EventQuoteOffer? change) =>
        Volatile.Write(ref pending, change is { Offer: { Length: > 0 } offer, Label.Length: > 0 }
            ? new Claim(change.Label, offer) : null);

    internal Claim? Take(Choice choice)
    {
        var shown = Volatile.Read(ref pending);
        return shown?.Choice == choice && Interlocked.CompareExchange(ref pending, null, shown) == shown
            ? shown : null;
    }
}

// Each client holds one ordered channel on the shared relay. Rust keeps
// peer authentication and the build handshake in Rust on both pipe and socket.
internal sealed class PickerEngine : IDisposable
{
    /// <summary>The receipt for a paste held for Word: nothing was written yet, and the citation goes in as a live
    /// field after delivery.</summary>
    internal const uint WordHeld = uint.MaxValue;

    private static readonly object Gate = new();
    private static Relay? shared;
    private readonly Relay relay;
    private readonly long channel;
    private volatile bool closed;
    internal bool Running => !closed && relay.Running;
    private readonly TaskCompletionSource disconnected = new(TaskCreationOptions.RunContinuationsAsynchronously);
    internal Task Disconnected => disconnected.Task;
    private readonly Dictionary<int, Pending> pending = [];
    private sealed record Pending(string Method, TaskCompletionSource<JsonElement> Reply);
    private TaskCompletionSource<PickerOpenResult>? loading;
    private ulong opening;
    private readonly object jobLock = new();
    private readonly Dictionary<ulong, TaskCompletionSource<PreviewWireReply>> previewJobs = [];
    private IOException? changeFailure;
    internal event Action<Change>? Changed;
    private readonly string program;
    private readonly bool useDaemon;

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
        else
            Changed?.Invoke(change);
    }
    private Channel<HomeJobState?>? home;
    public Task<PickerOpenResult>? LibraryChange => loading?.Task;
    private ulong epoch, sequence;
    private string? session;
    internal event Action? SettingsChanged;
    internal event Action? Resync;
    internal event Action<EventDelivery>? DeliveryChanged;
    internal event Action<string?>? EditorChanged;
    internal Language InterfaceLanguage { get; }
    private int nextId;
    private Language language = Language.EnUS;
    private bool greeted;

    public PickerEngine(string program, bool useDaemon, Language interfaceLanguage = Language.EnUS)
    {
        InterfaceLanguage = interfaceLanguage;
        this.program = program;
        this.useDaemon = useDaemon;
        lock (Gate)
        {
            relay = useDaemon ? shared ??= new Relay(program, true) : new Relay(program, false);
            channel = relay.Attach(this);
        }
    }

    public Task<ChangeSnapshot> SubscribeAsync(string? resume, CancellationToken cancellation) =>
        this.ChangesSubscribeAsync(new Subscribe(Resume: resume), cancellation);

    internal Task EnsureSubscribedAsync(CancellationToken cancellation)
    {
        lock (Gate)
            return session is null ? SubscribeAsync(null, cancellation) : Task.CompletedTask;
    }

    // One reader and one ordered writer for all windows. A cancelled turn
    // retires its channel, leaving unrelated sessions and held writes alive.
    private sealed class Relay
    {
        private readonly Process process;
        private readonly bool app;
        private readonly Dictionary<long, PickerEngine> clients = [];
        private long nextChannel;
        private sealed record Packet(long Id, byte[] Body, TaskCompletionSource? Flushed);
        private readonly Channel<Packet> writes = Channel.CreateBounded<Packet>(64);

        internal Relay(string program, bool app)
        {
            this.app = app;
            var start = new ProcessStartInfo(program)
            {
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            start.ArgumentList.Add(app ? "__picker_daemon" : "__picker_stdio");
            if (app) start.ArgumentList.Add("--app");
            process = Process.Start(start) ?? throw new IOException(SettingsDeclaration.Text("noEngine"));
            _ = Task.Run(RunAsync);
        }

        internal bool Running
        {
            get
            {
                try { return !process.HasExited; }
                catch (InvalidOperationException) { return false; }
            }
        }

        internal long Attach(PickerEngine client)
        {
            if (clients.Count >= 32) throw InvalidResponse("channel-limit");
            clients.Add(++nextChannel, client);
            return nextChannel;
        }

        internal void Send(long id, byte[]? body, TaskCompletionSource? flushed = null)
        {
            bool closing = body is null;
            if (app)
            {
                var buffer = new ArrayBufferWriter<byte>();
                using (var writer = new Utf8JsonWriter(buffer))
                {
                    writer.WriteStartObject();
                    writer.WriteNumber("channel", id);
                    if (body is not null)
                    {
                        writer.WritePropertyName("frame");
                        writer.WriteRawValue(body);
                    }
                    writer.WriteEndObject();
                }
                body = buffer.WrittenSpan.ToArray();
            }
            if (body is null || body.Length > 1024 * 1024 || !writes.Writer.TryWrite(new(closing ? 0 : id, body, flushed)))
                throw InvalidResponse("request-limit");
        }

        private async Task WriteAsync()
        {
            try
            {
                var input = process.StandardInput.BaseStream;
                await foreach (var (id, body, flushed) in writes.Reader.ReadAllAsync())
                {
                    lock (Gate)
                    {
                        if (id != 0 && !clients.ContainsKey(id))
                        {
                            flushed?.TrySetCanceled();
                            continue;
                        }
                    }
                    // A broken or stalled write can leave an incomplete outer
                    // frame. Only that failure retires the entire relay.
                    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(5));
                    using var abort = timeout.Token.Register(Kill);
                    byte[] header = Encoding.ASCII.GetBytes(FormattableString.Invariant($"Content-Length: {body.Length}\r\n\r\n"));
                    await input.WriteAsync(header);
                    await input.WriteAsync(body);
                    await input.FlushAsync();
                    flushed?.TrySetResult();
                }
            }
            catch (Exception error) when (error is IOException or InvalidOperationException) { Kill(); }
        }

        private async Task RunAsync()
        {
            var writing = WriteAsync();
            try
            {
                using var output = new BufferedStream(process.StandardOutput.BaseStream);
                while (true)
                {
                    using var document = JsonDocument.Parse(await ReadFrameAsync(output));
                    var packet = document.RootElement;
                    long id = app ? packet.GetProperty("channel").GetInt64() : 1;
                    lock (Gate)
                    {
                        if (!clients.TryGetValue(id, out var client)) continue;
                        if (app && !packet.TryGetProperty("frame", out packet))
                            client.Stop();
                        else
                            client.Receive(packet);
                    }
                }
            }
            catch (Exception error) when (error is IOException or InvalidOperationException or JsonException or KeyNotFoundException or FormatException) { }
            finally
            {
                lock (Gate)
                {
                    foreach (var client in clients.Values.ToArray()) client.Stop();
                }
                Kill();
                await writing;
                await process.WaitForExitAsync();
                process.Dispose();
            }
        }

        internal void Detach(long id)
        {
            clients.Remove(id);
            if (clients.Count == 0)
            {
                if (shared == this) shared = null;
                Kill();
            }
            else
            {
                try { Send(id, null); }
                catch (IOException) { Kill(); }
            }
        }

        private void Kill()
        {
            writes.Writer.TryComplete();
            try { if (!process.HasExited) process.Kill(); }
            catch (Exception error) when (error is InvalidOperationException or Win32Exception) { }
        }
    }

    /// <summary>This run of the picker app, so the engine keeps what was cited since it started (Reference List).</summary>
    private static readonly string AppRun = Guid.NewGuid().ToString("N");

    /// <summary>Open the library for one showing of the picker, for the app in front when it showed.</summary>
    public Task<PickerOpenResult> OpenAsync(string? file, CancellationToken cancellation, bool reload = false, Language language = Language.EnUS,
        string? app = null, string? identity = null, string? site = null, bool resume = false, bool? summoned = null,
        string? editor = null, PickerPresentation? presentation = null, PickerHistoryDocument? historyDocument = null,
        string? writerToken = null)
    {
        this.language = language;
        return this.LibraryOpenAsync(new PickerOpenRequest(Language: language, App: app, AppRun: editor is null ? AppRun : null, Editor: editor, File: file, Identity: identity,
            HistoryDocument: editor is null ? historyDocument : null, WriterToken: editor is null ? writerToken : null, Presentation: presentation,
            Reload: reload, Resume: resume, RowsFirst: true, Site: site, Summoned: summoned), cancellation);
    }

    private volatile bool desktopSubscribed;
    internal DesktopQuotes Quotes { get; } = new();
    private readonly Channel<Change> changes = Channel.CreateBounded<Change>(16);

    public async IAsyncEnumerable<Event> DesktopChanges([System.Runtime.CompilerServices.EnumeratorCancellation] CancellationToken cancellation)
    {
        desktopSubscribed = true;
        var snapshot = await this.ChangesSubscribeAsync(new Subscribe(Desktop: true), cancellation);
        foreach (var change in snapshot.Changes)
            yield return change.Event;
        await foreach (var change in changes.Reader.ReadAllAsync(cancellation))
        {
            if (change.Event is EventResync)
                yield break;
            yield return change.Event;
        }
    }

    public Task<SystemActionResult> SystemActionAsync(SystemAction action, CancellationToken cancellation, string? file = null) =>
        CallAsync(EngineMethods.SystemAction, new SystemActionRequest(action, InterfaceLanguage, file), cancellation);

    public Task<ProjectUndoResult> UndoProjectAppendAsync(ProjectAppendUndo append, CancellationToken cancellation) =>
        this.PickerProjectUndoAsync(new ProjectUndoRequest(append, InterfaceLanguage), cancellation);

    public async Task<HomeJobState> RunHomeAsync(HomeWork work, CancellationToken closing, string? libraryFile = null,
        Action<HomeJobState>? draw = null, CancellationToken cancel = default)
    {
        if (session is null) await SubscribeAsync(null, closing);
        // Register before sending the request. A fast job can finish before
        // the UI thread resumes from the start reply.
        var updates = Channel.CreateBounded<HomeJobState?>(new BoundedChannelOptions(1)
        {
            FullMode = BoundedChannelFullMode.DropOldest
        });
        lock (Gate)
        {
            if (home is not null) throw InvalidResponse("home-busy");
            home = updates;
        }
        try
        {
            var request = new HomeStartRequest(InterfaceLanguage, work, libraryFile);
            var job = await this.HomeStartAsync(request, closing);
            using var wait = CancellationTokenSource.CreateLinkedTokenSource(closing, cancel);
            while (job.Running)
            {
                closing.ThrowIfCancellationRequested();
                draw?.Invoke(job);
                try
                {
                    if (!await updates.Reader.WaitToReadAsync(job.Cancellable ? wait.Token : closing))
                        throw new IOException(SettingsDeclaration.Text("disconnected"));
                }
                catch (OperationCanceledException) when (cancel.IsCancellationRequested && !closing.IsCancellationRequested)
                {
                    job = await this.HomeCancelAsync(new HomeJobRequest(job.Id), closing);
                    continue;
                }
                if (!updates.Reader.TryRead(out var next)) continue;
                if (next is null) await SubscribeAsync(null, closing);
                else if (next.Id == job.Id) job = next;
            }
            return job;
        }
        finally
        {
            lock (Gate) home = null;
        }
    }

    /// <summary>
    /// Ask the engine for the citation, let the shell write it (<paramref name="write"/> returns a receipt, 0 on
    /// failure or null for cancellation), and run a granted paste before the acknowledgement: the engine and the relay hold the
    /// delivery until then. Return the engine's receipt for a native delivery.
    /// </summary>
    /// <remarks>Held frees the RPC turn while the relay keeps the restart fence until the receipt.</remarks>
    public async Task<DeliveryReceipt?> DeliverAsync(PickerDelivery press, CopyReason? refusal,
        Func<PickerDeliverResult, bool> current,
        Func<PickerDeliverResult, CancellationToken, Task<uint?>> write,
        Func<uint, Task<DeliveryEffect>> pasteWritten, Func<uint, bool> copyCurrent, CancellationToken cancellation,
        Func<PickerDeliverResult, CancellationToken, Task<WordInsertion?>>? wordHeld = null, long? started = null)
    {
        started ??= TimingStart();
        await GreetAsync(cancellation);
        var request = new PickerDeliverRequest(ContentHash: press.ContentHash, Delivery: Guid.NewGuid().ToString("N"),
            Intent: press.Intent, Refusal: refusal, Ticket: press.Ticket);
        var lookup = new WriteLookup(request.Delivery, session);
        uint published = 0;
        DeliveryReceipt LostCopy() =>
            DeliveryReceipt.Disconnected(new DeliveryEffectCopied(CopyReason.ClipboardChanged), false)
                with { Effect = new DeliveryEffectWriteFailed(), KeepDraft = true };
        DeliveryReceipt DisconnectedReceipt(DeliveryEffect effect, bool held) =>
            effect is DeliveryEffectCopied && !copyCurrent(published) ? LostCopy() : DeliveryReceipt.Disconnected(effect, held);
        async Task<DeliveryReceipt?> RecoverAsync()
        {
            // The original session owns the receipt even on a new relay.
            try
            {
                using var recovery = new PickerEngine(program, useDaemon, language);
                var reply = await recovery.WriteLookupAsync(lookup, cancellation);
                return reply.Receipt?.Effect is DeliveryEffectCopied && !copyCurrent(published) ? LostCopy() : reply.Receipt;
            }
            catch (Exception error) when (error is IOException or Win32Exception) { return null; }
        }
        DeliveryEffect effect = new DeliveryEffectWriteFailed();
        bool held = false;
        long heldAt = 0;
        long? effectAt = null;
        async Task<PickerDeliverResult> GrantAsync(CancellationToken token)
        {
            var result = await ExchangeAsync(EngineMethods.PickerDeliver, request, token);
            if (result.AuthorizeSend == true && current(result))
            {
                Task<JsonElement> response;
                int turn;
                lock (Gate)
                {
                    token.ThrowIfCancellationRequested();
                    turn = nextId;
                    response = Expect(turn, EngineMethods.PickerDeliver.Name);
                    relay.Send(channel, JsonSerializer.SerializeToUtf8Bytes(DeliveryAck.Held, EngineContractJson.Default.DeliveryAck));
                }
                result = Read(ReplyResult(await response.WaitAsync(token), turn), EngineMethods.PickerDeliver.Reply)
                    ?? throw InvalidResponse("empty-result");
            }
            Timing("return-to-grant", started, result.Word is not null);
            bool pasting = result.Plan.Action == DeliveryAction.Paste;
            uint receipt = 0;
            token.ThrowIfCancellationRequested();
            if (result.AuthorizeSend == true || !current(result))
                effect = new DeliveryEffectStopped();
            else if ((!pasting || (refusal is null && press.Intent is DeliveryIntentReturn { Shown: DeliveryAction.Paste }
                    or DeliveryIntentReturnBibliography { Shown: DeliveryAction.Paste })) &&
                !string.IsNullOrEmpty(result.Text) && !result.Text.Contains('\0'))
            {
                if (await write(result, token) is uint written)
                    receipt = written;
                else
                    effect = new DeliveryEffectStopped();
            }

            held = receipt == WordHeld;
            if (held && (result.Word is null || result.Editor is not null || wordHeld is null))
                throw InvalidResponse("word-grant");
            if (receipt != 0 && !held)
                effect = pasting ? await pasteWritten(receipt) : new DeliveryEffectCopied();
            if (result.Editor is null && effect is DeliveryEffectCopied copied)
            {
                published = receipt;
                await Task.Yield();
                if (copied.Reason == CopyReason.ClipboardChanged || !copyCurrent(receipt))
                {
                    receipt = 0;
                    effect = new DeliveryEffectCopied(CopyReason.ClipboardChanged);
                }
            }
            if (result.DestinationSend is { } destinationSend)
                effect = new DeliveryEffectDestinationSent(Copied: receipt != 0, Send: destinationSend);
            if (!held) effectAt = TimingStart();
            var ack = effect is DeliveryEffectStopped ? DeliveryAck.Stopped :
                held ? DeliveryAck.Held : receipt == 0 ? DeliveryAck.Declined : DeliveryAck.Written;
            if (held) heldAt = Stopwatch.GetTimestamp();
            var flushed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            Task<JsonElement>? confirmation;
            int id;
            lock (Gate)
            {
                token.ThrowIfCancellationRequested();
                id = nextId;
                // Written itself sends the citation to an editor. Recheck after the clipboard wait.
                if (result.Editor is not null && !current(result))
                {
                    effect = new DeliveryEffectStopped();
                    ack = DeliveryAck.Stopped;
                }
                confirmation = result.Editor is null ? null : Expect(id, EngineMethods.PickerDeliver.Name);
                relay.Send(channel, JsonSerializer.SerializeToUtf8Bytes(ack, EngineContractJson.Default.DeliveryAck), flushed);
            }
            // Held must reach the engine before Word may insert a field.
            if (await Task.WhenAny(flushed.Task, Disconnected).WaitAsync(token) != flushed.Task)
                throw new IOException(SettingsDeclaration.Text("disconnected"));
            await flushed.Task;
            if (confirmation is not null)
            {
                if (ReplyResult(await confirmation.WaitAsync(token), id).ValueKind != JsonValueKind.True)
                    throw new IOException(SettingsDeclaration.Text("editorDeliveryUnconfirmed"));
            }
            return result;
        }

        PickerDeliverResult grant;
        try
        {
            grant = await WithinAsync(EngineMethods.PickerDeliver.DeadlineMs, cancellation, GrantAsync);
        }
        catch (IOException) when (held && !cancellation.IsCancellationRequested)
        {
            // Without an acknowledgement the held Word insertion never started.
            return DeliveryReceipt.Disconnected(effect, held);
        }
        catch (PickerRequestException error) when (effect is DeliveryEffectStopped && !error.ClosesConnection)
        {
            throw;
        }
        catch (IOException) when (effect is not DeliveryEffectWriteFailed && !cancellation.IsCancellationRequested)
        {
            return await RecoverAsync() ?? DisconnectedReceipt(effect, held);
        }
        catch (IOException error) when (!cancellation.IsCancellationRequested &&
            error is not PickerRequestException { ClosesConnection: false })
        {
            // No grant came, but the engine may already have sent the citation into an app.
            if (await RecoverAsync() is { } recorded)
                return recorded;
            throw;
        }
        if (grant.Editor is not null)
            return null;

        try
        {
            return await WithinAsync(EngineMethods.PickerDeliveryReceipt.DeadlineMs, cancellation, async token =>
            {
                WordInsertion? word = null;
                if (held)
                {
                    effect = new DeliveryEffectUnknown(PasteUncertainty.WordField);
                    word = await wordHeld!(grant, token);
                    effect = word switch
                    {
                        null => new DeliveryEffectStopped(),
                        WordInsertionWritten or WordInsertionWrittenWithWarning => new DeliveryEffectWordInserted(),
                        WordInsertionRefused or WordInsertionDamaged => new DeliveryEffectWriteFailed(),
                        _ => effect,
                    };
                    effectAt = TimingStart();
                    token.ThrowIfCancellationRequested();
                }
                var receipt = await ExchangeAsync(EngineMethods.PickerDeliveryReceipt, new PickerDeliveryReceiptRequest(request.Delivery, effect, word), token);
                Timing("effect-to-receipt", effectAt, held);
                if (receipt.Effect is DeliveryEffectCopied && !copyCurrent(published))
                {
                    var changed = new DeliveryEffectCopied(CopyReason.ClipboardChanged);
                    try
                    {
                        return await ExchangeAsync(EngineMethods.PickerDeliveryReceipt,
                            new PickerDeliveryReceiptRequest(request.Delivery, changed, null), token);
                    }
                    catch (IOException)
                    {
                        return LostCopy();
                    }
                }
                return receipt;
            }, held ? heldAt : null);
        }
        catch (IOException) when (!cancellation.IsCancellationRequested)
        {
            return await RecoverAsync() ?? DisconnectedReceipt(effect, held);
        }
    }

    private static readonly bool TimingEnabled = Environment.GetEnvironmentVariable("IBIS_PICKER_TIMING") == "1";

    internal static long? TimingStart() => TimingEnabled ? Stopwatch.GetTimestamp() : null;

    internal static void Timing(string phase, long? start, bool word)
    {
        if (!TimingEnabled || start is not long timestamp || phase is not ("return-to-grant" or "effect-to-receipt" or "input-to-rows")) return;
        var lane = word ? "word" : "standard";
        var elapsed = (long)Stopwatch.GetElapsedTime(timestamp).TotalMilliseconds;
        Console.Error.WriteLine($$"""{"event":"picker-timing","lane":"{{lane}}","phase":"{{phase}}","ms":{{elapsed}}}""");
    }

    private async Task GreetAsync(CancellationToken cancellation)
    {
        if (greeted || InterfaceLanguage == Language.EnUS)
            return;
        await WithinAsync(EngineMethods.PickerHello.DeadlineMs, cancellation,
            token => ExchangeAsync(EngineMethods.PickerHello, new PickerHelloRequest(InterfaceLanguage), token));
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
        catch (Exception) when (cancellation.IsCancellationRequested)
        {
            Stop();
            throw new OperationCanceledException(cancellation);
        }
        catch (Exception) when (deadline.IsCancellationRequested)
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
        Task<JsonElement> reply;
        int id;
        lock (Gate)
        {
            token.ThrowIfCancellationRequested();
            id = ++nextId;
            reply = Expect(id, method.Name);
            relay.Send(channel, Request(method, id, parameters));
        }
        return Read(ReplyResult(await reply.WaitAsync(token), id), method.Reply)
            ?? throw InvalidResponse("empty-result");
    }

    private Task<JsonElement> Expect(int id, string method)
    {
        if (closed || pending.Count >= 2) throw InvalidResponse("channel-closed");
        var completion = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        pending.Add(id, new(method, completion));
        return completion.Task;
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

    // A union without its tag is a malformed answer, though the serializer calls it unsupported.
    internal static T? Read<T>(JsonElement json, JsonTypeInfo<T> type)
    {
        try { return json.Deserialize(type); }
        catch (NotSupportedException error) { throw new JsonException(error.Message, error); }
    }

    internal static JsonElement ReplyResult(JsonElement response, long id)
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
                ? Read(data, EngineContractJson.Default.ShellError)
                : null;
            throw new PickerRequestException(number,
                refusal ?? throw InvalidResponse("missing-refusal"));
        }
        if (!response.TryGetProperty("result", out var result))
            throw InvalidResponse("missing-result");

        return result;
    }

    // Register the snapshot and pending library revision on the pipe reader.
    // An immediate event may already be buffered behind the reply.
    private void Receive(JsonElement frame)
    {
        if (frame.GetProperty("jsonrpc").GetString() != "2.0") throw InvalidResponse("jsonrpc");
        if (!frame.TryGetProperty("id", out var id))
        {
            if (frame.GetProperty("method").GetString() != "ibis/changed")
                throw InvalidResponse("notification");
            var change = Read(frame.GetProperty("params"), EngineContractJson.Default.Change)
                ?? throw InvalidResponse("change");
            Apply(change, live: true);
            return;
        }
        if (frame.TryGetProperty("method", out _) || !pending.TryGetValue(id.GetInt32(), out var turn)
            || frame.TryGetProperty("result", out var result) == frame.TryGetProperty("error", out _))
            throw InvalidResponse("reply-id");
        if (result.ValueKind != JsonValueKind.Undefined)
        {
            if (turn.Method == EngineMethods.ChangesSubscribe.Name)
            {
                var snapshot = Read(result, EngineMethods.ChangesSubscribe.Reply)
                    ?? throw InvalidResponse("snapshot");
                session = snapshot.Session ?? throw InvalidResponse("session");
                epoch = snapshot.Epoch;
                lock (jobLock) changeFailure = null;
                sequence = 0;
                foreach (var change in snapshot.Changes)
                    if (change.Sequence <= snapshot.Sequence) Apply(change);
                sequence = snapshot.Sequence;
            }
            else if (turn.Method == EngineMethods.LibraryOpen.Name)
            {
                loading?.TrySetCanceled();
                opening = result.GetProperty("revision").GetUInt64();
                var libraries = result.GetProperty("libraries");
                loading = libraries.GetArrayLength() > 0 && libraries[0].GetProperty("condition").GetString() == "loading"
                    ? new(TaskCreationOptions.RunContinuationsAsynchronously) : null;
            }
        }
        pending.Remove(id.GetInt32());
        turn.Reply.TrySetResult(frame.Clone());
    }

    private void Apply(Change change, bool live = false)
    {
        if (session is null || (change.Session is not null && change.Session != session)) return;
        if (change.Epoch != epoch)
        {
            if (desktopSubscribed) throw InvalidResponse("change-epoch");
            FailPreviews(InvalidResponse("change-epoch"));
            home?.Writer.TryWrite(null);
            Resync?.Invoke();
            return;
        }
        if (change.Sequence <= sequence) return;
        // Keep offers out of the queued events, even while the UI awaits a tray refresh.
        if (change.Event is EventQuoteOffer quote)
        {
            if (live && desktopSubscribed) Quotes.Update(quote);
            sequence = change.Sequence;
            return;
        }
        if (change.Event is EventResync) Quotes.Update(null);
        if (live && desktopSubscribed && change.Event is EventEditor editor)
            EditorChanged?.Invoke(editor.Request);
        if (live && desktopSubscribed && !changes.Writer.TryWrite(change))
            throw InvalidResponse("desktop-changes");
        switch (change.Event)
        {
            case EventLibrary when change.Session is null:
            case EventSettings when change.Session is null:
                SettingsChanged?.Invoke();
                break;
            case EventOpened opened when change.Session == session && change.Revision == opening &&
                opened.Opening.Revision == opening:
                loading?.TrySetResult(opened.Opening);
                break;
            case EventJob update when change.Session == session && change.Revision == update.Job.Id:
                home?.Writer.TryWrite(update.Job);
                break;
            case EventDelivery delivery when change.Session == session:
                DeliveryChanged?.Invoke(delivery);
                break;
            case EventResync:
                FailPreviews(InvalidResponse("change-resync"));
                home?.Writer.TryWrite(null);
                Resync?.Invoke();
                break;
            case EventPeek or EventSuggestion or EventPreview or EventPicker when change.Session == session:
                PublishChange(change);
                break;
        }
        sequence = change.Sequence;
    }

    internal static async Task<byte[]> ReadFrameAsync(Stream output)
    {
        const string prefix = "Content-Length: ";
        const int maxResponse = 16 * 1024 * 1024;
        var header = new byte[64];
        for (int i = 0; i < header.Length; i++)
        {
            await output.ReadExactlyAsync(header.AsMemory(i, 1));
            if (i < 3 || header[i - 3] != '\r' || header[i - 2] != '\n' || header[i - 1] != '\r' || header[i] != '\n')
                continue;

            string line = Encoding.ASCII.GetString(header, 0, i - 3);
            if (!line.StartsWith(prefix, StringComparison.Ordinal) ||
                !int.TryParse(line.AsSpan(prefix.Length), NumberStyles.None, CultureInfo.InvariantCulture, out int length) ||
                length is <= 0 or > maxResponse)
                break;

            var body = new byte[length];
            await output.ReadExactlyAsync(body);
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

    private void FailPreviews(IOException error)
    {
        lock (jobLock)
        {
            changeFailure = error;
            foreach (var completion in previewJobs.Values)
                completion.TrySetException(error);
        }
    }

    private void Stop()
    {
        lock (Gate)
        {
            if (closed) return;
            closed = true;
            Quotes.Update(null);
            relay.Detach(channel);
            var error = new IOException(SettingsDeclaration.Text("disconnected"));
            loading?.TrySetException(error);
            FailPreviews(error);
            home?.Writer.TryComplete();
            foreach (var turn in pending.Values) turn.Reply.TrySetException(error);
            pending.Clear();
            changes.Writer.TryComplete(error);
            disconnected.TrySetResult();
        }
    }

    public void Dispose() => Stop();
}
