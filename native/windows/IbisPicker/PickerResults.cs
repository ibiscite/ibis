using System.ComponentModel;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;

namespace IbisPicker;

public sealed class PickerResult(PickerRow row, PickerAction[]? commands = null, string? note = null, bool showType = false) : INotifyPropertyChanged
{
    public PickerRow Row { get; } = row;

    /// <summary>A palette row's byline is its command's key, which sits at the row's end as Ctrl+Shift+F, as in a menu.</summary>
    private readonly string? key = row.Byline is { Length: > 0 } byline &&
        commands?.FirstOrDefault(action => action.Id.ToString() == row.Id.Key) is { } command &&
        command.Keys.FirstOrDefault() is { } primary && PickerKeys.Written(primary) == byline ? PickerKeys.Shown(primary) : null;
    public string Byline => key is null ? Row.Byline ?? "" : "";
    /// <summary>A command's glyph, so what it does reads at a glance, as in Windows 11's own command lists.</summary>
    // A reference row leads with what it is (article, book, web page), as the Mac does, unless Settings turns it off.
    public string Glyph { get; } = row.Command is { } command && commands is not null ? CommandGlyphs.For(command)
        : commands is null && showType ? CommandGlyphs.ForType(row.Kind, row.ItemType) : "";
    public Visibility GlyphVisibility => Glyph.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public string Trailing => key ?? Row.DateText ?? "";

    /// <summary>The engine's bylines, longest first, with the reference's page note after each, as the Mac adds it.</summary>
    public string[] Bylines => key is not null ? [] : (Row.Bylines.Length == 0 && Note is not null ? [""] : Row.Bylines)
        .Select(byline => Note is null ? byline : byline.Length == 0 ? Note : $"{byline} · {Note}").ToArray();
    public string[] Reasons => key is null ? Row.MatchReasons : [];
    public Visibility BylineVisibility => Bylines.Any(byline => !string.IsNullOrWhiteSpace(byline)) || Reasons.Length > 0
        ? Visibility.Visible : Visibility.Collapsed;
    internal string? Note { get; } = note;
    public string AddedLabel => SettingsDeclaration.Text("cited");
    public Visibility AddedVisibility { get; private set; } = Visibility.Collapsed;
    /// <summary>The active row's accent pill, drawn over the Fluent selection fill.</summary>
    public Visibility ActiveVisibility { get; private set; } = Visibility.Collapsed;
    /// <summary>A reference row can be added or removed with the mouse; a command row cannot.</summary>
    internal bool Toggles { get; } = commands is null;
    private bool hovered;
    /// <summary>Add or Remove shows on the active row, and on a row under the pointer or with focus.</summary>
    public double ToggleOpacity => Toggles && (hovered || ActiveVisibility == Visibility.Visible) ? 1 : 0;
    public string ToggleLabel => SettingsDeclaration.Text(AddedVisibility == Visibility.Visible ? "remove" : "add");
    /// <summary>The Peek button's name and key, as the Mac's eye button says it; set from the engine's Peek action.</summary>
    internal static string PeekWord { get; set; } = "";
    public string PeekLabel => PeekWord;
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

    internal void MarkActive(bool active)
    {
        var visibility = active ? Visibility.Visible : Visibility.Collapsed;
        if (ActiveVisibility == visibility)
            return;
        ActiveVisibility = visibility;
        Changed(nameof(ActiveVisibility), nameof(ToggleOpacity));
    }

    /// <summary>The Alt+number keycap laid over the year while Alt is held, or none.</summary>
    public string NumberKey { get; private set; } = "";
    public Visibility NumberVisibility => NumberKey.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

    internal void ShowNumber(string? key)
    {
        if (NumberKey == (key ?? ""))
            return;
        NumberKey = key ?? "";
        Changed(nameof(NumberKey), nameof(NumberVisibility));
    }

