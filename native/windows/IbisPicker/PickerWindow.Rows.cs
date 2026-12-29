using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace IbisPicker;

// A row's menu, the words found in it, and the Ibis window.
public sealed partial class PickerWindow
{
    private readonly MenuFlyout rowMenu = new();
    private PickerDropped? pendingDrop;
    private IbisWindow? ibisWindow;
    private bool checkingLibrary;

    private readonly HashSet<ListViewItem> trackedRows = [];

    private void TrackRow(ListViewItem container)
    {
        if (!trackedRows.Add(container))
            return;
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
        FillMenu(rowMenu, place.Groups, new PickerSpotRow(row));
        rowMenu.ShowAt(Results.ContainerFromItem(result) as FrameworkElement ?? Search);
    }

    /// <summary>A group with a name is a menu of its own.</summary>
    private void FillMenu(MenuFlyout menu, PickerButtonGroup[] groups, PickerSpot spot)
    {
        menu.Items.Clear();
        foreach (var group in groups)
        {
            var items = menu.Items;
            if (group.Label is { } label)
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
                item.Opacity = button.Off is null ? 1 : 0.45;
                item.KeyboardAcceleratorTextOverride = button.Keys.FirstOrDefault() is { } key ? PickerKeys.Shown(key) : "";
                AutomationProperties.SetHelpText(item, button.Off ?? button.Description ?? "");
                if (button.Off is { } reason)
                    ToolTipService.SetToolTip(item, reason);
                item.Click += (_, _) => dispatcher.TryEnqueue(() => PressButton(button.Id, spot));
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

    private void ShowRowWords(DependencyObject? root, PickerResult? result)
    {
        if (result is null || root is not FrameworkElement row ||
            row.FindName("RowTitle") is not TextBlock title || row.FindName("RowSentence") is not TextBlock sentence ||
            row.FindName("RowAbout") is not TextBlock about)
            return;

        title.MaxLines = !result.IsCommand ? 1 : 0;
        if (result.Row.Citation is { } citation)
            ShowDisplay(title, citation, result.Row.Title, singleLine: true);
        ToolTipService.SetToolTip(title, result.Row.Title);
        var found = !result.IsCommand ? result.Row.Sentence : null;
        sentence.Visibility = found is null ? Visibility.Collapsed : Visibility.Visible;
        if (found is null)
            sentence.Inlines.Clear();
        else
            ShowFoundWords(sentence, FromFoundWord(found.Words, ReadingScale), found.Place);
        about.Text = !result.IsCommand && density == Density.Large && found is null ? result.Row.About ?? "" : "";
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

    private void OpenAddReference() => OpenIbisWindow()?.AddReference();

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
