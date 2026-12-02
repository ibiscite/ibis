using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace IbisPicker;

// These projections consume the existing picker method table. The engine owns
// ordering, highlighting and citation text, including the opaque ItemRef.
internal sealed record PickerOpen(PickerLibrary[] Libraries, PickerFormat[] Formats,
    string SearchGlyph, bool PasteEnabled, string CopyConfirmation, PickerState State)
{
    // One library today; the list leaves room for libraries searched together.
    public PickerLibrary? Library => Libraries.Length > 0 ? Libraries[0] : null;
}
internal sealed record PickerLibrary(string Condition, string Name);
internal sealed record PickerSettings(SettingsPreferences Preferences, string? Version, string[] LibraryExtensions, JsonElement[] Libraries);
internal sealed record SettingsPreferences(string SearchGlyph);
internal sealed record PickerNotice(string Kind, string Text);
internal enum PickerNoticeCopyReason { CopyOnly, PasteOff }
internal enum PickerNoticeSurface { CopyOnlyStatus }
internal sealed record PickerFormat(string Id, string Name);
internal sealed record PickerSection(PickerRow[] Rows);
internal sealed record PickerPreview(string Ticket, string ContentHash, string Text);
internal sealed record PickerAction(string Id, string Label, bool Enabled);
internal sealed record PickerEmpty(string Title);
internal sealed record PickerScreen(PickerAction[] Actions, PickerEmpty? Empty, string FormatName,
    string? FormatContext, string FormatAccessibilityLabel)
{
    public PickerAction Action(string id) => Actions.First(action => action.Id == id);
}
internal sealed record PickerState(
    string Query, string? Format, bool FormatHeld, PickerSection[] Sections, JsonElement Highlight,
    PickerPreview? Preview, string? CountLabel, PickerNotice? Notice, PickerScreen Screen)
{
    public PickerRow[] Rows => Sections.SelectMany(section => section.Rows).ToArray();
}

public sealed partial record PickerRow(JsonElement Id, string? Title, string[] Bylines, string? Year, string? CitationKey)
{
    public string? Byline => Bylines.FirstOrDefault();
    public string? DisplayTitle => string.IsNullOrWhiteSpace(Title) &&
        string.IsNullOrWhiteSpace(Byline) && string.IsNullOrWhiteSpace(Year)
            ? (string.IsNullOrWhiteSpace(CitationKey) ? "Untitled" : CitationKey)
            : Title;

    public override string ToString() => DisplayTitle ?? Byline ?? Year ?? "";

    public bool Matches(JsonElement item) =>
        item.ValueKind == Id.ValueKind && item.GetRawText() == Id.GetRawText();
}

internal sealed class PickerRequestException : IOException { }

// Each process holds an ordered picker connection. The daemon bridge keeps
// peer authentication and the build handshake in Rust on both pipe and socket.
internal sealed class PickerEngine : IDisposable
{
    private static readonly JsonSerializerOptions Wire = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        Converters =
        {
            new JsonStringEnumConverter<PickerNoticeCopyReason>(JsonNamingPolicy.KebabCaseLower, allowIntegerValues: false),
            new JsonStringEnumConverter<PickerNoticeSurface>(JsonNamingPolicy.KebabCaseLower, allowIntegerValues: false),
        },
    };
    // Allow less time for the local clipboard than the engine waits for an acknowledgement.
    private static readonly TimeSpan CopyGrantBudget = TimeSpan.FromSeconds(1);
    private sealed record CopyGrant(string Text, bool Paste);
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

    public Task<PickerOpen> OpenAsync(string? file, CancellationToken cancellation, bool reload = false, string language = "en-US") =>
        CallAsync<PickerOpen>("picker/open", new { file, language, reload }, cancellation);

    public Task<PickerState> ActAsync(object intent, CancellationToken cancellation) =>
        CallAsync<PickerState>("picker/act", intent, cancellation);

    public Task<PickerState> SetCopyPresentationAsync(PickerNoticeCopyReason copy, CancellationToken cancellation) =>
        ActAsync(new
        {
            intent = "presentation",
            presentation = new { copy, notice_surface = PickerNoticeSurface.CopyOnlyStatus, text_percent = 100 },
        }, cancellation);

    public Task<PickerSettings> ReadSettingsAsync(CancellationToken cancellation) =>
        CallAsync<PickerSettings>("settings/read", new { operation = "read" }, cancellation);

    // A Settings row sends its binding key and the value it shows.
    public Task<PickerSettings> SetPreferenceAsync(string key, object value, CancellationToken cancellation) =>
        CallAsync<PickerSettings>("settings/change", new { operation = "set", key, value }, cancellation);

    public Task<PickerSettings> ChooseLibraryAsync(string file, CancellationToken cancellation) =>
        CallAsync<PickerSettings>("settings/change", new { operation = "choose-file", file }, cancellation);

    public async Task<bool> CopyAsync(PickerPreview preview, Func<string, bool> write, CancellationToken cancellation)
    {
        long started = Stopwatch.GetTimestamp();
        var grant = await CallAsync<CopyGrant>("picker/deliver", new
        {
            preview.Ticket,
            preview.ContentHash,
            paste = false,
            delivery = Guid.NewGuid().ToString("N"),
        }, cancellation);

        bool copied = false;
        try
        {
            copied = !cancellation.IsCancellationRequested && Stopwatch.GetElapsedTime(started) < CopyGrantBudget &&
                !grant.Paste && !string.IsNullOrEmpty(grant.Text) && !grant.Text.Contains('\0') && write(grant.Text);
            return copied;
        }
        finally
        {
            await WriteFrameAsync(copied, cancellation);
        }
    }

    private async Task<T> CallAsync<T>(string method, object parameters, CancellationToken cancellation) where T : class
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        deadline.CancelAfter(TimeSpan.FromSeconds(20));
        // Closing the child also unblocks a redirected pipe read on Windows.
        using var abort = deadline.Token.Register(Stop);

        int id = ++nextId;
        await WriteFrameAsync(new { jsonrpc = "2.0", id, method, @params = parameters }, deadline.Token);

        using var response = JsonDocument.Parse(await ReadFrameAsync(deadline.Token));
        if (!response.RootElement.TryGetProperty("id", out var replyId) ||
            replyId.ValueKind != JsonValueKind.Number || !replyId.TryGetInt32(out int receivedId) || receivedId != id)
            throw new IOException("Ibis engine returned a reply for a different turn.");
        if (response.RootElement.TryGetProperty("error", out _))
            throw new PickerRequestException();
        if (!response.RootElement.TryGetProperty("result", out var result))
            throw new IOException("Ibis engine did not return a picker result.");

        return result.Deserialize<T>(Wire) ?? throw new IOException("Ibis engine returned an empty picker result.");
    }

    private async Task WriteFrameAsync<T>(T message, CancellationToken cancellation)
    {
        byte[] body = JsonSerializer.SerializeToUtf8Bytes(message, Wire);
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
