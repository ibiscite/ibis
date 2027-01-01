using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace IbisPicker;

// The scene names every key that does something now. A pressed key is matched against those and the button is pressed;
// only the caret, open menus and the first moment without a scene belong to the window.
public sealed partial class PickerWindow
{
    private FlyoutBase? openFlyout;
    private bool menuOpen => openFlyout is not null;
    /// <summary>The search's selection is one Ibis made, so Ctrl+C copies the citation and not the search.</summary>
    private bool searchSelectionIsSeeded;

    // VK_PROCESSKEY: Windows reports this key while an input method owns the keystroke.
    private const int VkProcessKey = 0xE5;

    // PreviewKeyDown sees Backspace before the search box handles text editing.
    private void PickerKeyDown(object sender, KeyRoutedEventArgs args)
    {
        // While an input method composes, its keys are its own: Enter picks a candidate, arrows move
        // through them, Escape cancels the composition. The picker acts on none of them.
        if (pickerReview is not null || composing || editor?.Composing is true || (int)args.Key == VkProcessKey)
            return;
        if (args.Key is VirtualKey.Menu or VirtualKey.LeftMenu or VirtualKey.RightMenu) ShowNumbers(true);
        if (args.Key == VirtualKey.Escape)
            CancelDelivery();
        if (RunKey(args))
            args.Handled = true;
        else if (!PickerKeys.IsModifier(args.Key))
            searchSelectionIsSeeded = false;
    }

    private bool showingNumbers;

