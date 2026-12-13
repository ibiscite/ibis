namespace IbisPicker;

public sealed partial class PickerWindow
{
    private string? editorRequest;
    private bool editorDelivering;

    private async Task WaitForEditors()
    {
        while (!closing.IsCancellationRequested)
        {
            try
            {
                // An independent ordered stream keeps the long poll out of the picker queue.
                using var waiting = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                    interfaceLanguage: SettingsDeclaration.Language);
                ulong generation = 0;
                string? shown = null;
                while (!closing.IsCancellationRequested)
                {
                    var reply = await waiting.WaitForEditorAsync(generation, closing.Token);
                    var changed = generation != reply.Generation;
                    generation = reply.Generation;
                    if (changed && !editorDelivering && editorRequest is { } previous && previous != reply.Request)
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
                await Task.Delay(TimeSpan.FromSeconds(2));
            }
        }
    }
}
