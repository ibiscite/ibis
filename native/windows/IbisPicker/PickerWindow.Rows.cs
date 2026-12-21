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
        CitationPreviewButton.ContextRequested += (_, args) =>
        {
            if (mode != PickerMode.Results || InputPending || palette is not null ||
                shownState is not { Highlight: null, Screen.RowMenuTarget: { } item } ||
                !CanRun(PickerActionId.RowMenu))
                return;
            args.Handled = true;
            ShowTargetRowMenu(item);
        };
    }

    private void StartCitationDrag(DragStartingEventArgs args, ItemRef? item)
    {
        if (engine is null || closing.IsCancellationRequested || running || InputPending || Practicing || palette is not null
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
                SetCitationContent(args.Data, payload);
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

    private static void SetCitationContent(DataPackage package, PickerDragResult payload)
    {
        package.SetText(payload.Text);
        if (payload.Html is { } html)
            package.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
        if (payload.Rtf is { } rtf)
            package.SetRtf(rtf);
    }

    private void TrackRowMenu(ListViewItem container)
    {
        container.Tapped += (_, args) =>
        {
            if (container.Content is not PickerResult { Toggles: false } command ||
                palette is null || shownState?.Query != Search.Text || !Search.IsEnabled)
                return;
            args.Handled = true;
            SubmitCommand(command.Row.Id);
        };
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
            if (container.Content is not PickerResult { Toggles: true } result || !Search.IsEnabled)
                return;
            // Let ResultSelected highlight the pointer's row before reading its menu.
            Results.SelectedItem = result;
            ShowTargetRowMenu(result.Row.Id);
        };
    }

    private void ShowTargetRowMenu(ItemRef? requested = null)
    {
        if (palette is not null)
        {
            requested = screen?.RowMenuTarget;
            SubmitAct(new PickerIntentClosePalette());
        }
        long source = libraryRevision;
        long input = inputRevision;
        // Wait for a queued highlight, then let Shift+F10 finish before showing its flyout.
        Enqueue(_ =>
        {
            dispatcher.TryEnqueue(() =>
            {
                if (IsCurrent(source, input) && !InputPending && AppWindow.IsVisible && mode == PickerMode.Results &&
                    palette is null && CanRun(PickerActionId.RowMenu) && screen?.RowMenuTarget is { } item &&
                    (requested is null || item == requested))
                    ShowRowMenu(item);
            });
            return Task.CompletedTask;
        });
    }

    private void ShowRowMenu(ItemRef item)
    {
        rowMenu.Items.Clear();
        foreach (var id in new[] { PickerActionId.Toggle, PickerActionId.Page, PickerActionId.Peek })
            if (Action(id) is { Enabled: true } action)
                rowMenu.Items.Add(CommandItem(action, item));
        rowMenu.Items.Add(new MenuFlyoutSeparator());
        var commands = screen?.RowMenus.FirstOrDefault(menu => menu.Items.Contains(item))?.Commands ?? [];
        foreach (var command in commands)
            rowMenu.Items.Add(MenuItem(command.Label, () => SubmitAct(new PickerIntentRowAction(command.Id, item))));
        // Open PDF, Open at Page and Reveal in Zotero above belong to this specific row.
        if (Action(PickerActionId.OpenSource) is { Enabled: true } open)
        {
            rowMenu.Items.Add(new MenuFlyoutSeparator());
            rowMenu.Items.Add(CommandItem(open));
        }
        // A palette command can return before WinUI realizes the selected container.
        FrameworkElement anchor = Search;
        if (Results.SelectedItem is PickerResult result && result.Row.Id == item)
            anchor = Results.ContainerFromItem(result) as ListViewItem ?? anchor;
        else if (CitationPreviewButton.Visibility == Visibility.Visible)
            anchor = CitationPreviewButton;
        rowMenu.ShowAt(anchor);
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
        var window = new IbisWindow
        {
            OpenCitedPreview = (item, library) => OpenPreviewWindow(WinPreviewTarget.Reference(item), libraryFile: library),
        };
        if (citedSinceOpening)
            window.ShowCitedSinceOpening();
        window.BindSyncReview(ShowSyncSettings, syncPending);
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
