using Microsoft.Win32;
using System.Runtime.InteropServices;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

public sealed partial class SettingsWindow : Window
{
    private readonly Func<string, Func<bool>, Task<SettingsHit[]?>> search;
    private readonly Func<Task<bool>> copyDiagnostics;
    private readonly Action<SettingsResult> confirmSaved;
    private readonly Dictionary<SettingsPageId, NavigationViewItem> pages = [];
    private readonly PressCard additions;
    private readonly SemaphoreSlim turns = new(1);
    private readonly CancellationTokenSource closing = new();
    private readonly Dictionary<string, string> drafts = [], unsubmitted = [];
    private readonly TextBox filter = new();
    private PickerEngine? engine;
    private SettingsScreen? screen;
    private SettingsRowId? returnRow;
    private bool drawing, active, closePending;
    private string? filterQuery;
    private long searchRevision;
    private static string Text(string id) => SettingsDeclaration.Text(id);
    private static SettingsRow Declared(SettingsRowId id) => SettingsDeclaration.Pages.SelectMany(p => p.Groups)
        .SelectMany(group => group.Rows).First(row => row.Id == id);
    internal SettingsRows Rows { get; }
    internal event Action? DiscoveryPageChanged;
    internal bool ShowsLibrarySetup => screen?.Open == SettingsPageId.Libraries;

