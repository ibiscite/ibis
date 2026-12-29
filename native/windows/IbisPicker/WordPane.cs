using System.Diagnostics;
using System.Text.Json;

namespace IbisPicker;

/// <summary>
/// The Ibis pane in Word: the engine sets it up,
/// and the app runs <c>ibis word serve</c> for as long as it runs, so nobody needs a
/// terminal. The server stops when its standard input closes, so it ends with the
/// app even after a crash.
/// </summary>
internal static class WordPane
{
    private static readonly string Program = Path.Combine(AppContext.BaseDirectory, "ibis.exe");
    private static readonly object Gate = new();
    private static Process? server;
    private static Task started = Task.CompletedTask;

    internal static void StartServer()
    {
        lock (Gate)
        {
            if (server is { HasExited: false })
                return;
            try
            {
                var start = new ProcessStartInfo(Program)
                {
                    RedirectStandardInput = true,
                    RedirectStandardOutput = true,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                };
                start.ArgumentList.Add("word");
                start.ArgumentList.Add("serve");
                start.ArgumentList.Add("--with-app");
                // The pane speaks the app's interface language.
                start.ArgumentList.Add("--language");
                start.ArgumentList.Add(LanguageConverter.Wire(SettingsDeclaration.Language));
                // The redirected input stays open while the app runs.
                server = Process.Start(start);
                if (server is { } child)
                {
                    var startup = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                    started = startup.Task;
                    _ = WatchServerAsync(child, startup);
                }
            }
            catch (Exception error) when (error is System.ComponentModel.Win32Exception or IOException
                or InvalidOperationException)
            {
                server = null;
            }
        }
    }

    internal static Task StartAndWaitAsync()
    {
        lock (Gate)
        {
            StartServer();
            return started;
        }
    }

    private static async Task WatchServerAsync(Process child, TaskCompletionSource signal)
    {
        string? status = null;
        try
        {
            using var startup = new CancellationTokenSource(EngineMethods.PickerDeliveryReceipt.DeadlineMs);
            var output = child.StandardOutput;
            string? header = await output.ReadLineAsync(startup.Token);
            if (header is not null && header.StartsWith("Content-Length: ", StringComparison.Ordinal) &&
                int.TryParse(header.AsSpan(16), out int size) && size is > 0 and <= 32 &&
                await output.ReadLineAsync(startup.Token) == "")
            {
                char[] body = new char[size];
                await output.ReadBlockAsync(body.AsMemory(), startup.Token);
                status = JsonSerializer.Deserialize<string>(new string(body));
            }
            signal.TrySetResult();
            if (status == "unavailable") return;
            if (status == "ready") await child.WaitForExitAsync();
        }
        catch (Exception error) when (error is IOException or OperationCanceledException or
            InvalidOperationException or JsonException)
        {
            // A stopped or superseded child is checked under Gate below.
        }
        finally { signal.TrySetResult(); }
        await Task.Delay(TimeSpan.FromSeconds(5));
        lock (Gate)
        {
            if (server != child) return;
            StopServer();
            StartServer();
        }
    }

    internal static void StopServer()
    {
        lock (Gate)
        {
            try
            {
                server?.StandardInput.Close();
                if (server is { HasExited: false })
                    server.Kill();
            }
            catch (Exception error) when (error is InvalidOperationException or System.ComponentModel.Win32Exception
                or IOException)
            {
                // It already stopped: closing the input of a process that died breaks the pipe.
            }
            server?.Dispose();
            server = null;
        }
    }

    internal static void RestartServer()
    {
        StopServer();
        StartServer();
    }

    /// <summary>The receipt the picker gives for a paste held for Word: nothing was written yet, and the citation
    /// goes in as a live field after delivery.</summary>
    internal const uint Held = PickerEngine.WordHeld;