    internal void MarkHovered(bool value)
    {
        if (hovered == value)
            return;
        hovered = value;
        Changed(nameof(ToggleOpacity));
    }

    private void Changed(params string[] names)
    {
        foreach (string name in names)
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
    }

    /// <summary>
    /// What UI Automation reads for the row: the Mac's spoken label in the same order (title, flag, authors, venue,
    /// note, match reasons, date, Cited, kind, key), or a command's name, details and key.
    /// </summary>
    public override string ToString()
    {
        string? bylineKind = Row.ItemType is "dataset" or "software" ? Row.KindLabel : null;
        string?[] parts = !Toggles
            ? [Row.Title, Byline, Trailing]
            : [Row.Title, Row.Flag?.Title, .. Row.Authors, Row.Journal, bylineKind, Note, .. Row.MatchReasons, Row.DateText,
                AddedVisibility == Visibility.Visible ? AddedLabel : null, bylineKind is null ? Row.KindLabel : null, Row.CitationKey];
        return string.Join(", ", parts.Where(part => !string.IsNullOrWhiteSpace(part)));
    }

    internal bool Matches(PickerRow next, string? nextNote) => Row.Id == next.Id && Row.Title == next.Title &&
        Row.Bylines.SequenceEqual(next.Bylines) && Row.MatchReasons.SequenceEqual(next.MatchReasons) &&
        Row.DateText == next.DateText && Note == nextNote;
}

/// <summary>
/// One byline line: the longest of the engine's bylines that fits whole, then the match reasons in italics,
/// which give way first, as the Mac's row fits them.
/// </summary>
public sealed partial class RowByline : Panel
{
    private readonly TextBlock byline = Line(italic: false);
    private readonly TextBlock reasons = Line(italic: true);

    public RowByline()
    {
        Children.Add(byline);
        Children.Add(reasons);
    }

    public static readonly DependencyProperty OptionsProperty = DependencyProperty.Register(
        nameof(Options), typeof(string[]), typeof(RowByline), new PropertyMetadata(Array.Empty<string>(), Changed));
    public static readonly DependencyProperty ReasonsProperty = DependencyProperty.Register(
        nameof(Reasons), typeof(string[]), typeof(RowByline), new PropertyMetadata(Array.Empty<string>(), Changed));
    public static readonly DependencyProperty ForegroundProperty = DependencyProperty.Register(
        nameof(Foreground), typeof(Brush), typeof(RowByline), new PropertyMetadata(null, ForegroundChanged));

    public string[] Options
    {
        get => (string[])GetValue(OptionsProperty);
        set => SetValue(OptionsProperty, value);
    }

    public string[] Reasons
    {
        get => (string[])GetValue(ReasonsProperty);
        set => SetValue(ReasonsProperty, value);
    }

    public Brush? Foreground
    {
        get => (Brush?)GetValue(ForegroundProperty);
        set => SetValue(ForegroundProperty, value);
    }

    private static TextBlock Line(bool italic) => new()
    {
        MaxLines = 1,
        TextWrapping = TextWrapping.NoWrap,
        TextTrimming = TextTrimming.CharacterEllipsis,
        FontStyle = italic ? Windows.UI.Text.FontStyle.Italic : Windows.UI.Text.FontStyle.Normal,
        Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
        FontSize = 13,
    };

    private static void Changed(DependencyObject owner, DependencyPropertyChangedEventArgs args)
    {
        var panel = (RowByline)owner;
        string[] reasons = panel.Reasons ?? [];
        // Each reason is isolated, so the separators stay between them in either direction.
        panel.reasons.Text = reasons.Length == 0 ? "" :
            (panel.Options is { Length: > 0 } ? "  " : "") + string.Join(" · ", reasons.Select(reason => $"⁨{reason}⁩"));
        string full = string.Join("\n", (panel.Options ?? []).Append(panel.reasons.Text));
        ToolTipService.SetToolTip(panel, full.Trim().Length == 0 ? null : full.Trim());
        panel.InvalidateMeasure();
    }

