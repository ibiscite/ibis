using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

// What the mouse adds to a row, beside its keys: a context menu on right-click or Shift+F10, and dragging a row,
// or the preview, into another app as its citation. Also the Ibis window, opened from Actions, the tray and
// Ctrl+Shift+L.
public sealed partial class PickerWindow
{
    private readonly MenuFlyout rowMenu = new() { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft };
    private IbisWindow? ibisWindow;

    private void ConfigureRows()
    {
        TrackFlyout(rowMenu);
        CitationPreviewButton.CanDrag = true;
        CitationPreviewButton.DragStarting += (_, args) => StartCitationDrag(args, null);
    }

    private void StartCitationDrag(DragStartingEventArgs args, ItemRef? item)
    {
        if (engine is null || closing.IsCancellationRequested || running || Practicing || palette is not null
            || opening || shownState is not { } state || (item is null && state.Screen.Preview is null))
        {
            args.Cancel = true;
            return;
        }
        long source = libraryRevision;
        long input = inputRevision;
        var request = new PickerDragRequest(state.Revision, item);
        var deferral = args.GetDeferral();
        bool Current() => IsCurrent(source, input) && AppWindow.IsVisible && shownState?.Revision == state.Revision;
        Enqueue(async client =>
        {
            try
            {
                if (!Current())
                {
                    args.Cancel = true;
                    return;
                }
                var payload = await client.DragAsync(request, closing.Token);
                if (!Current())
                {
                    args.Cancel = true;
                    return;
                }
                args.Data.SetText(payload.Text);
                if (payload.Html is { } html)
                    args.Data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
                if (payload.Rtf is { } rtf)
                    args.Data.SetRtf(rtf);
                args.Data.RequestedOperation = DataPackageOperation.Copy;
            }
            catch (PickerRequestException)
            {
                args.Cancel = true;
            }
            catch (Exception error) when (IsEngineError(error))
            {
                args.Cancel = true;
                throw;
            }
            finally
            {
                deferral.Complete();
            }
        });
    }

    private void TrackRowMenu(ListViewItem container)
    {
        container.CanDrag = true;
        container.DragStarting += (_, args) =>
        {
            if (container.Content is PickerResult { Toggles: true } result)
                StartCitationDrag(args, result.Row.Id);
            else
                args.Cancel = true;
        };
        container.ContextRequested += (_, args) =>
        {
            args.Handled = true;
            ShowRowMenu(container);
        };
    }

    /// <summary>The row is highlighted first, so the engine's row commands act on it; then its menu opens.</summary>
    private void ShowRowMenu(ListViewItem container)
    {
        if (container.Content is not PickerResult { Toggles: true } result || !Search.IsEnabled)
            return;
        if (!ReferenceEquals(Results.SelectedItem, result))
            Results.SelectedItem = result;

        rowMenu.Items.Clear();
        foreach (var id in new[] { PickerActionId.Toggle, PickerActionId.Page, PickerActionId.Peek })
            if (Action(id) is { } action)
                rowMenu.Items.Add(CommandItem(action));
        rowMenu.Items.Add(new MenuFlyoutSeparator());
        if (Action(PickerActionId.Copy) is { Enabled: true } copy)
            rowMenu.Items.Add(CommandItem(copy));
        var commands = screen?.RowMenus.FirstOrDefault(menu => menu.Items.Contains(result.Row.Id))?.Commands ?? [];
        foreach (var command in commands)
            rowMenu.Items.Add(MenuItem(command.Label, () => SubmitAct(new PickerIntentRowAction(command.Id, result.Row.Id))));
        var open = new[] { PickerActionId.OpenReference, PickerActionId.OpenAtPage, PickerActionId.OpenSource }
            .Where(CanRun).Select(Action).OfType<PickerAction>().ToArray();
        if (open.Length > 0)
            rowMenu.Items.Add(new MenuFlyoutSeparator());
        foreach (var action in open)
            rowMenu.Items.Add(CommandItem(action));
        rowMenu.ShowAt(container);
    }

    private static void CopyText(string text)
    {
        var package = new DataPackage();
        package.SetText(text);
        Clipboard.SetContent(package);
    }

    /// <summary>Opens the Ibis window, or brings it forward, at This Document.</summary>
    private IbisWindow? OpenIbisWindow(bool citedSinceOpening = false)
    {
        if (closing.IsCancellationRequested)
            return null;
        if (AppWindow.IsVisible)
            HidePopup();
        if (ibisWindow is { } open)
        {
            if (citedSinceOpening)
                open.ShowCitedSinceOpening();
            BringForward(open, true);
            return open;
        }
        var window = new IbisWindow();
        if (citedSinceOpening)
            window.ShowCitedSinceOpening();
        ibisWindow = window;
        ApplyAppearance(window);
        window.Closed += (_, _) => ibisWindow = null;
        window.DidAppendProject = RememberAppend;
        BringForward(window, true);
        return window;
    }

    private void OpenAddReference() => OpenIbisWindow()?.AddReference(text =>
    {
        // Open for the saved library before asking the picker to look up the submitted text.
        ShowPopup(forceForeground: true);
        Enqueue(client => AppWindow.IsVisible && !opening && !Practicing
            ? Act(client, new PickerIntentLookupText(text), libraryRevision, BeginInput())
            : Task.CompletedTask);
    });
}
