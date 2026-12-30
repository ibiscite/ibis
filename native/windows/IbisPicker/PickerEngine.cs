using System.Buffers;
using System.Runtime.InteropServices;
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
    internal bool AllowsCommand(HomeLibraryQuery current, UndoOffer? requested, UndoOffer? offered) =>
        requested is null ? IsCurrent(current) : requested.Change == offered?.Change;
}

// The contract types are generated in EngineContract.g.cs. The engine owns
// ordering, highlighting and citation text, including the opaque ItemRef.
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

// The engine can replace or withdraw a quote while Explorer is tracking a menu.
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

// One native session per client. Only its worker opens, sends and closes.
// Cancellation and the last check before a paste may race a send.
internal sealed class PickerEngine : IDisposable
{
    private const string Lib = "ibis_native_ffi";
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct Utf8(nint Data, nuint Length);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void Frame(nint context, byte kind, nint data, nuint length);
    private static readonly Frame OnFrame = Receive;
    private static int saves, failedSaves;
    /// <summary>A request of any window that may change something has no answer yet. Quit waits for it.</summary>
    internal static bool Saving => Volatile.Read(ref saves) > 0;
    internal static int FailedSaves => Volatile.Read(ref failedSaves);

    /// <summary>Hold Quit from before the first wait of a save until its answer.</summary>
    internal static async Task<T> HoldAsync<T>(Func<Task<T>> save)
    {
        Interlocked.Increment(ref saves);
        try { return await save(); }
        catch
        {
            Interlocked.Increment(ref failedSaves);
            throw;
        }
        finally { Interlocked.Decrement(ref saves); }
    }

    /// <summary>Library jobs that write what is nowhere else yet. Checks and exports can be asked for again.</summary>
    internal static bool Saves(HomeWork work) =>
        work is HomeWorkLibraryChange { Change: not (HomeLibraryChangeReadIntake or HomeLibraryChangeReadMerge) }
            or HomeWorkCard { Act: CardActPress } or HomeWorkUndoRename;
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint ibis_link_open(Utf8 program, Utf8 config);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte ibis_link_on_frame(nint link, Frame callback, nint context);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte ibis_link_send(nint link, nint bytes, nuint length);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte ibis_link_private(nint link);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte ibis_link_alive(nint link);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void ibis_link_cancel(nint link);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void ibis_link_close(nint link);

    private readonly object gate = new();
    private readonly Channel<Action> turns = Channel.CreateBounded<Action>(256);
    private nint link;
    private volatile IOException? failure;
    private bool openingLibrary;
    private JsonElement reply;
    internal bool IsPrivate { get; private set; }
    internal bool Running
    {
        get
        {
            lock (gate)
                return failure is null && link != 0 && ibis_link_alive(link) == 1;
        }
    }
    private readonly TaskCompletionSource disconnected = new(TaskCreationOptions.RunContinuationsAsynchronously);
    internal Task Disconnected => disconnected.Task;
    private volatile TaskCompletionSource<PickerOpenResult>? loading;
    private ulong opening;
    private readonly Dictionary<ulong, TaskCompletionSource<PreviewWireReply>> previewJobs = [];
    internal event Action<Event>? Changed;

    internal Task<PreviewWireReply> PreviewCompletion(ulong job)
    {
        lock (gate)
        {
            if (failure is { } error)
                return Task.FromException<PreviewWireReply>(error);
            return Job(job).Task;
        }
    }