    private static void ForegroundChanged(DependencyObject owner, DependencyPropertyChangedEventArgs args)
    {
        var panel = (RowByline)owner;
        panel.byline.Foreground = panel.reasons.Foreground = args.NewValue as Brush;
    }

    protected override Size MeasureOverride(Size available)
    {
        var unbounded = new Size(double.PositiveInfinity, double.PositiveInfinity);
        reasons.Measure(unbounded);
        double reasonsWidth = reasons.DesiredSize.Width;
        string[] options = Options ?? [];
        // The reasons give way to at least the shortest byline.
        string? shortest = options.LastOrDefault();
        byline.Text = shortest ?? "";
        byline.Measure(unbounded);
        double room = Math.Max(available.Width - reasonsWidth, Math.Min(byline.DesiredSize.Width, available.Width));
        foreach (string option in options)
        {
            byline.Text = option;
            byline.Measure(unbounded);
            if (byline.DesiredSize.Width <= room)
                break;
        }
        byline.Measure(new Size(room, available.Height));
        reasons.Measure(new Size(Math.Max(0, available.Width - byline.DesiredSize.Width), available.Height));
        return new Size(Math.Min(available.Width, byline.DesiredSize.Width + reasons.DesiredSize.Width),
            Math.Max(byline.DesiredSize.Height, reasons.DesiredSize.Height));
    }

    protected override Size ArrangeOverride(Size final)
    {
        double width = Math.Min(final.Width, byline.DesiredSize.Width);
        byline.Arrange(new Rect(0, 0, width, final.Height));
        reasons.Arrange(new Rect(width, 0, Math.Max(0, final.Width - width), final.Height));
        return final;
    }
}

