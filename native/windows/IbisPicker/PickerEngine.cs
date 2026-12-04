using System.Buffers;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Json;

namespace IbisPicker;

// The contract types are generated in EngineContract.g.cs. The engine owns
// ordering, highlighting and citation text, including the opaque ItemRef.
public sealed partial record PickerScreen
{
    internal PickerAction Action(PickerActionId id) => Actions.First(action => action.Id == id);
}

public sealed partial record PickerState
{
    public PickerRow[] Rows => Sections.SelectMany(section => section.Rows).ToArray();
}

public sealed partial record PickerRow
{
    public string? Byline => Bylines.FirstOrDefault();
    public string? DisplayTitle => string.IsNullOrWhiteSpace(Title) &&
        string.IsNullOrWhiteSpace(Byline) && string.IsNullOrWhiteSpace(Year)
            ? (string.IsNullOrWhiteSpace(CitationKey) ? "Untitled" : CitationKey)
            : Title;
    public string? SourceMark => SearchRow?.Candidates is { Length: > 1 } candidates
        ? string.Join(" · ", candidates.DistinctBy(candidate => candidate.LibraryId).Select(candidate => candidate.SourceLabel))
        : null;

    public override string ToString() => DisplayTitle ?? Byline ?? Year ?? "";
}

/// <summary>The engine refused a request with this JSON-RPC error code.</summary>
internal sealed class PickerRequestException(int code, CitationError? citationError = null) : IOException
{
    public int Code { get; } = code;
    public CitationError? CitationError { get; } = citationError;
}

// Each process holds an ordered picker connection. The daemon bridge keeps
// peer authentication and the build handshake in Rust on both pipe and socket.
internal sealed class PickerEngine : IDisposable
{
    // Allow less time for the local clipboard than the engine waits for an acknowledgement.
    private static readonly TimeSpan CopyGrantBudget = TimeSpan.FromSeconds(1);
    private readonly Process process;
    private readonly Stream input;
    private readonly BufferedStream output;
    private int nextId;

    public PickerEngine(string program, bool useDaemon)
    {
        var start = new ProcessStartInfo(program)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        start.ArgumentList.Add(useDaemon ? "__picker_daemon" : "__picker_stdio");
        process = Process.Start(start) ?? throw new IOException("Ibis engine could not be started.");
        input = process.StandardInput.BaseStream;
        output = new BufferedStream(process.StandardOutput.BaseStream);
    }

    public Task<PickerOpenResult> OpenAsync(string? file, CancellationToken cancellation, bool reload = false, Language language = Language.EnUS) =>
        CallAsync(EngineMethods.PickerOpen, new PickerOpenRequest(Language: language, File: file, Reload: reload), cancellation);

    public Task<PickerState> ActAsync(PickerIntent intent, CancellationToken cancellation) =>
        CallAsync(EngineMethods.PickerAct, intent, cancellation);

    public Task<PickerState> SetCopyPresentationAsync(PickerNoticeCopyReason copy, CancellationToken cancellation) =>
        ActAsync(new PickerIntentPresentation(new PickerPresentation(TextPercent: 100, Copy: copy,
            NoticeSurface: PickerNoticeSurface.CopyOnlyStatus)), cancellation);

    public Task<SettingsResult> ReadSettingsAsync(CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsRead, new SettingsReadRequestRead(), cancellation);

    // A Settings row sends its preference key and the value it shows.
    public Task<SettingsResult> SetPreferenceAsync(SettingsPreference key, PreferenceValue value, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsChange, new SettingsChangeRequestSet(key, value), cancellation);

    public Task<SettingsResult> ChooseLibraryAsync(string file, CancellationToken cancellation) =>
        CallAsync(EngineMethods.SettingsChange, new SettingsChangeRequestChooseFile(file), cancellation);

    public async Task<bool> CopyAsync(PickerPreviewResult preview, Func<string, bool> write, CancellationToken cancellation)
    {
        long started = Stopwatch.GetTimestamp();
        var grant = await CallAsync(EngineMethods.PickerDeliver, new PickerDeliverRequest(
            ContentHash: preview.ContentHash, Delivery: Guid.NewGuid().ToString("N"), Paste: false, Ticket: preview.Ticket), cancellation);

        bool copied = false;
        try
        {
            copied = !cancellation.IsCancellationRequested && Stopwatch.GetElapsedTime(started) < CopyGrantBudget &&
                !grant.Paste && !string.IsNullOrEmpty(grant.Text) && !grant.Text.Contains('\0') && write(grant.Text);
            return copied;
        }
        finally
        {
            await WriteFrameAsync(copied ? "true"u8.ToArray() : "false"u8.ToArray(), cancellation);
        }
    }

    private async Task<TReply> CallAsync<TParams, TReply>(EngineMethod<TParams, TReply> method, TParams parameters,
        CancellationToken cancellation)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        deadline.CancelAfter(TimeSpan.FromSeconds(20));
        // Closing the child also unblocks a redirected pipe read on Windows.
        using var abort = deadline.Token.Register(Stop);

        int id = ++nextId;
        await WriteFrameAsync(Request(method, id, parameters), deadline.Token);
        return Reply(method, id, await ReadFrameAsync(deadline.Token));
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
        if (response.RootElement.ValueKind != JsonValueKind.Object ||
            !response.RootElement.TryGetProperty("id", out var replyId) ||
            replyId.ValueKind != JsonValueKind.Number || !replyId.TryGetInt64(out long receivedId) || receivedId != id)
            throw new IOException("Ibis engine returned a reply for a different turn.");
        if (response.RootElement.TryGetProperty("error", out var error))
        {
            if (error.ValueKind != JsonValueKind.Object || !error.TryGetProperty("code", out var code) ||
                code.ValueKind != JsonValueKind.Number || !code.TryGetInt32(out int number))
                throw new IOException("Ibis engine returned an invalid error code.");
            var citationError = error.TryGetProperty("data", out var data) && data.ValueKind == JsonValueKind.Object &&
                data.TryGetProperty("citation_error", out var cause) && cause.ValueKind == JsonValueKind.String
                    ? CitationErrorConverter.Parse(cause.GetString())
                    : null;
            throw new PickerRequestException(number, citationError);
        }
        if (!response.RootElement.TryGetProperty("result", out var result))
            throw new IOException("Ibis engine did not return a picker result.");

        return result.Deserialize(method.Reply) ?? throw new IOException("Ibis engine returned an empty picker result.");
    }

    private async Task WriteFrameAsync(byte[] body, CancellationToken cancellation)
    {
        byte[] header = Encoding.ASCII.GetBytes(FormattableString.Invariant($"Content-Length: {body.Length}\r\n\r\n"));
        await input.WriteAsync(header, cancellation);
        await input.WriteAsync(body, cancellation);
        await input.FlushAsync(cancellation);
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

        throw new IOException("Ibis engine returned an invalid frame.");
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
