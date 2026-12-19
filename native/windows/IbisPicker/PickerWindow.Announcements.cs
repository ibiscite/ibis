using Microsoft.UI.Xaml.Automation.Peers;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private ResultAnnouncement? pendingAnnouncement;

    private sealed record ResultAnnouncement(string Query, string? Count, string? Selection, TimeSpan Delay);

    private void CancelResultAnnouncement() => pendingAnnouncement = null;

    private void AnnounceState(PickerState state, bool noticeOpened)
    {
        if (!active || !AppWindow.IsVisible || state.Announcement is not { } change)
            return;

        var pending = pendingAnnouncement;
        if (change.Results is { } results)
        {
            var count = results.Count;
            var delay = TimeSpan.FromMilliseconds(results.DelayMs);
            if (results.KeepCount && pending?.Count is { } previous && pending.Query == state.Query)
            {
                count = previous;
                delay = pending.Delay;
            }
            pending = state.Query == inputQuery && (count is not null || results.Selection is not null)
                ? new ResultAnnouncement(state.Query, count, results.Selection, delay)
                : null;
        }

        if (change.Citation.Length != 0 || change.Notice is not null || change.Hint is not null)
        {
            CancelResultAnnouncement();
            // WinUI already announced the notice if this reply opened the InfoBar.
            var parts = change.Citation.ToList();
            if (!noticeOpened && change.Notice is { } notice)
                parts.Add(notice);
            if (change.Hint is { } hint)
                parts.Add(hint);
            if (pending is not null && state.Query == inputQuery && pending.Query == inputQuery)
                parts.AddRange(new[] { pending.Count, pending.Selection }.OfType<string>());
            Speak(parts, "PickerChange");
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
}