    internal void ForgetPreview(ulong job)
    {
        lock (gate)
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

    internal void PublishChange(Event change)
    {
        if (change is EventPreview preview)
        {
            lock (gate)
                if (failure is null) Job(preview.Job).TrySetResult(preview.Reply);
        }
        else
            Changed?.Invoke(change);
    }
    private volatile Channel<HomeJobState>? home;
    public Task<PickerOpenResult>? LibraryChange => loading?.Task;
    private Task? subscription;
    internal event Action? SettingsChanged;
    internal event Action<string?>? EditorChanged;
    /// <summary>The checked document, or a bibliography behind it, was saved again.</summary>
    internal event Action<string>? DocumentSaved;
    internal event Action? LibrarySaved;
    internal Language InterfaceLanguage { get; }
    private int nextId;
    private bool greeted;

    public PickerEngine(string program, Language interfaceLanguage = Language.EnUS)
    {
        InterfaceLanguage = interfaceLanguage;
        _ = Task.Run(() => WorkAsync(program));
    }

    internal Task EnsureSubscribedAsync(CancellationToken cancellation)
    {
        lock (gate)
            return subscription ??= this.ChangesSubscribeAsync(new Subscribe(), cancellation);
    }

    private static unsafe nint Open(string program)
    {
        var path = Encoding.UTF8.GetBytes(Path.GetFullPath(program));
        fixed (byte* p = path)
            return ibis_link_open(new((nint)p, (nuint)path.Length), default);
    }

    private async Task WorkAsync(string program)
    {
        var context = GCHandle.Alloc(this);
        nint handle = 0;
        try
        {
            handle = Open(program);
            if (handle == 0 || ibis_link_on_frame(handle, OnFrame, GCHandle.ToIntPtr(context)) != 1)
                throw new IOException(SettingsDeclaration.Text("noEngine"));
            IsPrivate = ibis_link_private(handle) == 1;
            lock (gate)
            {
                if (failure is not null) return;
                link = handle;
            }
            await foreach (var turn in turns.Reader.ReadAllAsync())
                turn();
        }
        catch (Exception error)
        {
            Stop(error as IOException ?? new IOException(SettingsDeclaration.Text("noEngine"), error));
        }
        finally
        {
            // No later cancel or liveness check can borrow the retired handle.
            lock (gate) link = 0;
            while (turns.Reader.TryRead(out var turn)) turn();
            if (handle != 0) ibis_link_close(handle);
            context.Free();
        }
    }

    /// <summary>This run of the picker app, so the engine keeps what was cited since it started (Reference List).</summary>
    private static readonly string AppRun = Guid.NewGuid().ToString("N");

    /// <summary>Open the library for one showing of the picker, for the app in front when it showed.</summary>
    public Task<PickerOpenResult> OpenAsync(string? file, CancellationToken cancellation, bool reload = false, Language language = Language.EnUS,
        string? app = null, string? identity = null, string? site = null, bool resume = false, bool? summoned = null,
        string? editor = null, PickerPresentation? presentation = null, PickerHistoryDocument? historyDocument = null,
        string? writerToken = null, PickerChoose? choose = null)
    {
        return this.LibraryOpenAsync(new PickerOpenRequest(Choose: choose, Language: language, App: app, AppRun: editor is null ? AppRun : null, Editor: editor, File: file, Identity: identity,
            HistoryDocument: editor is null ? historyDocument : null, WriterToken: editor is null ? writerToken : null, Presentation: presentation,
            Reload: reload, Resume: editor is null && resume, Site: site, Summoned: summoned), cancellation);
    }

    private volatile bool desktopSubscribed;
    internal DesktopQuotes Quotes { get; } = new();
    private readonly Channel<Event> changes = Channel.CreateBounded<Event>(16);

    public async IAsyncEnumerable<Event> DesktopChanges([System.Runtime.CompilerServices.EnumeratorCancellation] CancellationToken cancellation)
    {
        desktopSubscribed = true;
        await this.ChangesSubscribeAsync(new Subscribe(Desktop: true), cancellation);
        await foreach (var change in changes.Reader.ReadAllAsync(cancellation))
            yield return change;
    }

    public Task<SystemActionResult> SystemActionAsync(SystemAction action, CancellationToken cancellation, string? file = null) =>
        CallAsync(EngineMethods.SystemAction, new SystemActionRequest(action, InterfaceLanguage, file), cancellation);

    public Task<ProjectUndoResult> UndoProjectAppendAsync(UndoOffer append, CancellationToken cancellation) =>
        this.PickerProjectUndoAsync(new ProjectUndoRequest(InterfaceLanguage, append.Change), cancellation);

    public Task<HomeJobState> RunHomeAsync(HomeWork work, HomeBasis? basis, CancellationToken closing,
        Action<HomeJobState>? draw = null, CancellationToken cancel = default, string? libraryFile = null)
    {
        Task<HomeJobState> Run() => RunHomeJobAsync(work, basis, closing, draw, cancel, libraryFile);
        return Saves(work) ? HoldAsync(Run) : Run();
    }

    private async Task<HomeJobState> RunHomeJobAsync(HomeWork work, HomeBasis? basis, CancellationToken closing,
        Action<HomeJobState>? draw, CancellationToken cancel, string? libraryFile)
    {
        await EnsureSubscribedAsync(closing);
        // Register before sending the request. A fast job can finish before
        // the UI thread resumes from the start reply.
        var updates = Channel.CreateBounded<HomeJobState>(new BoundedChannelOptions(1)
        {
            FullMode = BoundedChannelFullMode.DropOldest
        });
        lock (gate)
        {
            if (failure is not null) throw failure;
            if (home is not null) throw InvalidResponse("home-busy");
            home = updates;
        }
        try
        {
            var request = new HomeStartRequest(InterfaceLanguage, work, basis, libraryFile);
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
                if (next.Id == job.Id) job = next;
            }
            return job;
        }
        finally
        {
            lock (gate) home = null;
        }
    }

