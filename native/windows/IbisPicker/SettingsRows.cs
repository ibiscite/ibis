using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using VirtualKey = Windows.System.VirtualKey;

namespace IbisPicker;

// The controls shared with Welcome need the picker's registered shortcut and library discovery.
internal sealed class SettingsRows(Window window, InfoBar status, Action<SettingsRows, SettingsChangeRequest> submit,
    Action<Window, SettingsRows, SettingsLibrarySourceId?> chooseFile, Action reloadLibrary, OpeningShortcutHost opening,
    Action<SettingsRows>? openFile = null)
{
    private readonly MenuFlyout moreSources = new(), libraryChoices = new();
    private (Panel Panel, Onboarding Words)? libraryCards;
    private (SettingsLibrary? Chosen, string Sources, int Limit)? shownLibraries;
    private FoundLibrary[]? welcomeFound;
    private DispatcherQueueTimer? undoTimer;
    private SettingsResult? saved;
    private Button? recording;
    private SettingsRowId? changing;
    private bool closed, editable, connected, choosing, pending;
    private (SettingsChangeRequest Request, TaskCompletionSource<bool> Completion)? applying;
    internal Task<bool> Apply(SettingsChangeRequest request)
    {
        if (!connected || !editable) return Task.FromResult(false);
        var done = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        applying = (request, done);
        submit(this, request);
        return done.Task;
    }

    private event Action? Changed;
    private static string Text(string id) => SettingsDeclaration.Text(id);
    internal bool DialogOpen { get; private set; }
    internal bool LibraryMenuOpen => libraryChoices.IsOpen || moreSources.IsOpen;
    internal bool Recording => recording != null;
    internal bool IsClosed => closed;
    internal string? LiveShortcut => opening.Label();
    // Scale freshly created text once. Windows applies its own accessibility
    // setting during layout. Keep system chrome, glyphs and hit targets native.
    internal double ReadingFactor => PickerWindow.ScaleFor(Saved?.Preferences.TextSize ?? TextSize.Default);

    internal TextBlock Reading(TextBlock text)
    {
        text.FontSize *= ReadingFactor;
        return text;
    }

    internal TextBlock Words(string text, bool secondary = false, double? scale = null)
    {
        var label = secondary ? Themed.SecondaryText("CaptionTextBlockStyle")
            : new TextBlock { Style = (Style)Application.Current.Resources["BodyTextBlockStyle"] };
        label.Text = text;
        label.TextWrapping = TextWrapping.Wrap;
        label.FontSize *= scale ?? ReadingFactor;
        return label;
    }

    internal SettingsResult? Saved => saved;
    internal bool CanContinue => editable && !choosing && !pending;
    internal Action? OnSaved { get; set; }
    internal Action<bool>? WelcomeSaved { get; set; }
    internal Action? ZoteroWeb { get; set; }
    internal Action? Quit { get; set; }
    internal Thickness? CardInset { get; init; }

    private PressCard NewCard(string header, string line) =>
        new() { Header = header, Description = line, Padding = CardInset ?? (Thickness)Application.Current.Resources["WelcomeCardInset"] };

    internal static Button Button(string label, Action run)
    {
        var button = new Button { Content = label };
        AutomationProperties.SetName(button, label);
        button.Click += (_, _) => run();
        return button;
    }

    internal static void Describe(PressCard card, string label, string help, string? key)
    {
        AutomationProperties.SetName(card, label);
        if (key != null)
        {
            help += "\n" + key;
            var copy = new MenuFlyoutItem { Text = Text("settings-copy-key") };
            copy.Click += (_, _) => Copying.Put(key);
            card.ContextFlyout = new MenuFlyout { Items = { copy } };
        }
        AutomationProperties.SetHelpText(card, help);
        ToolTipService.SetToolTip(card, help);
    }

    internal Control? Add(SettingsRow row, Panel parent, SettingsUpdates? updates = null)
    {
        string label = Text(row.Label), help = Text(row.HelpLine);
        var card = new PressCard { Header = Words(label), Description = Words(help, secondary: true) };
        if (CardInset is { } inset) card.Padding = inset;
        Describe(card, label, Text(row.Help), row.SettingsKey);
        parent.Children.Add(card);
        switch (row.Control)
        {
            case SettingsControl.Integration integration:
                return integration.App switch
                {
                    WritingApp.Obsidian => ObsidianVaults.Card(card, window, label, help, RunDialog),
                    WritingApp.Word => IntegrationCards.Card(card, window, label, help, new IntegrationActionWordStatus()),
                    WritingApp.LibreOffice => IntegrationCards.Card(card, window, label, help, new IntegrationActionLibreOfficeStatus()),
                    WritingApp.GoogleDocs => IntegrationCards.Card(card, window, label, help, new IntegrationActionGoogleDocsStatus()),
                };
            case SettingsControl.Shortcut: return Shortcut(row, card, label, help);
            case SettingsControl.Library library: return Library(parent, card, Text(library.Choose));
            case SettingsControl.Status state: return updates?.Status(card, label, help, state.States);
            case SettingsControl.Choice choice: return updates?.Channel(card, label, choice);
            case SettingsControl.Toggle when row.Binding is SettingsBinding.Native { Key: SettingsNative.LoginItem }:
                var login = LoginItemSwitch(card, label, help);
                card.Content = login;
                return login;
            case SettingsControl.Toggle: return updates?.Checks(card, label);
            default: throw new InvalidOperationException();
        }
    }

    private Button Shortcut(SettingsRow row, SettingsCard card, string label, string help)
    {
        bool global = row.Binding is SettingsBinding.Native;
        var record = new Button { MinWidth = 120 };
        record.FontSize *= ReadingFactor;
        record.Tag = $"shortcut-{row.Id}";  // The page is drawn again after a change and finds it by this.
        var reset = Button(Text("shortcuts-use-default"), () => Change(null));
        AutomationProperties.SetName(record, label);
        AutomationProperties.SetName(reset, $"{reset.Content} · {label}");
        card.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { reset, record } };
        void Show()
        {
            var key = saved?.Keys.FirstOrDefault(k => k.Row == row.Id);
            string? binding = global ? LiveShortcut : key?.Keys.FirstOrDefault() is { } k ? PickerKeys.Shown(k) : null;
            record.Content = recording == record ? Text("recordShortcut") : binding ?? Text("shortcutNotAssigned");
            card.Description = Words(global && binding == null ? Text("missingShortcut") : help, secondary: true);
            AutomationProperties.SetItemStatus(record, (string)record.Content);
            reset.Visibility = (global ? saved?.Shortcut != null : key?.Custom == true) ? Visibility.Visible : Visibility.Collapsed;
            reset.IsEnabled = record.IsEnabled = CanContinue;
            // Both are off while the change is saved, which gives the keyboard's place away.
            if (changing == row.Id && CanContinue && record.IsLoaded)
            {
                changing = null;
                record.Focus(FocusState.Programmatic);
            }
        }
        void Listen(bool active)
        {
            recording = active ? record : null;
            opening.Hold(active);
            Show();
        }
        void Change(string? binding)
        {
            pending = true;
            changing = row.Id;
            if (global) opening.Change(this, binding);
            else submit(this, new SettingsChangeRequestSetKey(row.Id, binding));
        }
        record.Click += (_, _) => Listen(recording != record);
        record.LostFocus += (_, _) => { if (recording == record) Listen(false); };
        record.PreviewKeyDown += (_, args) =>
        {
            if (recording != record) return;
            if (args.Key == VirtualKey.Tab) { Listen(false); return; }
            args.Handled = true;
            if (PickerKeys.IsModifier(args.Key) || args.KeyStatus.WasKeyDown) return;
            string? pressed = PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode);
            Listen(false);
            if (pressed != "Escape") Change(pressed ?? args.Key.ToString());
        };
        record.Loaded += (_, _) => { Changed += Show; Show(); };
        record.Unloaded += (_, _) => { Changed -= Show; if (recording == record) Listen(false); };
        return record;
    }

    private Button Library(Panel parent, SettingsCard card, string label)
    {
        var found = new StackPanel { Spacing = DesignTokens.GapTight };
        parent.Children.Add(found);
        var choose = new Button { Content = label };
        AutomationProperties.SetName(choose, label);
        card.Content = choose;
        choose.Click += (_, _) =>
        {
            if (!connected) { reloadLibrary(); return; }
            if (saved?.LibrarySources == null) { chooseFile(window, this, SettingsLibrarySourceId.File); return; }
            libraryChoices.Items.Clear();
            void Offer(string name, Action run, SettingsLibrarySource? source = null)
            {
                var item = new MenuFlyoutItem { Text = name };
                item.Click += (_, _) => window.DispatcherQueue.TryEnqueue(() => { if (!closed) run(); });
                if (source != null) Describe(item, source);
                libraryChoices.Items.Add(item);
            }
            if (saved.Libraries.FirstOrDefault()?.Fix is { Id: PickerFix.ReloadLibrary } fix) Offer(fix.Label, reloadLibrary);
            foreach (var source in saved.LibrarySources.Sources)
            {
                Offer(source.Label, SourceAction(source.Id, file => chooseFile(window, this, file)), source);
                if (source.Id == SettingsLibrarySourceId.File) Offer(Text("intake-folder"), ChooseFolder);
            }
            libraryChoices.ShowAt(choose);
        };
        void Show()
        {
            var current = saved?.Libraries.FirstOrDefault();
            var name = current?.Name ?? Text("noLibrarySelected");
            card.Header = Words(name);
            AutomationProperties.SetName(choose, $"{label} · {name}");
            card.Description = current?.Status is { Length: > 0 } detail ? Words(detail, secondary: true) : "";
            choose.IsEnabled = !connected || CanContinue;
            found.Children.Clear();
            foreach (var file in saved?.FoundLibraries ?? [])
            {
                if (string.Equals(current?.File, file.File, StringComparison.OrdinalIgnoreCase)) continue;
                if (found.Children.Count == 0) found.Children.Add(Themed.Heading(Text("settings-found-title")));
                var use = Button(Text("settings-use-found"), () => SubmitLibrary(new SettingsChangeRequestChooseFile(file.File)));
                use.IsEnabled = CanContinue;
                AutomationProperties.SetName(use, $"{use.Content} {file.Name}");
                var item = new SettingsCard { Header = file.Name, Description = file.FoundIn, Content = use };
                ToolTipService.SetToolTip(item, file.File);
                found.Children.Add(item);
            }
            if (saved?.LibrarySources?.Manager is { } manager) found.Children.Add(ManagerLine(manager));
        }
        choose.Loaded += (_, _) => { Changed += Show; Show(); };
        choose.Unloaded += (_, _) => Changed -= Show;
        return choose;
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
            {
                Offer(source);
                if (source.Id == SettingsLibrarySourceId.File)
                    AddCard(Text("intake-folder"), Text("choice-folder-line"), Symbol.Folder, ChooseFolder);
            }
            foreach (var file in found.Skip(limit).Where(file => !Matches(file)))
                AddMore(file.Name, file.File, () => Use(file));
            foreach (var source in offered.Where(s => !s.First && words.SecondarySources.Contains(s.Id)))
            {
                AddMore(source.Label, source.Line, ActionFor(source));
                if (source.Id == SettingsLibrarySourceId.File)
                    AddMore(Text("intake-folder"), Text("choice-folder-line"), ChooseFolder);
            }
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

    /// <summary>A folder of PDFs, in which Ibis writes the .bib that lists them.</summary>
    private void ChooseFolder() => chooseFile(window, this, null);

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
                Style = (Style)Application.Current.Resources["SecondaryCaptionTextBlockStyle"],
            },
            new HyperlinkButton { Content = manager.Link, NavigateUri = new Uri(manager.Url), Padding = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight) },
        },
    };

    internal static void Describe(MenuFlyoutItem item, SettingsLibrarySource source)
    {
        ToolTipService.SetToolTip(item, source.Line);
        AutomationProperties.SetHelpText(item, source.Line);
    }

    internal void Command(SettingsButtonCommand key)
    {
        switch (key)
        {
            case SettingsButtonCommand.OpenSettingsFile: openFile!(this); break;
            case SettingsButtonCommand.ResetSettings: RunDialog(ConfirmReset); break;
            case SettingsButtonCommand.RepairIbis: RunDialog(() => Maintain(MaintenanceAction.Repair)); break;
            case SettingsButtonCommand.RemoveIbis: RunDialog(() => Maintain(MaintenanceAction.Uninstall)); break;
            case SettingsButtonCommand.ReloadLibrary: reloadLibrary(); break;
        }
    }

    private void SubmitLibrary(SettingsChangeRequest request)
    {
        if (closed || !CanContinue) return;
        choosing = true;
        Changed?.Invoke();
        OnSaved?.Invoke();
        submit(this, request);
    }

    internal void Show(SettingsResult? state, bool canEdit, bool isConnected, bool canSave, bool discovered)
    {
        if (closed) return;
        saved = state;
        editable = canEdit;
        connected = isConnected;
        if (!connected)
        {
            pending = choosing = false;
            applying?.Completion.TrySetResult(false);
            applying = null;
        }
        Changed?.Invoke();
        ShowLibraryCards();
        OnSaved?.Invoke();
    }

    internal void FinishLibraryChoice(string? problem)
    {
        pending = choosing = false;
        if (closed) return;
        if (problem != null || status.ActionButton == null) ShowProblem(problem);
        Changed?.Invoke();
        ShowLibraryCards();
        OnSaved?.Invoke();
    }

    internal void CompleteOpening(string? problem) => FinishLibraryChoice(problem);

    internal void Complete(SettingsChangeRequest request, string? problem)
    {
        if (applying is { } change && ReferenceEquals(change.Request, request))
        {
            change.Completion.TrySetResult(problem == null);
            applying = null;
        }
        if (request is SettingsChangeRequestFinishWelcome)
        {
            // A refused save leaves Done available. Nothing about the library changed.
            pending = false;
            WelcomeSaved?.Invoke(problem == null);
            if (!closed) ShowProblem(problem);
            return;
        }
        FinishLibraryChoice(request is SettingsChangeRequestSetKey ? problem ?? saved?.KeyRefusal : problem);
    }

    internal void Close()
    {
        closed = true;
        applying?.Completion.TrySetResult(false);
        if (Recording) opening.Hold(false);
        undoTimer?.Stop();
        libraryChoices.Hide();
        moreSources.Hide();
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

    /// <summary>A warning belongs to the page where it came up. An offered Undo stays.</summary>
    internal void LeavePage()
    {
        if (status.ActionButton is null && status.Severity == InfoBarSeverity.Warning)
            ShowProblem(null);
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
            card.Description = Words(state.Reason is { } reason ? Text(reason) : helpLine, secondary: true);
            toggle.IsEnabled = state.CanToggle;
            updating = false;
        }

        WindowsLoginItem.Changed += ShowLogin;
        toggle.Unloaded += (_, _) => WindowsLoginItem.Changed -= ShowLogin;
        toggle.Loaded += async (_, _) => await WindowsLoginItem.UpdateAsync();
        toggle.Toggled += async (_, _) =>
        {
            if (closed || updating)
                return;
            // Until Windows answers, a second press waits; a disabled switch would lose the keyboard's place.
            updating = true;
            await WindowsLoginItem.UpdateAsync(toggle.IsOn);
        };
        async void Activated(object sender, WindowActivatedEventArgs args)
        {
            if (toggle.IsLoaded && args.WindowActivationState != WindowActivationState.Deactivated)
                await WindowsLoginItem.UpdateAsync();
        }
        window.Activated += Activated;
        toggle.Unloaded += (_, _) => window.Activated -= Activated;
        return toggle;
    }

}

internal sealed record OpeningShortcutHost(Func<string?> Label, Action<SettingsRows, string?> Change, Action<bool> Hold);
