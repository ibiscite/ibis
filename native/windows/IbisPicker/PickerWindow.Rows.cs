using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace IbisPicker;

// A row's menu, the words found in it, and the Ibis window.
public sealed partial class PickerWindow
{
    private readonly MenuFlyout rowMenu = new();
    private PickerDropped? pendingDrop;
    private IbisWindow? ibisWindow;
    /// <summary>Quit was asked for and waits for a save.</summary>
    private bool quitting;
    private bool checkingLibrary;
    private TaskCompletionSource<ItemRef[]?>? shareChoice;

    private async Task<ItemRef[]?> ChooseForShare(CancellationToken cancellation)
    {
        if (shareChoice is not null || demo is not null || practice is not null || editorRequest is not null ||
            closing.IsCancellationRequested || cancellation.IsCancellationRequested || !EnsureEngine()) return null;
        if (AppWindow.IsVisible) HidePopup();
        var pending = shareChoice = new(TaskCreationOptions.RunContinuationsAsynchronously);
        using var registration = cancellation.Register(() => pending.TrySetResult(null));
        try
        {
            ShowPopup(forceForeground: true);
            return await pending.Task;
        }
        finally
        {
            if (shareChoice == pending)
            {
                shareChoice = null;
                if (AppWindow.IsVisible) HidePopup();
            }
        }
    }

    private (PickerResult Row, Gesture? At, PickerTouch? Touch, bool File)? rowDown;
    private sealed record Tap(ItemRef Item, string Cite, ulong Row, ulong Time, Windows.Foundation.Point Where);
    private Tap? lastTap, pendingTap;

    private void RowDown(ListViewItem container, PointerRoutedEventArgs args)
    {
        rowDown = null;
        var tap = lastTap;
        lastTap = pendingTap = null;
        if (container.Content is not PickerResult result || PlaceOf(result) is not { } row || scene is null) return;
        var point = args.GetCurrentPoint(Results);
        for (var node = args.OriginalSource as DependencyObject; node is not null && node != container; node = VisualTreeHelper.GetParent(node))
            if (node is Button or Border { Name: "RowPdf" })
            {
                rowDown = (result, Drawn(), null, node is Border);
                return;
            }
        var place = scene.RowMenus.FirstOrDefault(menu => menu.Rows.Contains(row));
        bool twice = tap is not null && point.Properties.IsLeftButtonPressed && tap.Row == row &&
            tap.Item == result.Row.Id && tap.Cite == result.Row.Cite &&
            point.Timestamp - tap.Time <= appearance.DoubleClickTime * 1000UL &&
            Math.Abs(point.Position.X - tap.Where.X) <= 4 && Math.Abs(point.Position.Y - tap.Where.Y) <= 4;
        var id = PickerKeys.IsDown(VirtualKey.Control) ? place?.Toggle : twice ? place?.Activate : null;
        pendingTap = twice || !point.Properties.IsLeftButtonPressed || id is not null ? null :
            new(result.Row.Id, result.Row.Cite, row, point.Timestamp, point.Position);
        rowDown = (result, Drawn(), id is null ? new PickerTouchRow(row) : new PickerTouchButton(id, new PickerSpotRow(row)), false);
    }

    private readonly System.Runtime.CompilerServices.ConditionalWeakTable<ListViewItem, object> trackedRows = new();

