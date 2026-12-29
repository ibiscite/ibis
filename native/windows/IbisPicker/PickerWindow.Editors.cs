namespace IbisPicker;

public sealed partial class PickerWindow
{
    private volatile string? editorRequest;
    private string? additionsLabel;

    private void ShowAiAdditions(string? label)
    {
        additionsLabel = label;
        settingsWindow?.ShowAiAdditions(label);
        if (notificationArea is { } tray)
            tray.PendingAdditions = label;
    }

    // The relay can see the disconnect while ObserveDesktop is awaiting a tray refresh.
    private void EditorChanged(string? request)
    {
        if (editorRequest is { } previous && previous != request)
            CancelDelivery();
    }

    private async Task ObserveDesktop()
    {
        ulong noticed = 0;
        while (!closing.IsCancellationRequested)
        {
            try
            {
                using var client = SettingsDeclaration.OpenEngine();
                client.EditorChanged += EditorChanged;
                if (notificationArea is { } menu) menu.Quotes = client.Quotes;
                string? shown = null;
                await foreach (var change in client.DesktopChanges(closing.Token))
                {
                    if (closing.IsCancellationRequested)
                        return;
                    if (change is EventAiAdditions { State: var state })
                    {
                        ShowAiAdditions(state.Count > 0 ? state.Label : null);
                        if (notificationArea is { } tray)
                            await RefreshTrayAsync(client, tray);
                    }
                    if (change is EventProjectAdditions project && notificationArea is { } icon)
                    {
                        icon.ProjectAppend = project.Undo;
                        icon.ProjectReferences = project.Open;
                        if (project.Notice is { } notice && notice.Id > noticed)
                        {
                            noticed = notice.Id;
                            // The full explanation names works and files. Keep it in Ibis.
                            icon.Notify(SettingsDeclaration.Text("picker-project-notice"));
                        }
                    }
                    if (change is EventUpdate update)
                    {
                        bool idle = !AppWindow.IsVisible && settingsWindow is null && welcomeWindow is null &&
                            ibisWindow is null && pickerPreview is null && editorRequest is null;
                        SettingsUpdates.Changed(update.Result, idle,
                            label => { if (notificationArea is { } area) area.UpdateLabel = label; });
                    }
                    if (change is not EventEditor reply)
                        continue;
                    if (editorRequest is { } previous && previous != reply.Request)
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
                ShowAiAdditions(null);
            }
            catch (Exception error) when (IsEngineError(error))
            {
                if (closing.IsCancellationRequested)
                    return;
                ShowAiAdditions(null);
                if (editorRequest is not null)
                    HidePopup();
                if (!await RetryWatch(closing.Token)) return;
            }
        }
    }
}
