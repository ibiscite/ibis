using Microsoft.UI.Xaml;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

/// <summary>Files dropped on the picker or the Ibis window. The engine says what they are for.</summary>
internal static class DroppedPaths
{
    /// <summary>Null paths mean Windows could not hand over the whole drop.</summary>
    internal static async Task<(string[]? Paths, string? Text)> ReadAsync(DragEventArgs args, bool allowText = false)
    {
        try
        {
            var deferral = args.GetDeferral();
            try
            {
                var data = args.DataView;
                if (!data.Contains(StandardDataFormats.StorageItems))
                {
                    if (allowText && data.Contains(StandardDataFormats.Text))
                        return ([], await data.GetTextAsync());
                    return ([], null);
                }
                var paths = (await data.GetStorageItemsAsync()).Select(item => item.Path).ToArray();
                return (paths.Any(string.IsNullOrEmpty) ? null : paths, null);
            }
            finally { deferral.Complete(); }
        }
        catch (OperationCanceledException) { return ([], null); }
        catch (Exception error) when (PickerWindow.IsShellError(error)) { return (null, null); }
    }

    internal static async Task<DroppedFiles?> UseAsync(PickerEngine client, DropPlace place, string[] paths, CancellationToken cancellation) =>
        (await client.SystemActionAsync(new SystemActionDropFiles(paths, place), cancellation) as SystemActionResultDroppedFiles)?.Dropped;
}
