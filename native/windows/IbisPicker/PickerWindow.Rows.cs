using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

// What the mouse adds to a row, beside its keys: a context menu on right-click or Shift+F10, and dragging a row,
// or the preview, into another app as its citation. Also the Ibis window, opened from Actions, the tray and
// Ctrl+Shift+L.
public sealed partial class PickerWindow
{
    private readonly MenuFlyout rowMenu = new();
    private IbisWindow? ibisWindow;
    private bool checkingLibrary;

    private void ConfigureRows()
    {
        Results.Choose = ChooseResult;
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
                var payload = await client.PickerDragAsync(request, closing.Token);
                if (!Current())
                {
                    args.Cancel = true;
                    return;
                }
                Copying.Fill(args.Data, payload.Text, payload.Html, payload.Rtf);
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
        container.Tapped += (_, args) =>
        {
            if (container.Content is not PickerResult { IsCommand: true } command ||
                shownState?.Query != Search.Text || !Search.IsEnabled)
                return;
            args.Handled = true;
            BeginInput();
            Press(clicked: command.Row.Id, runAction: true, origin: Search);
        };
        container.CanDrag = true;
        container.DragStarting += (_, args) =>
        {
            if (container.Content is PickerResult { IsCommand: false } result)
                StartCitationDrag(args, result.Row.Id);
            else
                args.Cancel = true;
        };
        container.ContextRequested += (_, args) =>
        {
            args.Handled = true;
            if (container.Content is not PickerResult { Row.IsReference: true } result || !Search.IsEnabled)
                return;
            ChooseResult(result);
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
            // Returning from Commands replaces the result containers. Finish the resize
            // before anchoring a flyout, or WinUI dismisses it on the next layout pass.
            Layout.UpdateLayout();
            dispatcher.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () =>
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
        if (shownState is not { } state || state.Screen.RowMenuTarget != item ||
            state.Screen.RowMenus.FirstOrDefault(menu => menu.Items.Contains(item)) is not { } menu)
            return;
        rowMenu.Items.Clear();
        foreach (var entry in menu.Actions)
            rowMenu.Items.Add(CommandItem(state.Screen.Action(entry.Id) with { Label = entry.Label }, item, state.Revision));
        foreach (var group in menu.Groups)
        {
            var submenu = group.Label is { } label ? new MenuFlyoutSubItem { Text = label } : null;
            if (submenu is not null)
                rowMenu.Items.Add(submenu);
            foreach (var command in group.Commands)
                (submenu?.Items ?? rowMenu.Items).Add(MenuItem(command.Label, () =>
                {
                    if (CurrentRow(item, state.Revision))
                        SubmitAct(new PickerIntentRowAction(command.Id, item));
                }));
        }
        ShowFileOrRowMenu(item);
    }

    private void ShowAttachments(PickerEffectAttachments choices)
    {
        if (shownState is not { } state || state.Screen.RowMenuTarget != choices.Item)
            return;
        rowMenu.Items.Clear();
        foreach (var file in choices.Files)
        {
            var actions = new MenuFlyoutSubItem { Text = file.Label };
            if (file.CanRead)
                actions.Items.Add(MenuItem(choices.Read, () =>
                {
                    if (CurrentRow(choices.Item, state.Revision))
                        SubmitAct(new PickerIntentReadAttachment(file.Id, choices.Item));
                }));
            if (file.CanOpen)
                actions.Items.Add(MenuItem(choices.Open, () =>
                {
                    if (CurrentRow(choices.Item, state.Revision))
                        SubmitAct(new PickerIntentOpenAttachment(file.Id, choices.Item));
                }));
            actions.Items.Add(MenuItem(choices.Save, () =>
            {
                if (CurrentRow(choices.Item, state.Revision))
                    SaveFileCopy(choices.Item, file.Name, file.Id);
            }));
            rowMenu.Items.Add(actions);
        }
        ShowFileOrRowMenu(choices.Item);
    }

    private void ShowFileOrRowMenu(ItemRef item)
    {
        // A palette command can return before WinUI realizes the selected container.
        FrameworkElement anchor = Search;
        if (Results.SelectedItem is PickerResult result && result.Row.Id == item)
            anchor = Results.ContainerFromItem(result) as ListViewItem ?? anchor;
        else if (CitationPreviewButton.Visibility == Visibility.Visible)
            anchor = CitationPreviewButton;
        rowMenu.ShowAt(anchor);
    }

    private bool CurrentRow(ItemRef item, ulong revision) =>
        AppWindow.IsVisible && !InputPending && palette is null &&
        shownState?.Revision == revision && screen?.RowMenuTarget == item;

    /// <summary>Copies, and says so in Search's status: <paramref name="done"/>, or that it failed.</summary>
    private void Copy(string text, string? html = null, string? rtf = null, string? done = null)
    {
        if ((Copying.Put(text, html, rtf) ? done : SettingsDeclaration.Text("requestFailed")) is { } message)
            SetStatus(message);
    }

    // The capture identifies an app, not a file. Only Ibis knows the document
    // on its own active page. Never infer a path from a title or a recent file.
    private HomeDocument? DocumentAtOpening =>
        !captureSuperseded && targetWindow != 0 && ibisWindow is { } home &&
        WinRT.Interop.WindowNative.GetWindowHandle(home) == targetWindow ? home.CurrentDocument : null;

    private bool EmptyForDocument => mode == PickerMode.Results && palette is null && !LibraryScreen &&
        !Practicing && editorRequest is null && !opening && !composing && inputQuery.Length == 0 && Search.Text.Length == 0;

    private void ShowDocumentCheck(string[]? extensions, HomeDocument? current)
    {
        if (!EmptyForDocument || extensions is not { Length: > 0 })
        {
            CheckDocument.Visibility = Visibility.Collapsed;
            CheckDocument.Tag = null;
            return;
        }
        if (current is not null &&
            !extensions.Contains(Path.GetExtension(current.Path).TrimStart('.'), StringComparer.OrdinalIgnoreCase))
            current = null;
        string label = current is null ? SettingsDeclaration.Text("checkDocumentAction")
            : SettingsDeclaration.Text("checkDocument", current.Name);
        CheckDocument.Tag = current;
        CheckDocumentLabel.Text = label;
        AutomationProperties.SetName(CheckDocument, label);
        ToolTipService.SetToolTip(CheckDocument, label);
        CheckDocument.Visibility = Visibility.Visible;
    }

    private void CheckDocumentClicked(object sender, RoutedEventArgs args)
    {
        if (!CanDropFiles || !EmptyForDocument || InputPending || CheckDocument.Visibility != Visibility.Visible ||
            catalog is not { } opened)
            return;
        if (CheckDocument.Tag is HomeDocument shown && ReferenceEquals(shown, DocumentAtOpening))
        {
            OpenIbisWindow()?.CheckDocument(shown.Path);
            return;
        }

        long started = showing;
        choosingLibraryFile = true;
        try
        {
            string? path = LibraryFilePicker.Pick(this, opened.DocumentExtensions, null,
                button: SettingsDeclaration.Text("checkDocumentAction"));
            if (path is not null && AppWindow.IsVisible && showing == started && ReferenceEquals(catalog, opened) &&
                EmptyForDocument && !InputPending)
                OpenIbisWindow()?.CheckDocument(path);
        }
        catch (Exception error) when (IsShellError(error))
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
        }
        finally
        {
            choosingLibraryFile = false;
            if (AppWindow.IsVisible && showing == started && active)
                FocusPicker();
        }
    }

