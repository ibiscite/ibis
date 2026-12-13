using System.Diagnostics;
using System.Text.Json;

namespace IbisPicker;

/// <summary>
/// The Ibis pane in Word: Settings sets it up with the bundled <c>ibis word setup</c>,
/// and the app runs <c>ibis word serve</c> for as long as it runs, so nobody needs a
/// terminal. The server stops when its standard input closes, so it ends with the
/// app even after a crash.
/// </summary>
internal static class WordPane
{
    private static readonly string Program = Path.Combine(AppContext.BaseDirectory, "ibis.exe");
    private static readonly object Gate = new();
    private static Process? server;

    /// <summary>The Settings row's state id: working, removing, or the one <c>ibis word status</c> names.</summary>
    internal static string State { get; private set; } = "needed";

    /// <summary>The last problem setup or removal reported, in the command's own words.</summary>
    internal static string? Problem { get; private set; }

    /// <summary>Raised on a thread-pool thread whenever <see cref="State"/> or <see cref="Problem"/> changes.</summary>
    internal static event Action? Changed;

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
                if (server is { } child) _ = WatchServerAsync(child);
            }
            catch (Exception error) when (error is System.ComponentModel.Win32Exception or IOException
                or InvalidOperationException)
            {
                server = null;
            }
        }
    }

    private static async Task WatchServerAsync(Process child)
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
            if (status == "unavailable") return;
            if (status == "ready") await child.WaitForExitAsync();
        }
        catch (Exception error) when (error is IOException or OperationCanceledException or
            InvalidOperationException or JsonException)
        {
            // A stopped or superseded child is checked under Gate below.
        }
        await Task.Delay(TimeSpan.FromSeconds(5));
        lock (Gate)
        {
            if (server != child) return;
            StopServer();
            StartServer();
        }
    }

    private static void StopServer()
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

    /// <summary>Reads the certificate, the add-in and the port apart, as <c>ibis word status</c> reports them. A
    /// stopped pane server is the app's to run, so it starts it again and looks once more before it says so.</summary>
    internal static async Task RefreshAsync()
    {
        if (Busy)
            return;
        string state = await StatusAsync();
        if (state == "stopped" && !Busy)
        {
            RestartServer();
            await Task.Delay(TimeSpan.FromSeconds(1));
            state = await StatusAsync();
        }
        if (Busy)
            return;
        Set(state, Problem);
    }

    /// <summary>Restart for a stopped server or a busy port: no setup, so no security prompt.</summary>
    internal static Task RestartAsync()
    {
        RestartServer();
        return RefreshAsync();
    }

    private static void RestartServer()
    {
        StopServer();
        StartServer();
    }

    private static async Task<string> StatusAsync()
    {
        var (_, output, _) = await RunAsync("word", "status", "--json");
        return StateFrom(output);
    }

    /// <summary>The receipt the picker gives for a paste held for Word: nothing was written yet, and the citation
    /// goes in as a live field after delivery.</summary>
    internal const uint Held = PickerEngine.WordHeld;

    /// <summary>Only an explicit refusal permits a text fallback.</summary>
    internal static async Task<DeliveryEffect?> InsertAsync(PickerWordCitation citation, nint window, CancellationToken cancellation)
    {
        string input = JsonSerializer.Serialize(citation, EngineContractJson.Default.PickerWordCitation);
        // Word's COM property exposes the HWND as a signed 32-bit integer.
        string hwnd = unchecked((int)window).ToString(System.Globalization.CultureInfo.InvariantCulture);
        var (status, output, _) = await RunAsync(input, cancellation, "word", "insert", "--with-app", "--window-handle", hwnd);
        try
        {
            using var outcome = JsonDocument.Parse(output);
            if (outcome.RootElement.ValueKind == JsonValueKind.Object &&
                outcome.RootElement.TryGetProperty("outcome", out var value) && value.ValueKind == JsonValueKind.String)
            {
                if (status == 0 && value.GetString() == "written") return new DeliveryEffectWordInserted();
                if (value.GetString() == "refused") return null;
            }
        }
        catch (JsonException) { }
        return new DeliveryEffectUnknown(PasteUncertainty.WordField);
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

    /// <summary>Windows shows its own security warning before it trusts the certificate.</summary>
    internal static Task SetUpAsync() => PerformAsync(StartServer, "working", "word", "setup");

    internal static Task RemoveAsync() => PerformAsync(StopServer, "removing", "word", "remove");

    private static bool Busy => State is "working" or "removing";

    private static async Task PerformAsync(Action done, string phase, params string[] arguments)
    {
        if (Busy)
            return;
        Set(phase, null);
        var (status, _, errors) = await RunAsync(arguments);
        string? problem = null;
        if (status == 0)
            done();
        else
            problem = Explain(errors);
        Set("needed", problem);
        await RefreshAsync();
    }

    private static void Set(string state, string? problem)
    {
        State = state;
        Problem = problem;
        Changed?.Invoke();
    }

    private static string StateFrom(string output)
    {
        try
        {
            using var status = JsonDocument.Parse(output);
            // The engine names the state: ready only when the pane server answers too.
            return status.RootElement.TryGetProperty("state", out var state) && state.ValueKind == JsonValueKind.String
                && state.GetString() is { Length: > 0 } named
                ? named
                : "needed";
        }
        catch (JsonException)
        {
            return "needed";
        }
    }

    /// <summary>The command's own sentence, without the program's name in front.</summary>
    private static string? Explain(string errors)
    {
        string? last = errors.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).LastOrDefault();
        return last is null ? null : last.StartsWith("ibis: ", StringComparison.Ordinal) ? last[6..] : last;
    }

    private static async Task<(int Status, string Output, string Errors)> RunAsync(params string[] arguments)
    {
        int milliseconds = arguments[1] switch
        {
            "setup" or "remove" => EngineMethods.SystemMaintenance.DeadlineMs,
            "status" => EngineMethods.SettingsRead.DeadlineMs,
            _ => EngineMethods.PickerDeliveryReceipt.DeadlineMs,
        };
        using var deadline = new CancellationTokenSource(milliseconds);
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
