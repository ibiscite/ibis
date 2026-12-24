namespace IbisPicker;

public sealed partial class PickerWindow
{
    private string? editorRequest;
    private bool editorDelivering;
    private bool syncPending;

    private async Task ObserveDesktop()
    {
        ulong noticed = 0;
        while (!closing.IsCancellationRequested)
        {
            try
            {
                using var client = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                    interfaceLanguage: SettingsDeclaration.Language);
                string? shown = null;
                await foreach (var change in client.DesktopChanges(closing.Token))
                {
                    if (closing.IsCancellationRequested)
                        return;
                    if (change is EventAiAdditions { State: var state } && notificationArea is { } tray)
                    {
                        tray.PendingAdditions = state.Count > 0 ? state.Label : null;
                        await RefreshTrayAsync(client, tray);
                    }
                    if (change is EventProjectAdditions project && notificationArea is { } icon)
                    {
                        icon.ProjectAppend = project.Undo;
                        icon.ProjectReferences = project.Open;
                        if (project.Notice is { } notice && notice.Id > noticed)
                        {
                            noticed = notice.Id;
                            icon.Notify(notice.Text);
                        }
                    }
                    if (change is EventSyncAttention sync)
                    {
                        bool unattended = !AppWindow.IsVisible && settingsWindow is null && welcomeWindow is null &&
                            ibisWindow is null && pickerPreview is null;
                        if (Microsoft.UI.Xaml.Application.Current is App app)
                        {
                            if (sync.Needed && !syncPending && unattended)
                                app.Notify(sync: true);
                            else if (!sync.Needed && syncPending)
                                await app.ClearSyncAlert();
                        }
                        syncPending = sync.Needed;
                        ibisWindow?.SetSyncPending(syncPending);
                        settingsWindow?.RefreshSync();
                    }
                    if (change is EventUpdate update)
                    {
                        bool idle = !AppWindow.IsVisible && settingsWindow is null && welcomeWindow is null &&
                            ibisWindow is null && pickerPreview is null && !editorDelivering && editorRequest is null;
                        SettingsUpdates.Changed(update.Result, idle,
                            label => { if (notificationArea is { } area) area.UpdateLabel = label; });
                    }
                    if (change is not EventEditor reply)
                        continue;
                    if (!editorDelivering && editorRequest is { } previous && previous != reply.Request)
                        HidePopup();
                    if (reply.Request is { } request && shown != request && editorRequest is null && !running &&
                        settingsWindow is null && welcomeWindow is null && !choosingLibraryFile &&
                        screenSearch is null && !closing.IsCancellationRequested && EnsureEngine())
                    {
                        shown = request;
                        editorRequest = request;
                        capture = null;
                        PresentPopup(GetForegroundWindow());
                        Activate();
                    }
                }
            }
            catch (Exception error) when (IsEngineError(error))
            {
                if (closing.IsCancellationRequested)
                    return;
                if (editorRequest is not null)
                    HidePopup();
                if (!await RetryWatch(closing.Token)) return;
            }
        }
    }
}
