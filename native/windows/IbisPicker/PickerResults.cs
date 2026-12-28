using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace IbisPicker;

// SelectionChanged also fires as WinUI replaces rows. Only forward explicit choices.
public sealed partial class PickerResultList : ListView
{
    internal Action<PickerResult>? Choose { get; set; }

    public PickerResultList()
    {
        ItemClick += (_, args) => Choose?.Invoke((PickerResult)args.ClickedItem);
        AddHandler(KeyDownEvent, new KeyEventHandler(RowKeyDown), true);
    }

    private void RowKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.OriginalSource is not ListViewItem { Content: PickerResult origin })
            return;
        var key = PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode);
        if (key == "Space")
            Choose?.Invoke(origin);
        // Let WinUI navigate group headings, then take only a row the key moved to.
        else if (key is "Up" or "Down" or "Home" or "End" or "PageUp" or "PageDown" &&
            FocusManager.GetFocusedElement(XamlRoot) is ListViewItem { Content: PickerResult target } && target != origin)
            Choose?.Invoke(target);
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new ListPeer(this);

    private sealed partial class ListPeer(PickerResultList list) : ListViewAutomationPeer(list)
    {
        protected override ItemAutomationPeer OnCreateItemAutomationPeer(object item) =>
            item is PickerResult result ? new RowPeer(result, this, list) : base.OnCreateItemAutomationPeer(item);
    }

    private sealed partial class RowPeer(PickerResult result, ListPeer parent, PickerResultList list)
        : ListViewItemDataAutomationPeer(result, parent)
    {
        private readonly Action choose = () => list.Choose?.Invoke(result);

        protected override object GetPatternCore(PatternInterface pattern) =>
            pattern == PatternInterface.SelectionItem ? new Selection(this, choose) : base.GetPatternCore(pattern);
    }

    private sealed partial class Selection(ISelectionItemProvider row, Action choose) : ISelectionItemProvider
    {
        public bool IsSelected => row.IsSelected;
        public IRawElementProviderSimple SelectionContainer => row.SelectionContainer;
        public void RemoveFromSelection() => row.RemoveFromSelection();
        public void Select() { row.Select(); choose(); }
        public void AddToSelection() { row.AddToSelection(); choose(); }
    }
}

public sealed class PickerResult(PickerRow row, PickerAction[]? commands = null, string? note = null) : INotifyPropertyChanged
{
    public PickerRow Row { get; } = row;

    private readonly PickerAction? command = row.Command is { } id ? commands?.FirstOrDefault(action => action.Id == id) : null;
    public string Shortcut => PickerKeys.Shown(command) ?? "";
    public string? Refusal => command?.Refusal?.Text;
    /// <summary>A paper's title leads its row; a command is one plain line.</summary>
    public Windows.UI.Text.FontWeight TitleWeight => Row.IsReference ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
    public Visibility BylineVisibility => IsCommand ? Visibility.Collapsed : Visibility.Visible;
    public Visibility ReferenceVisibility => Row.IsReference ? Visibility.Visible : Visibility.Collapsed;
    public string Glyph => command switch
    {
        { Checked: true } => "\uE73E",
        { } action => action.Symbol,
        _ => "",
    };
    public Visibility GlyphVisibility => Glyph.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

    /// <summary>Who, where, when, and why it matched. The place of a found sentence says that better.</summary>
    public string Byline => IsCommand ? "" : Row.Sentence is not null
        ? ReferenceByline(Row, Note, ShowItemType)
        : string.Join(" · ", Row.MatchReasons.Where(reason => reason != Missing).Prepend(ReferenceByline(Row, Note, ShowItemType))
            .Prepend(Missing ?? "").Where(part => part.Length > 0));
    /// <summary>The words a closest match lacks. They lead the line, so a narrow row never cuts them.</summary>
    private string? Missing => Row.LineParts.FirstOrDefault(part => part.Priority == 3)?.Text;
    private string? Note { get; } = note;

    internal bool ShowItemType
    {
        get;
        set
        {
            if (field == value)
                return;
            field = value;
            Changed(nameof(Byline));
        }
    }

    internal static string ReferenceByline(PickerRow row, string? note, bool showItemType = false)
    {
        string? prefix = showItemType ? row.KindLabel : null;
        string? kind = !showItemType && row.ItemType is ("dataset" or "software") ? row.KindLabel : null;
        return string.Join(" · ", new[] { prefix, row.Bylines.FirstOrDefault(), kind, row.DateText, note }
            .Where(part => !string.IsNullOrWhiteSpace(part)).Select(part => $"\u2068{part}\u2069"));
    }

