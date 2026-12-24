using Microsoft.UI.Xaml;

namespace IbisPicker;

public sealed record ChangeReviewEntry(string Heading, string Details);

public sealed class ChangeReview(ChangeSet changes, HomeWords words)
{
    public string File => changes.File;
    public string Summary => changes.Summary;
    public string Diff => changes.Diff;
    public string ShowDiff => words.ShowDiff;
    public bool OnlyDiff => changes.Presentation == ChangePresentation.Diff;
    public Visibility DiffVisibility => Diff.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    public ChangeReviewEntry[] Entries => changes.Entries.Select(entry =>
    {
        string kind = entry.Change switch
        {
            EntryChangeKind.Added => words.ChangeAdded,
            EntryChangeKind.Removed => words.ChangeRemoved,
            EntryChangeKind.Changed => words.ChangeChanged,
            EntryChangeKind.Moved => words.ChangeMoved,
        };
        var details = entry.Fields.Select(change => $"{change.Field}  {change.Comparison}");
        if (entry.Title is { Length: > 0 } title) details = details.Prepend(title);
        return new ChangeReviewEntry($"{kind} · {entry.DisplayKey}", string.Join("\n", details));
    }).ToArray();
}
