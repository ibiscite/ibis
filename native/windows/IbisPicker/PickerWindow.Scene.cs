using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;

namespace IbisPicker;

// The engine sends the whole window as one scene. This draws it and remembers nothing but the search text on its way,
// the keyboard focus and what is scrolled.
public sealed partial class PickerWindow
{
    private bool showItemType;
    private SearchIcon searchIcon = SearchIcon.Bird;
    private ulong? shownSay;
    // WinUI reads a notice out as it opens.
    private bool noticeOpened;

    private void ConfigureScene()
    {
        Results.Choose = ChooseResult;
        EnableDrag(CitationPreviewButton);
        EnableDrag(PagePreview);
        Search.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => searchSelectionIsSeeded = false), true);
        TrackFlyout(rowMenu);
        BindButton(FormatChooser, () => scene?.FormatButton);
        foreach (var button in new[] { LibraryButton, ScreenSearch, ClosePicker })
            BindButton(button, () => button.Tag as string);
        BindButton(MainButton, () => MainButton.Tag as string);
        var closeNotice = TrackGesture(NoticeBar, () => scene?.Says.FirstOrDefault()?.Close);
        NoticeBar.CloseButtonClick += (_, _) => closeNotice();
        bool over = false, focused = false;
        void PauseReceipt()
        {
            if (scene?.Says.FirstOrDefault() is { Close: not null } say)
                Press(new PickerTouchPauseNotice(over || focused, say.Id));
        }
        NoticeBar.PointerEntered += (_, _) => { over = true; PauseReceipt(); };
        NoticeBar.PointerExited += (_, _) => { over = false; PauseReceipt(); };
        NoticeBar.GotFocus += (_, _) => { focused = true; PauseReceipt(); };
        NoticeBar.LostFocus += (_, _) => { focused = false; PauseReceipt(); };
        Layout.ActualThemeChanged += (_, _) => ShowCitation(scene?.Citation);
        ShowScene(null);
    }

    private PickerButton? Named(string? id) =>
        id is null ? null : scene?.Buttons.FirstOrDefault(button => button.Id == id);

    private PickerButton[] Named(IEnumerable<string>? ids) => (ids ?? []).Select(Named).OfType<PickerButton>().ToArray();

    private void Draw(PickerScene next)
    {
        bool cited = scene?.Citation?.Text != next.Citation?.Text || scene?.Format != next.Format;
        TellOutside(next);
        if (scene?.Field.Typed != next.Field.Typed)
        {
            referencesOpen = false;
            detailsOrigin = null;
        }
        scene = next;
        ApplyLook(density);
        demo?.Observe(next);
        SetField(next.Field);
        ShowScene(next);
        Announce(next);
        if (AppWindow.IsVisible && next.Says.FirstOrDefault() is { Kind: PickerSayKind.Offer } offer)
            Press(new PickerTouchShown(offer.Id));
        if (searchScreenOnOpen)
        {
            openingFact = null;
            if (!next.Searching)
            {
                searchScreenOnOpen = false;
                if (typed == 0 && !composing && AppWindow.IsVisible && Named("cmd-SearchFromScreen") is { Off: null } command)
                    PressButton(command.Id);
            }
        }
        else if (openingFact is { } fact)
        {
            openingFact = null;
            if (typed == 0 && !composing && AppWindow.IsVisible && pendingDrop is null)
                Press(fact);
        }
        if (pendingDrop is { } dropped)
        {
            pendingDrop = null;
            Press(new PickerTouchDrop(dropped));
        }
        if (cited)
            foreach (var reader in previewWindows) reader.PickerChanged();
    }

    /// <summary>Null is a window that waits for its first scene.</summary>
    private void ShowScene(PickerScene? shown)
    {
        if (shown is null)
            ClearResults();
        else
            ShowResults(shown);
        ShowPrompt(shown?.Field.Prompt ?? SettingsDeclaration.Text("search"));
        ShowProgress();
        ShowSearchActions(shown);
        ShowButtons(SearchTools, Named(shown?.SearchTools));
        SearchTools.Visibility = Shown(SearchTools.Children.Count > 0);
        ShowFilters(shown?.Filters ?? []);
        ShowEmpty(shown?.Empty);
        ShowClue(shown?.Clue);
        ShowSay(shown?.Says.FirstOrDefault());
        ShowCitation(shown?.Citation);
        ShowFooter(shown);
        ShowPanel(shown);
        ShowBands();
        ApplyPin(shown?.Stays is true);
        if (shown is not null) PressEarlyMenu(shown);
    }

    /// <summary>The engine's text for the search. What was typed since then wins.</summary>
    private void SetField(PickerFieldText field)
    {
        if (field.Set is not { } set || set.Id == appliedText || composing || Search.Text != fieldText || set.After != typed)
            return;
        appliedText = set.Id;
        fieldText = set.Text;
        if (Search.Text != set.Text)
        {
            settingField = true;
            Search.Text = set.Text;
            settingField = false;
        }
        if (set.Selected)
            Search.SelectAll();
        else
            Search.Select(set.Text.Length, 0);
        searchSelectionIsSeeded = set.Selected;
        // Letters still held for a menu count from here now.
        (heldStart, heldLength) = (Search.SelectionStart, Search.SelectionLength);
    }

    private void ShowSearchActions(PickerScene? shown)
    {
        // While typing, WinUI owns the clear button. The empty field instead
        // exposes the same commands as the keyboard and Commands menu.
        bool idle = shown is { Panel: null } && Search.Text.Length == 0;
        LibraryName.Text = shown?.Library ?? "";
        ResultCount.Text = shown?.Count ?? "";
        void ActionButton(Button control, PickerButton? command)
        {
            control.Tag = command?.Id;
            control.Visibility = Shown(command is not null);
            if (command == null) return;
            control.IsEnabled = command.Off == null;
            Describe(control, command, command.Keys.FirstOrDefault() is { } key ? PickerKeys.Shown(key) : "");
        }
        ActionButton(LibraryButton, idle && LibraryName.Text.Length > 0 ? Named("cmd-ChooseLibrary") : null);
        if (LibraryButton.Visibility == Visibility.Visible)
            AutomationProperties.SetItemStatus(LibraryButton, LibraryName.Text);
        var screen = idle ? Named("cmd-SearchFromScreen") : null;
        ActionButton(ScreenSearch, screen);
        if (screen?.Symbol is { } glyph) ((FontIcon)ScreenSearch.Content).Glyph = glyph;
        ActionButton(ClosePicker, idle ? Named("escape") : null);
        ResultCount.Visibility = Shown(LibraryButton.Visibility != Visibility.Visible && ResultCount.Text.Length > 0);
        LibraryLine.Visibility = Shown(shown?.Panel == null &&
            (LibraryButton.Visibility == Visibility.Visible || ResultCount.Visibility == Visibility.Visible));
    }

    private void ShowProgress()
    {
        Searching.IsActive = opening || scene?.Searching is true || catalog?.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Loading;
        Searching.Visibility = Shown(Searching.IsActive);
        SearchMarkSlot.Opacity = Searching.IsActive ? 0 : 1;
        AutomationProperties.SetName(Searching, Search.PlaceholderText);
    }

    private void ShowPrompt(string prompt)
    {
        if (Search.PlaceholderText == prompt)
            return;
        Search.PlaceholderText = prompt;
        AutomationProperties.SetName(Search, prompt);
    }

    private void ShowSearchMark(SearchIcon icon)
    {
        searchIcon = icon;
        UIElement? mark = icon switch
        {
            SearchIcon.Bird => IbisSearchMark,
            SearchIcon.Magnifier => MagnifierMark,
            SearchIcon.None => null,
        };
        foreach (var child in SearchMarkSlot.Children)
            child.Visibility = child == mark ? Visibility.Visible : Visibility.Collapsed;
    }

    private static Visibility Shown(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;

    // Capture both the visible action and the drawing before a release, including
    // a Space press. Automation can also invoke a button without pointer events.
    private Action TrackGesture(UIElement owner, Func<string?> id, PickerSpot? on = null)
    {
        (Gesture? At, string? Id)? down = null;
        (Gesture?, string?) Start() => (Drawn(), id());
        owner.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => down = Start()), true);
        void ClearAfterClick()
        {
            var held = down;
            dispatcher.TryEnqueue(() => { if (down == held) down = null; });
        }
        owner.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => ClearAfterClick()), true);
        owner.AddHandler(UIElement.KeyUpEvent, new KeyEventHandler((_, _) => ClearAfterClick()), true);
        owner.PreviewKeyDown += (_, args) =>
        {
            if (!args.KeyStatus.WasKeyDown && args.Key is Windows.System.VirtualKey.Space or Windows.System.VirtualKey.Enter)
                down = Start();
        };
        owner.PointerCanceled += (_, _) => down = null;
        return () =>
        {
            var (at, action) = down ?? Start();
            down = null;
            if (action is not null && !(action == "pin" && (filterWaiting || composing)))
            {
                Press(at, new PickerTouchButton(action, on));
                Press(at, new PickerTouchUsed(Mouse: true, Button: action));
            }
        };
    }

    private void BindButton(ButtonBase made, Func<string?> id, PickerSpot? on = null)
    {
        var invoke = TrackGesture(made, id, on);
        made.Click += (_, _) => invoke();
    }

    private static FontIcon? Picture(PickerButton button)
    {
        // The Windows command catalogue resolves each symbol to a Segoe Fluent glyph.
        string? glyph = button.Checked is true ? "\uE73E" : button.Symbol;
        if (string.IsNullOrEmpty(glyph)) return null;
        var icon = new FontIcon { Glyph = glyph, FontSize = 14, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetAccessibilityView(icon, AccessibilityView.Raw);
        return icon;
    }

    // Buttons

    /// <summary>One button of the scene. One that can't be used now looks so, and pressing it says why.</summary>
    private Button SceneButton(PickerButton button, bool accent = false, bool keys = false, PickerSpot? on = null, bool icons = false)
    {
        string label = button.Short ?? button.Label;
        var words = new TextBlock { Text = label, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
        TrackPickerText(words);
        string key = button.Keys.FirstOrDefault() is { } chord ? PickerKeys.Shown(chord) : "";
        var made = new Button { Tag = button.Id };
        AutomationProperties.SetAutomationId(made, button.Id);
        FrameworkElement caption = words;
        var icon = Picture(button);
        if (icon is not null && icons)
            caption = icon;
        else if (icon is not null)
        {
            var line = new Grid { ColumnSpacing = DesignTokens.GapRelated };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            line.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(words, 1);
            line.Children.Add(icon);
            line.Children.Add(words);
            caption = line;
        }
        if (accent)
            made.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        else if (icons || keys)
            made.Style = (Style)Application.Current.Resources["SubtleButtonStyle"];
        if (keys && key.Length > 0 && !OpensMenu(button))
        {
            var cap = new TextBlock { Text = key, VerticalAlignment = VerticalAlignment.Center, Opacity = accessibility.HighContrast ? 1 : 0.7 };
            AutomationProperties.SetAccessibilityView(cap, AccessibilityView.Raw);
            TrackPickerText(cap);
            made.Content = new PickerButtonLabel { Children = { caption, cap } };
        }
        else
            made.Content = caption;
        Describe(made, button, key);
        BindButton(made, () => button.Id, on);
        return made;
    }

    private void Describe(ButtonBase made, PickerButton button, string key)
    {
        if (made.Content is UIElement content)
            content.Opacity = button.Off is null || accessibility.HighContrast ? 1 : 0.6;
        AutomationProperties.SetItemStatus(made, button.Off ?? "");
        AutomationProperties.SetName(made, button.Label);
        AutomationProperties.SetHelpText(made, button.Off ?? button.Description ?? "");
        AutomationProperties.SetAcceleratorKey(made, key);
        string tip = button.Description ?? button.Label;
        if (key.Length > 0 && (button.Description == null || OpensMenu(button)) && !tip.Contains(key))
            tip = $"{tip} ({key})";
        ToolTipService.SetToolTip(made, button.Off ?? tip);
    }

    private sealed record ButtonSet(PickerButton[] Buttons, PickerSpot? On);

    /// <summary>The same buttons stay in place, so a scene that arrives between press and release loses no click.
    /// New ones keep the keyboard on the button that had it.</summary>
    private void ShowButtons(Panel host, PickerButton[] buttons, bool accentFirst = false, bool keys = false, PickerSpot? on = null, bool icons = false)
    {
        if (host.Tag is ButtonSet { Buttons: var shown, On: var spot } && spot == on && shown.Length == buttons.Length && shown.Zip(buttons).All(pair => Same(pair.First, pair.Second)))
            return;
        host.Tag = new ButtonSet(buttons, on);
        string? focused = host.Children.OfType<Button>().FirstOrDefault(button => button.FocusState != FocusState.Unfocused)?.Tag as string;
        host.Children.Clear();
        foreach (var button in buttons)
            host.Children.Add(SceneButton(button, accentFirst && host.Children.Count == 0, keys, on, icons));
        if (focused is not null &&
            host.Children.OfType<Button>().FirstOrDefault(button => button.Tag as string == focused)?.Focus(FocusState.Programmatic) != true)
            Search.Focus(FocusState.Programmatic);
    }

    private static bool Same(PickerButton one, PickerButton other) =>
        one with { Keys = other.Keys } == other && one.Keys.Select(PickerKeys.Written).SequenceEqual(other.Keys.Select(PickerKeys.Written));

    private void ShowFooter(PickerScene? shown)
    {
        var actions = Named(shown?.Footer.Where(id => id != shown.Main));
        bool menu = shown?.Panel is PickerPanelMenu;
        if (menu && actions.Length == 0 && Named("escape") is { } close)
            actions = [close];
        ShowButtons(FooterButtons, actions, keys: true);
        FormatLabel.Text = menu ? "" : shown?.Format ?? "";
        var format = Named(shown?.FormatButton);
        FormatChooser.Visibility = Shown(format is not null);
        FormatName.Text = FormatLabel.Text;
        if (format != null)
            Describe(FormatChooser, format with { Short = shown!.Format }, format.Keys.FirstOrDefault() is { } chord ? PickerKeys.Shown(chord) : "");
        FormatLabel.Visibility = Shown(format is null && FormatLabel.Text.Length > 0);
        ToolTipService.SetToolTip(FormatLabel, FormatLabel.Text);
        var main = Named(shown?.Main);
        MainButton.Visibility = Shown(main is not null);
        MainButton.Tag = main?.Id;
        AutomationProperties.SetAutomationId(MainButton, practice is not null && main?.Id == "cite" ? "PracticeConfirm" :
            shown?.Panel is PickerPanelDetails details && details.Close == main?.Id ? "DetailsClose" : "MainButton");
        if (main is null)
            return;
        MainLabel.Text = main.Short ?? main.Label;
        MainIcon.Glyph = main.Checked is true ? "\uE73E" : main.Symbol ?? "";
        MainIcon.Visibility = Shown(MainIcon.Glyph.Length > 0);
        MainCap.Visibility = Shown(main.Keys.Any(key => PickerKeys.Written(key) == "Return"));
        Describe(MainButton, main, main.Keys.FirstOrDefault() is { } key ? PickerKeys.Shown(key) : "");
    }

    // The bands, from the search down

    /// <summary>The finished filters of the search, each with a cross that takes it away.</summary>
    private void ShowFilters(PickerChip[] filters)
    {
        FilterRow.Visibility = Shown(filters.Length > 0);
        if (Filters.Tag is PickerChip[] shown && shown.SequenceEqual(filters))
            return;
        Filters.Tag = filters;
        // The keys go back to the search before the button that has them goes away.
        if (Filters.Children.OfType<Button>().Any(chip => chip.FocusState != FocusState.Unfocused))
            Search.Focus(FocusState.Programmatic);
        Filters.Children.Clear();
        foreach (var filter in filters)
        {
            var content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapTight };
            content.Children.Add(PanelText(filter.Label));
            content.Children.Add(new FontIcon { Glyph = "\uE711", FontSize = 12 });
            var chip = new Button { Content = content };
            string remove = Named(filter.Button)?.Label ?? filter.Label;
            AutomationProperties.SetName(chip, remove);
            ToolTipService.SetToolTip(chip, remove);
            BindButton(chip, () => filter.Button);
            chip.Click += (_, _) => Search.Focus(FocusState.Programmatic);
            Filters.Children.Add(chip);
        }
    }

    private void ShowEmpty(PickerNothing? empty)
    {
        string before = EmptyTitle.Text;
        EmptyTitle.Text = empty?.Title ?? "";
        EmptyDetail.Text = empty?.Detail ?? "";
        EmptyDetail.Visibility = Shown(EmptyDetail.Text.Length > 0);
        ShowButtons(EmptyButtons, Named(empty?.Buttons), accentFirst: true, keys: true);
        if (EmptyButtons.Children.FirstOrDefault() is Button primary)
            AutomationProperties.SetAutomationId(primary, "EmptyPrimary");
        if (EmptyButtons.Children.Skip(1).FirstOrDefault() is Button secondary)
            AutomationProperties.SetAutomationId(secondary, "EmptySecondary");
        // The engine already announces the result count for a typed search.
        if (empty is not null && scene?.Count is null && before != empty.Title && AppWindow.IsVisible)
            FrameworkElementAutomationPeer.CreatePeerForElement(EmptyTitle)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private void ShowClue(PickerClue? clue)
    {
        ClueCard.Visibility = Shown(clue is not null);
        ClueTitle.Text = clue?.Title ?? "";
        ClueDetail.Text = clue?.Detail ?? "";
        ClueDetail.Visibility = Shown(ClueDetail.Text.Length > 0);
        ShowButtons(ClueButtons, Named(clue?.Buttons), accentFirst: true, keys: true);
    }

    /// <summary>The first thing the engine has to say; the next one shows once it is gone.</summary>
    private void ShowSay(PickerSay? say)
    {
        noticeOpened = say is not null && !NoticeBar.IsOpen;
        if (say is null)
        {
            shownSay = null;
            NoticeBar.IsOpen = false;
            NoticeBar.ActionButton = null;
            NoticeBar.Content = null;
            NoticeBar.Visibility = Visibility.Collapsed;
            return;
        }
        var buttons = Named(say.Buttons);
        NoticeBar.Severity = say.Kind switch
        {
            PickerSayKind.Problem => InfoBarSeverity.Warning,
            PickerSayKind.Done => InfoBarSeverity.Success,
            _ => InfoBarSeverity.Informational,
        };
        NoticeBar.Message = say.Text;
        NoticeBar.IsClosable = say.Close is not null;
        if (shownSay != say.Id || NoticeBar.Tag is not PickerButton[] shown || shown.Length != buttons.Length ||
            !shown.Zip(buttons).All(pair => Same(pair.First, pair.Second)))
        {
            NoticeBar.Tag = buttons;
            NoticeBar.ActionButton = buttons.Length == 1 ? SceneButton(buttons[0]) : null;
            if (buttons.Length > 1)
            {
                var actions = new PickerFooter();
                ShowButtons(actions, buttons);
                NoticeBar.Content = actions;
            }
            else
                NoticeBar.Content = null;
        }
        shownSay = say.Id;
        NoticeBar.Visibility = Visibility.Visible;
        NoticeBar.IsOpen = true;
    }

    /// <summary>What lies over the list hides it. The notice floats over the results, and stands below anything else.</summary>
    private void ShowBands()
    {
        bool empty = scene?.Empty is not null;
        bool covered = PanelArea.Visibility == Visibility.Visible || MenuArea.Visibility == Visibility.Visible;
        EmptyLibrary.Visibility = Shown(empty && !covered);
        Results.Visibility = Shown(!covered && (!empty || scene?.Sections.Any(s => s.Rows.Length > 0) == true));
        SuggestionArea.Visibility = ClueArea.Visibility = Shown(!covered);
        CitationFooter.Visibility = Shown(scene is not null &&
            (FooterButtons.Children.Count > 0 || FormatLabel.Text.Length > 0 || MainButton.Visibility == Visibility.Visible));
        Grid.SetRow(NoticeBar, Results.Visibility == Visibility.Visible ? Grid.GetRow(Results) : FooterRow(PickerFooterBand.Notice));
        ShowHint();
        ShowStatusLine();
        FitBody();
    }

    /// <summary>The keys for an empty search, over the first group, or alone where no group carries them.</summary>
    private void ShowHint()
    {
        string? hint = Results.Visibility == Visibility.Visible && !NoticeBar.IsOpen ? scene?.Hint : null;
        var first = resultGroups.FirstOrDefault();
        bool inGroup = first?.HintVisibility == Visibility.Visible;
        first?.ShowHint(inGroup ? hint : null);
        EmptySearchKeys.Text = inGroup ? "" : hint ?? "";
        EmptySearchKeys.Visibility = Shown(EmptySearchKeys.Text.Length > 0);
        ToolTipService.SetToolTip(Search, hint);
    }

    /// <summary>
    /// What the window itself has to say sits where the citation goes, so the footer stays one band.
    /// </summary>
    private void ShowStatusLine()
    {
        // The format sample already shows the proposed citation. The old style's
        // shelf is not actionable while a menu owns the list.
        bool citation = scene?.Panel is not PickerPanelMenu && CitationPreviewButton.Visibility == Visibility.Visible;
        string text = remark ?? "";
        bool said = remark is not null && Status.Text != text;
        Status.Text = text;
        Status.Visibility = Shown(text.Length > 0);
        ShelfSurface.Visibility = CitationLine.Visibility = Shown(citation);
        PreviewStrip.Visibility = Shown(citation || text.Length > 0);
        if (said && AppWindow.IsVisible)
            FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    // Speech

    private ResultAnnouncement? pendingAnnouncement;

    private sealed record ResultAnnouncement(string Search, string? Count, string? Selection, TimeSpan Delay);

    private void CancelResultAnnouncement() => pendingAnnouncement = null;

    private void Announce(PickerScene shown)
    {
        if (!active || !AppWindow.IsVisible || shown.Announcement is not { } change)
            return;

        var pending = pendingAnnouncement;
        if (change.Results is { } results)
        {
            var count = results.Count;
            var delay = TimeSpan.FromMilliseconds(results.DelayMs);
            if (results.KeepCount && pending?.Count is { } previous && pending.Search == fieldText)
            {
                count = previous;
                delay = pending.Delay;
            }
            pending = shown.Field.Typed == typed && (count is not null || results.Selection is not null)
                ? new ResultAnnouncement(fieldText, count, results.Selection, delay)
                : null;
        }

        if (change.Citation.Length != 0 || change.Notice is not null || change.Hint is not null)
        {
            CancelResultAnnouncement();
            Speak([.. change.Citation, .. new[] { noticeOpened ? null : change.Notice, change.Hint, pending?.Count, pending?.Selection }.OfType<string>()],
                "PickerChange");
            return;
        }

        if (pending != pendingAnnouncement)
        {
            pendingAnnouncement = pending;
            if (pending is not null)
                _ = AnnounceResults(pending);
        }
    }

    private async Task AnnounceResults(ResultAnnouncement announcement)
    {
        await Task.Delay(announcement.Delay);
        if (!ReferenceEquals(pendingAnnouncement, announcement))
            return;
        CancelResultAnnouncement();
        if (announcement.Search == fieldText)
            Speak(new[] { announcement.Count, announcement.Selection }.OfType<string>(), "PickerResults");
    }

    private void Speak(IEnumerable<string> parts, string activity)
    {
        if (!active || !AppWindow.IsVisible || closing.IsCancellationRequested)
            return;
        string text = string.Join("\n", parts);
        if (text.Length > 0)
            FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseNotificationEvent(
                AutomationNotificationKind.Other, AutomationNotificationProcessing.CurrentThenMostRecent, text, activity);
    }
}
