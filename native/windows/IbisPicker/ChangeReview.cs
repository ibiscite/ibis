using Microsoft.UI.Xaml;

namespace IbisPicker;

public sealed record ChangeReviewEntry(string Heading, string Details);

public sealed class ChangeReview(ChangeSet changes)
{
    // Nothing is written, so the name is enough.
    public string File => changes.Presentation == ChangePresentation.Unchanged ? Path.GetFileName(changes.File) : changes.File;
    public string Summary => changes.Summary;
    public string Diff => changes.Diff;
    public string ShowDiff => SettingsDeclaration.Text("home-show-diff");
    public bool OnlyDiff => changes.Presentation == ChangePresentation.Diff;
    public Visibility DiffVisibility => Diff.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    public ChangeReviewEntry[] Entries => changes.Entries.Select(entry =>
    {
        string kind = entry.Change switch
        {
            EntryChangeKind.Added => SettingsDeclaration.Text("home-change-added"),
            EntryChangeKind.Removed => SettingsDeclaration.Text("home-change-removed"),
            EntryChangeKind.Changed => SettingsDeclaration.Text("home-change-changed"),
            EntryChangeKind.Moved => SettingsDeclaration.Text("home-change-moved"),
        };
        var details = entry.Fields.Select(change => $"{change.Field}  {change.Comparison}");
        if (entry.Title is { Length: > 0 } title) details = details.Prepend(title);
        return new ChangeReviewEntry($"{kind} · {entry.DisplayKey}", string.Join("\n", details));
    }).ToArray();
}