    /// <summary>The citation the cursor is in, for the picker to open on. The helper only reads: without a citation
    /// on its input it ends after this line.</summary>
    internal static async Task<string?> CitationHereAsync(nint window, string? documentDigest, CancellationToken cancellation)
    {
        var (_, output, _) = await RunAsync("", cancellation, WordArguments(window, documentDigest, "--offer-citation"));
        try
        {
            using var offer = JsonDocument.Parse(output);
            return offer.RootElement.TryGetProperty("citation", out var citation) ? citation.GetString() : null;
        }
        catch (Exception error) when (error is JsonException or InvalidOperationException)
        {
            return null;
        }
    }

    private static string[] WordArguments(nint window, string? documentDigest, params string[] more)
    {
        // Word's COM property exposes the HWND as a signed 32-bit integer.
        string hwnd = unchecked((int)window).ToString(System.Globalization.CultureInfo.InvariantCulture);
        string[] document = documentDigest is null ? [] : ["--document-digest", documentDigest];
        return ["word", "insert", "--with-app", "--window-handle", hwnd, .. document, .. more];
    }

    /// <summary>What the helper answered. Without an answer Word may or may not have written it.</summary>
    internal static async Task<WordInsertion> InsertAsync(PickerWordCitation citation, nint window,
        string? documentDigest, CancellationToken cancellation)
    {
        string input = JsonSerializer.Serialize(citation, EngineContractJson.Default.PickerWordCitation);
        var (_, output, _) = await RunAsync(input, cancellation, WordArguments(window, documentDigest));
        try
        {
            return JsonSerializer.Deserialize(output, EngineContractJson.Default.WordInsertion) ?? new WordInsertionUnconfirmed();
        }
        catch (JsonException)
        {
            return new WordInsertionUnconfirmed();
        }
    }

    /// <summary>A picker command on the front Word document. A bibliography in a document with no style yet, and a
    /// restyle, use the picker's format. Returns the command's own report, or its sentence when it fails.</summary>
    internal static async Task<string> DocumentAsync(PickerActionId id, string? format)
    {
        var arguments = new List<string> { "word", id == PickerActionId.WordBibliography ? "bibliography" : "refresh" };
        if (id != PickerActionId.WordRefresh && format is not null)
            arguments.AddRange(["--style", format]);
        var (status, output, errors) = await RunAsync([.. arguments]);
        if (status != 0)
            return Explain(errors) ?? SettingsDeclaration.Text("picker-word-not-done");
        string report = string.Join(' ', output.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries));
        return report.Length == 0 ? SettingsDeclaration.Text("picker-word-done") : report;
    }

    /// <summary>The command's own sentence, without the program's name in front.</summary>
    private static string? Explain(string errors)
    {
        string? last = errors.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).LastOrDefault();
        return last is null ? null : last.StartsWith("ibis: ", StringComparison.Ordinal) ? last[6..] : last;
    }

    private static async Task<(int Status, string Output, string Errors)> RunAsync(params string[] arguments)
    {
        using var deadline = new CancellationTokenSource(PublicDeadlines.Fields);
        try
        {
            var result = await RunAsync("", deadline.Token, arguments);
            if (!deadline.IsCancellationRequested) return result;
        }
        catch (OperationCanceledException) when (deadline.IsCancellationRequested) { }
        return (-1, "", SettingsDeclaration.Text("timedOut"));
    }

    private static async Task<(int Status, string Output, string Errors)> RunAsync(string input, CancellationToken cancellation,
        params string[] arguments)
    {
        try
        {
            var start = new ProcessStartInfo(Program)
            {
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            foreach (string argument in arguments)
                start.ArgumentList.Add(argument);
            using var process = Process.Start(start);
            if (process is null)
                return (-1, "", "");
            using var abort = cancellation.Register(() =>
            {
                try { if (!process.HasExited) process.Kill(entireProcessTree: true); }
                catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
            });
            await process.StandardInput.WriteAsync(input.AsMemory(), cancellation);
            process.StandardInput.Close();
            var output = process.StandardOutput.ReadToEndAsync(cancellation);
            var errors = process.StandardError.ReadToEndAsync(cancellation);
            await process.WaitForExitAsync(cancellation);
            return (process.ExitCode, await output, await errors);
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or IOException or InvalidOperationException)
        {
            return (-1, "", "");
        }
    }
}