    private PickerRowFlag? Flag => Row.Flag is { Kind: not PickerRowFlagKind.DeadLink } flag ? flag : null;
    public string FlagTitle => Flag?.Title ?? "";
    public string FlagLine => Flag?.Line ?? "";
    public Visibility FlagVisibility => Flag is null ? Visibility.Collapsed : Visibility.Visible;

    public string PeekLabel => SettingsDeclaration.Text("peekNamed", Row.Title);
    public string AddedLabel => SettingsDeclaration.Text("cited");
    public Visibility AddedVisibility { get; private set; } = Visibility.Collapsed;
    internal bool IsCommand => Row.Command is not null;
    public string ToggleLabel => SettingsDeclaration.Text(AddedVisibility == Visibility.Visible ? "removeNamed" : "addNamed", Row.Title);
    public string ToggleGlyph => AddedVisibility == Visibility.Visible ? "" : "";
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void MarkAdded(bool added)
    {
        var visibility = added ? Visibility.Visible : Visibility.Collapsed;
        if (AddedVisibility == visibility)
            return;
        AddedVisibility = visibility;
        Changed(nameof(AddedVisibility), nameof(ToggleLabel), nameof(ToggleGlyph));
    }

    /// <summary>The Alt+number keycap laid over the row buttons while Alt is held, or none.</summary>
    public string NumberKey { get; private set; } = "";
    public Visibility NumberVisibility => NumberKey.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

    internal void ShowNumber(string? key)
    {
        if (NumberKey == (key ?? ""))
            return;
        NumberKey = key ?? "";
        Changed(nameof(NumberKey), nameof(NumberVisibility));
    }

    private void Changed(params string[] names)
    {
        foreach (string name in names)
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
    }

    /// <summary>
    /// What UI Automation reads for the row: the Mac's spoken label in the same order (title, flag, authors, venue,
    /// date, note, match reasons, Cited, kind, key), or a command's name, details and key.
    /// </summary>
    public override string ToString()
    {
        string? bylineKind = Row.ItemType is "dataset" or "software" ? Row.KindLabel : null;
        string?[] parts = IsCommand
            ? [Row.Title, Refusal, Shortcut]
            : Row.Citation is not null ? [Row.Title, Row.FullByline]
            : [Row.Sentence is { } sentence ? string.Concat(sentence.Words.Select(word => word.Text)) : null,
                Row.Title, FlagTitle, .. Row.Authors, Row.Journal, bylineKind, Row.DateText, Note, .. Row.MatchReasons,
                AddedVisibility == Visibility.Visible ? AddedLabel : null, bylineKind is null ? Row.KindLabel : null, Row.CitationKey];
        return string.Join(", ", parts.Where(part => !string.IsNullOrWhiteSpace(part)).Select(part => $"\u2068{part}\u2069"));
    }

    internal bool Matches(PickerRow next, string? nextNote, PickerAction[]? commands) =>
        Row.Command == next.Command && (next.Command is not { } id ||
            (commands?.FirstOrDefault(action => action.Id == id) is { } current &&
             Shortcut == (PickerKeys.Shown(current) ?? "") && Refusal == current.Refusal?.Text)) &&
        Row.Id == next.Id && Row.Title == next.Title && Row.Flag == next.Flag &&
        (Row.Citation is null ? next.Citation is null : next.Citation is not null &&
            Row.Citation.Nodes.SelectMany(node => node.Content)
                .SequenceEqual(next.Citation.Nodes.SelectMany(node => node.Content))) &&
        (Row.Marks ?? []).SelectMany(mark => mark.Ranges.Select(range => (mark.Line, range)))
            .SequenceEqual((next.Marks ?? []).SelectMany(mark => mark.Ranges.Select(range => (mark.Line, range)))) &&
        Row.Bylines.SequenceEqual(next.Bylines) && Row.MatchReasons.SequenceEqual(next.MatchReasons) && Row.About == next.About &&
        Row.Sentence?.Place == next.Sentence?.Place &&
        (Row.Sentence?.Words ?? []).SequenceEqual(next.Sentence?.Words ?? []) &&
        Row.DateText == next.DateText && Row.ItemType == next.ItemType && Row.KindLabel == next.KindLabel && Note == nextNote;
}

