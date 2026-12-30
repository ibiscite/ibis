using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Windows.System;

namespace IbisPicker;

public sealed partial class PreviewWindow
{
    private async Task RestoreLink(WinPreviewDoc opened)
    {
        try
        {
            var reply = await engine.ActionReply(opened.Doc, "restore-link", null, null, lifetime.Token, screen: NumberShown);
            if (lifetime.IsCancellationRequested || !opened.SameHandle(document))
                return;
            if (reply is PreviewWireReplyLinked linked && linked.Doc == opened.Doc)
                ApplyLink(opened, linked);
            else if (reply is PreviewWireReplyLink proposal && proposal.Value.Doc == opened.Doc)
                await LinkToReference(opened, proposal.Value);
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
    }

    private void ApplyLink(WinPreviewDoc opened, PreviewWireReplyLinked linked)
    {
        if (lifetime.IsCancellationRequested || document is not { LinkLabel: not null } current ||
            !opened.SameHandle(current))
            return;
        document = current.Linked(linked);
        ShowReference(document);
        RefreshCitation();
    }

    private async Task LinkToReference(WinPreviewDoc opened, PreviewWireLinkDialog initial)
    {
        var owner = engine;
        var search = new TextBox { Text = initial.Query };
        AutomationProperties.SetAutomationId(search, "PreviewLinkSearch");
        var list = new ListView { MaxHeight = 280, SelectionMode = ListViewSelectionMode.Single };
        var create = new ToggleButton { HorizontalContentAlignment = HorizontalAlignment.Stretch };
        var notice = Line();
        var count = Line();
        var error = Line();
        AutomationProperties.SetLiveSetting(error, AutomationLiveSetting.Assertive);
        AutomationProperties.SetLiveSetting(count, AutomationLiveSetting.Polite);
        var body = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { search, notice, count, list, create, error } };
        var dialog = new ContentDialog
        {
            Content = body, FlowDirection = Layout.FlowDirection,
        };
        var state = initial;
        var turn = initial.Turn;
        bool composing = false;
        string requested = initial.Query;
        int revision = 0, composition = 0;
        bool drawing = false, closed = false, running = false, linked = false, resume = false;
        var pending = new Queue<PreviewWireLinkCommand>();

        static TextBlock Line(string? text = null) => new() { Text = text ?? "", TextWrapping = TextWrapping.Wrap };

        void UpdateConfirm() =>
            dialog.IsPrimaryButtonEnabled = state.Confirmation(search.Text, turn, running, composing) is not null;

        void Draw(PreviewWireLinkDialog value)
        {
            drawing = true;
            state = value;
            dialog.Title = value.Title;
            dialog.PrimaryButtonText = value.ConfirmLabel;
            UpdateConfirm();
            dialog.CloseButtonText = value.CancelLabel;
            search.PlaceholderText = value.SearchLabel;
            AutomationProperties.SetName(search, value.SearchLabel);
            notice.Text = value.Notice ?? "";
            notice.Visibility = value.Notice is null ? Visibility.Collapsed : Visibility.Visible;
            error.Visibility = Visibility.Collapsed;
            count.Text = value.Empty ?? value.CountLabel;
            AutomationProperties.SetName(list, value.CountLabel);
            create.Content = Line(value.CreateLabel);
            AutomationProperties.SetName(create, value.CreateLabel);
            create.IsChecked = value.CreateSelected;
            create.IsEnabled = value.CreateEnabled;
            while (list.Items.Count > value.Rows.Length) list.Items.RemoveAt(list.Items.Count - 1);
            for (int i = 0; i < value.Rows.Length; i++)
            {
                var row = value.Rows[i];
                var lines = new[] { row.Title, row.Byline, row.Source, row.Reason };
                var text = string.Join(Environment.NewLine, lines.Where(s => !string.IsNullOrEmpty(s)));
                var item = i < list.Items.Count ? (ListViewItem)list.Items[i] : new ListViewItem();
                if (AutomationProperties.GetName(item) != text)
                {
                    item.HorizontalContentAlignment = HorizontalAlignment.Stretch;
                    item.Content = Line(text);
                    AutomationProperties.SetName(item, text);
                }
                if (i == list.Items.Count) list.Items.Add(item);
            }
            list.SelectedIndex = value.Chosen is { } index ? checked((int)index) : -1;
            if (list.SelectedItem is { } chosen)
                list.ScrollIntoView(chosen);
            drawing = false;
        }

        // Consume every turn, including superseded searches, before sending the next intent.
        async Task Send(PreviewWireLinkCommand input)
        {
            // Confirmation belongs to the rows on screen and never waits in the queue.
            PreviewWireLinkRequest? confirmation = null;
            if (input is PreviewWireLinkCommandConfirm)
            {
                confirmation = state.Confirmation(search.Text, turn, running, composing);
                if (closed || confirmation is null) return;
            }
            if (input is PreviewWireLinkCommandSearch or PreviewWireLinkCommandCancel)
            {
                revision++;
                pending.Clear();
            }
            if (confirmation is null) pending.Enqueue(input);
            if (running) return;
            running = true;
            UpdateConfirm();
            try
            {
                while (confirmation is not null || pending.Count > 0)
                {
                    var request = confirmation ?? new PreviewWireLinkRequest(pending.Dequeue(), opened.Doc, turn);
                    confirmation = null;
                    int sent = revision;
                    try
                    {
                        var reply = await owner.Link(request);
                        switch (reply)
                        {
                            case PreviewWireReplyLink next when next.Value.Doc == opened.Doc:
                                turn = next.Value.Turn;
                                if (!closed && sent == revision && next.Value.Query == requested) Draw(next.Value);
                                break;
                            case PreviewWireReplyLinked result when result.Doc == opened.Doc:
                                linked = true;
                                resume = result.Resume;
                                ApplyLink(opened, result);
                                if (!closed) dialog.Hide();
                                return;
                            case PreviewWireReplyEmpty when request.Command is PreviewWireLinkCommandCancel:
                                return;
                            default:
                                throw new IOException(Word("invalidFrame"));
                        }
                    }
                    catch (Exception failure) when (PickerWindow.IsEngineError(failure))
                    {
                        if (closed || sent != revision)
                            continue;
                        pending.Clear();
                        if (state.Query == search.Text) Draw(state);
                        error.Text = failure switch
                        {
                            PreviewFailure preview => preview.Failure.Message,
                            PickerRequestException refusal => refusal.Error.Text,
                            _ => Word("requestFailed"),
                        };
                        error.Visibility = Visibility.Visible;
                    }
                }
            }
            finally
            {
                running = false;
                if (!closed) UpdateConfirm();
            }
        }

        void Cancel()
        {
            if (closed) return;
            closed = true;
            if (!linked) _ = Send(new PreviewWireLinkCommandCancel());
        }

        Draw(initial);
        dialog.StartIn(search);
        dialog.Closing += (_, _) => Cancel();
        dialog.PrimaryButtonClick += (sender, args) =>
        {
            args.Cancel = true;
            _ = Send(new PreviewWireLinkCommandConfirm());
        };
        void Search()
        {
            if (closed || composing || search.Text == requested) return;
            requested = search.Text;
            list.Items.Clear();
            count.Text = "";
            AutomationProperties.SetName(list, state.SearchLabel);
            _ = Send(new PreviewWireLinkCommandSearch(requested));
        }
        search.TextChanged += (_, _) => Search();
        search.TextCompositionStarted += (_, _) =>
        {
            composition++;
            composing = true;
            UpdateConfirm();
        };
        search.TextCompositionEnded += (_, _) =>
        {
            // Let the IME finish dispatching the commit key and text changes.
            int ended = composition;
            search.DispatcherQueue.TryEnqueue(() =>
            {
                if (closed || ended != composition) return;
                composing = false;
                Search();
                UpdateConfirm();
            });
        };
        search.KeyDown += (sender, args) =>
        {
            if (composing || args.Handled || args.Key is not (VirtualKey.Up or VirtualKey.Down or VirtualKey.Enter))
                return;
            args.Handled = true;
            _ = Send(args.Key switch
            {
                VirtualKey.Up => new PreviewWireLinkCommandPrevious(),
                VirtualKey.Down => new PreviewWireLinkCommandNext(),
                _ => new PreviewWireLinkCommandConfirm(),
            });
        };
        list.SelectionChanged += (_, _) =>
        {
            if (!closed && !drawing && list.SelectedIndex >= 0 && (ulong)list.SelectedIndex != state.Chosen)
                _ = Send(new PreviewWireLinkCommandChoose((ulong)list.SelectedIndex));
        };
        create.Click += (_, _) =>
        {
            create.IsChecked = state.CreateSelected;
            _ = Send(new PreviewWireLinkCommandCreate());
        };
        using var registration = lifetime.Token.Register(() => { Cancel(); dialog.Hide(); });
        try { await ShowDialog(dialog); }
        finally { Cancel(); }
        // The citation that asked for the link goes on once the dialog is gone.
        if (resume && opened.SameHandle(document))
            await RunAction("resume");
    }
}
