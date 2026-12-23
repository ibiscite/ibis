using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Diagnostics;

namespace IbisPicker;

/// <summary>Draw the engine's offer and hand a verified update to its replacement child.</summary>
internal sealed class SettingsUpdates
{
    private sealed record StatusRow(SettingsCard Card, TextBlock State, Button Press, HyperlinkButton Notes);

    private readonly List<StatusRow> statuses = [];
    private SettingsStatusState[] states = [];
    private ToggleSwitch? checks;
    private Action<string>? showChannel;
    private readonly List<SettingsCard> choiceCards = [];
    private readonly bool managed = Managed();

    private static bool Managed()
    {
        try { return WindowsLoginItem.HasPackageIdentity(); }
        catch (System.ComponentModel.Win32Exception) { return true; }
    }
    private UpdatesResult? shown;
    private bool busy;
    private bool applying;
    private string? problem;
    private static event Action<UpdatesResult>? BackgroundResult;
    private static string? notifiedVersion;
    internal static bool CanNotify(AppNotificationSetting setting) => setting == AppNotificationSetting.Enabled;

    private static string Text(string id) => SettingsDeclaration.Text(id);
    private static string Text(string id, string value) => SettingsDeclaration.Text(id, value);

    /// <summary>The status card: what the last check found, with the one action due.</summary>
    internal Button Status(SettingsCard card, string label, string helpLine, SettingsStatusState[] declared)
    {
        states = declared;
        var help = new TextBlock { Text = helpLine, TextWrapping = TextWrapping.Wrap };
        var state = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var press = new Button();
        AutomationProperties.SetName(press, label);
        press.Click += (_, _) => Pressed();
        var notes = new HyperlinkButton { Content = Text("whatsNew"), Visibility = Visibility.Collapsed };
        card.Description = new StackPanel { Spacing = DesignTokens.GapTight, Children = { help, state } };
        card.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { notes, press } };
        statuses.Add(new StatusRow(card, state, press, notes));
        // Settings builds its pages once, so the state is read each time the page shows.
        if (managed)
            card.Visibility = Visibility.Collapsed;
        else
        {
            card.Loaded += (_, _) =>
            {
                BackgroundResult += Receive;
                _ = Ask(new UpdatesRequestRead());
            };
            card.Unloaded += (_, _) => BackgroundResult -= Receive;
        }
        return press;
    }

    internal ToggleSwitch Checks(SettingsCard card, string label)
    {
        var toggle = new ToggleSwitch { OnContent = "", OffContent = "", MinWidth = 0 };
        AutomationProperties.SetName(toggle, label);
        toggle.Toggled += (_, _) =>
        {
            if (!applying)
                _ = Ask(new UpdatesRequestSetChecks(toggle.IsOn));
        };
        card.Content = checks = toggle;
        choiceCards.Add(card);
        if (managed)
            card.Visibility = Visibility.Collapsed;
        return toggle;
    }

    internal Control Channel(SettingsCard card, string label, SettingsControl.Choice choice)
    {
        void Select(string id)
        {
            if (!applying)
                _ = Ask(new UpdatesRequestSetChannel(id == "nightly" ? UpdateChannel.Nightly : UpdateChannel.Stable));
        }

        Control control;
        if (choice.Style == SettingsChoiceStyle.Menu)
        {
            var menu = new ComboBox { MinWidth = 160 };
            foreach (var option in choice.Options)
                menu.Items.Add(new ComboBoxItem { Content = Text(option.Label), Tag = option.Id });
            menu.SelectionChanged += (_, _) =>
            {
                if (menu.SelectedItem is ComboBoxItem { Tag: string id })
                    Select(id);
            };
            showChannel = id => menu.SelectedItem = menu.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == id);
            control = menu;
        }
        else
        {
            var segments = new Segmented();
            foreach (var option in choice.Options)
                segments.Items.Add(new SegmentedItem { Content = Text(option.Label), Tag = option.Id });
            segments.SelectionChanged += (_, _) =>
            {
                if (segments.SelectedItem is SegmentedItem { Tag: string id })
                    Select(id);
            };
            showChannel = id => segments.SelectedItem = segments.Items.OfType<SegmentedItem>().FirstOrDefault(item => (string)item.Tag == id);
            control = segments;
        }
        AutomationProperties.SetName(control, label);
        card.Content = control;
        choiceCards.Add(card);
        if (managed)
            card.Visibility = Visibility.Collapsed;
        return control;
    }

    private void Pressed()
    {
        if (managed || busy)
            return;
        switch (shown is null ? null : Declared(states, UpdatesStateConverter.Wire(shown.State)).Action?.Id)
        {
            case SettingsAction.InstallUpdate:
                _ = Ask(new UpdatesRequestInstall());
                break;
            case SettingsAction.RestartToUpdate:
                Relaunch();
                break;
            default:
                _ = Ask(new UpdatesRequestCheck(true));
                break;
        }
    }

    internal static SettingsStatusState Declared(SettingsStatusState[] states, string id) => states.Single(state => state.Id == id);

    private async Task Ask(UpdatesRequest request)
    {
        if (managed || busy)
            return;
        busy = true;
        problem = null;
        foreach (var card in choiceCards)
            card.IsEnabled = false;
        string waiting = request switch
        {
            UpdatesRequestInstall when shown?.Version is { } version => Text(Declared(states, "downloading").Text, version),
            UpdatesRequestCheck or UpdatesRequestSetChannel => Text(Declared(states, "checking").Text),
            _ => "",
        };
        foreach (var status in statuses)
        {
            if (waiting.Length > 0)
                status.State.Text = waiting;
            status.Press.IsEnabled = false;
        }
        try
        {
            var result = await Request(request, async command =>
            {
                using var engine = Engine();
                return await engine.AppUpdatesAsync(command, CancellationToken.None);
            },
                Show, error => problem = error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed"));
            if (result?.Restart == true && request is UpdatesRequestInstall)
                Relaunch();
        }
        catch (Exception error) when (RequestFailed(error))
        {
            problem ??= error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed");
        }
        finally
        {
            busy = false;
            if (problem is not null && shown is { } state)
                Show(state);
            foreach (var card in choiceCards)
                card.IsEnabled = shown is not null;
            foreach (var status in statuses)
            {
                status.Press.IsEnabled = true;
                if (problem is { } failure)
                    status.State.Text = failure;
            }
        }
    }

    internal static async Task<UpdatesResult?> Request(UpdatesRequest request, Func<UpdatesRequest, Task<UpdatesResult>> send,
        Action<UpdatesResult> show, Action<Exception> report)
    {
        try
        {
            var result = await send(request);
            show(result);
            return result;
        }
        catch (Exception error) when (RequestFailed(error))
        {
            report(error);
            if (request is UpdatesRequestSetChecks or UpdatesRequestSetChannel)
                show(await send(new UpdatesRequestRead()));
            return null;
        }
    }

    private static bool RequestFailed(Exception error) => error is IOException or OperationCanceledException
        or System.ComponentModel.Win32Exception or System.Text.Json.JsonException or UnauthorizedAccessException;

    private void Receive(UpdatesResult result)
    {
        if (!busy)
            Show(result);
    }

    private void Show(UpdatesResult result)
    {
        shown = result;
        applying = true;
        if (checks is not null)
            checks.IsOn = result.Checks;
        showChannel?.Invoke(result.Channel == UpdateChannel.Nightly ? "nightly" : "stable");
        foreach (var card in choiceCards)
            card.Visibility = result.Available ? Visibility.Visible : Visibility.Collapsed;
        applying = false;
        string when = result.CheckedAt is { } at
            ? DateTimeOffset.FromUnixTimeSeconds((long)at).ToLocalTime().ToString("g", SettingsDeclaration.Culture)
            : "";
        var action = states.Length == 0 ? null : Declared(states, UpdatesStateConverter.Wire(result.State)).Action;
        foreach (var status in statuses)
        {
            status.Card.Visibility = result.Available || result.ManagedBy != null ? Visibility.Visible : Visibility.Collapsed;
            status.Press.Visibility = result.Available && action is not null ? Visibility.Visible : Visibility.Collapsed;
            status.State.Text = problem ?? result.Text.Replace("{IBIS_VALUE}", when);
            status.Press.Content = action is null ? null : Text(action.Label);
            status.Press.Style = action is { Id: not SettingsAction.CheckForUpdates }
                ? (Style)Application.Current.Resources["AccentButtonStyle"]
                : null;
            status.Notes.Visibility = result.Notes is null ? Visibility.Collapsed : Visibility.Visible;
            if (result.Notes is { } notes)
                status.Notes.NavigateUri = new Uri(notes);
        }
    }

    /// <summary>Start the new version once this one has quit: it waits for this process, then takes over.</summary>
    internal static void Relaunch()
    {
        Process.Start(new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "ibis.exe"))
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetTempPath(),
            ArgumentList = { "__apply_update", Environment.ProcessId.ToString(System.Globalization.CultureInfo.InvariantCulture) },
        });
        ((App)Application.Current).Quit();
    }

    private static PickerEngine Engine() => new(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
        interfaceLanguage: SettingsDeclaration.Language);

    internal static void Changed(UpdatesResult result, bool idle, Action<string?> offer)
    {
        if (Managed())
        {
            offer(null);
            return;
        }
        offer(result.MenuLabel);
        if (result.Restart && idle)
        {
            Relaunch();
            return;
        }
        var visible = BackgroundResult;
        visible?.Invoke(result);
        if (visible is not null || !HasUnattendedOffer(result) || result.Version == notifiedVersion)
            return;
        notifiedVersion = result.Version;
        (Application.Current as App)?.Notify(sync: false);
    }

    internal static bool HasUnattendedOffer(UpdatesResult result) =>
        result is { Available: true, ManagedBy: null, Checks: true, State: UpdatesState.Available, Version: not null };

    internal static bool NotificationUnavailable(Exception error) =>
        error is COMException or UnauthorizedAccessException or InvalidOperationException or NotSupportedException or FileNotFoundException;

    internal static void Notify(AppNotificationManager manager, bool sync)
    {
        if (!CanNotify(manager.Setting))
            return;
        manager.Show(new AppNotificationBuilder()
            .SetTag(sync ? "sync" : "updates")
            .AddArgument("action", sync ? "sync" : "updates")
            .AddText(Text(sync ? "syncAlertTitle" : "updateOfferTitle"))
            .AddText(Text(sync ? "syncAlertBody" : "updateOfferBody"))
            .BuildNotification());
    }
}