public sealed class PickerResultGroup(PickerSection section, PickerAction[]? commands = null,
    IReadOnlyDictionary<ItemRef, string>? notes = null, bool first = false)
    : List<PickerResult>(section.Rows.Select(row => new PickerResult(row, commands, notes?.GetValueOrDefault(row.Id)))), INotifyPropertyChanged
{
    private PickerSectionKind Kind { get; } = section.Kind;
    private string? Title { get; } = section.Title;
    private bool Heading { get; } = section.Heading is true;

    /// <summary>The engine says which groups stand under a heading: never a lone list of matches.</summary>
    public Visibility HeadingVisibility =>
        Heading && Word is null ? Visibility.Visible : Visibility.Collapsed;
    public string? Word => section.Word;
    public string? More => section.More;
    public Visibility WordVisibility => Word is null ? Visibility.Collapsed : Visibility.Visible;
    public Visibility HintVisibility { get; } = first && section.Word is null ? Visibility.Visible : Visibility.Collapsed;
    public string SearchHint { get; private set; } = "\u00a0";
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void ShowHint(string? hint)
    {
        // Even without a heading, the first caption keeps its height as the keys come and go.
        string text = string.IsNullOrEmpty(hint) ? "\u00a0" : hint;
        if (SearchHint == text)
            return;
        SearchHint = text;
        PropertyChanged?.Invoke(this, new(nameof(SearchHint)));
    }

    /// <summary>The engine names a command group; otherwise the palette takes the Actions heading rather than a match kind.</summary>
    public string Label => Title ?? ((section.Rows.FirstOrDefault()?.Command is null ? null : commands)?.FirstOrDefault(action => action.Id == PickerActionId.Actions)?.Label is { } actions
        ? actions.TrimEnd('…', '.')
        : SettingsDeclaration.Text(Kind switch
    {
        PickerSectionKind.Chosen => "chosenReferences",
        PickerSectionKind.Best => "best",
        PickerSectionKind.Closest => "closest",
        PickerSectionKind.CitedHere => "citedHere",
        PickerSectionKind.RecentlyAdded => "recentlyAdded",
        PickerSectionKind.Pasted => "pasted",
        _ => throw new ArgumentOutOfRangeException(nameof(Kind)),
    }));

    /// <summary>What UI Automation reads for the group's heading, rather than the type name.</summary>
    public override string ToString() => Label;

    internal bool Matches(PickerSection next, IReadOnlyDictionary<ItemRef, string> notes, PickerAction[]? commands) => Kind == next.Kind && Title == next.Title &&
        Heading == (next.Heading is true) && Word == next.Word && More == next.More &&
        Count == next.Rows.Length &&
        this.Zip(next.Rows, (result, row) => result.Matches(row, notes.GetValueOrDefault(row.Id), commands)).All(matches => matches);
}

public sealed partial class PickerWindow
{
    private readonly CollectionViewSource resultsView = new() { IsSourceGrouped = true };
    private PickerResultGroup[] resultGroups = [];
    private bool showingCommands;
    // The Zotero highlight card shows until the person types, as on the Mac.
    private bool highlightCardHidden;
    private (ulong Revision, ulong Sequence, PickerSuggestion? Value)? completedSuggestion;

