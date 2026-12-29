using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

// What lies over the list: choices, the fields of one reference, or a question. A paper stands beside it instead.
public sealed partial class PickerWindow
{
    private CitationDetailsEditor? editor;
    private PickerPanelAsk? shownAsk;
    private string shownMenu = "";
    private PickerReference[]? shownReferences;

    private void ShowPanel(PickerScene? shown)
    {
        var panel = shown?.Panel;
        var references = shown?.Citation?.References ?? [];
        referencesOpen &= panel is null or PickerPanelPaper && references.Length > 0;
        ShelfChevron.Glyph = referencesOpen ? "\uE70E" : "\uE70D";
        ShowPaper(panel as PickerPanelPaper);
        ShowMenu(panel as PickerPanelMenu);

        bool wasOpen = PanelArea.Visibility == Visibility.Visible;
        if (panel is not PickerPanelDetails)
            editor = null;
        if (panel is not PickerPanelAsk)
            shownAsk = null;
        if (!referencesOpen)
            shownReferences = null;
        switch (panel)
        {
            case PickerPanelDetails details when details.Reference < (ulong)references.Length:
                ShowDetails(details, references[details.Reference]);
                break;
            case PickerPanelAsk ask:
                ShowQuestion(ask);
                break;
            default:
                if (!referencesOpen)
                    PanelContent.Children.Clear();
                // An open menu hangs from its row, so the row stays until the menu has gone.
                else if (shownReferences is null || !menuOpen && !shownReferences.SequenceEqual(references))
                {
                    shownReferences = references;
                    ShowReferences(references);
                }
                break;
        }
        PanelArea.Visibility = Shown(PanelContent.Children.Count > 0);
        if (wasOpen && PanelArea.Visibility == Visibility.Collapsed && active)
            Search.Focus(FocusState.Programmatic);
        ApplyFrame();
    }

    // The fields of one reference

    private void ShowDetails(PickerPanelDetails panel, PickerReference reference)
    {
        if (catalog is not { } choices)
            return;
        // Text as typed stays while the engine answers. Only a change from elsewhere, such as Undo, fills the fields anew.
        if (editor?.Shows(panel.Reference, reference) != true)
        {
            var row = scene?.Sections.SelectMany(section => section.Rows).FirstOrDefault(row => row.Id == reference.Item);
            var opened = new CitationDetailsEditor(panel.Reference, reference, row, choices.Locators, showItemType,
                details => Press(new PickerTouchDetails(details, panel.Reference)));
            opened.Content.Width = double.NaN;
            opened.Content.Margin = new Thickness(DesignTokens.GapGroup, DesignTokens.GapRelated, DesignTokens.GapGroup, 0);
            if (Named(panel.Close) is { } close)
                opened.Content.Children.Add(SceneButton(close, keys: true));
            editor = opened;
            PanelContent.Children.Clear();
            PanelContent.Children.Add(opened.Content);
            dispatcher.TryEnqueue(() =>
            {
                if (editor == opened && active)
                    opened.FocusLocator();
            });
        }
        editor!.ShowForms(choices.Forms.Where(option => panel.Forms.Contains(option.Form)).ToArray());
    }

    private bool CloseDetails()
    {
        if (scene?.Panel is not PickerPanelDetails panel)
            return false;
        PressButton(panel.Close);
        return true;
    }

    // A question before something is saved or sent

