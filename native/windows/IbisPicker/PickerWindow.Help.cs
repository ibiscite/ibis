namespace IbisPicker;

// The Mac's Help menu and About, on Windows: About Ibis, Copy Diagnostics and the welcome, from the
// notification area and from Settings.
public sealed partial class PickerWindow
{
    /// <summary>
    /// The engine's diagnostics report on the clipboard: codes and counts, never titles, keys, paths or citations.
    /// </summary>
    private async Task<bool> CopyDiagnostics()
    {
        if (!EnsureEngine())
            return false;
        var facts = new ShellFacts(
            AppBuild: savedSettings?.BuildCommit ?? "",
            AppVersion: savedSettings?.Version ?? "",
            OsVersion: Environment.OSVersion.Version.ToString(),
            System: ShellSystem.Windows,
            ShortcutRegistered: OpeningLabel is not null);
        var done = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
        Enqueue(async client =>
        {
            try
            {
                done.TrySetResult((await client.DiagnosticsAsync(facts, closing.Token)).Text);
            }
            catch (PickerRequestException)
            {
                // A refused report copies nothing.
            }
            finally
            {
                done.TrySetResult(null);
            }
        });
        string? report;
        try
        {
            report = await done.Task.WaitAsync(TimeSpan.FromSeconds(10), closing.Token);
        }
        catch (Exception error) when (error is TimeoutException or OperationCanceledException)
        {
            return false;
        }
        return report is not null && AboutDialog.CopyText(report);
    }

    private async void CopyDiagnosticsFromTray()
    {
        bool copied = await CopyDiagnostics();
        notificationArea?.Notify(SettingsDeclaration.Text(copied ? "diagnosticsCopied" : "requestFailed"));
    }

    private void ShowAbout()
    {
        OpenSettings();
        if (settingsWindow is { } settings)
        {
            SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(settings));
            settings.ShowAboutWhenReady();
        }
    }

    /// <summary>The welcome again, with a library or without: its last step opens Ibis.</summary>
    private void ReopenWelcome()
    {
        CancelScreenSearch();
        ShowWelcome(fromShortcut: true);
    }
}