    private void WordClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: string word } && shownState?.Query == Search.Text &&
            resultGroups.Any(group => group.Word == word))
        {
            Search.Text = word;
            Search.Select(word.Length, 0);
            Search.Focus(FocusState.Programmatic);
        }
    }

    private void ResultTextLoaded(object sender, RoutedEventArgs args)
    {
        PickerTextLoaded(sender, args);
        MarkFound(sender);
    }

    private static void MarkFound(object? sender)
    {
        if (sender is not TextBlock { Tag: PickerRow { Marks.Length: > 0 } row } block)
            return;
        string text = block.Text;
        block.Inlines.Clear();
        foreach (var (part, found) in row.Marked(text))
        {
            var run = new Microsoft.UI.Xaml.Documents.Run { Text = part };
            if (found)
            {
                run.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
                run.TextDecorations = Windows.UI.Text.TextDecorations.Underline;
            }
            block.Inlines.Add(run);
        }
    }

    private void ShowResults(PickerState state)
    {
        // Keep the native containers, focus and scroll position while the engine moves the highlight.
        var commands = state.Palette is not null || state.Screen.Sections.Any(section => section.Rows.Any(row => row.Command is not null))
            ? state.Screen.Actions : null;
        var notes = state.Citation.Where(entry => entry.Note is not null)
            .GroupBy(entry => entry.Row.Id).ToDictionary(group => group.Key, group => group.First().Note!);
        bool changed = resultGroups.Length != state.Screen.Sections.Length || showingCommands != (commands is not null) ||
            resultGroups.Where((group, index) => !group.Matches(state.Screen.Sections[index], notes, commands)).Any();
        if (changed)
        {
            showingCommands = commands is not null;
            resultGroups = state.Screen.Sections.Select((section, index) =>
                new PickerResultGroup(section, commands, notes, first: index == 0 && state.Palette is null)).ToArray();
            resultsView.Source = resultGroups;
            Results.ItemsSource = resultsView.View;
        }

        var added = state.Citation.Where(entry => entry.Added).Select(entry => entry.Row.Id).ToHashSet();
        PickerResult? selected = null;
        foreach (var row in resultGroups.SelectMany(group => group))
        {
            row.ShowItemType = showItemType;
            row.MarkAdded(added.Contains(row.Row.Id));
            if (row.Row.Id == state.Highlight)
                selected = row;
        }

        if (!ReferenceEquals(Results.SelectedItem, selected))
        {
            Results.SelectedItem = selected;
            if (selected is not null)
                Results.ScrollIntoView(selected);
        }
    }

    private void ClearResults()
    {
        resultGroups = [];
        Results.ItemsSource = null;
        resultsView.Source = null;
        ShowHighlightCard(null);
    }

    private PickerSuggestion? HighlightSuggestion(PickerState? state) =>
        state is not null && completedSuggestion is { } result && result.Revision == state.Revision
            ? result.Value : state?.Suggestion;

    private void ApplyPickerChange(PickerEngine origin, Change change)
    {
        if (!ReferenceEquals(engine, origin) || closing.IsCancellationRequested)
            return;
        switch (change.Event)
        {
            case EventSuggestion suggestion when (shownState is null || change.Revision >= shownState.Revision) &&
                (completedSuggestion is null || change.Sequence > completedSuggestion.Value.Sequence):
                completedSuggestion = (change.Revision, change.Sequence, suggestion.Suggestion);
                if (shownState?.Revision == change.Revision && AppWindow.IsVisible && !InputPending)
                    ShowHighlightCard(shownState);
                break;
            case EventPicker { State: var state }:
                // Its turn comes after the reply it follows. Input typed since then has its own reply.
                Enqueue(_ =>
                {
                    if (!InputPending && !Practicing)
                        ApplyReply(state, libraryRevision, inputRevision);
                    return Task.CompletedTask;
                });
                break;
            case EventPeek { IncludePdf: false } peek when peekRequest is { } request && request.Revision == change.Revision &&
                request.Item == peek.Item && shownState?.Screen.PeekTarget is { } row && CurrentPeek(request):
                peekDetails = peek.Peek;
                ShowPeek(row, peekDetails);
                break;
        }
    }

    private async void SuggestClipboard(object sender, RoutedEventArgs args)
    {
        long input = inputRevision, source = libraryRevision;
        uint sequence = ScreenSnip.GetClipboardSequenceNumber();
        string text = "";
        try
        {
            var content = Clipboard.GetContent();
            if (content.Contains(StandardDataFormats.StorageItems))
            {
                var items = await content.GetStorageItemsAsync();
                if (items.Count == 1 && items[0] is StorageFile file)
                    text = file.Path;
            }
            else if (content.Contains(StandardDataFormats.Text))
                text = await content.GetTextAsync();
            else if (content.Contains(StandardDataFormats.WebLink))
                text = (await content.GetWebLinkAsync()).AbsoluteUri;
        }
        catch (Exception) { return; }
        if (input == inputRevision && source == libraryRevision && AppWindow.IsVisible && active &&
            sequence == ScreenSnip.GetClipboardSequenceNumber())
        {
            highlightCardHidden = false;
            SubmitAct(new PickerIntentSuggest(PickerSuggestionKind.Clipboard, text.Length <= 2048 ? text : ""));
        }
    }

    private void DismissSuggestionClicked(object sender, RoutedEventArgs args)
    {
        SubmitAct(new PickerIntentDismissSuggestion());
        Search.Focus(FocusState.Programmatic);
    }

    private void ShowHighlightCard(PickerState? state)
    {
        var card = highlightCardHidden || opening || Practicing ? null : HighlightSuggestion(state);
        HighlightCard.Visibility = card is null ? Visibility.Collapsed : Visibility.Visible;
        if (card is not null)
        {
            HighlightExcerpt.Text = card.Excerpt;
            HighlightSource.Text = string.Join(" · ", new[] { card.Page, card.Citation }.Where(part => !string.IsNullOrEmpty(part)));
            DismissSuggestion.Content = SettingsDeclaration.Text("dismissSuggestion");
            HighlightCite.Content = card.ActionLabel;
            AutomationProperties.SetName(HighlightCite, card.ActionLabel);
            AutomationProperties.SetHelpText(HighlightCite, card.Excerpt);
        }
    }

    /// <summary>
    /// Alt+1 to 9: highlight that visible row and deliver it, as the Mac's Command+number does. Rows count
    /// from the top of the list as it is scrolled.
    /// </summary>
    private bool QuickPick(int number)
    {
        if (!Search.IsEnabled || palette is not null || Practicing || InputPending)
            return false;
        var visible = VisibleRows();
        if (number > visible.Count)
            return false;
        BeginInput();
        Press(clicked: visible[number - 1].Row.Id);
        return true;
    }
    /// <summary>The reference rows wholly in view, top to bottom: the rows Alt+1 to 9 reach.</summary>
    private List<PickerResult> VisibleRows()
    {
        if (peekSide == PeekSide.Inline || Results.Visibility != Visibility.Visible || Results.ItemsPanelRoot is not { } panel)
            return [];
        return panel.Children.OfType<ListViewItem>()
            .Select(item => (Item: item, Top: item.TransformToVisual(Results).TransformPoint(default).Y))
            .Where(row => row.Top >= -1 && row.Top + row.Item.ActualHeight <= Results.ActualHeight + 1 &&
                row.Item.Content is PickerResult { IsCommand: false })
            .OrderBy(row => row.Top).Select(row => (PickerResult)row.Item.Content).ToList();
    }

    /// <summary>Alt+1 to 9 over the first nine visible rows, or none.</summary>
    private void ShowRowNumbers(bool show)
    {
        var numbered = show && Search.IsEnabled && palette is null && !Practicing ? VisibleRows().Take(9).ToList() : new List<PickerResult>();
        foreach (var result in Results.Items.OfType<PickerResult>())
        {
            int index = numbered.IndexOf(result);
            result.ShowNumber(index < 0 ? null : $"Alt+{index + 1}");
        }
    }

    /// <summary>A row's Add or Remove target, at the trailing edge, for the mouse; search keeps the keyboard.</summary>
    private void RowToggleClicked(object sender, RoutedEventArgs args)
    {
        if ((sender as FrameworkElement)?.DataContext is not PickerResult { Row.IsReference: true } result || !Search.IsEnabled)
            return;
        SubmitAct(new PickerIntentToggle(result.Row.Id));
        Search.Focus(FocusState.Programmatic);
    }

    private void RowPeekClicked(object sender, RoutedEventArgs args)
    {
        if (sender is not Button { DataContext: PickerResult { Row.IsReference: true } result } ||
            applying || InputPending || !Search.IsEnabled || Practicing || mode != PickerMode.Results || palette is not null ||
            shownState is not { } state || state.Query != Search.Text || !resultGroups.Any(group => group.Contains(result)))
            return;

        Search.Focus(FocusState.Programmatic);
        var item = result.Row.Id;
        if (state.Highlight == item && state.Screen.PeekTarget?.Id == item)
        {
            if (CanRun(PickerActionId.Peek))
                TogglePeek();
            return;
        }

        // Let the engine select the hovered paper first. A newer search or
        // a refused selection must never open the previous paper instead.
        ChooseResult(result);
        long source = libraryRevision, input = inputRevision;
        Enqueue(_ =>
        {
            if (IsCurrent(source, input) && !InputPending && AppWindow.IsVisible && mode == PickerMode.Results &&
                palette is null && !Practicing && shownState?.Highlight == item &&
                shownState.Screen.PeekTarget?.Id == item && CanRun(PickerActionId.Peek))
            {
                peekOverride = true;
                UpdatePeek();
            }
            return Task.CompletedTask;
        });
    }

    private void HighlightCiteClicked(object sender, RoutedEventArgs args)
    {
        if (shownState is not { } state || HighlightSuggestion(state) is not { } card)
            return;
        if (card.Kind == PickerSuggestionKind.DocumentLibrary)
            SubmitAct(new PickerIntentUseDocumentLibrary(state.Revision));
        else if (Search.IsEnabled)
            SubmitAct(new PickerIntentCiteSuggestion(card.Offer));
        Search.Focus(FocusState.Programmatic);
    }
}
