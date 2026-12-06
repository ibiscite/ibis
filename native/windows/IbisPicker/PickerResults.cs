using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Data;

namespace IbisPicker;

public sealed class PickerResult(PickerRow row, PickerAction[]? commands = null) : INotifyPropertyChanged
{
    public PickerRow Row { get; } = row;

    /// <summary>A palette row's byline is its command's key, which sits at the row's end as Ctrl+Shift+F, as in a menu.</summary>
    private readonly string? key = row.Byline is { Length: > 0 } byline &&
        commands?.FirstOrDefault(action => action.Id.ToString() == row.Id.Key) is { } command &&
        command.Keys.FirstOrDefault() == byline ? PickerKeys.Shown(byline) : null;
    public string Byline => key is null ? Row.Byline ?? "" : "";
    public string Trailing => key ?? Row.DateText ?? "";
    public Visibility BylineVisibility => string.IsNullOrWhiteSpace(Byline) ? Visibility.Collapsed : Visibility.Visible;
    public string AddedLabel => SettingsDeclaration.Text("cited");
    public Visibility AddedVisibility { get; private set; } = Visibility.Collapsed;
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void MarkAdded(bool added)
    {
        var visibility = added ? Visibility.Visible : Visibility.Collapsed;
        if (AddedVisibility == visibility)
            return;
        AddedVisibility = visibility;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(AddedVisibility)));
    }

    internal bool Matches(PickerRow next) => Row.Id == next.Id && Row.Title == next.Title &&
        Row.Byline == next.Byline && Row.DateText == next.DateText;
}

public sealed class PickerResultGroup(PickerSection section, PickerAction[]? commands = null)
    : List<PickerResult>(section.Rows.Select(row => new PickerResult(row, commands)))
{
    private PickerSectionKind Kind { get; } = section.Kind;

    /// <summary>The palette lists commands, so it takes the Actions heading rather than a match kind.</summary>
    public string Label => commands?.FirstOrDefault(action => action.Id == PickerActionId.Actions)?.Label is { } actions
        ? actions.TrimEnd('…', '.')
        : SettingsDeclaration.Text(Kind switch
    {
        PickerSectionKind.Best => "best",
        PickerSectionKind.Closest => "closest",
        PickerSectionKind.CitedHere => "citedHere",
        PickerSectionKind.RecentlyAdded => "recentlyAdded",
        PickerSectionKind.Pasted => "pasted",
        _ => throw new ArgumentOutOfRangeException(nameof(Kind)),
    });

    internal bool Matches(PickerSection next) => Kind == next.Kind && Count == next.Rows.Length &&
        this.Zip(next.Rows, (result, row) => result.Matches(row)).All(matches => matches);
}

public sealed partial class PickerWindow
{
    private readonly CollectionViewSource resultsView = new() { IsSourceGrouped = true };
    private PickerResultGroup[] resultGroups = [];
    private bool showingCommands;

    private void ShowResults(PickerState state)
    {
        // Keep the native containers, focus and scroll position while the engine moves the highlight.
        var commands = state.Palette is null ? null : screen?.Actions;
        bool changed = resultGroups.Length != state.Sections.Length || showingCommands != (commands is not null) ||
            resultGroups.Where((group, index) => !group.Matches(state.Sections[index])).Any();
        if (changed)
        {
            showingCommands = commands is not null;
            resultGroups = state.Sections.Select(section => new PickerResultGroup(section, commands)).ToArray();
            resultsView.Source = resultGroups;
            Results.ItemsSource = resultsView.View;
        }

        var added = state.Citation.Where(entry => entry.Added).Select(entry => entry.Row.Id).ToHashSet();
        PickerResult? selected = null;
        foreach (var row in resultGroups.SelectMany(group => group))
        {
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
    }
}
