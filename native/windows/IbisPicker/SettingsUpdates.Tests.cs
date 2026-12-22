#if DEBUG
using System.Text.Json;
using Microsoft.Windows.AppNotifications;

namespace IbisPicker;

internal static class SettingsUpdatesTests
{
    internal static void Check()
    {
        const string reply = """
            {"state":"available","text":"An invented update is available","checks":true,
             "version":"99.0.0","restart":false,"channel":"stable","available":true,
             "menu_label":"Invented update","interval_seconds":3600}
            """;
        var offer = JsonSerializer.Deserialize(reply, EngineMethods.AppUpdates.Reply)
            ?? throw new InvalidOperationException("The generated updater reply was null.");
        if (!SettingsUpdates.HasUnattendedOffer(offer)
            || SettingsUpdates.HasUnattendedOffer(offer with { Available = false, ManagedBy = "MSIX" })
            || SettingsUpdates.HasUnattendedOffer(offer with { Checks = false }))
            throw new InvalidOperationException("The generated updater reply did not respect update ownership.");

        Action updates = () => { };
        Action sync = () => { };
        if (App.Destination("action=updates", updates, sync) != updates
            || App.Destination("action=sync", updates, sync) != sync
            || App.Destination("action=sync&path=private", updates, sync) is not null
            || SettingsUpdates.CanNotify(AppNotificationSetting.DisabledForApplication)
            || !SettingsUpdates.CanNotify(AppNotificationSetting.Enabled))
            throw new InvalidOperationException("Notification denial and activation must be respected.");

        List<UpdatesRequest> sent = [];
        UpdatesResult? shown = null;
        Exception? problem = null;
        var failure = new IOException("Invented policy write failure.");
        var result = SettingsUpdates.Request(new UpdatesRequestSetChecks(false), request =>
        {
            sent.Add(request);
            return request is UpdatesRequestRead
                ? Task.FromResult(offer)
                : Task.FromException<UpdatesResult>(failure);
        }, value => shown = value, error => problem = error).GetAwaiter().GetResult();
        if (sent is not [UpdatesRequestSetChecks, UpdatesRequestRead] || shown != offer || problem != failure || result is not null)
            throw new InvalidOperationException("A failed policy write must report the error and draw the reread reply.");
    }
}
#endif
