using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace IbisPicker;

/// <summary>Draws declared Settings rows and keeps their controls in sync with engine replies.</summary>
internal sealed class SettingsRows(Window window, InfoBar status, Action<SettingsRows, SettingsChangeRequest> submit,
    Action<Window, SettingsRows, string?> chooseFile, Action reloadLibrary, OpeningShortcutHost opening,
    Action? openPicker = null, Action<SettingsRows>? openFile = null)
{
    internal sealed record RenderedRow(SettingsCard Card, Control? Focus);

    private sealed record PreferenceRow(SettingsCondition? EnabledWhen, Control Control, Action<SettingsPreferences> Show);
    private sealed record KeyRow(PickerActionId Command, SettingsCard Card, Button Record, Button Reset, string HelpLine)
    {
        internal string Shown { get; set; } = Text("shortcutNotAssigned");
    }

    private readonly List<PreferenceRow> preferences = [];
    private readonly SettingsUpdates updates = new();
    private readonly List<KeyRow> keys = [];
    private readonly List<Button> fileActions = [];
    private DispatcherQueueTimer? undoTimer;
    private readonly MenuFlyout libraryChoices = new();
    private SettingsResult? saved;
    private Action<SettingsEditorEndpoint?, bool>? showEditorEndpoint;
    private SettingsCard? libraryCard;
    private Button? libraryAction;
    private MenuFlyoutItem? reload;
    // The engine's Choose Library choices, the same on every system, after a discovery read.
    private SettingsLibrarySources? sources;
    private readonly List<MenuFlyoutItem> sourceItems = [];
    private StackPanel? foundPanel;
    private readonly List<(string File, SettingsCard Card, Button Use)> foundRows = [];
    private ZoteroPresence? zotero;
    private bool editable;
    private bool connected;
    private bool checkedSources;
    private bool applying;
    private bool choosing;
    private bool libraryRequestPending;
    private bool clearingHistory;
    private bool chooseFileAfterMenu;
    private bool closed;
    private bool chooseWhenReady;
    private int pendingPreferences;
    private PickerActionId? recording;
    private PickerActionId? pendingKey;
    // General and Shortcuts both show the opening shortcut; each page has its own controls.
    private readonly List<OpeningRow> openingRows = [];
    private string? openingProblem;
    private bool recordingOpening;
    private bool openingPending;
    // Registering the global shortcut is independent of opening a library.
    private bool shortcutEditable;
    private bool CanChangeOpening => !closed && shortcutEditable && !openingPending;
    private bool holdingOpening;

    private static string Text(string id) => SettingsDeclaration.Text(id);

    internal bool LibraryMenuOpen => libraryChoices.IsOpen;
    /// <summary>A shortcut recorder is listening, so Escape cancels it rather than closing the window.</summary>
    internal bool Recording => recordingOpening || recording is not null;
    internal bool IsClosed => closed;
    internal string? LiveShortcut => opening.Label();
    internal bool HasLibrary => saved?.Libraries.Length > 0;
    internal SettingsResult? Saved => saved;
    internal const string TypeSample = "Aa";
    private Action? updateWelcome;
    private bool sample;
    internal bool LibraryChosen => editable && !choosing && (sample || saved?.Libraries.Length > 0);
    internal bool ZoteroFound => zotero is not null and not ZoteroPresence.Absent;
    internal string? LibraryPath => saved?.Libraries.FirstOrDefault()?.File;
    internal Action? OnSaved { get; set; }
    internal Action<SettingsPageId>? Navigate { get; set; }
    internal Action<SettingsDetailTarget>? ShowDetail { get; set; }
    internal Action? CopyDiagnostics { get; set; }
    /// <summary>Opens the zotero.org page, where the key and libraries are chosen.</summary>
    internal Action? ZoteroWeb { get; set; }
    /// <summary>Quits Ibis, as the tray's Quit does; Remove Ibis ends with it.</summary>
    internal Action? Quit { get; set; }

    internal RenderedRow? Add(SettingsRow row, Panel parent)
    {
        string label = Text(row.Label);
        string help = row.SettingsKey is { } setting ? $"{Text(row.Help)}\n{setting}" : Text(row.Help);
        string helpLine = Text(row.HelpLine);
        var card = new SettingsCard { Header = label, Description = helpLine };
        AutomationProperties.SetHelpText(card, help);
        if (help != helpLine)
            ToolTipService.SetToolTip(card, help);

        Control? focus = null;
        InfoBar? warning = null;
        bool library = false;
        var key = (row.Binding as SettingsBinding.Preference)?.Key;
        if (row.SettingsKey is { } fileKey)
        {
            var menu = new MenuFlyout();
            var copy = new MenuFlyoutItem { Text = Text("settings-copy-key") };
            copy.Click += (_, _) =>
            {
                var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
                data.SetText(fileKey);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
            };
            menu.Items.Add(copy);
            card.ContextFlyout = menu;
        }
        row.Control.Match(
            onToggle: _ =>
            {
                if (key is not { } preference)
                {
                    if (row.Binding is SettingsBinding.Native { Key: SettingsNative.LoginItem })
                        card.Content = focus = LoginItemSwitch(card, label, helpLine);
                    else if (row.Binding is SettingsBinding.Native { Key: SettingsNative.AutomaticUpdates })
                        focus = updates.Checks(card, label);
                    return;
                }
                var toggle = new ToggleSwitch { IsEnabled = false, OnContent = "", OffContent = "", MinWidth = 0 };
                AutomationProperties.SetName(toggle, label);
                toggle.Toggled += (_, _) => ChangePreference(preference, new PreferenceValueBoolean(toggle.IsOn));
                preferences.Add(new PreferenceRow(row.EnabledWhen, toggle, state => toggle.IsOn = Flag(state, preference)));
                card.Content = focus = toggle;
            },
            onChoice: choice =>
            {
                if (key is not { } preference)
                {
                    if (row.Binding is SettingsBinding.Native { Key: SettingsNative.UpdateChannel })
                        focus = updates.Channel(card, label, choice);
                    return;
                }
                if (choice.Style is SettingsChoiceStyle.Segmented or SettingsChoiceStyle.Swatches
                    or SettingsChoiceStyle.Thumbnails or SettingsChoiceStyle.Samples)
                {
                    // Two or three choices side by side, as Windows Settings shows them; a look is shown, not named.
                    var segments = new Segmented { IsEnabled = false };
                    foreach (var option in choice.Options)
                        segments.Items.Add(new SegmentedItem
                        {
                            Content = Look(choice.Style, option.Id, Text(option.Label)),
                            Tag = option.Id,
                        });
                    AutomationProperties.SetName(segments, label);
                    bool showing = false;
                    segments.SelectionChanged += (_, _) =>
                    {
                        if (!showing && segments.SelectedItem is SegmentedItem { Tag: string chosen })
                            ChangePreference(preference, new PreferenceValueString(chosen));
                    };
                    preferences.Add(new PreferenceRow(row.EnabledWhen, segments, state =>
                    {
                        string value = Choice(state, preference);
                        showing = true;
                        segments.SelectedItem = segments.Items.OfType<SegmentedItem>().FirstOrDefault(item => (string)item.Tag == value);
                        showing = false;
                    }));
                    card.Content = focus = segments;
                    return;
                }
                var menu = new ComboBox { IsEnabled = false, MinWidth = 160 };
                foreach (var option in choice.Options)
                    menu.Items.Add(new ComboBoxItem { Content = Text(option.Label), Tag = option.Id });
                AutomationProperties.SetName(menu, label);
                menu.SelectionChanged += (_, _) =>
                {
                    if (menu.SelectedItem is ComboBoxItem { Tag: string id })
                        ChangePreference(preference, new PreferenceValueString(id));
                };
                preferences.Add(new PreferenceRow(row.EnabledWhen, menu, state =>
                {
                    string value = Choice(state, preference);
                    menu.SelectedItem = menu.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == value);
                }));
                card.Content = focus = menu;
            },
            onShortcut: shortcut =>
            {
                if (row.Binding is SettingsBinding.PickerKey { Command: var command })
                {
                    focus = KeyControls(command, card, label, helpLine);
                    return;
                }
                if (row.Binding is not SettingsBinding.Native { Key: SettingsNative.OpeningShortcut })
                    return;
                var openingWarning = warning = new InfoBar
                {
                    IsClosable = false,
                    Severity = InfoBarSeverity.Warning,
                    Message = Text(shortcut.Unavailable ?? "missingShortcut"),
                };
                focus = OpeningControls(card, label, helpLine, openingWarning);
            },
            onLibrary: _ =>
            {
                card.Content = focus = LibraryButton(card);
                library = true;
            },
            onDetail: detail =>
            {
                if (detail.Button is { } buttonLabel && ShowDetail is { } show)
                    card.Content = focus = Button(Text(buttonLabel), () => show(detail.Target));
                else if (detail.Button is null && LinkRows.Contains(row.Id))
                    focus = Link(card, row.Target, () => ShowDetail?.Invoke(detail.Target), row.Id);
            },
            onStatus: status =>
            {
                if (row.Binding is SettingsBinding.Native { Key: SettingsNative.WordPane })
                    focus = WordPaneControls(card, label, helpLine, status.States);
                else if (row.Binding is SettingsBinding.Native { Key: SettingsNative.Updates })
                    focus = updates.Status(card, label, helpLine);
                else if (row.Binding is SettingsBinding.Native { Key: SettingsNative.ObsidianVaults })
                    focus = ObsidianVaults.Card(card, window, label, helpLine, status.States);
                else if (row.Binding is SettingsBinding.Native { Key: SettingsNative.LibreOffice })
                    focus = LibreOfficeAddOn.Card(card, window, label, helpLine, status.States);
                else if (row.Target is { } target)
                    focus = Link(card, target, null, null);
            },
            onText: _ => { },
            onAction: action =>
            {
                if (row.Target is { } target && Navigate is { } navigate)
                {
                    card.Content = focus = Button(Text(action.Button), () => navigate(target));
                    return;
                }
                if (row.Binding is SettingsBinding.OpenLink link)
                {
                    card.Content = focus = Button(Text(action.Button), async () =>
                        await Windows.System.Launcher.LaunchUriAsync(new Uri(link.Url)));
                    return;
                }
                if (row.Binding is not SettingsBinding.Action { Key: var actionKey })
                    return;
                Action? Go(SettingsPageId page) => Navigate is { } go ? () => go(page) : null;
                // Every action says what Windows does with it, so a new one fails to build until it is handled.
                Action? run = actionKey switch
                {
                    SettingsAction.OpenPicker => openPicker,
                    SettingsAction.CopyDiagnostics => CopyDiagnostics,
                    SettingsAction.OpenSettingsFile => () =>
                    {
                        ShowProblem(null);
                        openFile?.Invoke(this);
                    },
                    SettingsAction.ResetSettings => () =>
                    {
                        ShowProblem(null);
                        ConfirmReset();
                    },
                    SettingsAction.RepairIbis => () => Maintain(MaintenanceAction.Repair),
                    SettingsAction.RemoveIbis => () => Maintain(MaintenanceAction.Uninstall),
                    SettingsAction.ReloadLibrary => reloadLibrary,
                    SettingsAction.OpenCiting => Go(SettingsPageId.Citing),
                    SettingsAction.OpenOnline => Go(SettingsPageId.Libraries),
                    SettingsAction.OpenShortcuts => Go(SettingsPageId.Shortcuts),
                    SettingsAction.OpenIntegrations => Go(SettingsPageId.Ai),
                    // Only with a target, above.
                    SettingsAction.OpenPage => null,
                    // Drawn by their own controls: the Word pane, LibreOffice, the editor switch and the email field.
                    SettingsAction.SetUpWord or SettingsAction.RemoveWord or SettingsAction.AddToLibreOffice
                        or SettingsAction.SetEditorEndpoint or SettingsAction.SetUnpaywallEmail => null,
                    // Only the Mac app is kept out of Word's folder.
                    SettingsAction.RevealWordAddIn => null,
                    // The engine declares no such action row for Windows.
                    SettingsAction.ChooseLibrary
                        or SettingsAction.ChooseZoteroProfile or SettingsAction.ChooseDefaultFormat
                        or SettingsAction.ChooseDefaultKeyFormat or SettingsAction.EditAppFormats
                        or SettingsAction.ChooseCitationLocale or SettingsAction.ShowScreenAccess
                        or SettingsAction.OpenLanguageSettings or SettingsAction.PauseAi
                        or SettingsAction.ClearHistory or SettingsAction.ClearSearchHistory
                        or SettingsAction.InstallCli or SettingsAction.ManagePinnedStyles
                        or SettingsAction.ManageCustomStyles or SettingsAction.ManageProjects
                        or SettingsAction.ResetPickerKeys or SettingsAction.ImportSettings
                        or SettingsAction.ExportSettings
                        or SettingsAction.CopyVersion or SettingsAction.ViewLicence
                        or SettingsAction.OpenSourceLicences or SettingsAction.OpenAboutLinks
                        or SettingsAction.AllowPaste or SettingsAction.CheckForUpdates
                        or SettingsAction.InstallUpdate or SettingsAction.RestartToUpdate => null,
                };
                if (run is null)
                    return;
                var button = Button(Text(action.Button), run);
                // The settings file's actions wait until the file has been read.
                if (actionKey is SettingsAction.OpenSettingsFile or SettingsAction.ResetSettings)
                {
                    button.IsEnabled = false;
                    fileActions.Add(button);
                }
                card.Content = focus = button;
            },
            onEditorEndpoint: _ => card.Content = EditorControls(card, label, helpLine, out focus));
        if (card.Content is null)
            return null;

        parent.Children.Add(card);
        if (warning is not null)
            parent.Children.Add(warning);
        if (library)
            parent.Children.Add(FoundPanel());
        return new RenderedRow(card, focus);
    }

    /// <summary>A choice's word, with the accent swatch or the small window it gives where the engine asks for one.</summary>
    private static object Look(SettingsChoiceStyle style, string id, string word)
    {
        if (style == SettingsChoiceStyle.Segmented)
            return word;
        var text = new TextBlock { Text = word, HorizontalAlignment = HorizontalAlignment.Center };
        if (style == SettingsChoiceStyle.Swatches)
        {
            var colour = id == "ibis"
                ? Windows.UI.Color.FromArgb(255, 0xC2, 0x3A, 0x1C)
                : new Windows.UI.ViewManagement.UISettings().GetColorValue(Windows.UI.ViewManagement.UIColorType.Accent);
            var dot = new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = 14,
                Height = 14,
                Fill = new Microsoft.UI.Xaml.Media.SolidColorBrush(colour),
                VerticalAlignment = VerticalAlignment.Center,
            };
            return new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { dot, text } };
        }
        if (style == SettingsChoiceStyle.Samples)
        {
            // "Aa" at the size the choice gives; the word under it names it.
            var sample = new TextBlock
            {
                Text = TypeSample,
                FontSize = id switch { "smaller" => 13, "larger" => 19, _ => 16 },
                Height = 26,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Bottom,
            };
            AutomationProperties.SetAccessibilityView(sample, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
            return new StackPanel { Spacing = DesignTokens.GapTight, Margin = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight), Children = { sample, text } };
        }
        var picture = new Grid { Width = 56, Height = 36, CornerRadius = new CornerRadius(DesignTokens.RadiusControl) };
        static Microsoft.UI.Xaml.Media.SolidColorBrush Shade(byte value, byte alpha = 255) =>
            new(Windows.UI.Color.FromArgb(alpha, value, value, value));
        var accent = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["AccentFillColorDefaultBrush"];
        if (id is "comfortable" or "compact")
        {
            // Result rows as the picker lists them, the first chosen: two lines each, or one.
            picture.Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"];
            picture.BorderBrush = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"];
            picture.BorderThickness = new Thickness(1);
            bool compact = id == "compact";
            var list = new Grid { Margin = new Thickness(DesignTokens.GapTight) };
            for (int row = 0; row < (compact ? 4 : 2); row++)
            {
                list.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
                var item = new StackPanel
                {
                    Spacing = DesignTokens.GapTight,
                    Padding = new Thickness(DesignTokens.GapTight, 0, 0, 0),
                    VerticalAlignment = VerticalAlignment.Center,
                };
                item.Children.Add(SampleStroke(DesignTokens.Control, Shade(0x80, 0xB0)));
                if (!compact)
                    item.Children.Add(SampleStroke(DesignTokens.GapPage, Shade(0x80, 0x60)));
                if (row == 0)
                {
                    var selection = new Border
                    {
                        CornerRadius = new CornerRadius(DesignTokens.RadiusSmall),
                        Background = accent,
                        Opacity = 0.3,
                    };
                    Grid.SetRow(selection, row);
                    list.Children.Add(selection);
                }
                Grid.SetRow(item, row);
                list.Children.Add(item);
            }
            picture.Children.Add(list);
            return new StackPanel { Spacing = DesignTokens.GapTight, Margin = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight), Children = { picture, text } };
        }
        picture.ColumnDefinitions.Add(new ColumnDefinition());
        picture.ColumnDefinitions.Add(new ColumnDefinition());
        // Light, dark, or light with its right half dark for following Windows.
        var left = Shade(id == "dark" ? (byte)0x29 : (byte)0xF7);
        var right = Shade(id == "light" ? (byte)0xF7 : (byte)0x29);
        var halves = new[] { new Border { Background = left }, new Border { Background = right } };
        Grid.SetColumn(halves[1], 1);
        picture.Children.Add(halves[0]);
        picture.Children.Add(halves[1]);
        var lines = new StackPanel { Spacing = DesignTokens.GapTight, Margin = new Thickness(DesignTokens.GapRelated) };
        foreach (var (length, coloured) in new[] { (26.0, false), (32.0, true), (20.0, false) })
            lines.Children.Add(SampleStroke(length, coloured ? accent : Shade(0x80, 0x60)));
        Grid.SetColumnSpan(lines, 2);
        picture.Children.Add(lines);
        return new StackPanel { Spacing = DesignTokens.GapTight, Margin = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight), Children = { picture, text } };
    }

    private static Border SampleStroke(double width, Microsoft.UI.Xaml.Media.Brush brush) => new()
    {
        Width = width,
        Height = DesignTokens.GapTight,
        CornerRadius = Themed.FullRadius(DesignTokens.GapTight),
        HorizontalAlignment = HorizontalAlignment.Left,
        Background = brush,
    };

    /// <summary>Rows that sum up a page of their own; the engine gives each a state word.</summary>
    private static readonly HashSet<SettingsRowId> LinkRows =
        [SettingsRowId.AiPermission, SettingsRowId.BackupFolder];

    private readonly List<(SettingsRowId Row, TextBlock State)> rowStates = [];

    /// <summary>A card that opens a page, as Windows Settings does: its state dimmed, then a chevron.
    /// It opens the target page where there is one, and the row's detail otherwise.</summary>
    private SettingsCard Link(SettingsCard card, SettingsPageId? target, Action? detail, SettingsRowId? stated)
    {
        card.IsClickEnabled = true;
        var state = new TextBlock
        {
            Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            VerticalAlignment = VerticalAlignment.Center,
        };
        card.Content = state;
        if (stated is { } id)
            rowStates.Add((id, state));
        card.Click += (_, _) =>
        {
            if (target is { } page && Navigate is { } navigate)
                navigate(page);
            else
                detail?.Invoke();
        };
        return card;
    }

    private void UpdateRowStates()
    {
        foreach (var (row, state) in rowStates)
            state.Text = saved?.RowStates?.FirstOrDefault(shown => shown.Row == row)?.Text ?? "";
    }

    /// <summary>The Word pane's state in the engine's words, with its one action while one is due.</summary>
    private Button WordPaneControls(SettingsCard card, string label, string helpLine, SettingsStatusState[] states)
    {
        // The state line is long, so it sits under the description, where it wraps; beside the
        // button it squeezed the title, or left the card blank in a narrow window.
        var help = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var state = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var action = new Button();
        AutomationProperties.SetName(action, label);
        SettingsAction? actionKey = null;
        action.Click += async (_, _) =>
        {
            if (actionKey == SettingsAction.SetUpWord && WordPane.State is "stopped" or "port-busy")
                await WordPane.RestartAsync();
            else if (actionKey == SettingsAction.SetUpWord)
                await WordPane.SetUpAsync();
            else if (actionKey == SettingsAction.RemoveWord)
                await WordPane.RemoveAsync();
        };
        void Show()
        {
            var shown = states.FirstOrDefault(candidate => candidate.Id == WordPane.State) ?? states[0];
            state.Text = Text(shown.Text);
            help.Text = WordPane.Problem ?? helpLine;
            actionKey = shown.Action?.Id;
            action.Content = shown.Action is { } due ? Text(due.Label) : null;
            action.Visibility = shown.Action is null ? Visibility.Collapsed : Visibility.Visible;
        }
        void Changed() => window.DispatcherQueue.TryEnqueue(Show);
        WordPane.Changed += Changed;
        window.Closed += (_, _) => WordPane.Changed -= Changed;
        Show();
        // Settings builds its pages once, so the state is read again each time the page shows: the pane
        // server may have stopped since, and a stopped one is restarted or offers Restart.
        card.Loaded += (_, _) => _ = WordPane.RefreshAsync();
        card.Description = new StackPanel { Spacing = DesignTokens.GapTight, Children = { help, state } };
        card.Content = action;
        return action;
    }

    /// <summary>Reset asks first, as on the Mac; Cancel is the default, and Undo stays for a few seconds after.</summary>
    private async void ConfirmReset()
    {
        if (window.Content is not FrameworkElement { XamlRoot: { } root } content || closed)
            return;
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            RequestedTheme = content.ActualTheme,
            Title = Text("resetConfirm"),
            Content = new TextBlock { Text = Text("resetConfirmLine"), TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = Text("resetConfirmButton"),
            CloseButtonText = Text("cancel"),
            DefaultButton = ContentDialogButton.Close,
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary && !closed)
            submit(this, new SettingsChangeRequestResetAll());
    }
    /// <summary>
    /// Repair or Remove Ibis: the engine's plan, confirmed, then what happened. Remove ends as
    /// Windows apps do: Ibis stops starting with Windows, opens Installed apps and quits.
    /// </summary>
    private async void Maintain(MaintenanceAction action)
    {
        if (window.Content is not FrameworkElement { XamlRoot: { } root } content || closed)
            return;
        ShowProblem(null);
        try
        {
            using var engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                interfaceLanguage: SettingsDeclaration.Language);
            var plan = await engine.MaintainAsync(new MaintenanceRequest(action), CancellationToken.None);
            if (closed)
                return;
            // A plan with nothing to confirm is only shown: nothing needs repair.
            if (await Show(plan) != ContentDialogResult.Primary || plan.Confirm is null || closed)
                return;
            var done = await engine.MaintainAsync(new MaintenanceRequest(action, plan.Plan), CancellationToken.None);
            if (closed)
                return;
            await Show(done);
            if (done is { Action: MaintenanceAction.Uninstall, Applied: true }
                && !done.Steps.Any(step => step.Outcome == MaintenanceOutcome.Failed))
            {
                await WindowsLoginItem.UpdateAsync(false);
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("ms-settings:appsfeatures") { UseShellExecute = true });
                Quit?.Invoke();
            }
        }
        catch (Exception error) when (error is IOException or System.ComponentModel.Win32Exception
            or OperationCanceledException or System.Text.Json.JsonException or UnauthorizedAccessException)
        {
            ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed"));
        }

        async Task<ContentDialogResult> Show(MaintenanceResult result)
        {
            var dialog = new ContentDialog
            {
                XamlRoot = root,
                RequestedTheme = content.ActualTheme,
                Title = result.Title,
                Content = new TextBlock { Text = result.Message, TextWrapping = TextWrapping.Wrap },
                CloseButtonText = result.Dismiss,
                DefaultButton = ContentDialogButton.Close,
            };
            if (result.Confirm is { } confirm)
                dialog.PrimaryButtonText = confirm;
            return await dialog.ShowAsync();
        }
    }

    private static Button Button(string label, Action run)
    {
        var button = new Button { Content = label };
        AutomationProperties.SetName(button, label);
        button.Click += (_, _) => run();
        return button;
    }

    private StackPanel EditorControls(SettingsCard card, string label, string helpLine, out Control focus)
    {
        var toggle = new ToggleSwitch { IsEnabled = false, OnContent = "", OffContent = "", MinWidth = 0 };
        AutomationProperties.SetName(toggle, label);
        toggle.Toggled += (_, _) =>
        {
            if (applying || !editable || closed)
                return;
            pendingPreferences++;
            toggle.IsEnabled = false;
            ShowProblem(null);
            submit(this, new SettingsChangeRequestSetEditorEndpoint(toggle.IsOn));
        };
        var copy = Button(Text("citations-editor-copy"), () =>
        {
            if (saved?.EditorEndpoint.Address is not { } address)
                return;
            try
            {
                var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
                data.SetText(address);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
            }
            catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
            {
                ShowProblem(Text("settingsSaveFailed"));
            }
        });
        showEditorEndpoint = (endpoint, enabled) =>
        {
            toggle.IsOn = endpoint?.On == true;
            toggle.IsEnabled = enabled;
            copy.Visibility = endpoint?.Address is null ? Visibility.Collapsed : Visibility.Visible;
            card.Description = endpoint?.Address is { } address
                ? string.Join("\n", helpLine, Text("citations-editor-address"), address,
                    Text("citations-editor-address-description"))
                : string.Join("\n", new[] { helpLine, endpoint?.Note }.OfType<string>()
                    .Where(line => !string.IsNullOrEmpty(line)).Distinct());
        };
        focus = toggle;
        return new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { copy, toggle } };
    }

    private Button KeyControls(PickerActionId command, SettingsCard card, string label, string helpLine)
    {
        var record = new Button { Content = Text("shortcutNotAssigned"), MinWidth = 120, IsEnabled = false };
        AutomationProperties.SetName(record, label);
        var reset = Button(Text("shortcuts-use-default"), () => ChangeKey(command, null));
        reset.Visibility = Visibility.Collapsed;
        reset.IsEnabled = false;
        keys.Add(new KeyRow(command, card, record, reset, helpLine));
        record.Click += (_, _) =>
        {
            if (pendingKey is null && pendingPreferences == 0)
                Record(recording == command ? null : command);
        };
        record.LostFocus += (_, _) =>
        {
            if (recording == command)
                Record(null);
        };
        record.PreviewKeyDown += RecordKey;
        card.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { reset, record } };
        return record;
    }

    /// <summary>The shortcut that opens Ibis: Windows registers it, and the engine saves it.</summary>
    private Button OpeningControls(SettingsCard card, string label, string helpLine, InfoBar warning)
    {
        var record = new Button { MinWidth = 120, IsEnabled = false };
        AutomationProperties.SetName(record, label);
        var reset = Button(Text("shortcuts-use-default"), () => ChangeOpening(null));
        openingRows.Add(new OpeningRow(card, record, reset, warning, helpLine));
        reset.Visibility = Visibility.Collapsed;
        record.Click += (_, _) =>
        {
            if (CanChangeOpening)
                RecordOpening(!recordingOpening);
        };
        record.LostFocus += (_, _) =>
        {
            if (recordingOpening)
                RecordOpening(false);
        };
        record.PreviewKeyDown += RecordOpeningKey;
        card.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { reset, record } };
        UpdateOpening();
        return record;
    }

    private void RecordOpening(bool on)
    {
        if (on)
            Record(null);
        recordingOpening = on;
        HoldOpening();
        UpdateOpening();
    }

    // While a recorder listens, the opening shortcut must reach it rather than open the picker.
    private void HoldOpening()
    {
        bool held = !closed && (recordingOpening || recording is not null);
        if (held != holdingOpening)
            opening.Hold(holdingOpening = held);
    }

    private void RecordOpeningKey(object sender, KeyRoutedEventArgs args)
    {
        if (!recordingOpening)
            return;
        // Tab still moves on, so the recorder never traps the keyboard.
        if (args.Key == Windows.System.VirtualKey.Tab)
        {
            RecordOpening(false);
            return;
        }
        args.Handled = true;
        if (PickerKeys.IsModifier(args.Key) || args.KeyStatus.WasKeyDown)
            return;
        string? pressed = PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode);
        RecordOpening(false);
        if (pressed != "Escape")
            ChangeOpening(pressed ?? args.Key.ToString());
    }

    private void ChangeOpening(string? binding)
    {
        if (!CanChangeOpening)
            return;
        openingPending = true;
        openingProblem = null;
        UpdateOpening();
        opening.Change(this, binding);
    }

    /// <summary>The engine's answer to a new opening shortcut; a refusal shows under the row.</summary>
    internal void CompleteOpening(string? problem)
    {
        if (closed)
            return;
        openingPending = false;
        openingProblem = problem;
        UpdateOpening();
        if (problem is not null && openingRows.FirstOrDefault(row => row.Card.XamlRoot is not null) is { Card: var card } &&
            FrameworkElementAutomationPeer.FromElement(card) is { } peer)
            peer.RaiseNotificationEvent(AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, problem, "OpeningShortcut");
    }

    private void UpdateOpening()
    {
        string shown = recordingOpening ? Text("recordShortcut") : LiveShortcut ?? Text("shortcutNotAssigned");
        foreach (var (card, record, reset, warning, helpLine) in openingRows)
        {
            record.Content = shown;
            AutomationProperties.SetItemStatus(record, shown);
            record.IsEnabled = CanChangeOpening;
            reset.Visibility = saved?.Shortcut is not null ? Visibility.Visible : Visibility.Collapsed;
            reset.IsEnabled = CanChangeOpening;
            card.Description = openingProblem ?? helpLine;
            warning.IsOpen = LiveShortcut is null && openingProblem is null;
        }
    }

    private sealed record OpeningRow(SettingsCard Card, Button Record, Button Reset, InfoBar Warning, string HelpLine);

    private void Record(PickerActionId? command)
    {
        if (command is not null && recordingOpening)
            RecordOpening(false);
        recording = command;
        HoldOpening();
        foreach (var row in keys)
        {
            string label = command == row.Command ? Text("recordShortcut") : row.Shown;
            row.Record.Content = label;
            AutomationProperties.SetItemStatus(row.Record, label);
        }
    }

    private void RecordKey(object sender, KeyRoutedEventArgs args)
    {
        if (recording is not { } command)
            return;
        args.Handled = true;
        if (PickerKeys.IsModifier(args.Key) || args.KeyStatus.WasKeyDown)
            return;
        string? pressed = PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode);
        if (pressed == "Escape")
            Record(null);
        else
            ChangeKey(command, pressed ?? args.Key.ToString());
    }

    private void ChangeKey(PickerActionId command, string? binding)
    {
        Record(null);
        if (closed || !editable || pendingKey is not null || pendingPreferences != 0)
            return;
        pendingKey = command;
        ShowProblem(null);
        submit(this, new SettingsChangeRequestSetKey(command, binding));
    }

    private void UpdateKeys()
    {
        foreach (var row in keys)
        {
            var key = saved?.Keys.FirstOrDefault(key => key.Command == row.Command);
            row.Shown = key?.Keys.FirstOrDefault() is { } primary ? PickerKeys.Shown(primary) : Text("shortcutNotAssigned");
            bool custom = key?.Custom == true;
            if (!custom && row.Reset.FocusState != FocusState.Unfocused)
                row.Record.Focus(FocusState.Programmatic);
            row.Reset.Visibility = custom ? Visibility.Visible : Visibility.Collapsed;
            row.Record.IsEnabled = row.Reset.IsEnabled = editable;
            if (pendingKey is { } requested)
                row.Card.Description = requested == row.Command ? saved?.KeyRefusal ?? row.HelpLine : row.HelpLine;
        }
        if (pendingKey is not null && saved?.KeyRefusal is { } refusal &&
            FrameworkElementAutomationPeer.FromElement(status) is { } peer)
            peer.RaiseNotificationEvent(AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, refusal, "SettingsKey");
        if (keys.Count != 0)
            Record(editable ? recording : null);
    }

    /// <summary>Welcome presents the engine's choices directly. Sample only opts into the practice page.</summary>
    internal void AddWelcomeLibraries(Panel parent)
    {
        var words = SettingsDeclaration.Onboarding;
        var use = Choice(words.Zotero, "\uE8F1", words.HelloFound, () =>
        {
            if (saved?.Libraries.FirstOrDefault() is { File: null })
            {
                sample = false;
                UpdateLibrary();
            }
            else
                SubmitLibrary(new SettingsChangeRequestChooseZotero());
        });
        var recommended = new Border
        {
            CornerRadius = new CornerRadius(DesignTokens.RadiusCard),
            Padding = new Thickness(DesignTokens.GapRelated, DesignTokens.GapTight,
                DesignTokens.GapRelated, DesignTokens.GapTight),
            Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["ControlFillColorSecondaryBrush"],
            Child = new TextBlock { Text = Text("settings-welcome-recommended"),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] },
        };
        use.Content = recommended;
        var file = Choice(words.File, "\uE8A5", "settings-welcome-file-line", () =>
            chooseFile(window, this, saved?.Libraries.FirstOrDefault() is { Fix.Id: PickerFix.LocateLibrary } missing ? missing.File : null));
        var create = Choice(words.Create, "\uE8A7", "settings-welcome-create-line", Create);
        var samples = Choice(words.Sample, "\uE735", "settings-welcome-sample-line", () =>
        {
            sample = true;
            UpdateLibrary();
        });
        var restore = Choice("usePreviousZotero", "\uE81C", null, () => SubmitLibrary(new SettingsChangeRequestRestoreNightly()));
        var retry = Choice("tryAgain", "\uE72C", null, reloadLibrary);
        parent.Children.Add(FoundPanel());

        updateWelcome = () =>
        {
            var source = saved?.Libraries.FirstOrDefault();
            bool zoteroSaved = source is { File: null };
            bool fileChosen = !sample && source?.File is not null;
            use.Visibility = zoteroSaved || ZoteroFound ? Visibility.Visible : Visibility.Collapsed;
            recommended.Visibility = zoteroSaved ? Visibility.Collapsed : Visibility.Visible;
            file.Description = fileChosen ? source!.Name : Text("settings-welcome-file-line");
            bool previousZotero = sources?.Sources.Any(offered => offered.Id == SettingsLibrarySourceId.PreviousZotero) == true;
            restore.Visibility = previousZotero && source is null ? Visibility.Visible : Visibility.Collapsed;
            retry.Visibility = !connected || source?.Fix?.Id == PickerFix.ReloadLibrary ? Visibility.Visible : Visibility.Collapsed;
            retry.IsEnabled = !choosing;
            foreach (var card in new[] { use, file, create, samples, restore })
            {
                card.IsEnabled = editable && !choosing;
                bool selected = card == samples ? sample : card == file ? fileChosen : card == use && zoteroSaved && !sample;
                card.ActionIcon = new FontIcon { Glyph = selected ? "\uE73E" : "\uE76C", FontSize = 14 };
                AutomationProperties.SetItemStatus(card, selected ? Text("settings-welcome-done") : "");
            }
        };

        SettingsCard Choice(string title, string glyph, string? line, Action choose)
        {
            var card = new SettingsCard
            {
                Header = Text(title), Description = line is null ? "" : Text(line),
                HeaderIcon = new FontIcon { Glyph = glyph }, IsClickEnabled = true,
            };
            card.Click += (_, _) => choose();
            parent.Children.Add(card);
            return card;
        }

        void Create()
        {
            try
            {
                string name = Text("settings-welcome-filename");
                if (LibraryFilePicker.SaveNew(window, "bib", Text(words.Create), name, Path.GetExtension(name)) is { } path)
                    SubmitLibrary(new SettingsChangeRequestCreateFile(path));
            }
            catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
            {
                ShowProblem(Text("requestFailed"));
            }
        }
    }

    private Button LibraryButton(SettingsCard card)
    {
        libraryCard = card;
        card.HeaderIcon = new SymbolIcon(Symbol.Library);
        libraryAction = new Button { IsEnabled = false };
        libraryAction.Click += (_, _) => ChooseLibrary();
        reload = AddChoice(Text("tryAgain"), reloadLibrary);
        libraryChoices.Closed += (_, _) =>
        {
            if (!chooseFileAfterMenu)
                return;
            chooseFileAfterMenu = false;
            window.DispatcherQueue.TryEnqueue(() => chooseFile(window, this, null));
        };
        return libraryAction;
    }

    /// <summary>Libraries other reference managers have open (JabRef), under the library row in
    /// Welcome and Settings, each one click away. The engine fills them on a discovery read.</summary>
    private StackPanel FoundPanel()
    {
        var heading = new TextBlock
        {
            Text = Text("settings-found-title"),
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            Margin = new Thickness(0, DesignTokens.GapGroup, 0, DesignTokens.GapTight),
        };
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        return foundPanel = new StackPanel { Spacing = DesignTokens.GapTight, Visibility = Visibility.Collapsed, Children = { heading } };
    }

    /// <summary>One row per found library with Use; the chosen one leaves the list.</summary>
    private void ShowFound()
    {
        if (foundPanel is not { } panel)
            return;
        if (saved?.FoundLibraries is { } found)
        {
            foreach (var (_, card, _) in foundRows)
                panel.Children.Remove(card);
            foundRows.Clear();
            foreach (var library in found)
            {
                string label = Text("settings-use-found");
                var use = new Button { Content = label };
                AutomationProperties.SetName(use, $"{label} {library.Name}");
                string file = library.File;
                use.Click += (_, _) => SubmitLibrary(new SettingsChangeRequestChooseFile(file));
                var card = new SettingsCard { Header = library.Name, Description = library.FoundIn, Content = use };
                ToolTipService.SetToolTip(card, file);
                panel.Children.Add(card);
                foundRows.Add((file, card, use));
            }
        }
        string? chosen = saved?.Libraries.FirstOrDefault()?.File;
        bool shown = false;
        foreach (var (file, card, use) in foundRows)
        {
            bool visible = !string.Equals(file, chosen, StringComparison.OrdinalIgnoreCase);
            card.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
            use.IsEnabled = connected && editable && !choosing;
            shown |= visible;
        }
        panel.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
    }

    private MenuFlyoutItem AddChoice(string label, Action choose)
    {
        var item = new MenuFlyoutItem { Text = label };
        AutomationProperties.SetName(item, item.Text);
        item.Click += (_, _) => choose();
        libraryChoices.Items.Add(item);
        return item;
    }

    /// <summary>One menu item per way the engine offers, in its order and words.</summary>
    private void ShowSources(SettingsLibrarySources declared)
    {
        sources = declared;
        foreach (var item in sourceItems)
            libraryChoices.Items.Remove(item);
        sourceItems.Clear();
        foreach (var source in declared.Sources)
        {
            Action choose = source.Id switch
            {
                SettingsLibrarySourceId.PreviousZotero => () => SubmitLibrary(new SettingsChangeRequestRestoreNightly()),
                SettingsLibrarySourceId.Zotero => () => SubmitLibrary(new SettingsChangeRequestChooseZotero()),
                SettingsLibrarySourceId.ZoteroWeb => () => ZoteroWeb?.Invoke(),
                SettingsLibrarySourceId.File => () => chooseFileAfterMenu = true,
            };
            sourceItems.Add(AddChoice(source.Label, choose));
        }
    }

    private void ChooseLibrary()
    {
        if (!connected)
            reloadLibrary();
        else if (saved?.Libraries.FirstOrDefault() is { Fix.Id: PickerFix.LocateLibrary, File: { } missing })
            chooseFile(window, this, missing);
        else if (sources is null && reload?.Visibility != Visibility.Visible)
            chooseFile(window, this, null);
        else if (libraryAction is { } action)
            libraryChoices.ShowAt(action);
    }

    /// <summary>Welcome's library choices, the same requests as the library menu.</summary>
    internal void UseZotero() => SubmitLibrary(new SettingsChangeRequestChooseZotero());

    internal void ChooseLibraryFile() => chooseFile(window, this, null);

    internal void CreateLibrary(string file) => SubmitLibrary(new SettingsChangeRequestCreateFile(file));

    private void SubmitLibrary(SettingsChangeRequest request)
    {
        if (closed || choosing || !editable)
            return;

        choosing = libraryRequestPending = true;
        UpdateLibrary();
        submit(this, request);
    }

    internal void ChooseLibraryWhenReady()
    {
        chooseWhenReady = true;
        OfferRequestedChoice();
    }

    private void OfferRequestedChoice()
    {
        if (!chooseWhenReady || !checkedSources || !editable || libraryAction is not { IsEnabled: true } button)
            return;
        chooseWhenReady = false;
        window.DispatcherQueue.TryEnqueue(() =>
        {
            if (!closed && editable && button.IsEnabled)
                ChooseLibrary();
        });
    }

    /// <summary>A library choice is on its way to the engine.</summary>
    internal bool ChoosingLibrary => choosing;

    /// <summary>The engine answered a library choice, saved or refused.</summary>
    internal Action? OnLibraryChoiceFinished { get; set; }

    internal void FinishLibraryChoice(string? problem)
    {
        choosing = libraryRequestPending = false;
        if (closed)
            return;
        ShowProblem(problem);
        UpdateLibrary();
        OnLibraryChoiceFinished?.Invoke();
        window.DispatcherQueue.TryEnqueue(() =>
        {
            if (!closed && libraryAction is { IsLoaded: true, IsEnabled: true } action)
                action.Focus(FocusState.Programmatic);
        });
    }

    internal void Show(SettingsResult? state, bool canEdit, bool isConnected, bool canSave, bool discovered)
    {
        if (closed)
            return;

        if (state?.Libraries.FirstOrDefault() is { } source &&
            (source.File != LibraryPath || saved?.Libraries.Length == 0 || libraryRequestPending))
            sample = false;
        saved = state;
        editable = canEdit && state is not null;
        shortcutEditable = canSave && state is not null;
        if (!shortcutEditable && recordingOpening)
            RecordOpening(false);
        connected = isConnected;
        if (!connected)
        {
            pendingPreferences = 0;
            pendingKey = null;
            openingPending = false;
            clearingHistory = false;
            if (libraryRequestPending)
                choosing = libraryRequestPending = false;
        }
        if (discovered)
        {
            checkedSources = true;
            zotero = state?.ZoteroPresence;
            if (state?.LibrarySources is { } declared)
                ShowSources(declared);
        }
        // The previous Nightly's Zotero is offered only until a library is chosen.
        else if (state?.Libraries.Length > 0 && sources is { } offered &&
            offered.Sources.Any(source => source.Id == SettingsLibrarySourceId.PreviousZotero))
        {
            ShowSources(offered with
            {
                Sources = offered.Sources.Where(source => source.Id != SettingsLibrarySourceId.PreviousZotero).ToArray(),
            });
        }

        UpdatePreferences();
        UpdateRowStates();
        UpdateKeys();
        UpdateOpening();
        UpdateLibrary();
        OnSaved?.Invoke();
        foreach (var button in fileActions)
            button.IsEnabled = connected;
        OfferRequestedChoice();
    }

    private void UpdateLibrary()
    {
        if (libraryAction is not { } action || libraryCard is not { } card)
        {
            updateWelcome?.Invoke();
            ShowFound();
            return;
        }

        var source = saved?.Libraries.FirstOrDefault();
        card.Header = source?.Name ?? Text("noLibrarySelected");
        card.Description = source?.Status ?? Text("chooseHint");
        string label = !connected ? Text("tryAgain") : source?.Fix is { Id: PickerFix.LocateLibrary } locate
            ? locate.Label : Text(source is null ? "choose" : "settingsReplaceLibrary");
        action.Content = label;
        AutomationProperties.SetName(action, label);
        action.IsEnabled = !choosing && (!connected || (editable && saved is { LibraryExtensions.Length: > 0 }));
        reload!.Visibility = source?.Fix is { Id: PickerFix.ReloadLibrary } ? Visibility.Visible : Visibility.Collapsed;
        if (source?.Fix is { Id: PickerFix.ReloadLibrary } fix)
        {
            reload.Text = fix.Label;
            AutomationProperties.SetName(reload, fix.Label);
        }
        ShowFound();
    }

    internal void Complete(SettingsChangeRequest request, string? problem)
    {
        if (request is SettingsChangeRequestSet or SettingsChangeRequestSetEditorEndpoint or SettingsChangeRequestSetAppDelivery)
        {
            pendingPreferences = Math.Max(0, pendingPreferences - 1);
            if (!closed)
            {
                UpdatePreferences();
            }
            ShowProblem(problem);
        }
        else if (request is SettingsChangeRequestSetKey)
        {
            pendingKey = null;
            ShowProblem(problem);
        }
        else if (request is SettingsChangeRequestClearHistory)
        {
            clearingHistory = false;
            ShowProblem(problem);
        }
        else if (request is SettingsChangeRequestResetAll or SettingsChangeRequestUndoReset)
        {
            if (problem is not null)
                ShowProblem(problem);
        }
        else
            FinishLibraryChoice(problem);
    }

    internal void ShowProblem(string? problem, InfoBarSeverity severity = InfoBarSeverity.Warning)
    {
        if (closed || (status.ActionButton is null && status.Message == (problem ?? "")))
            return;

        undoTimer?.Stop();
        status.ActionButton = null;
        status.Severity = severity;
        status.IsOpen = false;
        status.Message = problem ?? "";
        status.IsOpen = !string.IsNullOrEmpty(problem);
    }

    internal void ShowUndo(SettingsUndo undo)
    {
        if (closed)
            return;
        undoTimer?.Stop();
        status.ActionButton = Button(undo.Label, () =>
        {
            ShowProblem(null);
            submit(this, new SettingsChangeRequestUndoReset(undo.Token));
        });
        status.Severity = InfoBarSeverity.Informational;
        status.Message = undo.Text;
        status.IsOpen = true;
        undoTimer = window.DispatcherQueue.CreateTimer();
        undoTimer.Interval = TimeSpan.FromSeconds(undo.Seconds);
        undoTimer.IsRepeating = false;
        undoTimer.Tick += (_, _) => ShowProblem(null);
        if (!undoHeld)
        {
            // The receipt waits while the pointer or focus is on it, as docs/patterns.md asks on every system.
            undoHeld = true;
            status.PointerEntered += (_, _) => undoTimer?.Stop();
            status.GotFocus += (_, _) => undoTimer?.Stop();
            status.PointerExited += (_, _) => ResumeUndo();
            status.LostFocus += (_, _) => ResumeUndo();
        }
        undoTimer.Start();
    }

    private bool undoHeld;

    private void ResumeUndo()
    {
        if (status.ActionButton is not null && status.IsOpen)
            undoTimer?.Start();
    }

    internal void Close()
    {
        closed = true;
        HoldOpening();
        undoTimer?.Stop();
        libraryChoices.Hide();
    }

    internal void ClearCitationHistory(SettingsChangeRequestClearHistory request)
    {
        if (closed || !editable || clearingHistory)
            return;
        clearingHistory = true;
        ShowProblem(null);
        submit(this, request);
    }

    private void ChangePreference(SettingsPreference key, PreferenceValue value)
    {
        if (applying || !editable || closed)
            return;
        pendingPreferences++;
        ShowProblem(null);
        submit(this, new SettingsChangeRequestSet(key, value));
    }

    private void UpdatePreferences()
    {
        applying = true;
        try
        {
            if (pendingPreferences == 0)
                showEditorEndpoint?.Invoke(saved?.EditorEndpoint, editable);
            foreach (var row in preferences)
            {
                if (saved is { } state && pendingPreferences == 0)
                    row.Show(state.Preferences);
                bool condition = true;
                row.EnabledWhen?.Match(onOn: on => condition = saved is { } state && Flag(state.Preferences, on.Key));
                row.Control.IsEnabled = editable && condition;
            }
        }
        finally
        {
            applying = false;
        }
    }

    private ToggleSwitch LoginItemSwitch(SettingsCard card, string label, string helpLine)
    {
        var toggle = new ToggleSwitch { IsEnabled = false, OnContent = "", OffContent = "", MinWidth = 0 };
        AutomationProperties.SetName(toggle, label);
        bool updating = false;

        void ShowLogin(WindowsLoginItem.State state)
        {
            if (closed)
                return;
            updating = true;
            toggle.IsOn = state.IsOn == true;
            card.Description = state.Reason is { } reason ? Text(reason) : helpLine;
            toggle.IsEnabled = state.CanToggle;
            updating = false;
        }

        WindowsLoginItem.Changed += ShowLogin;
        window.Closed += (_, _) => WindowsLoginItem.Changed -= ShowLogin;
        toggle.Loaded += async (_, _) => await WindowsLoginItem.UpdateAsync();
        toggle.Toggled += async (_, _) =>
        {
            if (closed || updating)
                return;
            toggle.IsEnabled = false;
            await WindowsLoginItem.UpdateAsync(toggle.IsOn);
        };
        window.Activated += async (_, args) =>
        {
            if (toggle.IsLoaded && args.WindowActivationState != WindowActivationState.Deactivated)
                await WindowsLoginItem.UpdateAsync();
        };
        return toggle;
    }

    private static bool Flag(SettingsPreferences state, SettingsPreference key) => key switch
    {
        SettingsPreference.Paste => state.Paste,
        SettingsPreference.OnlineActions => state.OnlineActions,
        SettingsPreference.GiveBackClipboard => state.GiveBackClipboard,
        SettingsPreference.WordFields => state.WordFields,
        SettingsPreference.RowAuthors => state.RowAuthors,
        SettingsPreference.RowYear => state.RowYear,
        SettingsPreference.RowVenue => state.RowVenue,
        SettingsPreference.PreviewPanel => state.PreviewPanel,
        SettingsPreference.SmallSurprises => state.SmallSurprises,
        SettingsPreference.ShowTips => state.ShowTips,
        SettingsPreference.ShowCopyReceipt => state.ShowCopyReceipt,
        SettingsPreference.ShowCopiedText => state.ShowCopiedText,
        SettingsPreference.MonochromeMenuBar => state.MonochromeMenuBar,
        SettingsPreference.RecentCitations => state.RecentCitations,
        SettingsPreference.LearnSearch => state.LearnSearch,
        SettingsPreference.SearchLibrary => state.SearchLibrary,
        SettingsPreference.DoubleClickSends => state.DoubleClickSends,
        SettingsPreference.CommandsInSearch => state.CommandsInSearch,
        SettingsPreference.ShowItemType => state.ShowItemType,
        SettingsPreference.RememberSearch => state.RememberSearch,
        SettingsPreference.RowCitekey => state.RowCitekey,
        SettingsPreference.RowDoi => state.RowDoi,
        SettingsPreference.RowTags => state.RowTags,
        _ => false,
    };

    private static string Choice(SettingsPreferences state, SettingsPreference key) => key switch
    {
        SettingsPreference.Appearance => AppearanceConverter.Wire(state.Appearance),
        SettingsPreference.Density => DensityConverter.Wire(state.Density),
        SettingsPreference.TextSize => TextSizeConverter.Wire(state.TextSize),
        SettingsPreference.Accent => AccentConverter.Wire(state.Accent),
        SettingsPreference.InterfaceLanguage => InterfaceLanguageConverter.Wire(state.InterfaceLanguage),
        SettingsPreference.BibliographyFormat => BibliographyFormatConverter.Wire(state.BibliographyFormat),
        SettingsPreference.SearchIcon => SearchIconConverter.Wire(state.SearchIcon),
        SettingsPreference.PickerSize => PickerSizeConverter.Wire(state.PickerSize),
        _ => "",
    };
}

/// <summary>What Settings needs from the window that owns the opening shortcut.</summary>
internal sealed record OpeningShortcutHost(Func<string?> Label, Action<SettingsRows, string?> Change, Action<bool> Hold);