    internal Task TellAsync<TParams>(EngineMethod<TParams, PickerHeard> method, TParams parameters, CancellationToken cancellation) =>
        CallAsync(method, parameters, cancellation);

    internal Task<TReply> CallAsync<TParams, TReply>(EngineMethod<TParams, TReply> method, TParams parameters,
        CancellationToken cancellation) =>
        // What may not be sent twice may change something.
        method.Resend ? ExchangeAsync(method, parameters, cancellation)
            : HoldAsync(() => ExchangeAsync(method, parameters, cancellation));

    private async Task<TReply> ExchangeAsync<TParams, TReply>(EngineMethod<TParams, TReply> method, TParams parameters,
        CancellationToken cancellation)
    {
        var result = new TaskCompletionSource<TReply>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var abort = cancellation.Register(() => Stop());
        if (!turns.Writer.TryWrite(Exchange))
        {
            cancellation.ThrowIfCancellationRequested();
            Stop(InvalidResponse("request-limit"));
            throw failure!;
        }
        return await result.Task.ConfigureAwait(false);

        void Exchange()
        {
            try
            {
                cancellation.ThrowIfCancellationRequested();
                if (!greeted && InterfaceLanguage != Language.EnUS)
                {
                    Send(EngineMethods.PickerHello, new PickerHelloRequest(InterfaceLanguage));
                    greeted = true;
                }
                result.TrySetResult(Send(method, parameters));
            }
            catch (Exception error)
            {
                if (error is not PickerRequestException { ClosesConnection: false })
                    Stop(error as IOException);
                if (cancellation.IsCancellationRequested) result.TrySetCanceled(cancellation);
                else result.TrySetException(error);
            }
        }
    }

