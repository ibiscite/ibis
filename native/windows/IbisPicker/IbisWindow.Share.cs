using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private readonly SharePresenter sharePresenter = new();

    // Capture the live draft, including unsaved edits and the picker's file override.
    internal void ShareReferences(PickerEntry[] entries, string? file)
    {
        if (entries.Length > 0)
            ShowShare(new HomePackSourceDraft(entries.Select(entry => entry.Row.Id).ToArray()), file, null);
    }

    private void DocumentShareClicked(object sender, RoutedEventArgs args)
    {
        if (tools?.Pack is { } source)
            ShowShare(source, null, StyleId(DocumentStyle));
    }

    private bool sharing;
    private ContentDialog? libraryShareDialog;

    private void ShowShare(HomePackSource source, string? file, string? style, int? generation = null) =>
        RunWhenReady(async (client, _) =>
        {
            if (generation is not null && generation != libraryGeneration) return;
            sharing = true;
            ShareReceipt.IsOpen = false;
            try { await ShareAsync(client, model!, source, file, style, generation); }
            finally { sharing = false; libraryShareDialog = null; }
        });

    private async Task ShareAsync(PickerEngine client, HomeModel loaded, HomePackSource source, string? file,
        string? initialStyle, int? generation)
    {
        bool Switched() => generation is not null && generation != libraryGeneration;
        var words = loaded.Share.Words;
        // The margin keeps the scroller from cutting off the focus frame.
        var inset = new Thickness(DesignTokens.GapTight, 0, DesignTokens.GapTight, DesignTokens.GapTight);
        var body = new StackPanel { Spacing = DesignTokens.GapGroup, Margin = inset };
        // One width for every choice, so the sheet stays where it is.
        var layout = new Grid { RowSpacing = DesignTokens.GapGroup, MaxHeight = Navigation.ActualHeight * 0.6, MinWidth = 480 };
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var scroll = new ScrollViewer { Content = body };
        AutomationProperties.SetName(scroll, words.Title);
        layout.Children.Add(scroll);
        var dialog = new ContentDialog
        {
            XamlRoot = Navigation.XamlRoot, RequestedTheme = Navigation.ActualTheme,
            Title = words.Title, Content = layout,
        };
        dialog.CloseButtonText = words.Cancel;
        dialog.PrimaryButtonText = words.Copy;
        dialog.IsPrimaryButtonEnabled = false;
        dialog.DefaultButton = ContentDialogButton.Primary;
        var error = new InfoBar { Severity = InfoBarSeverity.Error, Visibility = Visibility.Collapsed };
        var progress = new ProgressBar { Opacity = 0 };
        AutomationProperties.SetName(progress, words.Title);
        var scope = ReviewText("");
        var choices = new StackPanel { Spacing = DesignTokens.GapRelated };
        var way = Menu(words.AsLabel, "ShareAs", nameof(HomeShareWay.Label));
        var style = Menu(words.Style, "ShareStyle", nameof(SettingsCatalogueOption.Label));
        var styles = StyleChoices(loaded);
        style.ItemsSource = styles;
        style.Visibility = Visibility.Collapsed;
        var format = Menu(words.FileFormat, "ShareFormat", nameof(HomeExport.Label));
        format.Visibility = Visibility.Collapsed;
        var switches = new Grid { Visibility = Visibility.Collapsed, ColumnSpacing = DesignTokens.GapGroup };
        for (int i = 0; i < 2; i++)
        {
            switches.ColumnDefinitions.Add(new ColumnDefinition());
            switches.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        var pdfs = Switch(words.Pdfs);
        var references = Switch(words.ReferenceFiles);
        var numbered = Switch(words.Numbered);
        var folder = Switch(words.Folder);
        var preview = ReviewText("");
        AutomationProperties.SetAutomationId(preview, "SharePreview");
        AutomationProperties.SetLiveSetting(preview, AutomationLiveSetting.Polite);
        var page = new Border { Child = preview, Style = (Style)Application.Current.Resources["SharePreviewStyle"] };
        var detail = new TextBlock { Style = (Style)Application.Current.Resources["SecondaryCaptionTextBlockStyle"], TextWrapping = TextWrapping.Wrap };
        var exclusions = ReviewText("");
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Margin = inset };
        var send = ActionButton(words.Share, Symbol.Share);
        var save = ActionButton(words.SaveAs, Symbol.Save);
        Grid.SetRow(actions, 1);
        var uploads = new StackPanel { Spacing = DesignTokens.GapRelated };
        actions.Children.Add(send);
        actions.Children.Add(save);
        layout.Children.Add(actions);
        body.Children.Add(error);
        body.Children.Add(scope);
        body.Children.Add(choices);
        choices.Children.Add(way);
        choices.Children.Add(style);
        choices.Children.Add(format);
        choices.Children.Add(switches);
        body.Children.Add(progress);
        // What is left out comes first: the preview can be longer than the sheet.
        body.Children.Add(exclusions);
        body.Children.Add(page);
        body.Children.Add(detail);
        body.Children.Add(uploads);

        static Button ActionButton(string label, Symbol symbol)
        {
            var button = new Button
            {
                Content = new StackPanel
                {
                    Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated,
                    Children = { new SymbolIcon(symbol), new TextBlock { Text = label } },
                },
                IsEnabled = false, Visibility = Visibility.Collapsed,
            };
            AutomationProperties.SetName(button, label);
            return button;
        }

        ComboBox Menu(string name, string id, string label)
        {
            var menu = new ComboBox
            {
                Header = name, DisplayMemberPath = label, HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            AutomationProperties.SetName(menu, name);
            AutomationProperties.SetAutomationId(menu, id);
            return menu;
        }

        CheckBox Switch(string name)
        {
            var box = new CheckBox { Content = new TextBlock { Text = name, TextWrapping = TextWrapping.Wrap } };
            AutomationProperties.SetName(box, name);
            Grid.SetColumn(box, switches.Children.Count % 2);
            Grid.SetRow(box, switches.Children.Count / 2);
            switches.Children.Add(box);
            return box;
        }

        HomeShareChoice choice = new(Style: initialStyle);
        HomeShare? ready = null;
        HomeShareWay[] ways = [];
        HomeExport[] formats = [];
        bool drawing = false, closed = false, sending = false;
        Task pending = Task.CompletedTask;
        CancellationTokenSource? current = null;
        dialog.Opened += (_, _) => Prepare(choice);
        dialog.Closing += (_, args) =>
        {
            if (sending) { args.Cancel = true; return; }
            closed = true;
            current?.Cancel();
        };
        way.SelectionChanged += (_, _) =>
        {
            if (!drawing && way.SelectedItem is HomeShareWay item)
                Prepare(choice with { Way = item.Way });
        };
        style.SelectionChanged += (_, _) =>
        {
            if (!drawing) Prepare(choice with { Style = StyleId(style) });
        };
        format.SelectionChanged += (_, _) =>
        {
            if (!drawing && format.SelectedItem is HomeExport item)
                Prepare(choice with { Format = item.Format });
        };
        foreach (CheckBox box in switches.Children)
            box.Click += (_, _) => Prepare(choice with
            {
                Pdfs = pdfs.IsChecked, ReferenceFiles = references.IsChecked,
                Numbered = numbered.IsChecked, Folder = folder.IsChecked,
            });
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            args.Cancel = true;
            if (ready?.Acknowledge is { } revision)
            {
                // The button waits for the answer; without this the keyboard would move on to Cancel.
                way.Focus(FocusState.Programmatic);
                Request(new HomeWorkAcknowledgeShare(revision));
            }
            else if (ready is { } answer) await Deliver(answer, answer.Main, false);
        };
        send.Click += async (_, _) => { if (ready is { } answer) await Deliver(answer, answer.Main, true); };
        save.Click += async (_, _) => { if (ready is { } answer) await Deliver(answer, HomeShareMain.Save, false); };
        if (generation is not null) libraryShareDialog = dialog;
        await dialog.ShowAsync();
        await pending;

        void Prepare(HomeShareChoice next)
        {
            choice = next;
            Request(new HomeWorkPrepareShare(next, source));
        }

        void Request(HomeWork work)
        {
            if (closed || sending || closing.IsCancellationRequested || Switched()) return;
            ready = null;
            SetActions();
            error.IsOpen = false;
            error.Visibility = Visibility.Collapsed;
            current?.Cancel();
            current = new();
            pending = Run(pending, work, current);
        }

        // One Home subscription per window. Drain the cancelled job before starting the latest choice.
        async Task Run(Task previous, HomeWork work, CancellationTokenSource request)
        {
            using (request)
            {
                try
                {
                    _ = ShowProgress(request);
                    await previous;
                    await client.EnsureSubscribedAsync(closing.Token);
                    if (request.IsCancellationRequested || closing.IsCancellationRequested || Switched()) return;
                    var job = await client.RunHomeAsync(work, closing.Token, file, cancel: request.Token);
                    if (request.IsCancellationRequested || closing.IsCancellationRequested || Switched()) return;
                    if (job.Result is HomeResultShare result) Draw(result.Share);
                    else Fail(job.Status);
                }
                catch (Exception problem) when (PickerWindow.IsEngineError(problem))
                {
                    if (request == current && !closed && !closing.IsCancellationRequested)
                        Fail(problem is PickerRequestException refusal ? refusal.Error.Text : SettingsDeclaration.Text("requestFailed"));
                }
                finally
                {
                    if (current == request)
                    {
                        current = null;
                        progress.IsIndeterminate = false;
                        progress.Opacity = 0;
                    }
                }
            }
        }

        async Task ShowProgress(CancellationTokenSource request)
        {
            await Task.Delay(400);
            if (current != request || closed || closing.IsCancellationRequested) return;
            progress.IsIndeterminate = true;
            progress.Opacity = 1;
        }

        void Fail(string message)
        {
            error.Message = message;
            error.Visibility = Visibility.Visible;
            error.IsOpen = true;
            scroll.ChangeView(null, 0, null, true);
        }

        void Draw(HomeShare answer)
        {
            drawing = true;
            choice = answer.Choice;
            scope.Text = answer.Scope;
            if (!ways.SequenceEqual(answer.Ways)) way.ItemsSource = ways = answer.Ways;
            way.SelectedIndex = Array.FindIndex(answer.Ways, item => item.Way == choice.Way);
            style.Visibility = Visible(answer.HasStyle);
            style.SelectedItem = styles.FirstOrDefault(item => item.Id == (choice.Style ?? ""));
            format.Visibility = Visible(answer.Formats.Length > 0);
            if (!formats.SequenceEqual(answer.Formats)) format.ItemsSource = formats = answer.Formats;
            format.SelectedIndex = Array.FindIndex(answer.Formats, item => item.Format == choice.Format);
            switches.Visibility = Visible(choice.Way == HomeShareAs.Pack);
            pdfs.IsChecked = choice.Pdfs == true;
            references.IsChecked = choice.ReferenceFiles == true;
            numbered.IsChecked = choice.Numbered == true;
            folder.IsChecked = choice.Folder == true;
            var text = string.Join("\n\n", answer.Preview.Select(entry => entry.Trim()));
            detail.Text = string.Join(" · ", new[] { answer.More, answer.Detail }.OfType<string>());
            detail.Visibility = Visible(detail.Text.Length > 0);
            exclusions.Text = string.Join("\n", answer.Exclusions);
            exclusions.Visibility = Visible(answer.Exclusions.Length > 0);
            if (preview.Text != text)
            {
                preview.Text = text;
                FrameworkElementAutomationPeer.CreatePeerForElement(preview)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
            }
            dialog.PrimaryButtonText = answer.Acknowledge != null ? words.ContinueWithout
                : answer.Main == HomeShareMain.Copy ? words.Copy : words.SaveAs;
            send.Visibility = Visible(answer.Handoff is { } payload &&
                (SharesFiles(answer) ? payload.Files.Length > 0 : payload.Text != null));
            save.Visibility = Visible(answer.Main != HomeShareMain.Save && answer.Handoff?.Files.Length > 0);
            actions.Visibility = Visible(send.Visibility == Visibility.Visible || save.Visibility == Visibility.Visible);
            uploads.Children.Clear();
            if (answer.Handoff is { Uploads.Length: > 0 } pack) DrawUploads(pack);
            ready = answer;
            drawing = false;
            SetActions();
        }

        static Visibility Visible(bool show) => show ? Visibility.Visible : Visibility.Collapsed;

        void SetActions()
        {
            var handoff = ready?.Handoff;
            dialog.IsPrimaryButtonEnabled = !sending && (ready?.Acknowledge != null ||
                (ready?.Main == HomeShareMain.Copy ? ready.CanCopy && handoff?.Text != null : handoff?.Files.Length > 0));
            send.IsEnabled = save.IsEnabled = !sending && handoff != null;
            foreach (Expander offer in uploads.Children.OfType<Expander>()) offer.IsEnabled = send.IsEnabled;
        }

        void SetSending(bool value)
        {
            sending = value;
            if (!sending && Switched()) { dialog.Hide(); return; }
            way.IsEnabled = style.IsEnabled = format.IsEnabled = !value;
            foreach (CheckBox box in switches.Children) box.IsEnabled = !value;
            SetActions();
        }

        async Task Deliver(HomeShare answer, HomeShareMain action, bool share)
        {
            bool IsCurrent() => ReferenceEquals(ready, answer) && !closed && !closing.IsCancellationRequested && !Switched();

            // Without a destination the engine checks each file just before Windows takes it.
            async Task<bool> SaveOrValidate(HomeShareFile item, string? destination = null, bool replace = false)
            {
                var result = await client.HomeSaveShareAsync(new(
                    Language: client.InterfaceLanguage, Path: item.Path, Replace: replace,
                    LibraryFile: file, Destination: destination), closing.Token);
                if (!IsCurrent()) return false;
                if (result.Problem is not { } problem) return true;
                Fail(problem);
                return false;
            }

            if (sending || !IsCurrent() || answer.Handoff is not { } handoff) return;
            try
            {
                // Windows shows its own window; only the person knows whether they sent it.
                string? receipt = null;
                if (share)
                {
                    SetSending(true);
                    var populate = await SystemSharePayloadAsync(answer, handoff);
                    if (!IsCurrent()) return;
                    if (SharesFiles(answer))
                    {
                        foreach (var item in handoff.Files)
                            if (!await SaveOrValidate(item)) return;
                    }
                    if (!sharePresenter.Show(this, answer.Scope, populate)) throw new IOException();
                }
                else if (action == HomeShareMain.Copy)
                {
                    CopyShare(handoff);
                    receipt = words.Copied;
                }
                else if (answer.Choice.Folder == true)
                {
                    if (LibraryFilePicker.PickFolder(this, words.SaveAs) is not { } parent || !IsCurrent()) return;
                    var pack = handoff.Files.Single();
                    if (Taken(Path.Combine(parent, pack.Filename))) return;
                    SetSending(true);
                    if (!await SaveOrValidate(pack)) return;
                    await Task.Run(() => SaveFolder(pack, parent), closing.Token);
                    receipt = pack.Filename;
                }
                else
                {
                    SetSending(true);
                    if (LibraryFilePicker.SaveShare(this, words.SaveAs, handoff.Files, closing.Token) is not { } target ||
                        !IsCurrent()) return;
                    if (!await SaveOrValidate(target.File, target.Path, target.Replace)) return;
                    receipt = Path.GetFileName(target.Path);
                }
                if (!IsCurrent()) return;
                if (receipt is not null) ShareReceipt.Message = receipt;
                ShareReceipt.IsOpen = receipt is not null;
                sending = false;
                dialog.Hide();
            }
            catch (Exception failure) when (PickerWindow.IsShellError(failure))
            {
                if (IsCurrent())
                    Fail(failure is PickerRequestException refusal ? refusal.Error.Text : SettingsDeclaration.Text("requestFailed"));
            }
            finally
            {
                if (sending && !closed && !closing.IsCancellationRequested) SetSending(false);
            }
        }

        bool Taken(string path)
        {
            if (!Path.Exists(path)) return false;
            Fail(SettingsDeclaration.Text("nameTaken"));
            return true;
        }

        void DrawUploads(HomeShareHandoff pack)
        {
            foreach (var offer in pack.Uploads)
            {
                var details = new StackPanel { Spacing = DesignTokens.GapRelated };
                details.Children.Add(ReviewText(offer.Review));
                if (offer.Confirmation is { } id)
                {
                    var upload = new Button { Content = new TextBlock { Text = offer.Label, TextWrapping = TextWrapping.Wrap } };
                    AutomationProperties.SetName(upload, offer.Label);
                    upload.Click += async (_, _) =>
                    {
                        if (ready?.Handoff != pack || sending || Switched()) return;
                        SetSending(true);
                        uploads.Children.Clear();
                        var receipt = await UploadPack(client, id, loaded.Words);
                        if (closed || closing.IsCancellationRequested) return;
                        uploads.Children.Add(receipt);
                        SetSending(false);
                    };
                    details.Children.Add(upload);
                }
                uploads.Children.Add(new Expander
                {
                    Header = offer.Destination, Content = details,
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Stretch,
                });
            }
        }
    }

    private static bool SharesFiles(HomeShare answer) =>
        answer.Choice.Way is HomeShareAs.ReferenceFile or HomeShareAs.Pack;

    private static async Task<Action<DataPackage>> SystemSharePayloadAsync(HomeShare answer, HomeShareHandoff handoff)
    {
        if (SharesFiles(answer))
        {
            var items = new List<IStorageItem>();
            foreach (var item in handoff.Files)
                items.Add(answer.Choice.Folder == true ? await StorageFolder.GetFolderFromPathAsync(item.Path)
                    : await StorageFile.GetFileFromPathAsync(item.Path));
            return data => data.SetStorageItems(items);
        }
        if (handoff.Text is { } text)
            return data => Copying.Fill(data, text, handoff.Html, handoff.Rtf);
        throw new IOException();
    }

    private static void CopyShare(HomeShareHandoff handoff)
    {
        uint sequence = ScreenSnip.GetClipboardSequenceNumber();
        if (handoff.Text is not { } text) throw new IOException();
        bool copied = Copying.Put(data =>
        {
            Copying.Fill(data, text, handoff.Html, handoff.Rtf);
            // Copying may have retried while another program held the clipboard.
            if (sequence != ScreenSnip.GetClipboardSequenceNumber()) throw new IOException();
        });
        if (!copied) throw new IOException();
    }

    private async Task<FrameworkElement> UploadPack(PickerEngine client, string confirmation, HomeWords words)
    {
        try
        {
            if (await JobAsync(client, new HomeWorkUpload(confirmation)) is not HomeResultReport { Report: var report })
                return ReviewText(Problem.Title ?? words.UploadUnknown);
            var receipt = new StackPanel { Spacing = DesignTokens.GapRelated };
            receipt.Children.Add(ReviewText(report.Message));
            if (report.Link is { } link)
            {
                var open = new HyperlinkButton { Content = words.OpenUpload };
                open.Click += async (_, _) => await OpenLinkAsync(link);
                receipt.Children.Add(open);
            }
            return receipt;
        }
        catch (PickerRequestException refusal) when (!refusal.ClosesConnection)
        {
            return ReviewText(refusal.Error.Text);
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            engine?.Dispose();
            engine = null;
            return ReviewText(words.UploadUnknown);
        }
    }

    private static void SaveFolder(HomeShareFile pack, string parent)
    {
        // Publish the complete copy without merging into an existing directory.
        string staging = Path.Combine(parent, Guid.NewGuid().ToString("N"));
        try
        {
            Microsoft.VisualBasic.FileIO.FileSystem.CopyDirectory(pack.Path, staging);
            Directory.Move(staging, Path.Combine(parent, pack.Filename));
        }
        finally
        {
            if (Directory.Exists(staging)) Directory.Delete(staging, recursive: true);
        }
    }
}
