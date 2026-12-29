using System.Text.Json;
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
    Action<Window, SettingsRows, SettingsLibrarySourceId> chooseFile, Action reloadLibrary, OpeningShortcutHost opening,
    Action<SettingsRows>? openFile = null)
{
    internal sealed record RenderedRow(SettingsCard Card, Control? Focus);

    private sealed record PreferenceRow(SettingsCondition? EnabledWhen, Control Control, Action<SettingsPreferences> Show);
    private sealed record KeyRow(SettingsRowId Row, SettingsCard Card, Button Record, Button Reset, string HelpLine)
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
    private Button? chooseLibrary;
    private readonly TextBlock libraryStatus = new() { TextWrapping = TextWrapping.Wrap };
    private MenuFlyoutItem? reload;
    // The engine's Choose Library choices, the same on every system, after a discovery read.
    private SettingsLibrarySources? sources;
    private readonly List<MenuFlyoutItem> sourceItems = [];
    private (Panel Panel, Onboarding Words)? libraryCards;
    private (SettingsLibrary? Chosen, string Sources, int Limit)? shownLibraries;
    private FoundLibrary[]? welcomeFound;
    private readonly MenuFlyout moreSources = new();
    private StackPanel? foundPanel;
    private ContentControl? managerLine;
    private readonly List<(string File, SettingsCard Card, Button Use)> foundRows = [];
    private bool editable;
    private bool connected;
    private bool applying;
    private bool choosing;
    private bool libraryRequestPending;
    private bool clearingHistory;
    private SettingsLibrarySourceId? fileAfterMenu;
    private bool closed;
    private int pendingPreferences;
    private readonly List<TextRow> texts = [];
    private bool closeAfterText;
    private SettingsRowId? recording;
    private SettingsRowId? pendingKey;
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

    /// <summary>A Settings dialog is pending, so Escape answers it rather than closing the window.</summary>
    internal bool DialogOpen { get; private set; }
    internal bool LibraryMenuOpen => libraryChoices.IsOpen || moreSources.IsOpen;
    /// <summary>A shortcut recorder is listening, so Escape cancels it rather than closing the window.</summary>
    internal bool Recording => recordingOpening || recording is not null;
    internal bool IsClosed => closed;
    internal string? LiveShortcut => opening.Label();
    internal SettingsResult? Saved => saved;
    internal bool CanContinue => editable && !choosing && !openingPending && pendingPreferences == 0;
    internal const string TypeSample = "Aa";
    internal Action? OnSaved { get; set; }
    internal Action<bool>? WelcomeSaved { get; set; }
    internal Action<SettingsDetailTarget>? ShowDetail { get; set; }
    internal Action? CopyDiagnostics { get; set; }
    /// <summary>Opens the zotero.org page, where the key and libraries are chosen.</summary>
    internal Action? ZoteroWeb { get; set; }
    /// <summary>Quits Ibis, as the tray's Quit does; Remove Ibis ends with it.</summary>
    internal Action? Quit { get; set; }

    /// <summary>A tighter card, where a window shows all its rows at once.</summary>
    internal Thickness? CardInset { get; init; }

    private PressCard NewCard(string header, string line)
    {
        var card = new PressCard { Header = header, Description = line };
        if (CardInset is { } inset)
            card.Padding = inset;
        return card;
    }

    internal RenderedRow? Add(SettingsRow row, Panel parent)
    {
        string label = Text(row.Label);
        string help = row.SettingsKey is { } setting ? $"{Text(row.Help)}\n{setting}" : Text(row.Help);
        string helpLine = Text(row.HelpLine);
        var card = NewCard(label, helpLine);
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
            copy.Click += (_, _) => Copying.Put(fileKey);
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
                if (choice.Style == SettingsChoiceStyle.Segmented)
                {
                    var segments = new Segmented { IsEnabled = false };
                    foreach (var option in choice.Options)
                        segments.Items.Add(new SegmentedItem
                        {
                            Content = Text(option.Label),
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
                if (row.Binding is SettingsBinding.Command)
                {
                    focus = KeyControls(row.Id, card, label, helpLine);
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
            onLibrary: control =>
            {
                focus = LibraryStatus(card, Text(control.Choose));
                library = true;
            },
            onDetail: detail =>
            {
                if (detail.Button is { } buttonLabel && ShowDetail is { } show)
                    card.Content = focus = Button(Text(buttonLabel), () => show(detail.Target));
                else if (row.Binding is SettingsBinding.DetailLink)
                    focus = Link(card, () => ShowDetail?.Invoke(detail.Target), row.Id);
            },
            onIntegration: integration => focus = integration.App switch
            {
                WritingApp.Obsidian => ObsidianVaults.Card(card, window, label, helpLine, RunDialog),
                WritingApp.Word => IntegrationCards.Card(card, window, label, helpLine, new IntegrationActionWordStatus()),
                WritingApp.LibreOffice => IntegrationCards.Card(card, window, label, helpLine, new IntegrationActionLibreOfficeStatus()),
                WritingApp.GoogleDocs => IntegrationCards.Card(card, window, label, helpLine, new IntegrationActionGoogleDocsStatus()),
            },
            onStatus: status =>
            {
                if (row.Binding is SettingsBinding.Native { Key: SettingsNative.Updates })
                    focus = updates.Status(card, label, helpLine, status.States);
            },
            onText: text =>
            {
                var field = new TextBox
                {
                    PlaceholderText = text.Placeholder is { } id ? Text(id) : "",
                    IsEnabled = false,
                    MinWidth = 180,
                    InputScope = Keys(text.Typed),
                };
                AutomationProperties.SetName(field, label);
                var line = new TextRow(row.Id, text.Entry, field);
                texts.Add(line);
                field.KeyDown += (_, args) =>
                {
                    if (args.Key != Windows.System.VirtualKey.Enter)
                        return;
                    args.Handled = true;
                    Save(line);
                };
                field.LostFocus += (_, _) => Save(line);
                preferences.Add(new PreferenceRow(row.EnabledWhen, field, _ =>
                {
                    if (field.FocusState == FocusState.Unfocused && !line.Changed)
                        line.Show(saved);
                }));
                card.Content = focus = field;
            },
            onAction: action =>
            {
                var actionKey = ((SettingsBinding.Action)row.Binding).Key;
                Action run = actionKey switch
                {
                    SettingsButtonCommand.CopyDiagnostics => CopyDiagnostics ?? throw new InvalidOperationException(),
                    SettingsButtonCommand.OpenSettingsFile => () =>
                    {
                        ShowProblem(null);
                        openFile!(this);
                    },
                    SettingsButtonCommand.ResetSettings => () => RunDialog(ConfirmReset),
                    SettingsButtonCommand.RepairIbis => () => RunDialog(() => Maintain(MaintenanceAction.Repair)),
                    SettingsButtonCommand.RemoveIbis => () => RunDialog(() => Maintain(MaintenanceAction.Uninstall)),
                    SettingsButtonCommand.ReloadLibrary => reloadLibrary,
                    SettingsButtonCommand.OpenLanguageSettings =>
                        throw new InvalidOperationException(actionKey.ToString()),
                };
                var button = Button(Text(action.Button), run);
                // The settings file's actions wait until the file has been read.
                if (actionKey is SettingsButtonCommand.OpenSettingsFile or SettingsButtonCommand.ResetSettings)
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
        {
            parent.Children.Add(FoundPanel());
            parent.Children.Add(managerLine = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch, IsTabStop = false });
        }
        return new RenderedRow(card, focus);
    }

    private readonly List<(SettingsRowId Row, PressCard Card, TextBlock State)> rowStates = [];

    /// <summary>A card that opens the row's detail, with its state dimmed beside a chevron.</summary>
    private SettingsCard Link(PressCard card, Action detail, SettingsRowId row)
    {
        var state = new TextBlock
        {
            Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            VerticalAlignment = VerticalAlignment.Center,
        };
        state.MaxWidth = 180;
        state.MaxLines = 2;
        state.TextWrapping = TextWrapping.Wrap;
        state.TextTrimming = TextTrimming.CharacterEllipsis;
        AutomationProperties.SetAutomationId(card, $"SettingsLink{row}");
        card.Content = state;
        rowStates.Add((row, card, state));
        card.Press = detail;
        return card;
    }

    private void UpdateRowStates()
    {
        foreach (var (row, card, state) in rowStates)
        {
            state.Text = saved?.RowStates?.FirstOrDefault(shown => shown.Row == row)?.Text ?? "";
            AutomationProperties.SetItemStatus(card, state.Text);
        }
    }


    internal bool CanClose()
    {
        // A field that can't be saved now must not keep the window open for ever.
        var waiting = texts.Where(line => line.Saving || line.Changed && editable && line.Field.IsEnabled).ToArray();
        if (waiting.Length == 0)
            return true;
        closeAfterText = true;
        foreach (var line in waiting)
            Save(line);
        return false;
    }

    /// <summary>A line of text saved with Enter or when the person leaves it.</summary>
    /// <summary>The keys a touch keyboard offers.</summary>
    internal static InputScope Keys(SettingsTextKind typed) => new()
    {
        Names =
        {
            new InputScopeName(typed switch
            {
                SettingsTextKind.Email => InputScopeNameValue.EmailSmtpAddress,
                SettingsTextKind.Address => InputScopeNameValue.Url,
                SettingsTextKind.Secret => InputScopeNameValue.Password,
                _ => InputScopeNameValue.Default,
            }),
        },
    };

    private sealed record TextRow(SettingsRowId Row, SettingsEntry Entry, TextBox Field)
    {
        private string shown = "";
        internal bool Saving { get; set; }
        internal bool Changed => Field.Text != shown;
        internal void Show(SettingsResult? saved) =>
            Field.Text = shown = saved?.RowStates?.FirstOrDefault(state => state.Row == Row)?.Text ?? "";
    }

    private void Save(TextRow line)
    {
        if (line.Saving || closed || !editable || !line.Field.IsEnabled || !line.Changed)
            return;
        line.Saving = true;
        pendingPreferences++;
        line.Field.IsEnabled = false;
        ShowProblem(null);
        submit(this, new SettingsChangeRequestEnter(line.Entry, line.Field.Text));
    }

    private async void RunDialog(Func<Task> show)
    {
        if (closed)
            return;
        if (DialogOpen)
        {
            ShowProblem(Text("requestFailed"));
            return;
        }
        ShowProblem(null);
        DialogOpen = true;
        try { await show(); }
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            ShowProblem(Text("requestFailed"));
        }
        finally { DialogOpen = false; }
    }

    /// <summary>Reset asks first, as on the Mac; Cancel is the default, and Undo stays for a few seconds after.</summary>
    private async Task ConfirmReset()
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
    private async Task Maintain(MaintenanceAction action)
    {
        if (window.Content is not FrameworkElement { XamlRoot: { } root } content || closed)
            return;
        try
        {
            using var engine = SettingsDeclaration.OpenEngine();
            var plan = await engine.SystemMaintenanceAsync(new MaintenanceRequest(action), CancellationToken.None);
            if (closed)
                return;
            // A plan with nothing to confirm is only shown: nothing needs repair.
            if (await Show(plan) != ContentDialogResult.Primary || plan.Confirm is null || closed)
                return;
            var done = await engine.SystemMaintenanceAsync(new MaintenanceRequest(action, plan.Plan), CancellationToken.None);
            if (closed)
                return;
            await Show(done);
            if (done is { Action: MaintenanceAction.Uninstall, Applied: true }
                && !done.Steps.Any(step => step.Outcome == MaintenanceOutcome.Failed))
            {
                if (!done.Steps.Any(step => step.Kind == MaintenanceKind.Installation))
                {
                    await WindowsLoginItem.UpdateAsync(false);
                    System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("ms-settings:appsfeatures") { UseShellExecute = true });
                }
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
            if (!Copying.Put(address))
                ShowProblem(Text("requestFailed"));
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

    private Button KeyControls(SettingsRowId id, SettingsCard card, string label, string helpLine)
    {
        var record = new Button { Content = Text("shortcutNotAssigned"), MinWidth = 120, IsEnabled = false };
        AutomationProperties.SetName(record, label);
        var reset = Button(Text("shortcuts-use-default"), () => ChangeKey(id, null));
        reset.Visibility = Visibility.Collapsed;
        reset.IsEnabled = false;
        keys.Add(new KeyRow(id, card, record, reset, helpLine));
        record.Click += (_, _) =>
        {
            if (pendingKey is null && pendingPreferences == 0)
                Record(recording == id ? null : id);
        };
        record.LostFocus += (_, _) =>
        {
            if (recording == id)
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
        OnSaved?.Invoke();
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

    private void Record(SettingsRowId? id)
    {
        if (id is not null && recordingOpening)
            RecordOpening(false);
        recording = id;
        HoldOpening();
        foreach (var row in keys)
        {
            string label = id == row.Row ? Text("recordShortcut") : row.Shown;
            row.Record.Content = label;
            AutomationProperties.SetItemStatus(row.Record, label);
        }
    }

    private void RecordKey(object sender, KeyRoutedEventArgs args)
    {
        if (recording is not { } id)
            return;
        args.Handled = true;
        if (PickerKeys.IsModifier(args.Key) || args.KeyStatus.WasKeyDown)
            return;
        string? pressed = PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode);
        if (pressed == "Escape")
            Record(null);
        else
            ChangeKey(id, pressed ?? args.Key.ToString());
    }

    private void ChangeKey(SettingsRowId id, string? binding)
    {
        Record(null);
        if (closed || !editable || pendingKey is not null || pendingPreferences != 0)
            return;
        pendingKey = id;
        ShowProblem(null);
        submit(this, new SettingsChangeRequestSetKey(id, binding));
    }

    private void UpdateKeys()
    {
        foreach (var row in keys)
        {
            var key = saved?.Keys.FirstOrDefault(key => key.Row == row.Row);
            row.Shown = key?.Keys.FirstOrDefault() is { } primary ? PickerKeys.Shown(primary) : Text("shortcutNotAssigned");
            bool custom = key?.Custom == true;
            if (!custom && row.Reset.FocusState != FocusState.Unfocused)
                row.Record.Focus(FocusState.Programmatic);
            row.Reset.Visibility = custom ? Visibility.Visible : Visibility.Collapsed;
            row.Record.IsEnabled = row.Reset.IsEnabled = editable;
            if (pendingKey is { } requested)
                row.Card.Description = requested == row.Row ? saved?.KeyRefusal ?? row.HelpLine : row.HelpLine;
        }
        if (pendingKey is not null && saved?.KeyRefusal is { } refusal &&
            FrameworkElementAutomationPeer.FromElement(status) is { } peer)
            peer.RaiseNotificationEvent(AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, refusal, "SettingsKey");
        if (keys.Count != 0)
            Record(editable ? recording : null);
    }

    private Button LibraryStatus(SettingsCard card, string choose)
    {
        libraryCard = card;
        card.HeaderIcon = new SymbolIcon(Symbol.Library);
        card.Description = libraryStatus;
        card.Content = chooseLibrary = Button(choose, ChooseLibrary);
        AutomationProperties.SetLiveSetting(libraryStatus, AutomationLiveSetting.Polite);
        reload = AddChoice(Text("tryAgain"), reloadLibrary);
        libraryChoices.Closed += (_, _) =>
        {
            if (fileAfterMenu is not { } source)
                return;
            fileAfterMenu = null;
            window.DispatcherQueue.TryEnqueue(() => chooseFile(window, this, source));
        };
        return chooseLibrary;
    }

    internal void AddLibraryCards(Panel parent, Onboarding words) => libraryCards = (parent, words);

    private void ShowLibraryCards()
    {
        if (libraryCards is not var (panel, words) || saved is null)
            return;
        // Discovery omits the chosen file. Keep the original order while this window is open.
        if (saved.LibrarySources is not null)
            welcomeFound ??= saved.FoundLibraries ?? [];
        var found = welcomeFound ?? [];
        var offered = saved.LibrarySources?.Sources ?? [];
        var chosen = saved.Libraries.FirstOrDefault();
        bool Matches(FoundLibrary file) => string.Equals(file.File, chosen?.File, StringComparison.OrdinalIgnoreCase);
        int limit = Math.Max(0, checked((int)words.FoundLimit) - offered.Count(source => source.First));
        bool unmatched = chosen is not null && (chosen.File is null
            ? !offered.Any(source => source.Id == SettingsLibrarySourceId.Zotero)
            : !found.Take(limit).Any(Matches));
        if (unmatched)
            limit = Math.Max(0, limit - 1);
        var shown = (chosen, string.Join('\n', offered.Select(source => source.Label + source.Line)), limit);
        if (shownLibraries != shown)
        {
            var focused = window.Content.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) as PressCard : null;
            bool restore = focused is not null && panel.Children.Contains(focused);
            shownLibraries = shown;
            panel.Children.Clear();
            moreSources.Items.Clear();
            if (offered.Length == 0)
                AddCard(Text(words.Choose), "", Symbol.OpenFile, ActionForFile);
            if (unmatched)
                AddCard(chosen!.Name, chosen.Status, Symbol.Library, null, chosen.File);
            foreach (var source in offered.Where(s => s.First))
                Offer(source);
            foreach (var file in found.Take(limit))
                AddCard(file.Name, file.FoundIn, Symbol.Library, Matches(file) ? null : () => Use(file), file.File);
            foreach (var source in offered.Where(s => !s.First && !words.SecondarySources.Contains(s.Id)))
                Offer(source);
            foreach (var file in found.Skip(limit).Where(file => !Matches(file)))
                AddMore(file.Name, file.File, () => Use(file));
            foreach (var source in offered.Where(s => !s.First && words.SecondarySources.Contains(s.Id)))
                AddMore(source.Label, source.Line, ActionFor(source));
            if (moreSources.Items.Count > 0)
            {
                var more = NewCard(Text(words.MoreSources), "");
                more.HeaderIcon = new SymbolIcon(Symbol.More);
                more.Press = () => moreSources.ShowAt(more);
                AutomationProperties.SetName(more, Text(words.MoreSources));
                panel.Children.Add(more);
            }
            if (restore)
                panel.Children.OfType<PressCard>().FirstOrDefault(c => c.IsClickEnabled)?.Focus(FocusState.Programmatic);
        }
        foreach (var card in panel.Children.OfType<SettingsCard>())
            card.IsEnabled = connected && editable && !choosing;

        void ActionForFile() => chooseFile(window, this, SettingsLibrarySourceId.File);
        void Use(FoundLibrary library) => SubmitLibrary(new SettingsChangeRequestChooseFile(library.File));
        Action ActionFor(SettingsLibrarySource source) => SourceAction(source.Id, file => chooseFile(window, this, file));

        void Offer(SettingsLibrarySource source) => AddCard(source.Label, source.Line, source.Id switch
        {
            SettingsLibrarySourceId.ZoteroWeb => Symbol.World,
            SettingsLibrarySourceId.File => Symbol.OpenFile,
            SettingsLibrarySourceId.NewFile => Symbol.Add,
            _ => Symbol.Library,
        }, source.Id == SettingsLibrarySourceId.Zotero && chosen is { File: null } ? null : ActionFor(source));

        void AddMore(string name, string line, Action action)
        {
            var item = new MenuFlyoutItem { Text = name };
            AutomationProperties.SetHelpText(item, line);
            ToolTipService.SetToolTip(item, line);
            item.Click += (_, _) => window.DispatcherQueue.TryEnqueue(() =>
            {
                if (!closed && editable && !choosing)
                    action();
            });
            moreSources.Items.Add(item);
        }

        void AddCard(string name, string line, Symbol symbol, Action? choose, string? file = null)
        {
            var card = NewCard(name, choose is null ? chosen!.Status : line);
            card.HeaderIcon = new SymbolIcon(choose is null ? Symbol.Accept : symbol);
            AutomationProperties.SetName(card, name);
            AutomationProperties.SetHelpText(card, (string)card.Description);
            if (file is not null)
                ToolTipService.SetToolTip(card, file);
            if (choose is not null)
                card.Press = choose;
            else
                AutomationProperties.SetItemStatus(card, chosen!.Status);
            panel.Children.Add(card);
        }
    }

    private Action SourceAction(SettingsLibrarySourceId source, Action<SettingsLibrarySourceId> pickFile) => source switch
    {
        SettingsLibrarySourceId.PreviousZotero => () => SubmitLibrary(new SettingsChangeRequestRestoreNightly()),
        SettingsLibrarySourceId.Zotero => () => SubmitLibrary(new SettingsChangeRequestChooseZotero()),
        SettingsLibrarySourceId.ZoteroWeb => () => ZoteroWeb?.Invoke(),
        SettingsLibrarySourceId.File or SettingsLibrarySourceId.NewFile => () => pickFile(source),
    };

    /// <summary>The quiet line for someone who wants to collect and organize papers.</summary>
    private static StackPanel ManagerLine(SettingsManagerLine manager) => new()
    {
        Margin = new Thickness(0, DesignTokens.GapGroup, 0, 0),
        Children =
        {
            new TextBlock
            {
                Text = manager.Line, TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            },
            new HyperlinkButton { Content = manager.Link, NavigateUri = new Uri(manager.Url), Padding = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight) },
        },
    };

    /// <summary>Libraries other reference managers have open (JabRef), under the library row, each one click away. The engine fills them on a discovery read.</summary>
    private StackPanel FoundPanel()
    {
        var heading = Themed.Heading(Text("settings-found-title"));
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

    /// <summary>What choosing this does, such as the file Ibis adds to a folder of PDFs.</summary>
    internal static void Describe(MenuFlyoutItem item, SettingsLibrarySource source)
    {
        ToolTipService.SetToolTip(item, source.Line);
        AutomationProperties.SetHelpText(item, source.Line);
    }

    /// <summary>One menu item per way the engine offers, in its order and words.</summary>
    private void ShowSources(SettingsLibrarySources declared)
    {
        sources = declared;
        if (managerLine is { } manager)
            manager.Content = ManagerLine(declared.Manager);
        foreach (var item in sourceItems)
            libraryChoices.Items.Remove(item);
        sourceItems.Clear();
        foreach (var source in declared.Sources)
        {
            var item = AddChoice(source.Label, SourceAction(source.Id, file => fileAfterMenu = file));
            Describe(item, source);
            sourceItems.Add(item);
        }
    }

    private void ChooseLibrary()
    {
        if (!connected)
            reloadLibrary();
        else if (sources is null && reload?.Visibility != Visibility.Visible)
            chooseFile(window, this, SettingsLibrarySourceId.File);
        else if (chooseLibrary is { } action)
            libraryChoices.ShowAt(action);
    }

    private void SubmitLibrary(SettingsChangeRequest request)
    {
        if (closed || choosing || !editable)
            return;

        choosing = libraryRequestPending = true;
        UpdateLibrary();
        OnSaved?.Invoke();
        submit(this, request);
    }

    internal void FinishLibraryChoice(string? problem)
    {
        choosing = libraryRequestPending = false;
        if (closed)
            return;
        ShowProblem(problem);
        UpdateLibrary();
        OnSaved?.Invoke();
        window.DispatcherQueue.TryEnqueue(() =>
        {
            if (!closed && chooseLibrary is { IsLoaded: true, IsEnabled: true } action)
                action.Focus(FocusState.Programmatic);
        });
    }

    internal void Show(SettingsResult? state, bool canEdit, bool isConnected, bool canSave, bool discovered)
    {
        if (closed)
            return;

        saved = state;
        editable = canEdit && state is not null;
        shortcutEditable = canSave && state is not null;
        if (!shortcutEditable && recordingOpening)
            RecordOpening(false);
        connected = isConnected;
        if (!connected)
        {
            pendingPreferences = 0;
            closeAfterText = false;
            foreach (var line in texts)
                line.Saving = false;
            pendingKey = null;
            openingPending = false;
            clearingHistory = false;
            if (libraryRequestPending)
                choosing = libraryRequestPending = false;
        }
        if (discovered)
        {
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
    }

    private void UpdateLibrary()
    {
        ShowLibraryCards();
        ShowFound();
        if (libraryCard is not { } card)
            return;

        chooseLibrary!.IsEnabled = !choosing && (editable || !connected);

        var source = saved?.Libraries.FirstOrDefault();
        card.Header = source?.Name ?? Text("noLibrarySelected");
        libraryStatus.Text = source?.Status ?? "";
        libraryStatus.Visibility = source is null ? Visibility.Collapsed : Visibility.Visible;
        reload!.Visibility = source?.Fix is { Id: PickerFix.ReloadLibrary } ? Visibility.Visible : Visibility.Collapsed;
        if (source?.Fix is { Id: PickerFix.ReloadLibrary } fix)
        {
            reload.Text = fix.Label;
            AutomationProperties.SetName(reload, fix.Label);
        }
    }

    internal void Complete(SettingsChangeRequest request, string? problem)
    {
        if (request is SettingsChangeRequestFinishWelcome)
        {
            // A failed save leaves Done available for another attempt in this window.
            var finished = WelcomeSaved;
            if (problem is null || closed)
                WelcomeSaved = null;
            finished?.Invoke(problem is null);
            ShowProblem(problem);
        }
        else if (request is SettingsChangeRequestSet or SettingsChangeRequestSetEditorEndpoint or SettingsChangeRequestEnter or SettingsChangeRequestSetAppDelivery)
        {
            pendingPreferences = Math.Max(0, pendingPreferences - 1);
            bool close = false;
            if (request is SettingsChangeRequestEnter entered && texts.Find(line => line.Entry == entered.Entry) is { } line)
            {
                line.Saving = false;
                if (!closed && problem is null)
                    line.Show(saved);
                close = closeAfterText && problem is null && !texts.Exists(other => other.Saving);
                closeAfterText = closeAfterText && problem is null && !close;
            }
            if (!closed)
            {
                UpdatePreferences();
                OnSaved?.Invoke();
            }
            ShowProblem(problem);
            if (!closed && close)
                window.Close();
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
        moreSources.Hide();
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
                row.Control.IsEnabled = editable && condition && !texts.Exists(line => line.Saving && line.Field == row.Control);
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
            // Until Windows answers, a second press waits; a disabled switch would lose the keyboard's place.
            updating = true;
            await WindowsLoginItem.UpdateAsync(toggle.IsOn);
        };
        window.Activated += async (_, args) =>
        {
            if (toggle.IsLoaded && args.WindowActivationState != WindowActivationState.Deactivated)
                await WindowsLoginItem.UpdateAsync();
        };
        return toggle;
    }

    private static bool Flag(SettingsPreferences state, SettingsPreference key) => ValueOf(state, key).GetBoolean();

    private static string Choice(SettingsPreferences state, SettingsPreference key) => ValueOf(state, key).GetString() ?? "";

    /// <summary>One row's saved value. Read by key, so a new preference needs no C#.</summary>
    private static JsonElement ValueOf(SettingsPreferences state, SettingsPreference key) =>
        JsonSerializer.SerializeToElement(state, EngineContractJson.Default.SettingsPreferences)
            .GetProperty(SettingsPreferenceConverter.Wire(key));
}

/// <summary>What Settings needs from the window that owns the opening shortcut.</summary>
internal sealed record OpeningShortcutHost(Func<string?> Label, Action<SettingsRows, string?> Change, Action<bool> Hold);
