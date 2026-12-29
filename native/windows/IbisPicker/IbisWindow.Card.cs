using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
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
        void Draw()
        {
            panel.Children.Clear();
            var heading = ReviewText(card.Heading);
            AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
            panel.Children.Add(heading);
            foreach (var row in card.Rows)
            {
                if (row.Tick is not { } tick) continue;
                var check = CardCheck(row, tick, async act => await WhenFreeAsync(() => RunAsync(async client =>
                {
                    if (await JobAsync(client, new HomeWorkCard(act, card.Revision, [])) is HomeResultCard next
                        && shownReport?.Card?.Revision == card.Revision)
                    {
                        card = next.Card;
                        shownReport = shownReport with { Card = card };
                        Draw();
                    }
                })));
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
    private async Task CardAsync(PickerEngine client, HomeCard card)
    {
        Navigation.SelectedItem = LibraryItem;
        var source = libraryGeneration;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var dialog = ReferenceDialog(card.Heading, content);
        var message = ReviewText("");
        AutomationProperties.SetLiveSetting(message, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        content.Children.Add(message);
        var next = new TaskCompletionSource<CardAct>(TaskCreationOptions.RunContinuationsAsynchronously);
        var typed = new Dictionary<string, string>();
        var focus = card.Focus;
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
                var check = CardCheck(row, tick, act => next.TrySetResult(act));
                if (tick.Enabled && row.Input is null) StartIn(row, check);
                panel.Children.Add(check);
            }
            else if (row.Title is { } title) panel.Children.Add(ReviewText(title));
            if (row.Line is null) foreach (string text in row.Details ?? []) panel.Children.Add(ReviewText(text));
            if (row.Input is { } input)
            {
                var box = new TextBox { Header = input.Label, Text = typed.GetValueOrDefault(row.Id, input.Value) };
                box.TextChanged += (_, _) => typed[row.Id] = box.Text;
                StartIn(row, box);
                panel.Children.Add(box);
            }
            if (row.More is { } more)
            {
                var lines = new StackPanel { Spacing = DesignTokens.GapRelated };
                foreach (string text in more.Lines ?? []) lines.Children.Add(ReviewText(text));
                bool open = more.Lines is not null;
                var disclosure = new Expander { Header = more.Label, Content = lines, IsExpanded = open };
                AutomationProperties.SetName(disclosure, $"{more.Label} {row.Title}");
                disclosure.Expanding += (_, _) => { if (!open) next.TrySetResult(new CardActOpen(row.Id)); };
                disclosure.Collapsed += (_, _) => { if (open) next.TrySetResult(new CardActOpen(row.Id)); };
                panel.Children.Add(disclosure);
            }
            if (row.Action is { } action)
                AddLibraryButton(panel, action.Label, () => source == libraryGeneration ? ActAsync(client, action) : Task.CompletedTask);
        }
        var rows = new ObservableCollection<CardRow>(card.Rows);
        var list = new ItemsRepeater
        {
            Layout = new StackLayout { Spacing = DesignTokens.GapRelated },
            ItemsSource = rows,
            ItemTemplate = new CardRows(DrawRow),
        };
        content.Children.Add(list);
        CardButton? Button(CardRole role) => card.Buttons.FirstOrDefault(button => button.Role == role);
        CardButton? Second() => Button(CardRole.Back) ?? Button(CardRole.More);
        dialog.DefaultButton = ContentDialogButton.Primary;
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
        bool waiting = false;
        dialog.Closing += (_, args) =>
        {
            args.Cancel = waiting && source == libraryGeneration && !closing.IsCancellationRequested;
            if (args.Cancel) cancelJob?.Cancel();
        };
        void Draw(string? error)
        {
            dialog.Title = card.Heading;
            dialog.CloseButtonText = Button(CardRole.Cancel)?.Label ?? "";
            dialog.PrimaryButtonText = Button(CardRole.Main)?.Label ?? "";
            dialog.IsPrimaryButtonEnabled = Button(CardRole.Main)?.Enabled == true;
            dialog.SecondaryButtonText = Second()?.Label ?? "";
            dialog.IsSecondaryButtonEnabled = Second()?.Enabled == true;
            message.Text = error ?? card.Message ?? "";
            message.Visibility = message.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
        void DrawRows()
        {
            if (card.Rows.Length != rows.Count) list.ItemsSource = rows = new(card.Rows);
            else
                for (int i = 0; i < rows.Count; i++)
                    // The row that gets the keyboard is drawn again to take it.
                    if (!SameRow(rows[i], card.Rows[i]) || rows[i].Id == focus) rows[i] = card.Rows[i];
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
        libraryDialog = dialog;
        async Task ShowAsync() => await dialog.ShowAsync();
        var shown = ShowAsync();
        HomeResult? done = null;
        try
        {
            while (await Task.WhenAny(shown, next.Task) != shown)
            {
                waiting = true;
                list.IsHitTestVisible = false;
                dialog.IsPrimaryButtonEnabled = dialog.IsSecondaryButtonEnabled = false;
                var act = await next.Task;
                if (source != libraryGeneration) break;
                var lost = act is CardActPress press ? Button(press.Button)?.Lost : null;
                HomeResult? answer;
                try
                {
                    answer = await JobAsync(client, new HomeWorkCard(act, card.Revision,
                        typed.Select(text => new CardTyped(text.Key, text.Value)).ToArray()));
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
                waiting = false;
                list.IsHitTestVisible = true;
                next = new(TaskCreationOptions.RunContinuationsAsynchronously);
                if (answer is HomeResultCard updated)
                {
                    card = updated.Card;
                    focus = card.Focus;
                    typed.Clear();
                    DrawRows();
                }
                else if (answer is not null)
                {
                    done = answer;
                    break;
                }
                Draw(answer is null ? Problem.Title : null);
                if (answer is null) Problem.IsOpen = false;
                if ((act is CardActPress || message.Visibility == Visibility.Visible) && dialog.Content is ScrollViewer scroll)
                    scroll.ChangeView(null, 0, null, true);
                if (answer is not null) ShowFocus();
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
