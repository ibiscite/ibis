using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Windows.Storage.Pickers;
using System.Runtime.InteropServices;

namespace IbisPicker;

/// <summary>Draws declared Settings rows and keeps their controls in sync with engine replies.</summary>
internal sealed class SettingsRows(Window window, InfoBar status, Action<SettingsRows, SettingsChangeRequest> submit,
    Action reloadLibrary, bool shortcutRegistered, Action? openPicker = null)
{
    internal sealed record RenderedRow(SettingsCard Card, Control? Focus);

    private sealed record PreferenceRow(SettingsCondition? EnabledWhen, Control Control, Action<SettingsPreferences> Show);

    private readonly List<PreferenceRow> preferences = [];
    private readonly MenuFlyout libraryChoices = new();
    private SettingsResult? saved;
    private SettingsCard? libraryCard;
    private Button? libraryAction;
    private MenuFlyoutItem? chooseZotero;
    private MenuFlyoutItem? restoreZotero;
    private MenuFlyoutItem? reload;
    private ZoteroPresence? zotero;
    private bool previousZotero;
    private bool editable;
    private bool connected;
    private bool checkedSources;
    private bool applying;
    private bool choosing;
    private bool libraryRequestPending;
    private bool chooseFileAfterMenu;
    private bool closed;
    private bool chooseWhenReady;
    private int pendingPreferences;

    private static string Text(string id) => SettingsDeclaration.Text(id);

    internal bool LibraryMenuOpen => libraryChoices.IsOpen;

    internal RenderedRow? Add(SettingsRow row, Panel parent)
    {
        string label = Text(row.Label);
        string help = Text(row.Help);
        string helpLine = Text(row.HelpLine);
        var card = new SettingsCard { Header = label, Description = helpLine };
        AutomationProperties.SetHelpText(card, help);
        if (help != helpLine)
            ToolTipService.SetToolTip(card, help);

        Control? focus = null;
        InfoBar? warning = null;
        var key = (row.Binding as SettingsBinding.Preference)?.Key;
        row.Control.Match(
            onToggle: _ =>
            {
                if (key is not { } preference)
                {
                    if (row.Binding is SettingsBinding.Native { Key: SettingsNative.LoginItem })
                        card.Content = focus = LoginItemSwitch(card, label, helpLine);
                    return;
                }
                var toggle = new ToggleSwitch { IsEnabled = false };
                AutomationProperties.SetName(toggle, label);
                toggle.Toggled += (_, _) => ChangePreference(preference, new PreferenceValueBoolean(toggle.IsOn));
                preferences.Add(new PreferenceRow(row.EnabledWhen, toggle, state => toggle.IsOn = Flag(state, preference)));
                card.Content = focus = toggle;
            },
            onChoice: choice =>
            {
                if (key is not { } preference)
                    return;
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
                // Windows shows the registered opening shortcut.
                if (row.Binding is not SettingsBinding.Native { Key: SettingsNative.OpeningShortcut })
                    return;
                card.Content = new TextBlock
                {
                    Text = PickerWindow.OpeningShortcut,
                    Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                };
                if (!shortcutRegistered)
                {
                    warning = new InfoBar
                    {
                        IsOpen = true,
                        IsClosable = false,
                        Severity = InfoBarSeverity.Warning,
                        Message = Text(shortcut.Unavailable ?? "missingShortcut"),
                    };
                }
            },
            onLibrary: _ => card.Content = focus = LibraryButton(card),
            onStatus: _ => { },
            onText: _ => { },
            onAction: action =>
            {
                if (row.Binding is SettingsBinding.Action { Key: SettingsAction.OpenPicker } && openPicker is not null)
                    card.Content = focus = Button(Text(action.Button), openPicker);
            });
        if (card.Content is null)
            return null;

        parent.Children.Add(card);
        if (warning is not null)
            parent.Children.Add(warning);
        return new RenderedRow(card, focus);
    }

    private static Button Button(string label, Action run)
    {
        var button = new Button { Content = label };
        AutomationProperties.SetName(button, label);
        button.Click += (_, _) => run();
        return button;
    }

    private Button LibraryButton(SettingsCard card)
    {
        libraryCard = card;
        card.HeaderIcon = new SymbolIcon(Symbol.Library);
        libraryAction = new Button { IsEnabled = false };
        libraryAction.Click += (_, _) => ChooseLibrary();
        reload = AddChoice("tryAgain", reloadLibrary);
        restoreZotero = AddChoice("usePreviousZotero", () => SubmitLibrary(new SettingsChangeRequestRestoreNightly()));
        chooseZotero = AddChoice("useZotero", () => SubmitLibrary(new SettingsChangeRequestChooseZotero()));
        AddChoice("chooseLibraryFile", () => chooseFileAfterMenu = true);
        libraryChoices.Closed += (_, _) =>
        {
            if (!chooseFileAfterMenu)
                return;
            chooseFileAfterMenu = false;
            window.DispatcherQueue.TryEnqueue(() => _ = ChooseFileAsync());
        };
        return libraryAction;
    }

    private MenuFlyoutItem AddChoice(string word, Action choose)
    {
        var item = new MenuFlyoutItem { Text = Text(word) };
        AutomationProperties.SetName(item, item.Text);
        item.Click += (_, _) => choose();
        libraryChoices.Items.Add(item);
        return item;
    }

    private void ChooseLibrary()
    {
        if (!connected)
            reloadLibrary();
        else if (saved?.Libraries.FirstOrDefault()?.Missing == true ||
            (zotero == ZoteroPresence.Absent && !previousZotero && reload?.Visibility != Visibility.Visible))
            _ = ChooseFileAsync();
        else if (libraryAction is { } action)
            libraryChoices.ShowAt(action);
    }

    private async Task ChooseFileAsync()
    {
        if (closed || choosing || !editable || saved is null)
            return;

        choosing = true;
        UpdateLibrary();
        bool submitted = false;
        try
        {
            var picker = new FileOpenPicker(window.AppWindow.Id)
            {
                SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
                CommitButtonText = Text("openLibrary"),
            };
            foreach (string extension in saved.LibraryExtensions)
                picker.FileTypeFilter.Add($".{extension}");

            var result = await picker.PickSingleFileAsync();
            if (result is not null && editable && !closed)
            {
                submitted = libraryRequestPending = true;
                submit(this, new SettingsChangeRequestChooseFile(result.Path));
            }
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException)
        {
            ShowProblem(Text("requestFailed"));
        }
        finally
        {
            if (!submitted)
                FinishChoosing();
        }
    }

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

    private void FinishChoosing()
    {
        choosing = libraryRequestPending = false;
        if (closed)
            return;
        UpdateLibrary();
        window.DispatcherQueue.TryEnqueue(() =>
        {
            if (!closed && libraryAction is { IsLoaded: true, IsEnabled: true } action)
                action.Focus(FocusState.Programmatic);
        });
    }

    internal void Show(SettingsResult? state, bool canEdit, bool isConnected, bool discovered = false)
    {
        if (closed)
            return;

        saved = state;
        editable = canEdit && state is not null;
        connected = isConnected;
        if (!connected)
        {
            pendingPreferences = 0;
            if (libraryRequestPending)
                choosing = libraryRequestPending = false;
        }
        if (discovered)
        {
            checkedSources = true;
            zotero = state?.ZoteroPresence;
            previousZotero = state?.PreviousNightlyZotero == PreviousNightlyZotero.Available;
        }
        else if (state?.Libraries.Length > 0)
            previousZotero = false;

        UpdatePreferences();
        UpdateLibrary();
        OfferRequestedChoice();
    }

    private void UpdateLibrary()
    {
        if (libraryAction is not { } action || libraryCard is not { } card)
            return;

        var source = saved?.Libraries.FirstOrDefault();
        card.Header = source?.Name ?? Text("noLibrarySelected");
        card.Description = source?.Status ?? Text("chooseHint");
        string label = !connected ? Text("tryAgain") : source?.Fix is { Id: PickerFix.LocateLibrary } locate
            ? locate.Label : Text(source is null ? "choose" : "settingsReplaceLibrary");
        action.Content = label;
        AutomationProperties.SetName(action, label);
        action.IsEnabled = !choosing && (!connected || (editable && saved is { LibraryExtensions.Length: > 0 }));
        chooseZotero!.Visibility = zotero == ZoteroPresence.Absent ? Visibility.Collapsed : Visibility.Visible;
        restoreZotero!.Visibility = previousZotero ? Visibility.Visible : Visibility.Collapsed;
        reload!.Visibility = source?.Fix is { Id: PickerFix.ReloadLibrary } ? Visibility.Visible : Visibility.Collapsed;
        if (source?.Fix is { Id: PickerFix.ReloadLibrary } fix)
        {
            reload.Text = fix.Label;
            AutomationProperties.SetName(reload, fix.Label);
        }
    }

    internal void Complete(SettingsChangeRequest request, string? problem)
    {
        if (request is SettingsChangeRequestSet)
        {
            pendingPreferences = Math.Max(0, pendingPreferences - 1);
            if (!closed)
                UpdatePreferences();
        }
        else
            FinishChoosing();
        ShowProblem(problem);
    }

    internal void ShowProblem(string? problem)
    {
        if (closed || status.Message == (problem ?? ""))
            return;

        status.IsOpen = false;
        status.Message = problem ?? "";
        status.IsOpen = !string.IsNullOrEmpty(problem);
    }

    internal void Close()
    {
        closed = true;
        libraryChoices.Hide();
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
        var toggle = new ToggleSwitch { IsEnabled = false };
        AutomationProperties.SetName(toggle, label);
        bool updating = false;

        async Task RefreshAsync(bool? requested = null)
        {
            if (closed || updating)
                return;

            updating = true;
            try
            {
                var update = requested is { } enabled ? WindowsLoginItem.SetAsync(enabled) : WindowsLoginItem.ReadAsync();
                if (!update.IsCompleted)
                    toggle.IsEnabled = false;
                var state = await update;
                if (closed)
                    return;

                toggle.IsOn = state.IsOn == true;
                card.Description = state.Reason is { } reason ? Text(reason) : helpLine;
                toggle.IsEnabled = state.IsOn.HasValue;
            }
            finally
            {
                updating = false;
            }
        }

        toggle.Loaded += async (_, _) => await RefreshAsync();
        toggle.Toggled += async (_, _) => await RefreshAsync(toggle.IsOn);
        window.Activated += async (_, args) =>
        {
            if (toggle.IsLoaded && args.WindowActivationState != WindowActivationState.Deactivated)
                await RefreshAsync();
        };
        return toggle;
    }

    private static bool Flag(SettingsPreferences state, SettingsPreference key) => key switch
    {
        SettingsPreference.Paste => state.Paste,
        SettingsPreference.GiveBackClipboard => state.GiveBackClipboard,
        SettingsPreference.RowAuthors => state.RowAuthors,
        SettingsPreference.RowYear => state.RowYear,
        SettingsPreference.RowVenue => state.RowVenue,
        _ => false,
    };

    private static string Choice(SettingsPreferences state, SettingsPreference key) => key switch
    {
        SettingsPreference.Appearance => AppearanceConverter.Wire(state.Appearance),
        SettingsPreference.Density => DensityConverter.Wire(state.Density),
        SettingsPreference.TextSize => TextSizeConverter.Wire(state.TextSize),
        _ => "",
    };
}
