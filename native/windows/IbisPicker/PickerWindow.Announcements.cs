using Microsoft.UI.Xaml.Automation.Peers;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private PickerState? previousAnnouncementState;
    private ResultAnnouncement? pendingAnnouncement;

    private sealed record ResultAnnouncement(string Query, string? Count, string? Selection, int Delay);

    private void CancelResultAnnouncement() => pendingAnnouncement = null;

    private void AnnounceState(PickerState next, PickerIntent? intent)
    {
        var previous = previousAnnouncementState;
        previousAnnouncementState = next;
        if (!active || !AppWindow.IsVisible)
            return;

        var notice = next.Screen.Notice?.Text != previous?.Screen.Notice?.Text ? next.Screen.Notice : null;
        var citation = CitationChanges(previous, next, intent, notice);
        bool adding = intent is PickerIntentAdd && citation.Count > 0;
        bool countChanged = previous?.Query != next.Query || previous?.CountLabel != next.CountLabel;
        bool selectionChanged = previous?.Highlight != next.Highlight;
        string? count = null;
        string? selection = null;
        if (!adding && next.Query == inputQuery)
        {
            count = countChanged ? next.CountLabel : pendingAnnouncement?.Count;
            if (selectionChanged || pendingAnnouncement?.Selection is not null)
                selection = SelectionAnnouncement(next);
        }

        if (citation.Count != 0 || notice is not null)
        {
            CancelResultAnnouncement();
            // The InfoBar announces a notice when it displays it. A queued action can remove a
            // reference before a newer input is drawn, so speak that removal here if needed.
            if (notice?.Kind == PickerNoticeKind.Removal && !ReferenceEquals(shownState, next))
                citation.Add(notice.Text);
            citation.AddRange(new[] { count, selection }.OfType<string>());
            Speak(citation, "PickerChange");
            return;
        }

        if (count is null && selection is null)
        {
            CancelResultAnnouncement();
            return;
        }

        int delay = countChanged || count is not null ? 500 : selectionChanged ? 120 : pendingAnnouncement?.Delay ?? 120;
        var announcement = new ResultAnnouncement(next.Query, count, selection, delay);
        if (pendingAnnouncement != announcement)
        {
            pendingAnnouncement = announcement;
            _ = AnnounceResults(announcement);
        }
    }

    private async Task AnnounceResults(ResultAnnouncement announcement)
    {
        await Task.Delay(announcement.Delay);
        if (!ReferenceEquals(pendingAnnouncement, announcement))
            return;
        CancelResultAnnouncement();
        if (announcement.Query == inputQuery)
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

    private static string? SelectionAnnouncement(PickerState state)
    {
        var row = state.Screen.Sections.SelectMany(section => section.Rows).FirstOrDefault(row => row.Id == state.Highlight);
        if (row is null)
            return null;
        string? author = row.Authors.FirstOrDefault() ?? row.FirstAuthor;
        return string.IsNullOrEmpty(author) ? row.Title : $"{row.Title}, {author}";
    }

    private static List<string> CitationChanges(PickerState? previous, PickerState next, PickerIntent? intent, PickerNotice? notice)
    {
        if (previous is null || intent is null)
            return [];
        var before = previous.Citation.Where(entry => entry.Added || intent is PickerIntentStartOver).ToArray();
        var after = next.Citation.Where(entry => entry.Added).ToArray();
        var beforeIds = before.Select(entry => (entry.Row.Id, entry.Occurrence)).ToHashSet();
        var afterIds = after.Select(entry => (entry.Row.Id, entry.Occurrence)).ToHashSet();
        var messages = after.Where(entry => !beforeIds.Contains((entry.Row.Id, entry.Occurrence)))
            .Select(entry => $"{entry.Row.Title}, {SettingsDeclaration.Text("cited")}").ToList();
        if (notice?.Kind != PickerNoticeKind.Removal)
            messages.AddRange(before.Where(entry => !afterIds.Contains((entry.Row.Id, entry.Occurrence)))
                .Select(entry => SettingsDeclaration.Text("removedToken", entry.Row.Title)));

        if (messages.Count == 0 && intent is PickerIntentUndo && previous.CanUndo && !next.CanUndo &&
            next.Screen.Preview?.Text is { Length: > 0 } restored && restored != previous.Screen.Preview?.Text)
            messages.Add(restored);
        return messages;
    }
}
