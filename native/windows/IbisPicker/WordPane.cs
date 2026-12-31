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
    private static readonly System.Text.UTF8Encoding Utf8 = new(encoderShouldEmitUTF8Identifier: false);
    private static Process? server;
    private static Task started = Task.CompletedTask;

    private static Process? Start(string[] arguments, bool readErrors = false)
    {
        var start = new ProcessStartInfo(Program)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = readErrors,
            // The helper speaks UTF-8. Windows would read its answers in the
            // computer's old code page and return a changed citation.
            StandardInputEncoding = Utf8,
            StandardOutputEncoding = Utf8,
            StandardErrorEncoding = readErrors ? Utf8 : null,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        foreach (string argument in arguments) start.ArgumentList.Add(argument);
        return Process.Start(start);
    }

    internal static void StartServer()
    {
        lock (Gate)
        {
            if (server is { HasExited: false })
                return;
            try
            {
                // The redirected input stays open while the app runs.
                server = Start(["word", "serve", "--with-app", "--language", LanguageConverter.Wire(SettingsDeclaration.Language)]);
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
            using var startup = new CancellationTokenSource(EngineMethods.PickerDone.DeadlineMs);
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

    private static string[] WordArguments(nint window, string? documentDigest, params string[] more)
    {
        // Word's COM property exposes the HWND as a signed 32-bit integer.
        string hwnd = unchecked((int)window).ToString(System.Globalization.CultureInfo.InvariantCulture);
        string[] document = documentDigest is null ? [] : ["--document-digest", documentDigest];
        return ["word", "insert", "--with-app", "--window-handle", hwnd, .. document, .. more];
    }

    /// <summary>
    /// The offering helper keeps its document while focus changes refresh its baseline.
    /// </summary>
    internal sealed class Reader(Process process) : IDisposable
    {
        internal PickerDocument Document { get; private set; } = new PickerDocumentUnavailable();
        private bool disposed;

        /// <summary>The first line is the offer. The helper then waits for the citation.</summary>
        internal async Task<bool> ReadAsync(CancellationToken cancellation)
        {
            if (await process.StandardOutput.ReadLineAsync(cancellation) is not { } line) return false;
            Document = ReadOffer(line);
            return true;
        }

        private Task? pending;
        internal bool Refreshed => pending is not null;
        internal void Baseline() => pending = RefreshAsync(pending);

        private async Task RefreshAsync(Task? previous)
        {
            if (previous is not null) await previous;
            await process.StandardInput.WriteAsync("B");
            await process.StandardInput.FlushAsync();
        }

        /// <summary>What the helper answered. Without an answer Word may or may not have written it.</summary>
        internal async Task<WordInsertion> InsertAsync(PickerWordCitation citation, CancellationToken cancellation)
        {
            try
            {
                if (pending is not null) await pending;
                string input = JsonSerializer.Serialize(citation, EngineContractJson.Default.PickerWordCitation);
                using var abort = cancellation.Register(Dispose);
                await process.StandardInput.WriteAsync(input.AsMemory(), cancellation);
                process.StandardInput.Close();
                string output = await process.StandardOutput.ReadToEndAsync(cancellation);
                return JsonSerializer.Deserialize(output, EngineContractJson.Default.WordInsertion) ?? new WordInsertionUnconfirmed();
            }
            catch (Exception error) when (error is JsonException or IOException or InvalidOperationException)
            {
                return new WordInsertionUnconfirmed();
            }
            finally { Dispose(); }
        }

        public void Dispose()
        {
            lock (process)
            {
                if (disposed) return;
                disposed = true;
                try { if (!process.HasExited) process.Kill(entireProcessTree: true); }
                catch (Exception error) when (error is InvalidOperationException or System.ComponentModel.Win32Exception) { }
                process.Dispose();
            }
        }
    }

    internal static async Task<Reader?> ReadAsync(nint window, string? digest, CancellationToken cancellation)
    {
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        limit.CancelAfter(TimeSpan.FromSeconds(4));
        Reader? reader = null;
        try
        {
            if (Start(WordArguments(window, digest, "--offer-citation")) is not { } process) return null;
            reader = new Reader(process);
            if (await reader.ReadAsync(limit.Token)) return reader;
        }
        catch (Exception error) when (error is OperationCanceledException or IOException or InvalidOperationException or
            System.ComponentModel.Win32Exception) { }
        reader?.Dispose();
        return null;
    }

    internal static PickerDocument ReadOffer(string output)
    {
        try
        {
            using var reply = JsonDocument.Parse(output);
            var root = reply.RootElement;
            if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("outside", out _)) return new PickerDocumentOutside();
            if (root.ValueKind == JsonValueKind.Object && !root.TryGetProperty("unavailable", out _))
                return new PickerDocumentWord(root.TryGetProperty("citation", out var citation) ? citation.GetString() : null,
                    root.TryGetProperty("style", out var style) ? style.GetString() : null,
                    root.TryGetProperty("undo", out var undo) ? undo.GetString() : null);
        }
        catch (Exception error) when (error is JsonException or InvalidOperationException) { }
        return new PickerDocumentUnavailable();
    }

    internal static async Task<(bool Ok, string Report)> DocumentAsync(PickerTaskWord request, nint window,
        string? digest, CancellationToken cancellation)
    {
        if (request.Command is not (PickerActionId.WordBibliography or PickerActionId.WordRefresh or PickerActionId.WordRestyle or PickerActionId.Undo) ||
            (request.Command == PickerActionId.Undo) != (request.Change is not null) ||
            request is { Command: PickerActionId.WordRestyle, Format: null })
            return (false, SettingsDeclaration.Text("picker-word-not-done"));
        string action = request.Command == PickerActionId.WordBibliography ? "bibliography" : request.Command == PickerActionId.Undo ? "undo" : "refresh";
        string[] style = request.Command != PickerActionId.WordRefresh && request.Format is { } format ? ["--style", format] : [];
        var args = WordArguments(window, digest)[3..];
        if (request.Change is { } change) args = [.. args, "--change", change];
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        limit.CancelAfter(PublicDeadlines.Fields);
        var (status, output, errors) = await RunAsync("", limit.Token, ["word", action, .. args, .. style]);
        string report = status == 0 ? output.Trim() : Refusal(errors);
        return (status == 0 && report.Length > 0, report.Length > 0 ? report : SettingsDeclaration.Text("claim-word-unknown"));
    }

    /// <summary>What the command line said last, without its own name in front.</summary>
    private static string Refusal(string errors)
    {
        string last = errors.Trim().Split('\n')[^1].Trim();
        return last.StartsWith("ibis: ", StringComparison.Ordinal) ? last[6..] : last;
    }

    private static async Task<(int Status, string Output, string Errors)> RunAsync(string input, CancellationToken cancellation,
        params string[] arguments)
    {
        try
        {
            using var process = Start(arguments, readErrors: true);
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
