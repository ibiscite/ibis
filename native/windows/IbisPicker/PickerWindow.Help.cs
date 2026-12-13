using Windows.System;

namespace IbisPicker;

// Help on Windows, as the engine declares it for every system: the welcome, keys, release notes,
// feedback, Copy Diagnostics and About, from the notification area and from Settings.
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
            report = await done.Task.WaitAsync(TimeSpan.FromMilliseconds(EngineMethods.DiagnosticsReport.DeadlineMs), closing.Token);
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

    private void ShowAbout() => ShowSettingsPage(SettingsPageId.About);

    private void ShowSettingsPage(SettingsPageId page)
    {
        OpenSettings();
        if (settingsWindow is { } settings)
        {
            SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(settings));
            settings.ShowPageWhenReady(page);
        }
    }

    /// <summary>Settings at the zotero.org page: the key, its libraries and sync.</summary>
    private void ShowZoteroWeb()
    {
        OpenSettings();
        if (settingsWindow is { } settings)
        {
            SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(settings));
            settings.ShowDetailWhenReady(SettingsPageId.Libraries, new SettingsDetailTargetZoteroWeb());
        }
    }

    /// <summary>One Help item, as the engine declares Help for every system.</summary>
    private void RunHelp(HelpItem item)
    {
        System.Action run = item.Command switch
        {
            HelpCommand.Welcome => ReopenWelcome,
            // The Demo window is the Mac's; Windows Help does not list it.
            HelpCommand.Demo => () => { },
            HelpCommand.KeyboardShortcuts => () => ShowSettingsPage(SettingsPageId.Shortcuts),
            HelpCommand.WhatsNew => () => OpenHelpLink(item.Link),
            HelpCommand.ReportProblem => () => OpenFeedback(FeedbackKind.Problem, item.Link),
            HelpCommand.SuggestIdea => () => OpenFeedback(FeedbackKind.Idea, item.Link),
            HelpCommand.CopyDiagnostics => CopyDiagnosticsFromTray,
            HelpCommand.About => ShowAbout,
        };
        run();
    }

    private static async void OpenHelpLink(string? link)
    {
        if (Uri.TryCreate(link, UriKind.Absolute, out Uri? uri))
            await Launcher.LaunchUriAsync(uri);
    }

    /// <summary>
    /// The public form filled with the version and Windows's version and nothing else; the empty form
    /// when no engine answers. The person reads it in the browser before anything is sent.
    /// </summary>
    private async void OpenFeedback(FeedbackKind kind, string? fallback)
    {
        var done = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
        if (EnsureEngine())
        {
            var request = new FeedbackRequest(kind, Environment.OSVersion.Version.ToString());
            Enqueue(async client =>
            {
                try
                {
                    done.TrySetResult((await client.FeedbackAsync(request, closing.Token)).Url);
                }
                catch (PickerRequestException)
                {
                    // The empty form below.
                }
                finally
                {
                    done.TrySetResult(null);
                }
            });
        }
        else
            done.TrySetResult(null);
        string? link;
        try
        {
            link = await done.Task.WaitAsync(TimeSpan.FromMilliseconds(EngineMethods.AppFeedback.DeadlineMs), closing.Token);
        }
        catch (Exception error) when (error is TimeoutException or OperationCanceledException)
        {
            link = null;
        }
        OpenHelpLink(link ?? fallback);
    }

    /// <summary>The welcome again, with a library or without: its last step opens Ibis.</summary>
    private void ReopenWelcome()
    {
        CancelScreenSearch();
        ShowWelcome(fromShortcut: true);
    }
}