    internal SettingsWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, SettingsLibrarySourceId?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Func<string, Func<bool>, Task<SettingsHit[]?>> search, Action<SettingsRows> openFile,
        Func<Task<bool>> copyDiagnostics, Action<SettingsResult> confirmSaved, Action reviewAiAdditions)
    {
        InitializeComponent();
        this.search = search;
        this.copyDiagnostics = copyDiagnostics;
        this.confirmSaved = confirmSaved;
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, Text("settingsWindow"), tall: true);
        Navigation.ExpandedModeThresholdWidth = LayoutTokens.SettingsWidth;
        SearchBox.PlaceholderText = Text("settingsSearch");
        AutomationProperties.SetName(SearchBox, SearchBox.PlaceholderText);
        additions = new PressCard { Content = Text("reviewAdditions"), Press = reviewAiAdditions, Visibility = Visibility.Collapsed };
        AutomationProperties.SetAutomationId(additions, "ReviewAiAdditions");
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, openFile);
        Rows.ZoteroWeb = () => ShowDetailWhenReady(SettingsPageId.Libraries, new SettingsDetailTargetZoteroWeb());
        Rows.OnSaved = () => { if (!active && Rows.Saved != null) Turn(new SettingsActRefresh()); };
        content.Spacing = DesignTokens.GapTight;
        content.Padding = new Thickness(DesignTokens.GapPage, 0, DesignTokens.GapPage, DesignTokens.GapPage);
        filter.TextChanged += async (_, _) =>
        {
            if (drawing || filter.Text == filterQuery || filter.Parent == null) return;
            string query = filter.Text;
            await Task.Delay(150);
            if (!Rows.IsClosed && filter.Text == query && filter.Parent != null) Turn(new SettingsActFilter(query));
        };
        Activated += (_, args) => { if (args.WindowActivationState != WindowActivationState.Deactivated) FocusLayoutWhenNothingIs(); };
        AppWindow.Closing += (_, args) =>
        {
            if (active || drafts.Count > 0 && Rows.CanContinue)
            {
                args.Cancel = closePending = true;
                if (!active && drafts.FirstOrDefault() is { Key: not null } draft)
                    Turn(new SettingsActEnter(draft.Key, draft.Value));
            }
        };
        Closed += (_, _) => { Rows.Close(); closing.Cancel(); engine?.Dispose(); };
        Turn(new SettingsActShow(SettingsPageId.General));
    }

    internal void ShowAiAdditions(string? label)
    {
        additions.Header = label ?? "";
        AutomationProperties.SetName(additions, label == null ? "" : $"{label} {additions.Content}");
        additions.Visibility = label == null ? Visibility.Collapsed : Visibility.Visible;
    }

    private async void Turn(SettingsAct input, SettingsRowId? reveal = null, string? secret = null)
    {
        await turns.WaitAsync();
        try
        {
            if (Rows.IsClosed) return;
            active = true;
            engine ??= SettingsDeclaration.OpenEngine();
            async Task<SettingsScreen> Ask(SettingsAct act) =>
                (await engine.SettingsReadAsync(new SettingsReadRequestAct(act), closing.Token)).Screen ?? throw new IOException();
            if (drafts.Count > 0 && input is SettingsActShow or SettingsActBack or SettingsActPress)
            {
                // A refused edit stays on its page until corrected or reverted.
                drawing = true;
                Navigation.SelectedItem = pages[screen!.Open];
                closePending = false;
                return;
            }
            var next = await Ask(input);
            if (next.Effect is { } effect)
            {
                bool ok = false;
                try
                {
                    // Keep secrets out of read requests and screen replies.
                    if (secret != null && effect is SettingsDetailActionChange { Request: SettingsChangeRequestEnter field } change)
                        effect = change with { Request = field with { Text = secret } };
                    ok = await Perform(effect);
                }
                catch (Exception error) when (PickerWindow.IsShellError(error)) { Problem(error); }
                if (Rows.IsClosed) return;
                next = await Ask(new SettingsActFinished(next.Number, ok));
                if (ok && input is SettingsActEnter entry)
                {
                    if (drafts.GetValueOrDefault(entry.Id) == entry.Text) drafts.Remove(entry.Id);
                    if (unsubmitted.GetValueOrDefault(entry.Id)?.Trim() == entry.Text) unsubmitted.Remove(entry.Id);
                }
                if (!ok) closePending = false;
            }
            if (Rows.IsClosed) return;
            // Returning from a detail should put the keyboard back at the row that opened it.
            if (input is SettingsActShow) returnRow = null;
            else if (input is SettingsActPress press && screen is { Back: false } page && next.Back)
                returnRow = page.Body.SelectMany(group => group.Rows)
                    .FirstOrDefault(row => row.Parts.OfType<SettingsPartButton>().Any(button => button.Id == press.Id))?.Origin;
            else if (screen is { Back: true } detail && !next.Back && next.Open == detail.Open)
                reveal ??= returnRow;
            Draw(next, reveal, input is not (SettingsActShow or SettingsActBack) && next.Open == screen?.Open && next.Title == screen.Title);
        }
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            Problem(error);
        }
        finally
        {
            drawing = active = false;
            turns.Release();
            if (closePending && !Rows.IsClosed && drafts.Count == 0) Close();
        }
    }

    private void Problem(Exception error)
    {
        closePending = false;
        if (!Rows.IsClosed) Rows.ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed"));
    }

    private SettingsRowId? revealing;

    private void Draw(SettingsScreen next, SettingsRowId? reveal, bool keep)
    {
        drawing = true;
        var before = screen;
        screen = next;
        // A page drawn again before the setting searched for was reached still goes to it.
        reveal = revealing = reveal ?? (keep ? revealing : null);
        var focus = Root.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) as FrameworkElement : null;
        var restore = keep ? focus?.Tag as string : null;
        if (keep && focus is SegmentedItem segment) restore = ItemsControl.ItemsControlFromItemContainer(segment)?.Tag as string;
        double offset = keep ? Layout.VerticalOffset : 0;
        foreach (var tab in next.Pages.Where(tab => !pages.ContainsKey(tab.Id)))
        {
            var item = new NavigationViewItem { Tag = tab.Id, Content = tab.Title,
                Icon = new SymbolIcon(Enum.TryParse<Symbol>(tab.Symbol, out var symbol) ? symbol : Symbol.Setting) };
            AutomationProperties.SetName(item, tab.Title);
            AutomationProperties.SetAutomationId(item, $"SettingsPage{tab.Id}");
            pages.Add(tab.Id, item);
            if (tab.Id == SettingsPageId.About) Navigation.FooterMenuItems.Add(item);
            else Navigation.MenuItems.Add(item);
        }
        Navigation.SelectedItem = pages[next.Open];
        PageTitle.Text = next.Title;
        WindowTitleBar.IsBackButtonVisible = next.Back;
        bool expanded = keep && content.Children.OfType<Expander>().Any(e => e.IsExpanded);
        content.Children.Clear();
        if (next.Search != null)
        {
            if (!keep) filter.Text = "";
            filterQuery = filter.Text;
            filter.PlaceholderText = next.Search;
            AutomationProperties.SetName(filter, next.Search);
            content.Children.Add(filter);
        }
        var updates = new SettingsUpdates();
        Control? target = null;
        foreach (var group in next.Body)
        {
            var panel = content;
            if (group.Collapsed)
            {
                panel = new StackPanel { Spacing = DesignTokens.GapTight };
                var fold = new Expander { Header = group.Title is string name ? Rows.Words(name) : null, Content = panel, HorizontalAlignment = HorizontalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Stretch, IsExpanded = expanded || reveal != null && group.Rows.Any(r => r.Origin == reveal) };
                AutomationProperties.SetName(fold, group.Title);
                content.Children.Add(fold);
            }
            else if (group.Title != null)
            {
                var heading = Rows.Reading(Themed.Heading(group.Title));
                // The page title already provides the first section's top inset.
                if (panel.Children.Count == 0) heading.Margin = new Thickness(0, 0, 0, DesignTokens.GapTight);
                panel.Children.Add(heading);
            }
            foreach (var row in group.Rows)
            {
                Control? control = row.Parts is [SettingsPartNative native] ? Native(panel, row, native.Slot, updates)
                    : Render(panel, row, next.Number, restore);
                if (control != null && (reveal != null && row.Origin == reveal || restore != null && Equals(control.Tag, restore))) target = control;
            }
            if (group.Footer is { } note) panel.Children.Add(Rows.Reading(Themed.Note(note)));
        }
        drawing = false;
        if (before != null && before.Open != next.Open) Rows.LeavePage();
        if (before?.Open != next.Open) DiscoveryPageChanged?.Invoke();
        DispatcherQueue.TryEnqueue(() =>
        {
            if (Rows.IsClosed || next != screen) return;
            if (target == null || reveal == null) Layout.ChangeView(null, offset, null, true);
            if (focus == filter && keep) filter.Focus(FocusState.Keyboard);
            // A control just made takes neither the focus nor a place until it is loaded.
            else if (target is { IsLoaded: false }) target.Loaded += Reach;
            else if (target != null) Reach(target, null);
            else if (next.Back && !keep) (FocusManager.FindFirstFocusableElement(content) as Control)?.Focus(FocusState.Keyboard);
        });

        void Reach(object sender, RoutedEventArgs? args)
        {
            target!.Loaded -= Reach;
            if (Rows.IsClosed || next != screen) return;
            revealing = null;
            // A late save can finish loading the old editor after Tab has
            // already moved into the next search. Keep typing in Search.
            if (keep && reveal == null && SearchHasFocus()) return;
            Show();
            if (!target.Focus(FocusState.Keyboard)) return;
            // A group that is still unfolding moves the setting out of sight, so follow it.
            content.SizeChanged += Follow;
            target.LostFocus += Left;
        }

        // Asked for during the layout itself, the page would stay where it is.
        void Follow(object sender, SizeChangedEventArgs args) => DispatcherQueue.TryEnqueue(Show);

        void Show()
        {
            if (!Rows.IsClosed && next == screen && target!.IsLoaded)
                VisibleRow(target).StartBringIntoView(new() { AnimationDesired = false, VerticalAlignmentRatio = .5 });
        }

        void Left(object sender, RoutedEventArgs args)
        {
            content.SizeChanged -= Follow;
            target!.LostFocus -= Left;
        }
    }

    // Keep the description with the focused editor. A tall card must still let
    // the individual fields scroll into view on a short screen.
    private FrameworkElement VisibleRow(FrameworkElement editor)
    {
        for (DependencyObject? node = editor; node != null && node != content;
             node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            if (node is SettingsCard card && card.ActualHeight <= Layout.ViewportHeight) return card;
        return editor;
    }

    private void RowFocused(object sender, RoutedEventArgs args)
    {
        if (args.OriginalSource is not Control { FocusState: FocusState.Keyboard } editor) return;
        var row = VisibleRow(editor);
        if (row != editor) row.StartBringIntoView(new() { AnimationDesired = false });
    }

    private Control? Native(Panel parent, SettingsLine line, SettingsSlot slot, SettingsUpdates updates)
    {
        switch (slot)
        {
            case SettingsSlot.Brand:
                parent.Children.Add(new Image { Source = new BitmapImage(new Uri("ms-appx:///Assets/AboutIcon.png")),
                    Width = 64, Height = 64, HorizontalAlignment = HorizontalAlignment.Left });
                return null;
            case SettingsSlot.Additions: parent.Children.Add(additions); return additions;
            case SettingsSlot.Palette:
                var palette = CommandPaletteCard();
                parent.Children.Add(palette);
                return palette;
            case SettingsSlot.Sample:
                if (Rows.Saved is not { } saved) return null;
                parent.Children.Add(PickerSample(saved));
                return null;
            default:
                var control = Rows.Add(Declared(line.Origin!.Value), parent, updates);
                if (control != null) control.Tag = line.Origin.ToString();
                return control;
        }
    }

    private Grid PickerSample(SettingsResult saved)
    {
        var look = saved.Preferences;
        var result = new PickerResult(saved.AppearanceSample) { ShowItemType = look.ShowItemType };
        double scale = PickerWindow.PickerScale(look.PickerSize, look.TextSize);
        double reading = scale * new Windows.UI.ViewManagement.UISettings().TextScaleFactor;
        var title = Rows.Words(result.Row.Title, scale: scale);
        title.FontWeight = result.TitleWeight;
        title.TextTrimming = TextTrimming.CharacterEllipsis;
        title.MaxLines = PickerResult.TitleLines(look.Density, reading);
        TextBlock Caption(string text, int lines)
        {
            var caption = Rows.Words(text, secondary: true, scale: scale);
            caption.TextTrimming = TextTrimming.CharacterEllipsis;
            caption.MaxLines = lines;
            return caption;
        }
        var byline = Caption(result.Byline, 1);
        var grid = new Grid
        {
            ColumnDefinitions = { new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) }, new ColumnDefinition { Width = GridLength.Auto } },
            RowDefinitions = { new RowDefinition { Height = GridLength.Auto }, new RowDefinition { Height = GridLength.Auto } },
            Children = { title, byline },
        };
        PickerResult.ArrangeText(grid, byline, look.Density);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { grid } };
        if (result.About(look.Density) is { Length: > 0 } about) words.Children.Add(Caption(about, 2));
        var sample = new Border
        {
            Style = (Style)Application.Current.Resources["SharePreviewStyle"],
            Padding = (Thickness)Application.Current.Resources["PickerRowInset"],
            MinHeight = PickerWindow.RowHeight(look.Density), Child = words,
        };
        // Keep type at reading size and stop growing at the real opening width.
        double largest = LayoutTokens.PickerFrame(PickerSize.Large).Width;
        double width = LayoutTokens.PickerFrame(look.PickerSize).Width;
        double inset = (largest - width) / 2;
        var frame = new Grid { MaxWidth = largest };
        foreach (double weight in new[] { inset, width, inset })
            frame.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(weight, GridUnitType.Star) });
        Grid.SetColumn(sample, 1);
        frame.Children.Add(sample);
        return frame;
    }

    private Control? Render(Panel parent, SettingsLine line, ulong number, string? restore)
    {
        string label = line.Label;
        string description = line.Description;
        // The apps listed below it: a name for the group, not a setting of its own.
        if (line.Origin == SettingsRowId.AiApps && line.Parts.Length == 0)
        {
            parent.Children.Add(Rows.Reading(Themed.Heading(label)));
            parent.Children.Add(Rows.Reading(Themed.Note(description)));
            return null;
        }
        if (line.Timestamp is { } time) description += "\n" + DateTimeOffset.FromUnixTimeSeconds((long)time).ToLocalTime().ToString("g", SettingsDeclaration.Culture);
        var card = new PressCard { Header = Rows.Words(label), IsEnabled = !line.Disabled };
        if (description.Length > 0) card.Description = Rows.Words(description, secondary: true);
        SettingsRows.Describe(card, label, line.Help ?? description, line.Key);
        parent.Children.Add(card);
        if (line.Link && line.Parts is [SettingsPartButton link])
        {
            card.Press = () => Turn(new SettingsActPress(link.Id, number));
            card.Tag = link.Id;
            // A format is chosen here. Only links lead to another page.
            if (line.Selected is bool selected)
            {
                card.IsActionIconVisible = selected;
                if (selected) card.ActionIcon = new SymbolIcon(Symbol.Accept);
            }
            if (line.Trailing.Length > 0)
            {
                var value = Rows.Reading(Themed.Note(line.Trailing));
                value.MaxWidth = 180;
                card.Content = value;
            }
            AutomationProperties.SetItemStatus(card, line.Selected == true ? description : line.Trailing);
            AutomationProperties.SetAutomationId(card, line.Origin == null ? $"SettingsDetail/{line.Id}" : $"SettingsLink{line.Origin}");
            return card;
        }
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        void Add(Control control, string id, string? name = null)
        {
            if (control is Button or ComboBox or TextBox or PasswordBox) control.FontSize *= Rows.ReadingFactor;
            control.Tag = id;
            AutomationProperties.SetName(control, name == null ? label : $"{name} · {label}");
            AutomationProperties.SetHelpText(control, description);
            controls.Children.Add(control);
        }
        foreach (var part in line.Parts)
        {
            switch (part)
            {
                case SettingsPartButton press:
                    var button = SettingsRows.Button(press.Label, () => Turn(new SettingsActPress(press.Id, number)));
                    if (press.Main) button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
                    Add(button, press.Id, press.Label);
                    break;
                case SettingsPartSwitch flag:
                    var toggle = new ToggleSwitch { IsOn = flag.On, IsEnabled = flag.Enabled, OnContent = "", OffContent = "", MinWidth = 0 };
                    toggle.Toggled += (_, _) => { if (!drawing) Turn(new SettingsActSet(flag.Id, toggle.IsOn)); };
                    Add(toggle, flag.Id);
                    break;
                case SettingsPartChoice choice:
                    Microsoft.UI.Xaml.Controls.Primitives.Selector menu = choice.Segmented ? new Segmented() : new ComboBox { MinWidth = 160 };
                    foreach (var item in choice.Options)
                    {
                        ContentControl option = choice.Segmented ? new SegmentedItem() : new ComboBoxItem();
                        option.FontSize *= Rows.ReadingFactor;
                        option.Content = item.Label;
                        option.Tag = item.Id;
                        AutomationProperties.SetName(option, $"{label} · {item.Label}");
                        menu.Items.Add(option);
                        if (item.Id == choice.Selected) menu.SelectedItem = option;
                    }
                    menu.SelectionChanged += (_, _) =>
                    {
                        // Segmented reports its initial selection after Draw has returned.
                        if (!drawing && menu.IsLoaded && menu.SelectedItem is ContentControl { Tag: string id } && id != choice.Selected)
                            Turn(new SettingsActChoose(choice.Id, id));
                    };
                    Add(menu, choice.Id);
                    break;
                case SettingsPartField field:
                    // Constrain long paths and addresses to the card, with Save below the editor.
                    controls.Orientation = Orientation.Vertical;
                    card.ContentAlignment = ContentAlignment.Vertical;
                    card.HorizontalContentAlignment = HorizontalAlignment.Stretch;
                    Button? send = field.Submit == null ? null : new Button { Content = field.Submit, IsEnabled = false };
                    Control input;
                    Action save;
                    if (field.Typed == SettingsTextKind.Secret)
                    {
                        var password = new PasswordBox { PlaceholderText = field.Placeholder };
                        password.Unloaded += (_, _) => password.Password = "";
                        password.PasswordChanged += (_, _) => send!.IsEnabled = !string.IsNullOrWhiteSpace(password.Password);
                        save = () => { var secret = password.Password; password.Password = ""; Turn(new SettingsActEnter(field.Id, ""), secret: secret); };
                        input = password;
                    }
                    else
                    {
                        var edits = send == null ? drafts : unsubmitted;
                        var box = new TextBox { Text = edits.GetValueOrDefault(field.Id, field.Value), PlaceholderText = field.Placeholder,
                            InputScope = new InputScope { Names = { new InputScopeName(field.Typed switch {
                                SettingsTextKind.Email => InputScopeNameValue.EmailSmtpAddress, SettingsTextKind.Address => InputScopeNameValue.Url,
                                _ => InputScopeNameValue.Default }) } } };
                        void Edited()
                        {
                            if (send != null) send.IsEnabled = box.Text.Trim().Length > 0 && box.Text != field.Value;
                            if (box.Text != field.Value) edits[field.Id] = box.Text;
                            else edits.Remove(field.Id);
                        }
                        Edited();
                        box.TextChanged += (_, _) => Edited();
                        // TextChanged comes late: Enter right after the last letter would find nothing to save.
                        save = () => { Edited(); if (send != null || drafts.ContainsKey(field.Id)) Turn(new SettingsActEnter(field.Id, send == null ? box.Text : box.Text.Trim())); };
                        if (send == null) box.LostFocus += (_, _) => { if (!drawing) save(); };
                        input = box;
                    }
                    input.KeyDown += (_, args) => { if (args.Key == VirtualKey.Enter && send?.IsEnabled != false) { args.Handled = true; save(); } };
                    Add(input, field.Id);
                    if (send != null) { send.Click += (_, _) => save(); Add(send, field.Id + "/submit", field.Submit); }
                    break;
            }
        }
        if (controls.Children.Count == 0) { card.IsTabStop = true; card.Tag = line.Origin?.ToString(); return card; }
        card.Content = controls;
        return controls.Children.OfType<Control>().FirstOrDefault(c => Equals(c.Tag, restore)) ?? (Control)controls.Children[0];
    }

    private async Task<bool> Perform(SettingsDetailAction action)
    {
        switch (action)
        {
            case SettingsDetailActionCommand command:
                Rows.Command(((SettingsBinding.Action)Declared(command.Row).Binding).Key);
                break;
            case SettingsDetailActionCopy copy:
                if (!Copying.Put(copy.Text)) throw new IOException();
                break;
            case SettingsDetailActionCopyDiagnostics:
                bool copied = await copyDiagnostics();
                Rows.ShowProblem(Text(copied ? "diagnosticsCopied" : "requestFailed"), copied ? InfoBarSeverity.Success : InfoBarSeverity.Warning);
                break;
            case SettingsDetailActionReveal path:
                System.Diagnostics.Process.Start("explorer.exe", $"/select,\"{path.Path}\"");
                break;
            case SettingsDetailActionOpenLink link:
                if (!await PickerWindow.LaunchAsync(link.Url)) throw new IOException();
                break;
            case SettingsDetailActionInstallUserPath install:
                AddUserPath(install.Directory);
                Rows.ShowProblem(Text("settings-tool-path-installed"), InfoBarSeverity.Success);
                break;
            case SettingsDetailActionPickFile { Picker: var picker }:
                string? file = picker.Kind == SettingsFileKind.Folder ? LibraryFilePicker.PickFolder(this, picker.Button)
                    : LibraryFilePicker.Pick(this, [.. picker.Extensions], null, save: picker.Kind == SettingsFileKind.Save, name: picker.Name, button: picker.Button);
                if (file == null) return false;
                if (picker.Entry is not { } entry)
                    ShowDetailWhenReady(screen!.Open, new SettingsDetailTargetImportPreflight(file));
                else return await Perform(new SettingsDetailActionChange(new SettingsChangeRequestEnter(entry, file), false));
                break;
            case SettingsDetailActionChange { Request: var request }
                when request is SettingsChangeRequestClearHistory or SettingsChangeRequestSet or SettingsChangeRequestSetEditorEndpoint:
                return await Rows.Apply(request);
            case SettingsDetailActionChange change:
                var saved = await engine!.SettingsChangeAsync(change.Request, closing.Token);
                confirmSaved(saved);
                if (saved.ResetUndo is { } undo) Rows.ShowUndo(undo);
                else Rows.ShowProblem(saved.Notice, InfoBarSeverity.Informational);
                if (change.Request is SettingsChangeRequestAskZotero) _ = RefreshAnswer();
                break;
            case SettingsDetailActionAgent agent:
                var reply = await engine!.SettingsAiChangeAsync(agent.Request, closing.Token);
                Rows.ShowProblem(reply.Outcome, InfoBarSeverity.Informational);
                break;
            default: throw new IOException();
        }
        return true;
    }

    private async Task RefreshAnswer()
    {
        await Task.Delay(1000);
        if (!Rows.IsClosed) Turn(new SettingsActRefresh());
    }

    private void UpdatePaneToggle(NavigationView sender, NavigationViewDisplayModeChangedEventArgs args) =>
        WindowTitleBar.IsPaneToggleButtonVisible = args.DisplayMode != NavigationViewDisplayMode.Expanded;
    private void TitleBarPaneToggleRequested(TitleBar sender, object args) => Navigation.IsPaneOpen = !Navigation.IsPaneOpen;
    private void TitleBarBackRequested(TitleBar sender, object args)
    {
        if (screen != null) Turn(new SettingsActBack(screen.Number));
        FocusPage();
    }
    private void RevealSelectedPage(NavigationView sender, object args) => (Navigation.SelectedItem as NavigationViewItem)?.StartBringIntoView();
    private void PageSelected(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (!drawing && args.SelectedItem is NavigationViewItem { Tag: SettingsPageId page } && page != screen?.Open)
            ShowPageWhenReady(page);
    }
    internal void ShowPageWhenReady(SettingsPageId page) => Turn(new SettingsActShow(page));
    internal void ShowDetailWhenReady(SettingsPageId page, SettingsDetailTarget target) => Turn(new SettingsActShow(page, target));

    private sealed record Hit(SettingsHit Target)
    {
        public override string ToString() => Target.Title;
    }

    private async void SearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason == AutoSuggestionBoxTextChangeReason.UserInput) await Suggest(sender, typing: true);
    }

    private bool SearchHasFocus()
    {
        if (SearchBox.XamlRoot is not { } root) return false;
        for (var node = FocusManager.GetFocusedElement(root) as DependencyObject; node != null;
             node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            if (node == SearchBox) return true;
        return false;
    }

    private async Task<SettingsHit?> Suggest(AutoSuggestBox sender, bool typing = false)
    {
        long revision = ++searchRevision;
        string query = sender.Text.Trim();
        // Don't let Down and Return choose a result from the previous query.
        sender.Header = sender.ItemsSource = null;
        if (query.Length == 0) return null;
        bool Current() => !Rows.IsClosed && revision == searchRevision;
        var hits = await search(query, Current);
        if (!Current()) return null;
        sender.Header = SettingsDeclaration.Text("settings-matching", query);
        sender.ItemsSource = hits switch
        {
            null => new[] { Text("requestFailed") },
            [] => new[] { Text("settingsNoResults").Replace("{IBIS_VALUE}", query), Text("settings-clear-query") },
            _ => hits.Select(h => new Hit(h)).ToArray(),
        };
        // Compact navigation can close the popup while the engine answers.
        // Open it only for the current edit, never after Enter or a move elsewhere.
        if (typing && !sender.IsSuggestionListOpen && SearchHasFocus()) sender.IsSuggestionListOpen = true;
        return hits?.FirstOrDefault();
    }

    private async void SearchSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        sender.IsSuggestionListOpen = false;
        if (args.ChosenSuggestion is string action && action == Text("settings-clear-query"))
        {
            ++searchRevision;
            sender.Text = "";
            sender.Header = sender.ItemsSource = null;
            return;
        }
        if (sender.ItemsSource is string[]) return;
        var hit = (args.ChosenSuggestion as Hit)?.Target ?? (sender.ItemsSource as Hit[])?.FirstOrDefault()?.Target
            ?? await Suggest(sender);
        if (hit == null || Rows.IsClosed) return;
        ++searchRevision;
        sender.Header = sender.ItemsSource = null;
        if (Navigation.DisplayMode != NavigationViewDisplayMode.Expanded) Navigation.IsPaneOpen = false;
        Turn(new SettingsActShow(hit.Page, hit.Detail), hit.Row);
    }
    // Refresh on opening the menu so a changed library never inherits another's checkmark.
    private CommunityToolkit.WinUI.Controls.SettingsCard CommandPaletteCard()
    {
        var choose = new Button { Content = Text("choose") };
        AutomationProperties.SetName(choose, Text("commandPalette"));
        choose.Click += async (_, _) =>
        {
            choose.IsEnabled = false;
            try
            {
                using var engine = SettingsDeclaration.OpenEngine();
                if (await engine.SystemActionAsync(new SystemActionSpotlightLibraries(), CancellationToken.None)
                    is not SystemActionResultSpotlightLibraries result || Rows.IsClosed)
                    return;
                var menu = new MenuFlyout();
                foreach (var library in result.Libraries)
                {
                    var item = new ToggleMenuFlyoutItem { Text = library.Name, IsChecked = library.Enabled };
                    item.Click += async (_, _) =>
                    {
                        try
                        {
                            using var client = SettingsDeclaration.OpenEngine();
                            await client.SystemSpotlightChangeAsync(new SpotlightChangeRequest(item.IsChecked, library.Id), CancellationToken.None);
                        }
                        catch (Exception error) when (PickerWindow.IsEngineError(error)) { Failed(error); }
                    };
                    menu.Items.Add(item);
                }
                if (menu.Items.Count == 0)
                    menu.Items.Add(new MenuFlyoutItem { Text = Text("noLibrarySelected"), IsEnabled = false });
                menu.ShowAt(choose);
            }
            catch (Exception error) when (PickerWindow.IsEngineError(error)) { Failed(error); }
            finally { choose.IsEnabled = true; }
        };
        void Failed(Exception error)
        {
            if (!Rows.IsClosed)
                Rows.ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed"),
                    InfoBarSeverity.Error);
        }
        return new() { Header = Text("commandPalette"), Description = Text("commandPaletteHelp"), Content = choose };
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Navigation.Loaded -= SizeOnOpen;
        double scale = Navigation.XamlRoot?.RasterizationScale ?? 1.0;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.ResizeClient(new SizeInt32(Math.Min((int)Math.Ceiling(LayoutTokens.SettingsWidth * scale), work.Width),
            Math.Min((int)Math.Ceiling((LayoutTokens.SettingsHeight + WindowTitleBar.ActualHeight) * scale), work.Height)));
        var size = AppWindow.Size;
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            // The presenter's limits count the title bar and frame.
            var client = AppWindow.ClientSize;
            presenter.PreferredMinimumWidth = (int)Math.Ceiling(LayoutTokens.SettingsMinWidth * scale) + size.Width - client.Width;
            presenter.PreferredMinimumHeight = (int)Math.Ceiling((LayoutTokens.SettingsMinHeight + WindowTitleBar.ActualHeight) * scale) + size.Height - client.Height;
        }
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        FocusLayoutWhenNothingIs();
    }

    private void SettingsKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !SearchBox.IsSuggestionListOpen && !Rows.LibraryMenuOpen && !Rows.DialogOpen && !Rows.Recording)
        {
            args.Handled = true;
            if (Navigation.DisplayMode != NavigationViewDisplayMode.Expanded && Navigation.IsPaneOpen)
                Navigation.IsPaneOpen = false;
            else
                Close();
        }
    }

    /// <summary>Escape closes the window only from inside it, so keep the keyboard there.</summary>
    private void FocusLayoutWhenNothingIs()
    {
        // Set on open by code, so no keyboard ring shows until a key is used.
        if (Navigation.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is null)
            (Navigation.SelectedItem as Control)?.Focus(FocusState.Pointer);
    }

    private void FocusPage() => (Navigation.SelectedItem as Control)?.Focus(FocusState.Programmatic);

    private static void AddUserPath(string directory)
    {
        if (!Path.IsPathFullyQualified(directory) || directory.Contains(';') ||
            !File.Exists(Path.Combine(directory, "ibis.exe")))
            throw new IOException();
        using var key = Registry.CurrentUser.CreateSubKey("Environment") ?? throw new IOException();
        var saved = key.GetValue("Path", null, RegistryValueOptions.DoNotExpandEnvironmentNames);
        if (saved is not null && saved is not string)
            throw new IOException();
        string path = (string?)saved ?? "";
        char[] separators = [Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar];
        if (path.Split(';', StringSplitOptions.RemoveEmptyEntries).Any(entry =>
            Environment.ExpandEnvironmentVariables(entry.Trim().Trim('"')).TrimEnd(separators)
                .Equals(directory.TrimEnd(separators), StringComparison.OrdinalIgnoreCase)))
            return;
        var kind = saved is null ? RegistryValueKind.ExpandString : key.GetValueKind("Path");
        key.SetValue("Path", path.TrimEnd(';') is { Length: > 0 } old ? $"{old};{directory}" : directory, kind);
        SendMessageTimeout(new nint(0xffff), 0x001a, 0, "Environment", 2, 1000, out _);
    }

    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode)]
    private static extern nint SendMessageTimeout(nint window, uint message, nint wParam, string lParam,
        uint flags, uint timeout, out nint result);

}