    private void TrackRow(ListViewItem container)
    {
        if (!trackedRows.TryAdd(container, this))
            return;
        container.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, args) => RowDown(container, args)), true);
        EnableDrag(container, () => rowDown is { } held && held.Row == container.Content &&
            (held.File || held.Touch is not null) && PlaceOf(held.Row) is { } index
            ? (index, held.File) : null);
        container.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) =>
        {
            var held = rowDown;
            dispatcher.TryEnqueue(() => { if (rowDown == held) rowDown = null; });
        }), true);
        container.PointerCanceled += (_, _) => { rowDown = null; pendingTap = null; };
        container.Loaded += (_, _) => ShowRowWords(container.ContentTemplateRoot, container.Content as PickerResult);
        container.ContextRequested += (_, args) =>
        {
            args.Handled = true;
            if (container.Content is PickerResult result)
                ShowRowMenu(result);
        };
    }

    private void ShowRowMenu(PickerResult result)
    {
        if (PlaceOf(result) is not { } row ||
            scene?.RowMenus.FirstOrDefault(menu => menu.Rows.Contains(row)) is not { } place)
            return;
        if (place.Groups.Length == 0) return;
        var down = rowDown;
        rowDown = null;
        var at = down?.At ?? Drawn();
        if (down is { } hit && (hit.Row != result || at?.Scene != scene.Number)) return;
        AutomationProperties.SetName(rowMenu, result.Row.Title);
        FillMenu(rowMenu, place.Groups, new PickerSpotRow(row), at);
        rowMenu.ShowAt(Results.ContainerFromItem(result) as FrameworkElement ?? Search);
    }

    /// <summary>A group with a name is a menu of its own.</summary>
    private void FillMenu(MenuFlyout menu, PickerButtonGroup[] groups, PickerSpot spot, Gesture? start, string? referenceId = null)
    {
        menu.Items.Clear();
        foreach (var group in groups)
        {
            var items = menu.Items;
            // A result's sole group names the paper anchoring the flyout.
            // Its actions belong one key away, without a title-only submenu.
            if (group.Label is { } label && !(spot is PickerSpotRow && groups.Length == 1))
            {
                var submenu = new MenuFlyoutSubItem { Text = label };
                menu.Items.Add(submenu);
                items = submenu.Items;
            }
            else if (menu.Items.Count > 0)
                menu.Items.Add(new MenuFlyoutSeparator());
            foreach (var button in Named(group.Buttons))
            {
                var item = button.Checked is { } on ? new ToggleMenuFlyoutItem { IsChecked = on } : new MenuFlyoutItem();
                item.Text = button.Label;
                AutomationProperties.SetAutomationId(item, button.Id);
                if (button.Checked is null) item.Icon = Picture(button);
                item.Opacity = button.Off is null || accessibility.HighContrast ? 1 : 0.6;
                item.KeyboardAcceleratorTextOverride = button.Keys.FirstOrDefault() is { } key ? PickerKeys.Shown(key) : "";
                AutomationProperties.SetHelpText(item, button.Off ?? button.Description ?? "");
                if (button.Off is { } reason)
                    ToolTipService.SetToolTip(item, reason);
                item.Click += (_, _) =>
                {
                    // A flyout can close before the Details scene reaches the window.
                    if (button.Id == "details") detailsOrigin = referenceId;
                    Press(start, new PickerTouchButton(button.Id, spot));
                };
                items.Add(item);
            }
        }
    }

    // A typographic mark inherits the actual text colour, including the high-contrast selection.
    private static void ShowFoundWords(TextBlock target, IEnumerable<PreviewWireWords> words, string? place = null)
    {
        target.Inlines.Clear();
        if (!string.IsNullOrEmpty(place))
            target.Inlines.Add(new Run { Text = $"\u2068{place}\u2069 \u00b7 " });
        foreach (var part in words)
        {
            var run = new Run { Text = part.Text };
            if (part.Found)
            {
                run.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
                run.TextDecorations = Windows.UI.Text.TextDecorations.Underline;
            }
            target.Inlines.Add(run);
        }
    }

    private sealed record ShownMatch(PickerSentence Sentence, double Scale);

    private void ShowRowWords(DependencyObject? root, PickerResult? result)
    {
        if (result is null || root is not FrameworkElement row ||
            row.FindName("RowTitle") is not TextBlock title || row.FindName("RowSentence") is not TextBlock sentence ||
            row.FindName("RowAbout") is not TextBlock about)
            return;

        if (row.FindName("RowButtons") is PickerFooter buttons && PlaceOf(result) is { } index)
        {
            var menu = scene?.RowMenus.FirstOrDefault(menu => menu.Rows.Contains(index));
            var inline = menu?.Inline;
            if (row.FindName("RowPdf") is Border pdf)
            {
                pdf.Visibility = Shown(menu?.DragFile is not null);
                if (menu?.DragFile is { } label)
                {
                    AutomationProperties.SetName(pdf, label);
                    ToolTipService.SetToolTip(pdf, label);
                }
            }
            buttons.MaxWidth = Math.Max(100, Layout.ActualWidth / 3);
            ShowButtons(buttons, Named(inline), on: new PickerSpotRow(index), icons: true);
            buttons.Visibility = Shown(buttons.Children.Count > 0);
        }
        double scale = ReadingScale;
        if (row.FindName("RowText") is Grid text && row.FindName("RowMetadata") is Grid metadata)
            PickerResult.ArrangeText(text, metadata, density);
        title.MaxLines = result.IsCommand ? 0 : PickerResult.TitleLines(density, scale);
        if (result.Row.Citation is { } citation)
            ShowDisplay(title, citation, result.Row.Title, singleLine: true);
        else if (title.Text != result.Row.Title)
        {
            title.Inlines.Clear();
            title.Text = result.Row.Title;
            if (ReferenceEquals(title.Tag, result.Row)) MarkFound(title);
        }
        ToolTipService.SetToolTip(title, result.Row.Title);
        var found = !result.IsCommand ? result.Row.Sentence : null;
        // Moving the selection refreshes every realized row. Keep its formatted
        // runs until WinUI recycles the row or the text scale changes the excerpt.
        var shown = sentence.Tag as ShownMatch;
        if (found is null && shown is not null)
        {
            sentence.Tag = null;
            sentence.Inlines.Clear();
            sentence.Visibility = Visibility.Collapsed;
        }
        else if (found is not null && (shown is null || !ReferenceEquals(shown.Sentence, found) || shown.Scale != scale))
        {
            sentence.Tag = new ShownMatch(found, scale);
            ShowFoundWords(sentence, FromFoundWord(found.Words, scale), found.Place);
            sentence.Visibility = Visibility.Visible;
        }
        about.Text = result.About(density);
        about.Visibility = about.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>Start near the found word instead of losing it at the end of the line.</summary>
    private static IEnumerable<PreviewWireWords> FromFoundWord(PreviewWireWords[] words, double scale)
    {
        // Leave room for the localized source and the hit as text grows.
        int before = Math.Max(0, (int)(56 / Math.Max(1, scale)) - 16);
        if (words is not [{ Found: false, Text: var lead } first, ..] || lead.Length <= before || !words.Any(word => word.Found))
            return words;
        int cut = lead.IndexOf(' ', lead.Length - before);
        return [first with { Text = cut < 0 ? "\u2026" : "\u2026" + lead[cut..] }, .. words.Skip(1)];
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
            ChooseReferences = ChooseForShare,
            ShowSettings = () => OpenSettings(),
            OpenReferencePreview = (item, library) => OpenPreviewWindow(WinPreviewTarget.Reference(item), libraryFile: library),
            LookUpPdf = LookUp,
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

    private bool OpenAddReference()
    {
        if (OpenIbisWindow() is not { } home) return false;
        home.AddReference();
        return true;
    }

    /// <summary>A PDF dropped somewhere else in Ibis is looked up in the picker.</summary>
    private void LookUp(string path)
    {
        ShowPopup(forceForeground: true);
        DropWhenOpen(new PickerDroppedFile(path));
    }

    /// <summary>What Ibis was given before there is a scene waits for the first one.</summary>
    private void DropWhenOpen(PickerDropped what)
    {
        if (scene is null)
            pendingDrop = what;
        else
            Press(new PickerTouchDrop(what));
    }
}