    private void ShowQuestion(PickerPanelAsk ask)
    {
        if (shownAsk is { } same && same.Title == ask.Title && same.Text.SequenceEqual(ask.Text) && same.Sends == ask.Sends &&
            same.Changes?.Diff == ask.Changes?.Diff && same.Changes?.Summary == ask.Changes?.Summary && same.Buttons.SequenceEqual(ask.Buttons))
            return;
        shownAsk = ask;
        PanelContent.Children.Clear();
        var title = PanelText(ask.Title, "SubtitleTextBlockStyle");
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level1);
        PanelContent.Children.Add(title);
        foreach (string paragraph in ask.Text)
            PanelContent.Children.Add(PanelText(paragraph));
        if (ask.Sends is { } sends)
            PanelContent.Children.Add(WordForWord(sends));
        if (ask.Changes is { } changes)
        {
            PanelContent.Children.Add(PanelText(changes.Summary, "BodyStrongTextBlockStyle"));
            if (changes.Diff.Length > 0)
                PanelContent.Children.Add(WordForWord(changes.Diff));
        }
        var buttons = new PickerFooter();
        ShowButtons(buttons, Named(ask.Buttons), accentFirst: true, keys: true);
        PanelContent.Children.Add(buttons);
        PanelArea.Visibility = Visibility.Visible;
        FrameworkElementAutomationPeer.CreatePeerForElement(title)?.RaiseNotificationEvent(
            AutomationNotificationKind.Other, AutomationNotificationProcessing.CurrentThenMostRecent,
            string.Join("\n", ask.Text.Prepend(ask.Title)), "PickerQuestion");
    }

    private Border WordForWord(string text)
    {
        var words = PanelText(text);
        words.FontFamily = new FontFamily("Cascadia Mono, Consolas");
        words.IsTextSelectionEnabled = true;
        return new Border { Child = words, Style = (Style)Layout.Resources["PeekSurface"] };
    }

    // Commands, formats or files. Typing filters them and the arrows move the mark, all through the engine.

    private void ShowMenu(PickerPanelMenu? menu)
    {
        MenuArea.Visibility = Shown(menu is not null);
        if (menu is null)
        {
            shownMenu = "";
            MenuList.Items.Clear();
            return;
        }
        MenuTitle.Text = menu.Title;
        MenuAbout.Text = menu.About ?? "";
        MenuAbout.Visibility = Shown(MenuAbout.Text.Length > 0);
        AutomationProperties.SetName(MenuList, menu.Title);

        var groups = menu.Groups.Select(group => (group.Label, Buttons: Named(group.Buttons))).ToArray();
        string key = string.Join('\u001e', groups.SelectMany(group => group.Buttons.Select(button => string.Join('\u001f',
            button.Id, button.Label, button.Description, button.Off, button.Checked, string.Concat(button.Keys.Select(PickerKeys.Written))))
            .Prepend(group.Label ?? "")));
        if (key != shownMenu)
        {
            shownMenu = key;
            MenuList.Items.Clear();
            foreach (var (label, buttons) in groups)
            {
                if (label is not null)
                {
                    var heading = PanelText(label, "SecondaryCaptionTextBlockStyle");
                    AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
                    MenuList.Items.Add(new ListViewItem { Content = heading, IsHitTestVisible = false, IsTabStop = false, MinHeight = 0 });
                }
                foreach (var button in buttons)
                    MenuList.Items.Add(MenuRow(button));
            }
        }
        var marked = MenuList.Items.OfType<ListViewItem>().FirstOrDefault(item => item.Tag is string id && id == menu.Marked);
        if (!ReferenceEquals(MenuList.SelectedItem, marked))
        {
            MenuList.SelectedItem = marked;
            if (marked is not null)
                MenuList.ScrollIntoView(marked);
        }
    }

    private ListViewItem MenuRow(PickerButton button)
    {
        var line = new Grid { ColumnSpacing = DesignTokens.GapGroup, Tag = button.Id, Opacity = button.Off is null ? 1 : 0.45 };
        foreach (var width in new[] { new GridLength(16), new GridLength(1, GridUnitType.Star), GridLength.Auto })
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        if (button.Checked is true)
            line.Children.Add(new FontIcon { Glyph = "\uE73E", FontSize = 14 });
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(PanelText(button.Label));
        if ((button.Off ?? button.Description) is { } more)
            words.Children.Add(PanelText(more, "SecondaryCaptionTextBlockStyle"));
        Grid.SetColumn(words, 1);
        line.Children.Add(words);
        string shortcut = button.Keys.FirstOrDefault() is { } chord ? PickerKeys.Shown(chord) : "";
        if (shortcut.Length > 0)
        {
            var cap = PanelText(shortcut, "SecondaryCaptionTextBlockStyle");
            cap.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(cap, 2);
            line.Children.Add(cap);
        }
        var item = new ListViewItem
        {
            Content = line, Tag = button.Id, MinHeight = LayoutTokens.PickerPaletteRow,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetName(item, button.Label);
        AutomationProperties.SetHelpText(item, button.Off ?? button.Description ?? "");
        AutomationProperties.SetAcceleratorKey(item, shortcut);
        return item;
    }

    private void MenuClicked(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is FrameworkElement { Tag: string id })
            PressButton(id);
    }
}
