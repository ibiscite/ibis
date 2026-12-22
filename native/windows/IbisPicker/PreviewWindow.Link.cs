using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Windows.System;

namespace IbisPicker;

public sealed partial class PreviewWindow
{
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
        var body = new StackPanel { Spacing = LayoutTokens.GapRelated, Children = { search, notice, count, list, create, error } };
        var dialog = new ContentDialog
        {
            Content = body, FlowDirection = Layout.FlowDirection,
            DefaultButton = ContentDialogButton.Primary,
        };
        var state = initial;
        var turn = initial.Turn;
        int revision = 0;
        bool drawing = false, closed = false, running = false, linked = false;
        var pending = new Queue<PreviewWireLinkCommand>();

        static TextBlock Line(string? text = null) => new() { Text = text ?? "", TextWrapping = TextWrapping.Wrap };

        void Draw(PreviewWireLinkDialog value)
        {
            drawing = true;
            state = value;
            dialog.Title = value.Title;
            dialog.PrimaryButtonText = value.ConfirmLabel;
            dialog.IsPrimaryButtonEnabled = value.ConfirmEnabled;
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
            if (input is PreviewWireLinkCommandSearch or PreviewWireLinkCommandCancel)
            {
                revision++;
                pending.Clear();
            }
            pending.Enqueue(input);
            if (running) return;
            running = true;
            try
            {
                while (pending.TryDequeue(out var command))
                {
                    if (command is PreviewWireLinkCommandConfirm && (!state.ConfirmEnabled || state.Query != search.Text))
                        continue;
                    int sent = revision;
                    try
                    {
                        var reply = await owner.Link(new(command, opened.Doc, turn));
                        switch (reply)
                        {
                            case PreviewWireReplyLink next when next.Value.Doc == opened.Doc:
                                turn = next.Value.Turn;
                                if (!closed && sent == revision && next.Value.Query == search.Text) Draw(next.Value);
                                break;
                            case PreviewWireReplyLinked result when result.Doc == opened.Doc:
                                linked = true;
                                if (ReferenceEquals(document, opened) && !lifetime.IsCancellationRequested)
                                {
                                    document = opened with
                                    {
                                        Title = result.Title, Authors = result.Authors, Year = result.Year,
                                        Reference = result.Reference, Zotero = result.Zotero,
                                        CiteEnabled = result.CiteEnabled, LinkLabel = null,
                                    };
                                    ShowReference(document);
                                    if (!closed) dialog.Hide();
                                }
                                return;
                            case PreviewWireReplyEmpty when command is PreviewWireLinkCommandCancel:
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
                            PreviewFailure preview => Word(preview.Failure.Error),
                            PickerRequestException refusal => refusal.Error.Text,
                            _ => Word("requestFailed"),
                        };
                        error.Visibility = Visibility.Visible;
                    }
                }
            }
            finally { running = false; }
        }

        void Cancel()
        {
            if (closed) return;
            closed = true;
            if (!linked) _ = Send(new PreviewWireLinkCommandCancel());
        }

        Draw(initial);
        dialog.Opened += (_, _) => search.Focus(FocusState.Programmatic);
        dialog.Closing += (_, _) => Cancel();
        dialog.PrimaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            _ = Send(new PreviewWireLinkCommandConfirm());
        };
        search.TextChanged += (_, _) =>
        {
            if (closed) return;
            list.Items.Clear();
            count.Text = "";
            AutomationProperties.SetName(list, state.SearchLabel);
            _ = Send(new PreviewWireLinkCommandSearch(search.Text));
        };
        search.PreviewKeyDown += (_, args) =>
        {
            if (args.Key == VirtualKey.Escape)
            {
                args.Handled = true;
                dialog.Hide();
                return;
            }
            if (args.Key is not (VirtualKey.Up or VirtualKey.Down or VirtualKey.Enter)) return;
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
    }
}