    internal void OpenManuscript(PickerLaunch request) => OpenIbisWindow()?.OpenManuscript(request);

    /// <summary>Opens My Library or brings the existing Ibis window forward.</summary>
    private IbisWindow? OpenIbisWindow(HomeLibraryListId? list = null, bool checkLibrary = false)
    {
        if (closing.IsCancellationRequested)
            return null;
        if (checkLibrary && AppWindow.IsVisible)
        {
            // Hide just the window. HidePopup ends editing and releases the captured destination.
            checkingLibrary = true;
            AppWindow.Hide();
        }
        else if (AppWindow.IsVisible)
            HidePopup();
        if (ibisWindow is { } open)
        {
            if (list is not null)
                open.ShowLibraryList(list);
            BringForward(open, true);
            return open;
        }
        var window = new IbisWindow
        {
            ShowSettings = () => OpenSettings(),
            OpenReferencePreview = (item, library) => OpenPreviewWindow(WinPreviewTarget.Reference(item), libraryFile: library),
            LookUpPdf = path => LookUp(new PickerIntentLookupPdf(path)),
        };
        window.Shortcuts = savedSettings?.HomeShortcuts ?? [];
        window.StartReferences = () => StartLibraryFile(window);
        if (list is not null)
            window.ShowLibraryList(list);
        ibisWindow = window;
        ApplyAppearance(window);
        window.Closed += (_, _) =>
        {
            ibisWindow = null;
            ReturnFromLibraryCheck();
        };
        BringForward(window, true);
        return window;
    }

    private bool ReturnFromLibraryCheck()
    {
        if (!checkingLibrary || closing.IsCancellationRequested)
            return false;
        checkingLibrary = false;
        AppWindow.Show();
        BringForward(this, true);
        return true;
    }

    private void OpenAddReference() => OpenIbisWindow()?.AddReference();

    private void LookUp(PickerIntent lookup)
    {
        // Open for the saved library before asking the picker to look anything up.
        ShowPopup(forceForeground: true);
        long asked = showing;
        Enqueue(client => AppWindow.IsVisible && showing == asked && !opening && !Practicing
            ? Act(client, lookup, libraryRevision, BeginInput())
            : Task.CompletedTask);
    }
}