public sealed class PickerResultGroup(PickerSection section, PickerAction[]? commands = null,
    IReadOnlyDictionary<ItemRef, string>? notes = null, bool showType = false)
    : List<PickerResult>(section.Rows.Select(row => new PickerResult(row, commands, notes?.GetValueOrDefault(row.Id), showType)))
{
    private PickerSectionKind Kind { get; } = section.Kind;
    private string? Title { get; } = section.Title;
    private bool Heading { get; } = section.Heading == true;

    /// <summary>The engine says which groups stand under a heading: never a lone list of matches.</summary>
    public Microsoft.UI.Xaml.Visibility HeadingVisibility =>
        Heading ? Microsoft.UI.Xaml.Visibility.Visible : Microsoft.UI.Xaml.Visibility.Collapsed;

    /// <summary>The engine names a command group; otherwise the palette takes the Actions heading rather than a match kind.</summary>
    public string Label => Title ?? (commands?.FirstOrDefault(action => action.Id == PickerActionId.Actions)?.Label is { } actions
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

    internal bool Matches(PickerSection next, IReadOnlyDictionary<ItemRef, string> notes) => Kind == next.Kind && Title == next.Title &&
        Heading == (next.Heading == true) &&
        Count == next.Rows.Length &&
        this.Zip(next.Rows, (result, row) => result.Matches(row, notes.GetValueOrDefault(row.Id))).All(matches => matches);
}

public sealed partial class PickerWindow
{
    private readonly CollectionViewSource resultsView = new() { IsSourceGrouped = true };
    private PickerResultGroup[] resultGroups = [];
    private bool showingCommands;
    // Settings > Picker > Show item type; the rows are rebuilt when it changes.
    private bool showItemType = true;
    private bool shownItemType = true;
    // The Zotero highlight card shows until the person types, as on the Mac.
    private bool highlightCardHidden;
    private PickerPresentation? lastPresentation;
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? highlightPoll;

    private void ShowResults(PickerState state)
    {
        // Keep the native containers, focus and scroll position while the engine moves the highlight.
        var commands = state.Palette is null ? null : state.Screen.Actions;
        if (state.Screen.Actions.FirstOrDefault(action => action.Id == PickerActionId.Peek) is { } peek)
            PickerResult.PeekWord = peek.Keys.FirstOrDefault() is { } key ? $"{peek.Label} ({PickerKeys.Shown(key)})" : peek.Label;
        var notes = state.Citation.Where(entry => entry.Note is not null)
            .GroupBy(entry => entry.Row.Id).ToDictionary(group => group.Key, group => group.First().Note!);
        bool changed = resultGroups.Length != state.Screen.Sections.Length || showingCommands != (commands is not null) ||
            shownItemType != showItemType ||
            resultGroups.Where((group, index) => !group.Matches(state.Screen.Sections[index], notes)).Any();
        if (changed)
        {
            showingCommands = commands is not null;
            shownItemType = showItemType;
            resultGroups = state.Screen.Sections.Select(section => new PickerResultGroup(section, commands, notes, showItemType)).ToArray();
            resultsView.Source = resultGroups;
            Results.ItemsSource = resultsView.View;
        }

        var added = state.Citation.Where(entry => entry.Added).Select(entry => entry.Row.Id).ToHashSet();
        PickerResult? selected = null;
        foreach (var row in resultGroups.SelectMany(group => group))
        {
            row.MarkAdded(added.Contains(row.Row.Id));
            row.MarkActive(row.Row.Id == state.Highlight);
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

    /// <summary>The latest Zotero PDF highlight, and while Zotero is still reading it, a quiet poll for it.</summary>
    private void ShowHighlightCard(PickerState? state)
    {
        var card = highlightCardHidden || opening || Practicing ? null : state?.Suggestion;
        HighlightCard.Visibility = card is null ? Visibility.Collapsed : Visibility.Visible;
        if (card is not null)
        {
            HighlightExcerpt.Text = card.Excerpt;
            HighlightSource.Text = string.Join(" · ", new[] { card.Page, card.Citation }.Where(part => !string.IsNullOrEmpty(part)));
            HighlightCite.Content = card.ActionLabel;
            AutomationProperties.SetName(HighlightCite, card.ActionLabel);
            AutomationProperties.SetHelpText(HighlightCite, card.Excerpt);
        }
        bool waiting = !highlightCardHidden && !opening && state?.SuggestionPending == true && lastPresentation is not null;
        if (!waiting)
        {
            highlightPoll?.Stop();
            return;
        }
        if (highlightPoll is null)
        {
            highlightPoll = dispatcher.CreateTimer();
            highlightPoll.Interval = TimeSpan.FromMilliseconds(100);
            highlightPoll.IsRepeating = false;
            highlightPoll.Tick += (_, _) => PollHighlight();
        }
        highlightPoll.Start();
    }

    private void PollHighlight()
    {
        if (highlightCardHidden || opening || !AppWindow.IsVisible || lastPresentation is not { } presentation ||
            InputPending || shownState?.SuggestionPending != true)
            return;
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(engine => IsCurrent(source, input) && !highlightCardHidden
            ? Act(engine, new PickerIntentPresentation(presentation), source, input)
            : Task.CompletedTask);
    }

    /// <summary>
    /// Alt+1 to 9: highlight that visible row and deliver it, as the Mac's Command+number does. Rows count
    /// from the top of the list as it is scrolled.
    /// </summary>
    private bool QuickPick(int number)
    {
        if (!Search.IsEnabled || palette is not null || Practicing)
            return false;
        var visible = VisibleRows();
        if (number > visible.Count)
            return false;
        var chosen = visible[number - 1].Row.Id;
        if (shownState?.Highlight != chosen)
            SubmitAct(new PickerIntentHighlight(chosen));
        long input = inputRevision;
        long source = libraryRevision;
        Enqueue(engine => Copy(engine, source, input, copyOnly: false, chosen, shownState?.Screen.DeliveryPlan, clicked: chosen));
        return true;
    }
    /// <summary>The reference rows wholly in view, top to bottom: the rows Alt+1 to 9 reach.</summary>
    private List<PickerResult> VisibleRows()
    {
        if (Results.Visibility != Visibility.Visible || Results.ItemsPanelRoot is not { } panel)
            return [];
        return panel.Children.OfType<ListViewItem>()
            .Select(item => (Item: item, Top: item.TransformToVisual(Results).TransformPoint(default).Y))
            .Where(row => row.Top >= -1 && row.Top + row.Item.ActualHeight <= Results.ActualHeight + 1 &&
                row.Item.Content is PickerResult { Toggles: true })
            .OrderBy(row => row.Top).Select(row => (PickerResult)row.Item.Content).ToList();
    }

    /// <summary>Alt+1 to 9 over the first nine visible rows' years, or none.</summary>
    private void ShowRowNumbers(bool show)
    {
        var numbered = show && Search.IsEnabled && palette is null && !Practicing ? VisibleRows().Take(9).ToList() : new List<PickerResult>();
        foreach (var result in Results.Items.OfType<PickerResult>())
        {
            int index = numbered.IndexOf(result);
            result.ShowNumber(index < 0 ? null : $"Alt+{index + 1}");
        }
    }

    /// <summary>A row's Peek button: the row becomes the highlight and Peek opens beside the picker, as the Mac's eye does.</summary>
    private void RowPeekClicked(object sender, RoutedEventArgs args)
    {
        if ((sender as FrameworkElement)?.DataContext is not PickerResult { Toggles: true } result || !Search.IsEnabled)
            return;
        if (shownState?.Highlight == result.Row.Id)
            TogglePeek();
        else
        {
            peekOverride = true;
            SubmitAct(new PickerIntentHighlight(result.Row.Id));
        }
        Search.Focus(FocusState.Programmatic);
    }

    /// <summary>A row's Add or Remove target, at the trailing edge, for the mouse; search keeps the keyboard.</summary>
    private void RowToggleClicked(object sender, RoutedEventArgs args)
    {
        if ((sender as FrameworkElement)?.DataContext is not PickerResult { Toggles: true } result || !Search.IsEnabled)
            return;
        SubmitAct(new PickerIntentToggle(result.Row.Id));
        Search.Focus(FocusState.Programmatic);
    }

    private readonly Dictionary<ListViewItem, Action> hoverRows = [];
    private bool touchInput;

    /// <summary>
    /// The target shows while the pointer is over the row or the row has focus, as well as on the active row.
    /// Touch and pen have no hover, so after a tap every row shows its target until the mouse is back.
    /// </summary>
    private void TrackRowHover(ListViewItem container)
    {
        if (hoverRows.ContainsKey(container))
            return;
        TrackRowMenu(container);
        bool over = false;
        void Show() => (container.Content as PickerResult)?.MarkHovered(over || touchInput || container.FocusState != FocusState.Unfocused);
        hoverRows[container] = Show;
        container.PointerEntered += (_, args) => { over = true; NoteInput(args); Show(); };
        container.PointerPressed += (_, args) => NoteInput(args);
        container.PointerExited += (_, _) => { over = false; Show(); };
        container.PointerCanceled += (_, _) => { over = false; Show(); };
        container.GotFocus += (_, _) => Show();
        container.LostFocus += (_, _) => Show();
    }

    private void NoteInput(PointerRoutedEventArgs args)
    {
        bool touch = args.Pointer.PointerDeviceType is PointerDeviceType.Touch or PointerDeviceType.Pen;
        if (touch == touchInput)
            return;
        touchInput = touch;
        foreach (var show in hoverRows.Values)
            show();
    }
    private void HighlightCiteClicked(object sender, RoutedEventArgs args)
    {
        if (shownState?.Suggestion is null || !Search.IsEnabled)
            return;
        SubmitAct(new PickerIntentCiteSuggestion());
        Search.Focus(FocusState.Programmatic);
    }
}
