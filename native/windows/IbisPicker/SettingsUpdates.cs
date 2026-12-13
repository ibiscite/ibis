using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Diagnostics;

namespace IbisPicker;

/// <summary>Windows updates. The engine asks GitHub, downloads the new version, checks its hash and puts its
/// files into this app's folder; Ibis then starts again in the new version. Nothing downloads or installs
/// until the person presses Install and Relaunch.</summary>
internal sealed class SettingsUpdates
{
    private sealed record StatusRow(SettingsCard Card, TextBlock State, Button Press, HyperlinkButton Notes);

    private readonly List<StatusRow> statuses = [];
    private ToggleSwitch? checks;
    private Action<string>? showChannel;
    private readonly List<SettingsCard> choiceCards = [];
    private UpdatesResult? shown;
    private bool busy;
    private bool applying;

    private static string Text(string id) => SettingsDeclaration.Text(id);
    private static string Text(string id, string value) => SettingsDeclaration.Text(id, value);

    /// <summary>The status card: what the last check found, with the one action due.</summary>
    internal Button Status(SettingsCard card, string label, string helpLine)
    {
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
        card.Loaded += (_, _) => _ = Ask(new UpdatesRequestRead());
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
        return control;
    }

    private void Pressed()
    {
        if (shown is { Restart: true })
            Relaunch();
        else if (shown?.State is UpdatesState.Available or UpdatesState.Ready)
            _ = Ask(new UpdatesRequestInstall());
        else
            _ = Ask(new UpdatesRequestCheck(true));
    }

    private async Task Ask(UpdatesRequest request)
    {
        if (busy)
            return;
        busy = true;
        string waiting = request switch
        {
            UpdatesRequestInstall when shown?.Version is { } version => Text("settings-updates-downloading", version),
            UpdatesRequestCheck or UpdatesRequestSetChannel => Text("settings-updates-checking"),
            _ => "",
        };
        foreach (var status in statuses)
        {
            if (waiting.Length > 0)
                status.State.Text = waiting;
            status.Press.IsEnabled = waiting.Length == 0;
        }
        try
        {
            using var engine = Engine();
            var result = await engine.UpdatesAsync(request, CancellationToken.None);
            Show(result);
            if (result.Restart)
                Relaunch();
        }
        catch (Exception error) when (error is IOException or OperationCanceledException or System.ComponentModel.Win32Exception
            or System.Text.Json.JsonException or UnauthorizedAccessException)
        {
            foreach (var status in statuses)
                status.State.Text = error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed");
        }
        finally
        {
            busy = false;
            foreach (var status in statuses)
                status.Press.IsEnabled = true;
        }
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
        string label = Text(result.State switch
        {
            UpdatesState.Available => "settings-updates-install",
            UpdatesState.Ready when result.Restart => "settings-updates-restart",
            UpdatesState.Ready => "settings-updates-install",
            _ => "settings-updates-check-now",
        });
        foreach (var status in statuses)
        {
            status.Card.Visibility = result.Available ? Visibility.Visible : Visibility.Collapsed;
            status.State.Text = result.Text.Replace("{IBIS_VALUE}", when);
            status.Press.Content = label;
            status.Press.Style = result.State is UpdatesState.Available or UpdatesState.Ready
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
        Process.Start(new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "IbisPicker.exe"))
        {
            UseShellExecute = false,
            ArgumentList = { App.AfterArgument, Environment.ProcessId.ToString(System.Globalization.CultureInfo.InvariantCulture) },
        });
        Application.Current.Exit();
    }

    private static PickerEngine Engine() => new(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
        interfaceLanguage: SettingsDeclaration.Language);

    /// <summary>Check in the background a few times a day; say once per version, from the notification area,
    /// when a newer one is out. The engine skips the request while the last check is fresh or checks are off.</summary>
    internal static void Watch(Microsoft.UI.Dispatching.DispatcherQueue dispatcher, Action<string> notify,
        Action<string?> offer)
    {
        string? told = null;
        async void Check()
        {
            try
            {
                using var engine = Engine();
                var result = await engine.UpdatesAsync(new UpdatesRequestCheck(false), CancellationToken.None);
                offer(result.MenuLabel);
                if (result.State == UpdatesState.Available && result.Version is { } version && version != told)
                {
                    told = version;
                    notify(result.Text);
                }
            }
            catch (Exception error) when (error is IOException or OperationCanceledException
                or System.ComponentModel.Win32Exception or System.Text.Json.JsonException or UnauthorizedAccessException)
            {
                // Settings shows why when the person looks; a background check stays quiet.
            }
        }
        var first = dispatcher.CreateTimer();
        first.Interval = TimeSpan.FromMinutes(2);
        first.IsRepeating = false;
        first.Tick += (_, _) => Check();
        first.Start();
        var again = dispatcher.CreateTimer();
        again.Interval = TimeSpan.FromHours(6);
        again.Tick += (_, _) => Check();
        again.Start();
        timers = [first, again];
    }

    // Held so the timers live as long as the app.
    private static Microsoft.UI.Dispatching.DispatcherQueueTimer[] timers = [];
}
