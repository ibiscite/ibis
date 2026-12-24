using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace IbisPicker;

/// <summary>Files dropped on the picker or the Ibis window. The engine says what they are for.</summary>
internal static class DroppedPaths
{
    /// <summary>The dropped files and folders, or null when Windows could not hand them over.</summary>
    internal static async Task<string[]?> ReadAsync(DragEventArgs args)
    {
        var deferral = args.GetDeferral();
        try
        {
            var paths = (await args.DataView.GetStorageItemsAsync()).Select(item => item.Path).ToArray();
            // All of the drag or none of it: the engine counts what was dropped.
            return paths.Contains("") ? null : paths;
        }
        catch (OperationCanceledException) { return []; }
        catch (Exception error) when (error is IOException or COMException or UnauthorizedAccessException) { return null; }
        finally { deferral.Complete(); }
    }

    internal static async Task<string> ReadTextAsync(DragEventArgs args)
    {
        var deferral = args.GetDeferral();
        try { return args.DataView.Contains(StandardDataFormats.Text) ? await args.DataView.GetTextAsync() : ""; }
        catch (Exception error) when (error is OperationCanceledException or COMException) { return ""; }
        finally { deferral.Complete(); }
    }

    internal static async Task<DroppedFiles?> UseAsync(PickerEngine client, DropPlace place, string[] paths, CancellationToken cancellation) =>
        (await client.SystemActionAsync(new SystemActionDropFiles(paths, place), cancellation) as SystemActionResultDroppedFiles)?.Dropped;
}
