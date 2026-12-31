using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;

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
        // Let WinUI navigate group headings, then take only a row the key moved to.
        if (key is "Up" or "Down" or "Home" or "End" or "PageUp" or "PageDown" &&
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

public sealed class PickerResult(PickerRow row, string? note = null) : INotifyPropertyChanged
{
    public PickerRow Row { get; } = row;

    internal static int TitleLines(Density density, double scale) => density != Density.Small && scale > 1 ? 2 : 1;

    internal string About(Density density) =>
        !IsCommand && density == Density.Large && Row.Sentence is null ? Row.About ?? "" : "";

    // Settings and the live list use the same density rules. Keep the
    // identifying byline beside the title even in the single-line layout.
    internal static void ArrangeText(Grid grid, FrameworkElement byline, Density density)
    {
        bool inline = density == Density.Small && byline.Visibility == Visibility.Visible;
        grid.ColumnDefinitions[1].Width = inline ? new GridLength(0.5, GridUnitType.Star) : new GridLength(0);
        grid.ColumnSpacing = inline ? DesignTokens.GapRelated : 0;
        Grid.SetColumn(byline, inline ? 1 : 0);
        Grid.SetRow(byline, inline ? 0 : 1);
    }

    /// <summary>A paper's title leads its row; a command is one plain line.</summary>
    public Windows.UI.Text.FontWeight TitleWeight => Row.IsReference ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
    public Visibility BylineVisibility => IsCommand ? Visibility.Collapsed : Visibility.Visible;
    /// <summary>Who, where, when, and why it matched. The place of a found sentence says that better.</summary>
    public string Byline => IsCommand ? "" : Row.Sentence is not null
        ? ReferenceByline(Row, Note, ShowItemType)
        : string.Join(" · ", Row.MatchReasons.Where(reason => reason != Missing).Prepend(ReferenceByline(Row, Note, ShowItemType))
            .Prepend(Missing ?? "").Where(part => part.Length > 0));
    /// <summary>The words a closest match lacks. They lead the line, so a narrow row never cuts them.</summary>
    private string? Missing => Row.LineParts.FirstOrDefault(part => part.Priority == 3)?.Text;
    internal string? Note
    {
        get;
        set
        {
            if (field == value) return;
            field = value;
            Changed(nameof(Byline));
        }
    } = note;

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

    private PickerRowFlag? Flag => Row.Flag;
    public string FlagTitle => Flag?.Title ?? "";
    public string FlagLine => Flag?.Line ?? "";
    public Visibility FlagVisibility => Flag is null ? Visibility.Collapsed : Visibility.Visible;

    public string AddedLabel => SettingsDeclaration.Text("cited");
    public Visibility AddedVisibility { get; private set; } = Visibility.Collapsed;
    internal bool IsCommand => Row.Command is not null;
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void MarkAdded(bool added)
    {
        var visibility = added ? Visibility.Visible : Visibility.Collapsed;
        if (AddedVisibility == visibility)
            return;
        AddedVisibility = visibility;
        Changed(nameof(AddedVisibility));
    }

    private void Changed(params string[] names)
    {
        foreach (string name in names)
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
    }

    /// <summary>
    /// What UI Automation reads for the row: the Mac's spoken label in the same order (title, flag, authors, venue,
    /// date, note, match reasons, Cited, kind, key), or a command's name.
    /// </summary>
    public override string ToString()
    {
        string? bylineKind = Row.ItemType is "dataset" or "software" ? Row.KindLabel : null;
        string?[] parts = IsCommand
            ? [Row.Title]
            : Row.Citation is not null ? [Row.Title, Row.FullByline]
            : [Row.Sentence is { } sentence ? string.Concat(sentence.Words.Select(word => word.Text)) : null,
                Row.Title, FlagTitle, .. Row.Authors, Row.Journal, bylineKind, Row.DateText, Note, .. Row.MatchReasons,
                AddedVisibility == Visibility.Visible ? AddedLabel : null, bylineKind is null ? Row.KindLabel : null, Row.CitationKey];
        return string.Join(", ", parts.Where(part => !string.IsNullOrWhiteSpace(part)).Select(part => $"\u2068{part}\u2069"));
    }

    internal bool Matches(PickerRow next) =>
        Row.Command == next.Command &&
        Row.Id == next.Id && Row.Cite == next.Cite && Row.FullByline == next.FullByline && Row.Authors.SequenceEqual(next.Authors) &&
        Row.Journal == next.Journal && Row.CitationKey == next.CitationKey && Row.LineParts.SequenceEqual(next.LineParts) &&
        Row.Title == next.Title && Row.Flag == next.Flag &&
        (Row.Citation is null ? next.Citation is null : next.Citation is not null &&
            Row.Citation.Nodes.SelectMany(node => node.Content)
                .SequenceEqual(next.Citation.Nodes.SelectMany(node => node.Content))) &&
        (Row.Marks ?? []).SelectMany(mark => mark.Ranges.Select(range => (mark.Line, range)))
            .SequenceEqual((next.Marks ?? []).SelectMany(mark => mark.Ranges.Select(range => (mark.Line, range)))) &&
        Row.Bylines.SequenceEqual(next.Bylines) && Row.MatchReasons.SequenceEqual(next.MatchReasons) && Row.About == next.About &&
        Row.Sentence?.Place == next.Sentence?.Place &&
        (Row.Sentence?.Words ?? []).SequenceEqual(next.Sentence?.Words ?? []) &&
        Row.DateText == next.DateText && Row.ItemType == next.ItemType && Row.KindLabel == next.KindLabel;
}

public sealed class PickerResultGroup(PickerSection section, IReadOnlyDictionary<ItemRef, string>? notes = null, bool first = false)
    : List<PickerResult>(section.Rows.Select(row => new PickerResult(row, notes?.GetValueOrDefault(row.Id)))), INotifyPropertyChanged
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
    public string SearchHint { get; private set; } = "";
    public Visibility CaptionVisibility => Heading || Word != null || SearchHint.Length > 0
        ? Visibility.Visible : Visibility.Collapsed;
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void ShowHint(string? hint)
    {
        string text = hint ?? "";
        if (SearchHint == text)
            return;
        SearchHint = text;
        PropertyChanged?.Invoke(this, new(nameof(SearchHint)));
        PropertyChanged?.Invoke(this, new(nameof(CaptionVisibility)));
    }

    /// <summary>The engine names a group itself, or its kind does.</summary>
    public string Label => Title ?? SettingsDeclaration.Text(Kind switch
    {
        PickerSectionKind.Chosen => "chosenReferences",
        PickerSectionKind.Best => "best",
        PickerSectionKind.Closest => "closest",
        PickerSectionKind.CitedHere => "citedHere",
        PickerSectionKind.RecentlyAdded => "recentlyAdded",
        PickerSectionKind.Pasted => "pasted",
        _ => throw new ArgumentOutOfRangeException(nameof(Kind)),
    });

    /// <summary>What UI Automation reads for the group's heading, rather than the type name.</summary>
    public override string ToString() => Label;

    internal bool Matches(PickerSection next) => Kind == next.Kind && Title == next.Title &&
        Heading == (next.Heading is true) && Word == next.Word && More == next.More &&
        Count == next.Rows.Length &&
        this.Zip(next.Rows, (result, row) => result.Matches(row)).All(matches => matches);
}

