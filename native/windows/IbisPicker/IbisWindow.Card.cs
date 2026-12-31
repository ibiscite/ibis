using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System.Collections.ObjectModel;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private string? PickLocalFile(string[] extensions, string prompt)
    {
        try
        {
            return LibraryFilePicker.Pick(this, extensions, null, button: prompt.TrimEnd('…'));
        }
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return null;
        }
    }

    /// <summary>Draws only the rows near the ones on screen: a whole library can be on one card.</summary>
    private sealed partial class CardRows(Action<StackPanel, CardRow> draw) : IElementFactory
    {
        private readonly Stack<StackPanel> spare = new();

        public UIElement GetElement(ElementFactoryGetArgs args)
        {
            var panel = spare.TryPop(out var used) ? used : new StackPanel { Spacing = DesignTokens.GapRelated };
            draw(panel, (CardRow)args.Data);
            return panel;
        }

        public void RecycleElement(ElementFactoryRecycleArgs args)
        {
            var panel = (StackPanel)args.Element;
            panel.Children.Clear();
            spare.Push(panel);
        }
    }

    private static bool SameRow(CardRow a, CardRow b)
    {
        // Arrays from separate replies are never equal by themselves.
        static bool Same(string[]? x, string[]? y) => x is null || y is null ? x == y : x.SequenceEqual(y);
        return Same(a.Details, b.Details) && Same(a.More?.Lines, b.More?.Lines) && a.More?.Label == b.More?.Label
            && (a with { Details = b.Details, More = b.More }) == b;
    }

    private static CheckBox CardCheck(CardRow row, CardTick tick, Action<CardAct> answer)
    {
        string text = row.Title ?? "";
        if (row.Line is { } line)
            text += $"\n− {line.Before}\n+ {line.After}\n{string.Join("\n", row.Details ?? [])}";
        var title = ReviewText(text);
        title.IsTextSelectionEnabled = false;
        var check = new CheckBox { Content = title, IsEnabled = tick.Enabled, IsChecked = tick.On };
        AutomationProperties.SetName(check, text);
        check.Click += (_, _) =>
        {
            check.IsChecked = tick.On;
            answer(new CardActSet(!tick.On, row.Id));
        };
        return check;
    }

    private StackPanel InlineCard(HomeCard card)
    {
        var panel = new StackPanel { Spacing = DesignTokens.GapRelated };
        void Answer(CardAct act)
        {
            var inputBase = card.Base;
            _ = WhenFreeAsync(() => RunAsync(async client =>
            {
                // An earlier edit can redraw the same card or replace its rows entirely.
                if (inputBase != card.Base) return;
                var revision = card.Revision;
                var answer = await JobAsync(client, new HomeWorkCard(act, inputBase, []));
                if (answer is HomeResultCard next && shownReport?.Card?.Revision == revision)
                {
                    card = next.Card;
                    shownReport = shownReport with { Card = card };
                }
                else if (answer is HomeResultPage page && libraryPane == LibraryPaneKind.Card && ReferenceEquals(LibraryCard.Content, panel))
                    card = page.Card;
                else return;
                Draw();
            }));
        }
        void Draw()
        {
            panel.Children.Clear();
            var heading = ReviewText(card.Heading);
            AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
            panel.Children.Add(heading);
            if (card.Message is { } message) panel.Children.Add(ReviewText(message));
            foreach (var row in card.Rows)
            {
                if (row.Choice is { } choice)
                {
                    var menu = new ComboBox { ItemsSource = choice.Options, SelectedIndex = (int)choice.Selected };
                    AutomationProperties.SetName(menu, card.Heading);
                    menu.SelectionChanged += (_, _) =>
                    {
                        if (menu.SelectedIndex >= 0 && (ulong)menu.SelectedIndex != choice.Selected)
                            Answer(new CardActChoose((ulong)menu.SelectedIndex, row.Id));
                    };
                    if (card.Focus == row.Id) menu.Loaded += (_, _) => menu.Focus(FocusState.Keyboard);
                    panel.Children.Add(menu);
                }
                if (row.Heading is { } title) panel.Children.Add(ReviewText(title));
                if (row.Action is { Target: HomeTargetOpenLink link } action)
                {
                    var open = new HyperlinkButton
                    {
                        Content = new TextBlock { Text = action.Label, TextWrapping = TextWrapping.Wrap },
                        HorizontalContentAlignment = HorizontalAlignment.Left,
                    };
                    AutomationProperties.SetName(open, action.Label);
                    open.Click += async (_, _) => await OpenLinkAsync(link.Url);
                    panel.Children.Add(open);
                }
                if (row.Tick is not { } tick)
                {
                    if (row.Title is { } text) panel.Children.Add(ReviewText(text));
                    foreach (var detail in row.Details ?? []) panel.Children.Add(ReviewText(detail));
                    continue;
                }
                var check = CardCheck(row, tick, Answer);
                if (card.Focus == row.Id) check.Loaded += (_, _) => check.Focus(FocusState.Keyboard);
                panel.Children.Add(check);
            }
            foreach (var button in card.Buttons)
            {
                if (button.Ask is not CardAskSave ask) continue;
                var save = new Button { Content = button.Label, IsEnabled = button.Enabled,
                    Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
                AutomationProperties.SetHelpText(save, ask.Help);
                ToolTipService.SetToolTip(save, ask.Help);
                var revision = card.Revision;
                save.Click += async (_, _) => await SaveAsync(ask.File, button.Label, (path, _) =>
                    new HomeWorkCard(new CardActPress(button.Role, path), revision, []));
                panel.Children.Add(save);
            }
        }
        void OnActivated(object sender, WindowActivatedEventArgs args)
        {
            if (!busy && args.WindowActivationState != WindowActivationState.Deactivated
                && libraryPane == LibraryPaneKind.Card && ReferenceEquals(LibraryCard.Content, panel))
                Answer(new CardActRefresh());
        }
        panel.Loaded += (_, _) => Activated += OnActivated;
        panel.Unloaded += (_, _) => Activated -= OnActivated;
        Draw();
        return panel;
    }

    /// <summary>Takes what a Library job answered. False when it failed.</summary>
    private async Task<bool> AnsweredAsync(PickerEngine client, HomeResult? answer)
    {
        if (answer is HomeResultCard { Card: var card }) await CardAsync(client, card);
        else if (answer is HomeResultLibraryChanged changed) await LibraryChangedAsync(client, changed);
        return answer is not null;
    }

    // Any card of the engine. One dialog and one scroll position stay while it answers.
    private async Task CardAsync(PickerEngine client, HomeCard card, string? shareStyle = null)
    {
        if (!sharing) Navigation.SelectedItem = LibraryItem;
        var source = libraryGeneration;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var dialog = ReferenceDialog(card.Heading, content);
        // The default title cuts off the destination when a merge names two long paths.
        var dialogHeading = new TextBlock { TextWrapping = TextWrapping.Wrap };
        dialog.Title = dialogHeading;
        var message = ReviewText("");
        AutomationProperties.SetLiveSetting(message, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        content.Children.Add(message);
        var next = new TaskCompletionSource<CardAct?>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var lifetime = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        dialog.Closed += (_, _) => lifetime.Cancel();
        var choose = new Button { Content = SettingsDeclaration.Text("home-share-choose-references") };
        if (sharing && ChooseReferences is not null)
        {
            AutomationProperties.SetAutomationId(choose, "ShareChooseReferences");
            choose.Click += (_, _) => next.TrySetResult(null);
            content.Children.Add(choose);
        }
        FileHandoff? handoff = null;
        bool waiting = false;
        bool preparing = false, dismiss = false;
        void Edit(CardAct act)
        {
            if (waiting && !preparing) return;
            if (next.TrySetResult(act) && preparing) cancelJob?.Cancel();
        }
        var typed = new Dictionary<string, string>();
        var focus = card.Focus;
        string? detailFocus = null;
        void StartIn(CardRow row, Control control)
        {
            if (row.Id != focus) return;
            focus = null;
            control.Loaded += (_, _) => control.Focus(FocusState.Keyboard);
        }
        void DrawRow(StackPanel panel, CardRow row)
        {
            if (row.Heading is { } heading)
            {
                var text = ReviewText(heading);
                text.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
                panel.Children.Add(text);
            }
            if (row.Tick is { } tick)
            {
                var check = CardCheck(row, tick, Edit);
                if (tick.Enabled && row.Input is null) StartIn(row, check);
                if (row.More is { } more)
                {
                    // Import and merge rows keep the disclosure separate from the decision to include a record.
                    bool open = more.Lines is not null;
                    var toggle = new ToggleButton { Content = more.Label, IsChecked = open, Tag = row.Id };
                    AutomationProperties.SetName(toggle, $"{more.Label} {row.Title}");
                    toggle.Click += (_, _) =>
                    {
                        toggle.IsChecked = open;
                        Edit(new CardActOpen(!open, row.Id));
                    };
                    if (row.Id == detailFocus)
                    {
                        detailFocus = null;
                        toggle.Loaded += (_, _) => toggle.Focus(FocusState.Keyboard);
                    }
                    var line = new Grid { ColumnSpacing = DesignTokens.GapRelated };
                    line.ColumnDefinitions.Add(new ColumnDefinition());
                    line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                    line.Children.Add(check);
                    Grid.SetColumn(toggle, 1);
                    line.Children.Add(toggle);
                    panel.Children.Add(line);
                }
                else panel.Children.Add(check);
            }
            else if (row.Choice is { } choice)
            {
                var menu = new ComboBox { Header = row.Title, ItemsSource = choice.Options,
                    SelectedIndex = (int)choice.Selected, IsTextSearchEnabled = true, HorizontalAlignment = HorizontalAlignment.Stretch };
                AutomationProperties.SetAutomationId(menu, row.Id);
                AutomationProperties.SetName(menu, row.Title ?? card.Heading);
                menu.SelectionChanged += (_, _) =>
                {
                    if (menu.SelectedIndex >= 0 && card.Rows.Any(item => ReferenceEquals(item, row)))
                        Edit(new CardActChoose((ulong)menu.SelectedIndex, row.Id));
                };
                StartIn(row, menu);
                panel.Children.Add(menu);
            }
            else if (row.Title is { } title) panel.Children.Add(ReviewText(title));
            if (row.Line is null && row.Details is { Length: > 0 } details)
            {
                var text = ReviewText(string.Join("\n\n", details));
                if (row.Preview?.Styled is { Length: > 0 } styled)
                {
                    text.Text = "";
                    for (int line = 0; line < details.Length; line++)
                    {
                        if (line > 0) text.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = "\n\n" });
                        var runs = styled.FirstOrDefault(runs => string.Concat(runs.Select(run => run.Text)) == details[line]);
                        PickerWindow.AppendDisplayRuns(text.Inlines, runs ?? [new DisplayRun(details[line])], singleLine: false);
                    }
                }
                if (row.Preview is { Monospaced: true }) text.FontFamily = new FontFamily(PickerWindow.Monospace);
                text.IsTextSelectionEnabled = row.Preview?.Selectable ?? true;
                AutomationProperties.SetAutomationId(text, row.Id);
                AutomationProperties.SetLiveSetting(text, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
                panel.Children.Add(text);
            }
            if (row.Preview is { Folder: var folder, Filename: { } filename, Save: { } save } preview)
                AddFileActions(panel, folder, preview.Cloud, chosen =>
                {
                    // The card's own Save button prepares the file. Only what follows differs.
                    if (!waiting && next.TrySetResult(new CardActPress(save))) handoff = new(filename, chosen);
                });
            if (row.Input is { } input)
            {
                var inputBase = card.Base;
                var box = new TextBox { Header = input.Label, Text = typed.GetValueOrDefault(row.Id, input.Value) };
                OpenForms.Watch(box, this);
                box.TextChanged += (_, _) =>
                {
                    if (card.Base != inputBase) return;
                    typed[row.Id] = box.Text;
                    if (preparing && row.Tick is { } current) Edit(new CardActSet(current.On, row.Id));
                };
                StartIn(row, box);
                panel.Children.Add(box);
            }
            foreach (string line in row.More?.Lines ?? []) panel.Children.Add(ReviewText(line));
            if (row.Action is { } action)
                AddLibraryButton(panel, action.Label, () => source == libraryGeneration ? ActAsync(client, action) : Task.CompletedTask);
        }
        var rows = new ObservableCollection<CardRow>(card.Rows);
        var list = new ItemsRepeater
        {
            Layout = new StackLayout { Spacing = DesignTokens.GapRelated },
            ItemsSource = rows,
            ItemTemplate = new CardRows(DrawRow),
            // By default the whole list is one Tab stop, and a row with several controls keeps the others from the keyboard.
            TabFocusNavigation = Microsoft.UI.Xaml.Input.KeyboardNavigationMode.Local,
        };
        content.Children.Add(list);
        var extra = new Button();
        extra.Click += (_, _) => next.TrySetResult(new CardActPress(CardRole.Extra));
        content.Children.Add(extra);
        CardButton? Button(CardRole role) => card.Buttons.FirstOrDefault(button => button.Role == role);
        CardButton? Second() => Button(CardRole.Back) ?? Button(CardRole.More);
        dialog.PrimaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            next.TrySetResult(new CardActPress(CardRole.Main));
        };
        dialog.SecondaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            if (Second() is not { } button) return;
            if (button.Ask is not CardAskOpen { Extensions: var extensions }) next.TrySetResult(new CardActPress(button.Role));
            else if (PickLocalFile(extensions, button.Label) is { } file) next.TrySetResult(new CardActPress(button.Role, file));
        };
        dialog.Closing += (_, args) =>
        {
            args.Cancel = waiting && source == libraryGeneration && !closing.IsCancellationRequested;
            if (args.Cancel && preparing)
            {
                dismiss = true;
                cancelJob?.Cancel();
            }
            else if (args.Cancel) cancelJob?.Cancel();
        };
        void Draw(string? error)
        {
            choose.IsEnabled = true;
            dialogHeading.Text = card.Heading;
            AutomationProperties.SetName(dialog, card.Heading);
            var other = Button(CardRole.Extra);
            extra.Content = other?.Label;
            extra.IsEnabled = other?.Enabled == true;
            extra.Visibility = other == null ? Visibility.Collapsed : Visibility.Visible;
            dialog.CloseButtonText = Button(CardRole.Cancel)?.Label ?? "";
            var main = Button(CardRole.Main);
            dialog.PrimaryButtonText = main?.Label ?? "";
            dialog.IsPrimaryButtonEnabled = main?.Enabled == true;
            dialog.DefaultButton = main is null || main.Explicit == true ? ContentDialogButton.None : ContentDialogButton.Primary;
            dialog.SecondaryButtonText = Second()?.Label ?? "";
            dialog.IsSecondaryButtonEnabled = Second()?.Enabled == true;
            message.Text = error ?? card.Message ?? "";
            message.Visibility = message.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
        void DrawRows()
        {
            // The list stays: drawn as a whole again, it would leave the keyboard on Cancel.
            while (rows.Count > card.Rows.Length) rows.RemoveAt(rows.Count - 1);
            for (int i = 0; i < rows.Count; i++)
                // The row that gets the keyboard is drawn again to take it.
                if (!SameRow(rows[i], card.Rows[i]) || rows[i].Id == focus) rows[i] = card.Rows[i];
            while (rows.Count < card.Rows.Length) rows.Add(card.Rows[rows.Count]);
        }
        void ShowFocus()
        {
            int place = Array.FindIndex(card.Rows, row => row.Id == card.Focus);
            if (place < 0) return;
            var element = list.GetOrCreateElement(place);
            element.UpdateLayout();
            element.StartBringIntoView();
        }
        Draw(null);
        dialog.Opened += (_, _) => ShowFocus();
        if (sharing) libraryShareDialog = dialog;
        libraryDialog = dialog;
        async Task ShowAsync() => await dialog.ShowAsync();
        var shown = ShowAsync();
        HomeResult? done = null;
        try
        {
            while (await Task.WhenAny(shown, next.Task) != shown)
            {
                waiting = true;
                var pressed = FocusManager.GetFocusedElement(dialog.XamlRoot) as Button;
                choose.IsEnabled = extra.IsEnabled = dialog.IsPrimaryButtonEnabled = dialog.IsSecondaryButtonEnabled = false;
                var act = await next.Task;
                var following = handoff;
                handoff = null;
                if (source != libraryGeneration) break;
                next = new(TaskCreationOptions.RunContinuationsAsynchronously);
                // A new scope needs a new preview and fresh confirmation, in this same dialog.
                var sent = typed.Select(text => new CardTyped(text.Key, text.Value)).ToArray();
                HomeWork work;
                if (act is null)
                {
                    waiting = false;
                    list.IsHitTestVisible = false;
                    var items = await ChooseReferences!(lifetime.Token);
                    list.IsHitTestVisible = true;
                    if (shown.IsCompleted || source != libraryGeneration) break;
                    if (items is not { Length: > 0 } || next.Task.IsCompleted)
                    {
                        Draw(null);
                        continue;
                    }
                    waiting = true;
                    work = new HomeWorkShareCard(new HomePackSourceDraft(items), shareStyle);
                }
                else work = new HomeWorkCard(act, act is CardActPress ? card.Revision : card.Base, sent);
                var lost = act is CardActPress press ? Button(press.Button)?.Lost : null;
                HomeResult? answer;
                try
                {
                    preparing = act is CardActChoose or CardActSet;
                    answer = await JobAsync(client, work, preparing: job =>
                    {
                        preparing = true;
                        message.Text = job.Status;
                        message.Visibility = Visibility.Visible;
                    });
                }
                catch (Exception error) when (lost is not null && error is not PickerRequestException { ClosesConnection: false }
                    && PickerWindow.IsEngineError(error))
                {
                    engine?.Dispose();
                    engine = null;
                    if (source == libraryGeneration) ShowProblem(lost);
                    return;
                }
                if (source != libraryGeneration) break;
                preparing = waiting = false;
                if (dismiss) break;
                if (next.Task.IsCompleted)
                {
                    Problem.IsOpen = false;
                    continue;
                }
                if (answer is HomeResultDelivery delivery && act is CardActPress deliver)
                {
                    waiting = true;
                    try
                    {
                        if (await (following is null
                            ? DeliverAsync(client, delivery, Button(deliver.Button)!.Label, source)
                            : HandOffAsync(client, delivery, following, source))) break;
                        Draw(null);
                    }
                    catch (Exception error) when (PickerWindow.IsShellError(error))
                    {
                        Draw(error is PickerRequestException refusal ? refusal.Error.Text : error.Message);
                    }
                    finally { waiting = false; }
                    continue;
                }
                if (answer is HomeResultReport { Report: var report } && lost is not null)
                {
                    dialog.PrimaryButtonText = dialog.SecondaryButtonText = "";
                    choose.Visibility = Visibility.Collapsed;
                    extra.Visibility = Visibility.Collapsed;
                    message.Text = report.Message;
                    message.Visibility = Visibility.Visible;
                    list.Visibility = Visibility.Collapsed;
                    if (report.Link is { } link)
                    {
                        var open = new HyperlinkButton { Content = SettingsDeclaration.Text("send-open") };
                        open.Click += async (_, _) => await OpenLinkAsync(link);
                        content.Children.Add(open);
                        open.Focus(FocusState.Keyboard);
                    }
                    await shown;
                    break;
                }
                if (answer is HomeResultCard updated)
                {
                    var replaced = updated.Card.Base != card.Base;
                    card = updated.Card;
                    if (replaced)
                    {
                        // Reused row numbers may now name different scans.
                        typed.Clear();
                        rows.Clear();
                    }
                    focus = card.Focus;
                    detailFocus = !replaced && focus is null && act is CardActOpen opened &&
                        FocusManager.GetFocusedElement(dialog.XamlRoot) is ToggleButton { Tag: string id } && id == opened.Row
                        ? id : null;
                    foreach (var field in sent)
                        if (typed.GetValueOrDefault(field.Row) == field.Text) typed.Remove(field.Row);
                    DrawRows();
                }
                else if (answer is not null)
                {
                    done = answer;
                    break;
                }
                if (sharing && answer is null)
                {
                    // The last preview and its destinations belong to the previous choice.
                    // Keep the choices available, with delivery disabled until a new card arrives.
                    int preview = Array.FindIndex(card.Rows, row => row.Id == "SharePreview");
                    if (preview >= 0)
                        while (rows.Count > preview) rows.RemoveAt(rows.Count - 1);
                    message.Text = Problem.Title;
                    message.Visibility = Visibility.Visible;
                }
                else Draw(answer is null ? Problem.Title : null);
                if (answer is null) Problem.IsOpen = false;
                if ((act is CardActPress || message.Visibility == Visibility.Visible) && dialog.Content is ScrollViewer scroll)
                    scroll.ChangeView(null, 0, null, true);
                if (answer is not null) ShowFocus();
                // Switched off while it waited, the pressed button left the keyboard on Cancel.
                if (pressed is { IsEnabled: true, Visibility: Visibility.Visible } &&
                    FocusManager.GetFocusedElement(dialog.XamlRoot) is Button { Name: "CloseButton" })
                    pressed.Focus(FocusState.Programmatic);
                // The row that takes the keyboard scrolls into view, and would take what went wrong out of it.
                if (message.Visibility == Visibility.Visible)
                    DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () => message.StartBringIntoView());
            }
        }
        finally
        {
            waiting = false;
            libraryDialog = null;
            if (!shown.IsCompleted) dialog.Hide();
            await shown;
        }
        if (source == libraryGeneration) await AnsweredAsync(client, done);
    }
}