    private void PickerKeyUp(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key is VirtualKey.Menu or VirtualKey.LeftMenu or VirtualKey.RightMenu) ShowNumbers(false);
    }

    private void ShowNumbers(bool show)
    {
        if (showingNumbers == show) return;
        showingNumbers = show;
        if (show) Results.LayoutUpdated += DrawNumbers;
        else Results.LayoutUpdated -= DrawNumbers;
        DrawNumbers(null, null);
    }

    // Measure after scrolling and on the press itself. A recycled container
    // or a partly hidden reference must never shift the key to another work.
    private void DrawNumbers(object? sender, object? args) => NumberRows();

    private List<ulong> NumberRows()
    {
        List<ulong> rows = [];
        // The reference list can cover results without changing the engine's search scene.
        PickerKeyChord[] keys = Results.Visibility == Visibility.Visible &&
            scene is { Searching: false, Panel: null } shown && shown.Field.Typed == typed &&
            Search.Text == fieldText && !composing && Named("cite-row") is { Off: null } command ? command.Keys : [];
        foreach (var container in (Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
            .OrderBy(Results.IndexFromContainer))
        {
            if (container.ContentTemplateRoot is not FrameworkElement root ||
                root.FindName("RowNumber") is not TextBlock cap) continue;
            string label = "";
            if (rows.Count < keys.Length && container.Content is PickerResult result &&
                PlaceOf(result) is { } row && scene!.RowMenus.Any(place => place.Rows.Contains(row)) &&
                Inside(Results) && Inside(BodyViewport))
            {
                if (showingNumbers) label = PickerKeys.Shown(keys[rows.Count]);
                rows.Add(row);
            }
            if (cap.Text != label)
            {
                cap.Text = label;
                cap.Visibility = label.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
            }

            bool Inside(FrameworkElement viewport)
            {
                double top = container.TransformToVisual(viewport).TransformPoint(default).Y;
                return container.ActualHeight > 0 && top >= 0 && top + container.ActualHeight <= viewport.ActualHeight;
            }
        }
        return rows;
    }

    private bool RunKey(KeyRoutedEventArgs args)
    {
        if (menuOpen || PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is not { } pressed)
            return false;
        bool repeat = args.KeyStatus.WasKeyDown;
        var focused = FocusManager.GetFocusedElement(Layout.XamlRoot);
        bool inSearch = Search.FocusState != FocusState.Unfocused;
        if (scene is not { } shown)
        {
            // Nothing is on screen to act on yet. A Return must never cite what the person has not seen.
            if (pressed == "Escape" && !repeat)
                DismissPopup(returnFocus: true);
            return pressed is "Escape" or "Return" or "Up" or "Down" || !repeat && HoldEarlyMenu(pressed);
        }
        if (pressed is "Return" or "Space" && focused is ButtonBase or Microsoft.UI.Xaml.Documents.Hyperlink && repeat)
            return true;
        // Return and Space press a focused button.
        if (pressed is "Return" or "Space" && focused is ButtonBase or Microsoft.UI.Xaml.Documents.Hyperlink)
            return false;
        if (pressed == "Space" && focused is ListViewItem { Content: PickerResult row })
        {
            if (!repeat) ChooseResult(row);
            return true;
        }
        if (focused is ComboBox { IsDropDownOpen: true })
            return false;
        if (pressed is "Tab" or "Shift+Tab" && editor is { } details && focused is Control field &&
            shown.Panel is PickerPanelDetails panel && details.Tab(field, panel.TabOrder, pressed == "Shift+Tab", CloseDetails))
            return true;
        // Text the person selected is copied as text.
        if (pressed == "Control+c" && (focused is TextBlock { SelectedText.Length: > 0 } ||
            focused is TextBox { SelectionLength: > 0 } box && !(searchSelectionIsSeeded && box == Search)))
            return false;
        if (pressed == "Escape" && referencesOpen)
        {
            if (!repeat)
                ToggleReferences();
            return true;
        }
        if (referencesOpen && pressed == "Return") return true;
        if (referencesOpen && focused is Button { Parent: Grid line } && PanelContent.Children.IndexOf(line) is >= 0 and var place && MovePart(place, pressed, repeat))
            return true;
        // The menu is on its way. Return must not cite from the list it covers.
        if (heldForMenu is not null && shown.Panel is not PickerPanelMenu && pressed is "Return" or "Up" or "Down")
            return true;
        if (shown.Panel is PickerPanelMenu menu)
        {
            SendFilter();
            if (!repeat && !PickerKeys.IsModifier(args.Key)) menuReturn = null;
            if (pressed == "Return")
            {
                if (!repeat) AcceptMenu(menu);
                return true;
            }
            if (pressed is "Up" or "Down" or "PageUp" or "PageDown")
            {
                int step = pressed is "PageUp" or "PageDown" ? (int)PageRows : 1;
                menuReturn = null;
                menuSteps.Add(pressed is "Up" or "PageUp" ? -step : step);
                if (!filterWaiting) MoveMenu(menu);
                return true;
            }
            if (!PickerKeys.IsModifier(args.Key)) ClearMenuChoice();
        }
        if (shown.Buttons.FirstOrDefault(button => button.Off is null && PickerKeys.Has(button.Keys, pressed)) is { } match)
        {
            if (repeat && !match.Repeats) return true;
            if (match.Id == "focus-footer")
            {
                if (!inSearch) return false;
                if (shown.Panel is null && CitationPreviewButton.Visibility == Visibility.Visible)
                    return CitationPreviewButton.Focus(FocusState.Keyboard);
                if (MainButton.Visibility != Visibility.Visible || !MainButton.Focus(FocusState.Keyboard))
                    FooterButtons.Children.OfType<Button>().LastOrDefault()?.Focus(FocusState.Keyboard);
                return true;
            }
            if (match.Id == "row-menu")
            {
                if (Results.Visibility != Visibility.Visible) return false;
                if (Results.SelectedItem is PickerResult marked) ShowRowMenu(marked);
                return true;
            }
            PickerSpot? target = null;
            if (match.Id == "cite-row")
            {
                int index = Array.FindIndex(match.Keys, key => PickerKeys.Written(key) == pressed);
                var rows = NumberRows();
                if (repeat || index < 0 || index >= rows.Count) return true;
                target = new PickerSpotRow(rows[index]);
            }
            var at = Drawn();
            if (OpensMenu(match) && shown.Panel is null) HoldLetters();
            Press(at, new PickerTouchButton(match.Id, target));
            if (pressed is not ("Return" or "Escape"))
                Press(at, new PickerTouchUsed(Mouse: false, Button: match.Id));
            return true;
        }
        if (pressed == "Escape")
        {
            if (!repeat)
                DismissPopup(returnFocus: true);
            return true;
        }
        if (!inSearch)
            return false;
        switch (pressed)
        {
            case "Up" or "Down":
                Press(new PickerTouchMove(pressed == "Up" ? -1 : 1));
                return true;
            case "PageUp" or "PageDown":
                Press(new PickerTouchMove(pressed == "PageUp" ? -PageRows : PageRows));
                return true;
            case "Left" when Search is { SelectionStart: 0, SelectionLength: 0 } && FocusLastPart():
                return true;
            case "Backspace" when Search.Text.Length == 0:
                if (!repeat)
                    Press(new PickerTouchBackspace());
                return true;
            case "Application" when Results.Visibility == Visibility.Visible:
                if (!repeat && Results.SelectedItem is PickerResult marked)
                    ShowRowMenu(marked);
                return true;
            // Nothing takes Return now.
            case "Return":
                return true;
            default:
                return false;
        }
    }

    /// <summary>The rows a page holds, less one that stays in view.</summary>
    // Wrapped titles and larger text change how many rows actually fit.
    private long PageRows => (MenuArea.Visibility == Visibility.Visible ? MenuList : Results).ItemsPanelRoot
        is ItemsStackPanel panel ? Math.Max(1, panel.LastVisibleIndex - panel.FirstVisibleIndex) : 1;

    private void TrackFlyout(FlyoutBase flyout)
    {
        flyout.Opening += (_, _) =>
        {
            openFlyout = flyout;
            // A flyout's content takes the picker's own light or dark, not the system's.
            if (flyout is Flyout { Content: FrameworkElement content })
                content.RequestedTheme = Layout.ActualTheme;
        };
        // WinUI can return focus to the search before Closed; keys typed from
        // then on belong to the picker.
        flyout.Closing += (_, _) =>
        {
            if (openFlyout == flyout)
                openFlyout = null;
        };
        flyout.Closed += (_, _) =>
        {
            if (openFlyout == flyout)
                openFlyout = null;
            dispatcher.TryEnqueue(() =>
            {
                // Inside the open citation, a reference's menu hands focus back to its row.
                if (!menuOpen && active && AppWindow.IsVisible && settingsWindow is null)
                {
                    if (referencesOpen) ShowPanel(scene);
                    else if (PanelArea.Visibility == Visibility.Collapsed) FocusPicker();
                }
                HideIfInactive();
            });
        };
    }

    /// <summary>The library file in the app that opens it, or Zotero for a Zotero library, as the Mac opens them.</summary>
    private async void OpenSource(string? file)
    {
        HidePopup(returnFocus: false);
        if (!await LaunchAsync(file ?? "zotero://select/library"))
            ReportRequestFailure();
    }

    /// <summary>The engine's ways to choose a library, in its order and words, in a menu on the picker.</summary>
    private void ChooseLibrary() => Enqueue(async client => { await OfferLibraries(client); });

    private async Task<bool> OfferLibraries(PickerEngine client)
    {
        ulong opening = session;
        SettingsLibrarySources? offered;
        try
        {
            offered = (await client.SettingsReadAsync(new SettingsReadRequestDiscover(), closing.Token)).LibrarySources;
        }
        catch (PickerRequestException refusal)
        {
            SetStatus(refusal.Error.Text);
            return false;
        }
        if (offered is null || opening != session || !AppWindow.IsVisible || !CanChooseLibraryFile)
            return false;

        System.Action? chosen = null;
        var menu = new MenuFlyout();
        TrackFlyout(menu);
        foreach (var source in offered.Sources)
        {
            System.Action choose = source.Id switch
            {
                SettingsLibrarySourceId.PreviousZotero => () => QueueLibraryChoice(() => new SettingsChangeRequestRestoreNightly()),
                SettingsLibrarySourceId.Zotero => () => QueueLibraryChoice(() => new SettingsChangeRequestChooseZotero()),
                SettingsLibrarySourceId.ZoteroWeb => () => ShowLibraryDetail(new SettingsDetailTargetZoteroWeb()),
                SettingsLibrarySourceId.File => () => ChooseLibraryFile(this),
                SettingsLibrarySourceId.NewFile => () => StartLibraryFile(this),
            };
            var item = new MenuFlyoutItem { Text = source.Label };
            SettingsRows.Describe(item, source);
            item.Click += (_, _) => chosen = choose;
            menu.Items.Add(item);
            if (source.Id != SettingsLibrarySourceId.File) continue;
            var folder = new MenuFlyoutItem { Text = SettingsDeclaration.Text("intake-folder") };
            folder.Click += (_, _) => chosen = () => ChooseLibraryFolder(this);
            menu.Items.Add(folder);
        }
        // The file dialog opens over the picker once the menu has gone.
        menu.Closed += (_, _) =>
        {
            if (chosen is { } choose)
                dispatcher.TryEnqueue(() => choose());
        };
        menu.ShowAt(LibraryButton.Visibility == Visibility.Visible ? LibraryButton : Search);
        return true;
    }

    /// Opens what the engine named. Windows launches no `file:` link, so a
    /// local file opens in its own app; when the engine gives a page and that
    /// app takes one on its command line, the file opens at that page.
    /// Anything else opens as a link.
    internal static async Task<bool> LaunchAsync(string uri, ulong? page = null)
    {
        try
        {
            var target = new Uri(uri);
            if (!target.IsFile)
                return await Launcher.LaunchUriAsync(target);
            if (page is > 1 && PdfPageOpener.Open(target, page.Value))
                return true;
            return await Launcher.LaunchFileAsync(await Windows.Storage.StorageFile.GetFileFromPathAsync(target.LocalPath));
        }
        catch (Exception error) when (IsShellError(error) || error is UriFormatException)
        {
            return false;
        }
    }

    /// Shows a local file selected in File Explorer.
    internal static bool Reveal(string uri)
    {
        if (!Uri.TryCreate(uri, UriKind.Absolute, out var target) || !target.IsFile || !File.Exists(target.LocalPath))
            return false;
        try
        {
            using var process = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", $"/select,\"{target.LocalPath}\""));
            return process is not null;
        }
        catch (System.ComponentModel.Win32Exception)
        {
            return false;
        }
    }
}