public sealed partial class PickerWindow
{
    private readonly CollectionViewSource resultsView = new() { IsSourceGrouped = true };
    private PickerResultGroup[] resultGroups = [];
    private readonly Dictionary<PickerResult, ulong> places = [];

    // The word is only typed: the engine reads it like any other search.
    private void WordClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: string word } && Search.Text == fieldText && resultGroups.Any(group => group.Word == word))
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

    /// <summary>Keep the native containers, focus and scroll position while only the mark moves.</summary>
    private void ShowResults(PickerScene shown)
    {
        var references = shown.Citation?.References ?? [];
        var notes = references.Where(reference => reference.Note is not null)
            .GroupBy(reference => reference.Item).ToDictionary(group => group.Key, group => group.First().Note!);
        if (resultGroups.Length != shown.Sections.Length ||
            resultGroups.Where((group, index) => !group.Matches(shown.Sections[index])).Any())
        {
            resultGroups = shown.Sections.Select((section, index) => new PickerResultGroup(section, notes, first: index == 0)).ToArray();
            places.Clear();
            foreach (var row in resultGroups.SelectMany(group => group))
                places.Add(row, (ulong)places.Count);
            resultsView.Source = resultGroups;
            Results.ItemsSource = resultsView.View;
        }

        var added = references.Where(reference => reference.Added).Select(reference => reference.Item).ToHashSet();
        PickerResult? marked = null;
        ulong place = 0;
        foreach (var row in resultGroups.SelectMany(group => group))
        {
            row.Note = notes.GetValueOrDefault(row.Row.Id);
            row.ShowItemType = showItemType;
            row.MarkAdded(row.Row.IsReference && added.Contains(row.Row.Id));
            if (place++ == shown.Marked)
                marked = row;
        }
        foreach (var container in Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
        {
            if (container.Content is not PickerResult row) continue;
            AutomationProperties.SetName(container, row.ToString());
            ShowRowWords(container.ContentTemplateRoot, row);
        }
        if (!ReferenceEquals(Results.SelectedItem, marked))
        {
            Results.SelectedItem = marked;
            if (marked is not null)
                Results.ScrollIntoView(marked);
        }
    }

    private void ClearResults()
    {
        lastTap = null;
        rowDown = null;
        places.Clear();
        resultGroups = [];
        Results.ItemsSource = null;
        resultsView.Source = null;
    }

    /// <summary>The place of a row over every section, as the scene counts it.</summary>
    private ulong? PlaceOf(PickerResult result)
    {
        return places.TryGetValue(result, out ulong index) ? index : null;
    }

    private void ChooseResult(PickerResult result)
    {
        if (rowDown is { } hit)
        {
            rowDown = null;
            if (hit.Row == result && hit.Touch is { } touch)
            {
                lastTap = pendingTap;
                Press(hit.At, touch);
            }
            return;
        }
        if (PlaceOf(result) is { } row)
            Press(new PickerTouchRow(row));
    }
}