    private unsafe TReply Send<TParams, TReply>(EngineMethod<TParams, TReply> method, TParams parameters)
    {
        int id = ++nextId;
        byte[] bytes = Request(method, id, parameters);
        lock (gate)
        {
            if (failure is not null) throw failure;
            openingLibrary = method.Name == EngineMethods.LibraryOpen.Name;
            reply = default;
        }
        byte status;
        fixed (byte* p = bytes)
            status = ibis_link_send(link, (nint)p, (nuint)bytes.Length);
        if (status == 2)
            throw new PickerRequestException(-32007, new ShellError(ErrorCode.TimedOut, SettingsDeclaration.Text("timedOut")));
        if (status == 3) throw InvalidResponse("request");
        if (status != 0) throw failure ?? new IOException(SettingsDeclaration.Text("disconnected"));
        JsonElement response;
        lock (gate)
        {
            response = reply;
            reply = default;
        }
        return Read(ReplyResult(response, id), method.Reply) ?? throw InvalidResponse("empty-result");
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

    // The reader lends bytes only until return. Record the opening here, before
    // an immediately following change. UI observers only enqueue their work.
    private static unsafe void Receive(nint context, byte kind, nint data, nuint length)
    {
        PickerEngine? client = null;
        try
        {
            client = (PickerEngine)GCHandle.FromIntPtr(context).Target!;
            if (kind == 0)
            {
                client.Stop();
                return;
            }
            var frame = JsonElement.Parse(new ReadOnlySpan<byte>((void*)data, checked((int)length)));
            if (kind == 1) client.AcceptReply(frame);
            else if (kind == 2)
                client.Apply(Read(frame.GetProperty("params"), EngineContractJson.Default.Event)
                    ?? throw InvalidResponse("change"));
            else throw InvalidResponse("kind");
        }
        catch (Exception error)
        {
            // Even a failing observer must never unwind across the C ABI.
            try { client?.Stop(new IOException(SettingsDeclaration.Text("invalidFrame"), error)); }
            catch { }
        }
    }

    private void AcceptReply(JsonElement frame)
    {
        lock (gate)
        {
            if (failure is not null) return;
            reply = frame;
            if (!openingLibrary || !frame.TryGetProperty("result", out var result)) return;
            loading?.TrySetCanceled();
            opening = result.GetProperty("revision").GetUInt64();
            var libraries = result.GetProperty("libraries");
            loading = libraries.GetArrayLength() > 0 && libraries[0].GetProperty("condition").GetString() == "loading"
                ? new(TaskCreationOptions.RunContinuationsAsynchronously) : null;
        }
    }

    private void Apply(Event change)
    {
        if (desktopSubscribed)
        {
            // Keep offers out of the queued events, even while the UI awaits a tray refresh.
            if (change is EventQuoteOffer quote)
            {
                lock (gate)
                    if (failure is null) Quotes.Update(quote);
                return;
            }
            if (change is EventEditor editor)
                EditorChanged?.Invoke(editor.Request);
            if (!changes.Writer.TryWrite(change))
                throw InvalidResponse("desktop-changes");
        }
        switch (change)
        {
            case EventSettings:
                SettingsChanged?.Invoke();
                break;
            case EventOpened opened when opened.Opening.Revision == opening:
                loading?.TrySetResult(opened.Opening);
                break;
            case EventDocument saved:
                DocumentSaved?.Invoke(saved.Path);
                break;
            case EventLibrary:
                LibrarySaved?.Invoke();
                break;
            case EventJob update:
                home?.Writer.TryWrite(update.Job);
                break;
            case EventScene or EventTask or EventPreview:
                PublishChange(change);
                break;
        }
    }

    // Keep the protocol failure available for diagnostics without exposing reply contents.
    private static IOException InvalidResponse(string reason)
    {
        var error = new PickerRequestException(-32600,
            new ShellError(ErrorCode.BadInput, SettingsDeclaration.Text("invalidFrame")), invalidFrame: true);
        error.Data["reason"] = reason;
        return error;
    }

    private void Stop(IOException? reason = null)
    {
        lock (gate)
        {
            if (failure is not null) return;
            failure = reason ?? new IOException(SettingsDeclaration.Text("disconnected"));
            turns.Writer.TryComplete();
            if (link != 0) ibis_link_cancel(link);
            Quotes.Update(null);
            loading?.TrySetException(failure);
            foreach (var completion in previewJobs.Values) completion.TrySetException(failure);
            previewJobs.Clear();
            home?.Writer.TryComplete();
            changes.Writer.TryComplete(failure);
            disconnected.TrySetResult();
        }
    }

    public void Dispose() => Stop();
}
