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
        SearchArea.Visibility = Shown(panel is not PickerPanelDetails);
        var references = shown?.Citation?.References ?? [];
        // Remember an occurrence, not the work or its position. The same work can be cited twice.
        string? restore = null;
        if (panel is PickerPanelDetails opening && opening.Reference < (ulong)references.Length)
        {
            var id = references[opening.Reference].Id;
            if (referencesOpen && ReferenceRows.Any(row =>
                    row.FocusState != FocusState.Unfocused && row.Tag as string == id))
                detailsOrigin = id;
            if (detailsOrigin != id) detailsOrigin = null;
        }
        // Closing a flyout redraws the current rows before the engine replies.
        // Keep the menu's origin through that redraw.
        else if (editor != null || panel != null || references.Length == 0)
        {
            if (editor != null && panel == null && detailsOrigin != null && references.Any(r => r.Id == detailsOrigin))
            {
                restore = detailsOrigin;
            }
            detailsOrigin = null;
        }
        // Adding a paper or refreshing the preview never opens the shelf.
        if (panel != null || references.Length == 0) referencesOpen = false;
        else if (restore != null) referencesOpen = true;
        // The same shelf heads its contents in the slot vacated by search suggestions.
        bool raised = referencesOpen || panel is PickerPanelDetails;
        Grid.SetRow(PreviewStrip, raised ? 0 : FooterRow(PickerFooterBand.Citation));
        ShelfChevron.Glyph = raised ? "\uE70E" : "\uE70D";
        Preview.MaxLines = referencesOpen ? 0 : 2;
        CitationProblems.Visibility = Shown(!referencesOpen && CitationProblems.Text.Length > 0);
        ShowPaper(shown?.Peek);
        ShowMenu(panel as PickerPanelMenu);

        bool wasOpen = PanelArea.Visibility == Visibility.Visible;
        bool closedDetails = editor != null && panel == null;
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
                else if (shownReferences is null || !menuOpen && !SameReferences(shownReferences, references))
                {
                    shownReferences = references;
                    ShowReferences(references);
                }
                break;
        }
        PanelArea.Visibility = Shown(PanelContent.Children.Count > 0);
        if (!wasOpen && referencesOpen)
            PanelArea.ChangeView(null, 0, null, true);
        if (active && restore == null && (closedDetails || wasOpen && PanelArea.Visibility == Visibility.Collapsed))
            dispatcher.TryEnqueue(() =>
            {
                if (active && editor == null && !referencesOpen && !menuOpen) FocusPicker();
            });
        if (restore != null)
            dispatcher.TryEnqueue(() =>
            {
                if (active && referencesOpen)
                    ReferenceRows.FirstOrDefault(row => row.Tag as string == restore)?.Focus(FocusState.Keyboard);
            });
        ApplyFrame();
    }

    private static bool SameReferences(PickerReference[] shown, PickerReference[] next) =>
        shown.Length == next.Length && shown.Zip(next).All(pair =>
            pair.First with { Menu = pair.Second.Menu } == pair.Second &&
            pair.First.Menu.Length == pair.Second.Menu.Length && pair.First.Menu.Zip(pair.Second.Menu).All(group =>
                group.First.Label == group.Second.Label && group.First.Buttons.SequenceEqual(group.Second.Buttons)));

    // The fields of one reference

    private void ShowDetails(PickerPanelDetails panel, PickerReference reference)
    {
        if (catalog is not { } choices)
            return;
        // Text as typed stays while the engine answers. Only a change from elsewhere, such as Undo, fills the fields anew.
        if (editor?.Shows(panel.Reference, reference) != true)
        {
            var row = scene?.Sections.SelectMany(section => section.Rows).FirstOrDefault(row => row.Id == reference.Item);
            var opened = new CitationDetailsEditor(panel.Reference, reference, row, panel.Locators, showItemType, TrackPickerText,
                (control, kind, details) =>
                {
                    if (scene?.Panel is PickerPanelDetails current && current.Reference == panel.Reference &&
                        scene.Citation?.References.ElementAtOrDefault((int)current.Reference)?.Id == reference.Id)
                        Press(new PickerTouchDetails(control, details, kind, panel.Reference));
                }, () => Press(new PickerTouchComposing()));
            opened.Content.Width = double.NaN;
            opened.Content.Margin = new Thickness(DesignTokens.GapGroup, DesignTokens.GapRelated, DesignTokens.GapGroup, 0);
            // The button at the bottom of the window closes it too. One is enough.
            if (panel.Close != scene?.Main && Named(panel.Close) is { } close)
            {
                var done = SceneButton(close, keys: true);
                AutomationProperties.SetAutomationId(done, "DetailsClose");
                opened.Content.Children.Add(done);
            }
            editor = opened;
            // Wait for WinUI to move focus off the disappearing search/menu first.
            opened.Content.Loaded += (_, _) =>
            {
                if (editor == opened && active)
                    opened.FocusLocator();
            };
            ShowReferences(scene!.Citation!.References, opened, panel.Reference);
        }
        var forms = panel.Forms.Join(choices.Forms, form => form, option => option.Form, (_, option) => option);
        editor!.ShowForms(forms.ToArray(), panel.Examples);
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
            same.Changes?.Diff == ask.Changes?.Diff && same.Changes?.Summary == ask.Changes?.Summary && same.Buttons.SequenceEqual(ask.Buttons) &&
            PanelContent.Children.LastOrDefault() is PickerFooter controls)
        {
            ShowButtons(controls, Named(ask.Buttons), accentFirst: true, keys: true);
            return;
        }
        shownAsk = ask;
        PanelArea.ChangeView(null, 0, null, true);
        PanelContent.Children.Clear();
        var title = PanelText(ask.Title, "SubtitleTextBlockStyle");
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level1);
        PanelContent.Children.Add(title);
        foreach (string paragraph in ask.Text)
        {
            var words = PanelText(paragraph);
            words.IsTextSelectionEnabled = true;
            PanelContent.Children.Add(words);
        }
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
        words.FontFamily = new FontFamily(Monospace);
        words.IsTextSelectionEnabled = true;
        return new Border { Child = words, Style = (Style)Layout.Resources["PeekSurface"] };
    }

    // Commands, formats or files. Typing filters them and the arrows move the mark, all through the engine.

    private string filter = "";
    private bool filterWaiting;
    private (string Id, Gesture? At)? menuClick;
    private (string? Label, string? Sample) shownSample;

    // Letters typed after the keys for Commands or formats, before the menu is drawn. They belong to it, not to the search.
    private string? heldForMenu;
    private int holding;
    // The search's caret then. During a change Windows already reports the caret after it.
    private int heldStart, heldLength;
    // The engine's own text for the search is nothing the person typed, so no menu gets it.
    private bool settingField;
    // The buttons of Commands and formats as last shown, and the one whose key came before this opening's first scene.
    private PickerButton[] menuKeys = [];
    private (string Id, string Key)? earlyMenu;

    private void CancelMenuInput()
    {
        ReleaseLetters();
        holding++;
        ClearMenuChoice();
        menuClick = null;
    }

    private static bool OpensMenu(PickerButton button) => button.Id is "cmd-Actions" or "cmd-Format";

    private bool HoldEarlyMenu(string pressed)
    {
        if (Array.Find(menuKeys, button => PickerKeys.Has(button.Keys, pressed)) is not { } button) return false;
        earlyMenu = (button.Id, pressed);
        HoldLetters();
        return true;
    }

    private void PressEarlyMenu(PickerScene shown)
    {
        if (shown.Buttons.Any(OpensMenu)) menuKeys = shown.Buttons.Where(OpensMenu).ToArray();
        if (earlyMenu is not { } request || shown.Panel is not null || Named(request.Id) is not { Off: null } button) return;
        earlyMenu = null;
        if (PickerKeys.Has(button.Keys, request.Key)) PressButton(button.Id);
        else RestoreLetters();
    }

    private async void HoldLetters()
    {
        heldForMenu = "";
        (heldStart, heldLength) = (Search.SelectionStart, Search.SelectionLength);
        int mine = ++holding;
        await Task.Delay(4000);
        // No menu came: the letters are typed text after all.
        if (mine == holding) RestoreLetters();
    }

    private void RestoreLetters()
    {
        if (ReleaseLetters() is { Length: > 0 } letters)
            Search.SelectedText = letters;
    }

    private string? ReleaseLetters()
    {
        earlyMenu = null;
        var letters = heldForMenu;
        heldForMenu = null;
        return letters;
    }

    private void HoldForMenu(TextBox sender, TextBoxBeforeTextChangingEventArgs args)
    {
        if (composing || settingField) return;
        string now = Search.Text, next = args.NewText;
        int start = Math.Min(heldStart, now.Length), after = Math.Max(0, now.Length - start - heldLength);
        int typedLetters = next.Length - start - after;
        if (heldForMenu is not { } held)
        {
            // Pressed before the menu took the keyboard, a letter can still arrive here after it. The engine would take
            // it for a new search and close the menu.
            if (scene?.Panel is not PickerPanelMenu || typedLetters != 1 ||
                !next.StartsWith(now[..start], StringComparison.Ordinal) || !next.EndsWith(now[^after..], StringComparison.Ordinal))
                return;
            args.Cancel = true;
            int caret = MenuFilter.SelectionStart;
            MenuFilter.Text = MenuFilter.Text.Insert(caret, next.Substring(start, 1));
            MenuFilter.Select(caret + 1, 0);
            SendFilter();
            return;
        }
        if (typedLetters < 0) held = held.Length > 0 ? held[..^1] : held;
        else if (next.StartsWith(now[..start], StringComparison.Ordinal)) held += next.Substring(start, typedLetters);
        heldForMenu = held;
        args.Cancel = true;
    }

    // Resolve navigation against the filtered list. Return can follow a mark
    // only when the same enabled choice was visible at the time of the key.
    private readonly List<int> menuSteps = [];
    private PickerButton? menuMark;
    private (Gesture At, PickerButton Button, string Filter)? menuReturn;

    private void ClearMenuChoice()
    {
        menuSteps.Clear();
        menuMark = null;
        menuReturn = null;
    }

    private PickerButton? MenuDestination(PickerPanelMenu menu)
    {
        var choices = Named(menu.Groups.SelectMany(group => group.Buttons)).Where(button => button.Off is null).ToArray();
        if (choices.Length == 0) return null;
        int at = Array.FindIndex(choices, button => button.Id == (menuMark?.Id ?? menu.Marked));
        foreach (int step in menuSteps) at = Math.Clamp(at + step, 0, choices.Length - 1);
        return at < 0 ? null : choices[at];
    }

    private void MoveMenu(PickerPanelMenu menu)
    {
        menuMark = MenuDestination(menu);
        menuSteps.Clear();
        if (menuMark is { } mark) Press(new PickerTouchMark(mark.Id));
    }

    private void AcceptMenu(PickerPanelMenu menu)
    {
        bool moving = menuSteps.Count > 0 || menuMark is not null;
        if (!moving && (MenuList.SelectedItem is not ListViewItem { Tag: string selected } || selected != menu.Marked))
            return;
        if (moving || filterWaiting)
        {
            if (MenuDestination(menu) is { } target && Drawn() is { } at)
                menuReturn = (at, target, MenuFilter.Text);
        }
        else if (menu.Marked is { } choice && Named(choice) is { Off: null })
            PressButton(choice);
    }

    private void FinishMenuInput(PickerPanelMenu menu)
    {
        if (filterWaiting || composing) return;
        if (menuSteps.Count > 0) MoveMenu(menu);
        if (menuMark is { } mark)
        {
            if (Named(mark.Id) is not { Off: null } now || !Same(mark, now))
            {
                ClearMenuChoice();
                return;
            }
            if (menuReturn is { } held && !Same(held.Button, mark)) menuReturn = null;
            if (menu.Marked != mark.Id) return;
            menuMark = null;
        }
        if (menuReturn is not { } pressed) return;
        menuReturn = null;
        if (pressed.At.Opening == session && menu.Filter == pressed.Filter &&
            menu.Marked == pressed.Button.Id && scene is { } current && current.Main == pressed.Button.Id &&
            Named(pressed.Button.Id) is { Off: null } button && Same(pressed.Button, button))
            Press(pressed.At with { Scene = current.Number }, new PickerTouchButton(button.Id));
    }

    private void FilterChanged(TextBox sender, TextBoxTextChangingEventArgs args) => SendFilter();

    private void SendFilter()
    {
        if (composing || scene?.Panel is not PickerPanelMenu || MenuFilter.Text == filter) return;
        filter = MenuFilter.Text;
        filterWaiting = true;
        ClearMenuChoice();
        Press(new PickerTouchFilter(filter));
    }

    private void ShowMenu(PickerPanelMenu? menu)
    {
        bool wasOpen = MenuArea.Visibility == Visibility.Visible;
        MenuArea.Visibility = MenuFilter.Visibility = Shown(menu is not null);
        Search.Visibility = Shown(menu is null);
        if (menu is null)
        {
            shownMenu = "";
            menuClick = null;
            ClearMenuChoice();
            ShowSample(null);
            if (MenuList.Items.Count > 0) MenuList.Items.Clear();
            if (wasOpen)
            {
                filter = MenuFilter.Text = "";
                filterWaiting = false;
                if (active && scene?.Panel is not PickerPanelDetails) FocusPicker();
            }
            return;
        }
        if (!wasOpen || MenuTitle.Text != menu.Title)
        {
            ClearMenuChoice();
            filter = menu.Filter;
            MenuFilter.Text = filter;
            if (active) MenuFilter.Focus(FocusState.Programmatic);
            if (ReleaseLetters() is { Length: > 0 } letters)
            {
                MenuFilter.Text = filter + letters;
                MenuFilter.Select(MenuFilter.Text.Length, 0);
                SendFilter();
            }
        }
        filterWaiting = menu.Filter != MenuFilter.Text;
        MenuFilter.PlaceholderText = menu.Title;
        AutomationProperties.SetName(MenuFilter, menu.Title);
        ShowSample(menu.Preview);
        MenuTitle.Text = menu.Title;
        MenuAbout.Text = menu.About ?? "";
        MenuAbout.Visibility = Shown(MenuAbout.Text.Length > 0);
        AutomationProperties.SetName(MenuList, menu.Title);

        var groups = menu.Groups.Select(group => (group.Label, Buttons: Named(group.Buttons))).ToArray();
        string key = string.Join('\u001e', groups.SelectMany(group => group.Buttons.Select(button => string.Join('\u001f',
            button.Id, button.Label, button.Symbol, button.Description, button.Off, button.Checked, string.Concat(button.Keys.Select(PickerKeys.Written))))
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
        FinishMenuInput(menu);
    }

    private ListViewItem MenuRow(PickerButton button)
    {
        var line = new Grid { ColumnSpacing = DesignTokens.GapGroup, Tag = button.Id, Opacity = button.Off is null || accessibility.HighContrast ? 1 : 0.6 };
        foreach (var width in new[] { new GridLength(16), new GridLength(1, GridUnitType.Star), GridLength.Auto })
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        if (Picture(button) is { } icon) line.Children.Add(icon);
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
        item.AddHandler(UIElement.PointerPressedEvent, new Microsoft.UI.Xaml.Input.PointerEventHandler((_, _) =>
        {
            ClearMenuChoice();
            menuClick = (button.Id, Drawn());
        }), true);
        item.AddHandler(UIElement.PointerReleasedEvent, new Microsoft.UI.Xaml.Input.PointerEventHandler((_, _) =>
        {
            var held = menuClick;
            dispatcher.TryEnqueue(() => { if (menuClick == held) menuClick = null; });
        }), true);
        item.PointerCanceled += (_, _) => menuClick = null;
        AutomationProperties.SetAutomationId(item, button.Id);
        AutomationProperties.SetName(item, button.Label);
        if (button.Checked is true) AutomationProperties.SetItemStatus(item, scene?.Panel is PickerPanelMenu { About: not null }
            ? SettingsDeclaration.Text("currentFormat") : "✓");
        AutomationProperties.SetHelpText(item, button.Off ?? button.Description ?? "");
        AutomationProperties.SetAcceleratorKey(item, shortcut);
        return item;
    }

    private void MenuClicked(object sender, ItemClickEventArgs args)
    {
        var hit = menuClick;
        ClearMenuChoice();
        menuClick = null;
        if (!filterWaiting && args.ClickedItem is FrameworkElement { Tag: string id } && (hit is null || hit.Value.Id == id))
            Press(hit is { } click ? click.At : Drawn(), new PickerTouchButton(id));
    }

    private void ArrangeSample()
    {
        bool show = SampleViewport.Visibility == Visibility.Visible;
        bool beside = show && MenuArea.ActualWidth >= LayoutTokens.PickerFrame(PickerSize.Compact).Width * ReadingScale;
        SampleColumn.Width = beside ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
        SampleRow.Height = show && !beside ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
        Grid.SetColumn(SampleViewport, beside ? 1 : 0);
        Grid.SetRow(SampleViewport, beside ? 1 : 2);
    }

    private void ShowSample(PickerFormatPreviewResult? preview)
    {
        string? key = preview is null ? null :
            System.Text.Json.JsonSerializer.Serialize(preview, EngineContractJson.Default.PickerFormatPreviewResult);
        string? label = preview != null && scene?.Panel is PickerPanelMenu menu ? Named(menu.Marked)?.Label : null;
        if (shownSample == (label, key)) return;
        shownSample = (label, key);
        SampleViewport.Visibility = Shown(preview is not null);
        ArrangeSample();
        Sample.Children.Clear();
        if (preview is null) return;
        if (label != null)
            Sample.Children.Add(PanelText(label, "BodyStrongTextBlockStyle"));
        var sample = preview.Sample;
        if (preview.Citation is { } citation)
        {
            var sentence = PanelText("");
            AutomationProperties.SetAutomationId(sentence, "FormatPreviewSentence");
            ShowDisplay(sentence, citation.Display, citation.Text, singleLine: false);
            if (sample?.NoteMark is { } mark)
            {
                var context = PanelText(sample.Before + mark + sample.After);
                AutomationProperties.SetAutomationId(context, "FormatPreviewSentence");
                AutomationProperties.SetAutomationId(sentence, "FormatPreviewNote");
                Sample.Children.Add(context);
                sentence.Inlines.Insert(0, new Microsoft.UI.Xaml.Documents.Run { Text = mark + " " });
            }
            else if (sample is not null)
            {
                sentence.Inlines.Insert(0, new Microsoft.UI.Xaml.Documents.Run { Text = sample.Before + " " });
                sentence.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = sample.After });
            }
            else Sample.Children.Add(PanelText(citation.Label, "SecondaryCaptionTextBlockStyle"));
            Sample.Children.Add(sentence);
        }
        if (preview.Entry is { } entry)
        {
            var heading = PanelText(sample?.Heading ?? entry.Label, "BodyStrongTextBlockStyle");
            AutomationProperties.SetAutomationId(heading, "FormatPreviewHeading");
            Sample.Children.Add(heading);
            double indent = sample?.HangingIndent is true ? 20 : 0;
            var words = new RichTextBlock { Margin = new Thickness(indent, 0, 0, 0) };
            // Each entry is a paragraph of its own: only a paragraph's first line hangs out.
            foreach (var one in Entries(entry))
            {
                var paragraph = new Microsoft.UI.Xaml.Documents.Paragraph { TextIndent = -indent };
                AppendDisplayRuns(paragraph.Inlines, one, singleLine: false);
                words.Blocks.Add(paragraph);
            }
            AutomationProperties.SetAutomationId(words, "FormatPreviewBibliography");
            AutomationProperties.SetName(words, entry.Text);
            TrackPickerText(words);
            Sample.Children.Add(words);
        }
    }

    private static List<List<DisplayRun>> Entries(PickerPeekText entry)
    {
        var entries = new List<List<DisplayRun>> { new() };
        var runs = entry.Display.Nodes.SelectMany(node => node.Content).ToArray();
        foreach (var run in runs.Length > 0 ? runs : [new DisplayRun(entry.Text)])
        {
            string[] lines = run.Text.Split('\n');
            for (int line = 0; line < lines.Length; line++)
            {
                if (line > 0) entries.Add([]);
                if (lines[line].Length > 0) entries[^1].Add(run with { Text = lines[line] });
            }
        }
        entries.RemoveAll(one => one.Count == 0);
        return entries;
    }
}
