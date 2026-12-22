using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    // A tray or picker command can arrive before Navigation loads or during a Home job.
    private void RunWhenReady(Func<PickerEngine, HomeWords, Task> command)
    {
        if (busy || model is null)
            pendingCommand = command;
        else
            _ = RunAsync(client => command(client, model.Words));
    }

    private ContentDialog ReferenceDialog(string title, FrameworkElement content) => new()
    {
        XamlRoot = Navigation.XamlRoot,
        RequestedTheme = Navigation.ActualTheme,
        Title = title,
        Content = new ScrollViewer { Content = content, MaxHeight = Navigation.ActualHeight * 0.6 },
        CloseButtonText = SettingsDeclaration.Text("cancel"),
    };

    internal void AddReference(Action<string> lookup) => RunWhenReady(async (client, words) =>
    {
        var input = new TextBox
        {
            PlaceholderText = words.ReferenceInput, AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap, MinHeight = 88, MaxHeight = 160,
        };
        AutomationProperties.SetName(input, words.ReferenceInput);
        var dialog = ReferenceDialog(words.AddReference, input);
        dialog.PrimaryButtonText = words.AddReference;
        dialog.DefaultButton = ContentDialogButton.Primary;
        dialog.IsPrimaryButtonEnabled = false;
        input.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(input.Text);
        dialog.Opened += (_, _) => input.Focus(FocusState.Programmatic);
        await ReadOverviewAsync(client);
        while (!closing.IsCancellationRequested)
        {
            input.Header = Path.GetFileName(BibFile);
            dialog.SecondaryButtonText = BibFile is null ? words.StartReferences : "";
            var choice = await dialog.ShowAsync();
            if (closing.IsCancellationRequested)
                return;
            if (choice == ContentDialogResult.Primary)
                lookup(input.Text.Trim());
            if (choice != ContentDialogResult.Secondary)
                return;

            // Only create and select a library when the person chooses Start References.
            try
            {
                var bib = model!.Exports.Single(option => option.Format == HomeExportFormat.Bibtex);
                var path = LibraryFilePicker.SaveNew(this, bib.File.Extension, words.StartReferences, bib.File.Basename, bib.Label);
                if (path is null)
                    continue;
                if (await JobAsync(client, new HomeWorkStartReferences(path)) is not HomeResultLibrary library)
                    return;
                await client.SettingsChangeAsync(new SettingsChangeRequestChooseFile(library.Path), closing.Token);
                await ReadOverviewAsync(client);
            }
            catch (COMException)
            {
                ShowProblem(SettingsDeclaration.Text("requestFailed"));
                return;
            }
        }
    });

    internal void ReviewAiAdditions() => RunWhenReady(async (client, words) =>
    {
        ulong offset = 0;
        while (!closing.IsCancellationRequested &&
            await client.SystemActionAsync(new SystemActionAiAdditions(offset), closing.Token) is SystemActionResultAiAdditions result)
        {
            var state = result.State;
            var body = new StackPanel { Spacing = DesignTokens.GapGroup };
            var dialog = ReferenceDialog(SettingsDeclaration.Text("aiAdded"), body);
            dialog.CloseButtonText = SettingsDeclaration.Text("done");
            SystemReferenceChange? change = null;
            AiAddition? removal = null;
            bool paging = false;
            void ButtonFor(StackPanel row, string key, Action select)
            {
                var button = new Button { Content = SettingsDeclaration.Text(key) };
                button.Click += (_, _) => { select(); dialog.Hide(); };
                row.Children.Add(button);
            }
            void Decision(StackPanel row, string key, AiAdditionDecision decision) =>
                ButtonFor(row, key, () => change = new SystemReferenceChangeReviewAiAddition(decision));
            StackPanel Actions()
            {
                var row = new StackPanel { Spacing = DesignTokens.GapRelated, Orientation = Orientation.Horizontal };
                body.Children.Add(row);
                return row;
            }

            if (state.Confirmation is { } request)
            {
                body.Children.Add(ReviewText(request.Title));
                body.Children.Add(ReviewText(request.Explanation));
                var choices = Actions();
                Decision(choices, "aiConfirmAdd", new AiAdditionDecisionAdd(request.Id));
                Decision(choices, "aiDontAdd", new AiAdditionDecisionDontAdd(request.Id));
            }
            body.Children.Add(ReviewText(state.Label));
            if (state.KeepAll is { } batch)
                Decision(body, "aiKeepAll", batch);
            foreach (var entry in state.Unreviewed)
            {
                body.Children.Add(ReviewText($"{entry.Title}\n{entry.Detail}"));
                var choices = Actions();
                Decision(choices, "aiKeep", new AiAdditionDecisionKeep(entry.Id));
                ButtonFor(choices, "aiRemove", () => removal = entry);
            }
            var pages = Actions();
            if (state.Previous is { } previous)
                ButtonFor(pages, "aiReviewPrevious", () => { offset = previous; paging = true; });
            if (state.Next is { } next)
                ButtonFor(pages, "aiReviewNext", () => { offset = next; paging = true; });
            if (state.AuthorizeZotero)
                ButtonFor(body, "aiAuthorizeZotero", () => change = new SystemReferenceChangeAuthorizeZoteroAdds());
            await dialog.ShowAsync();
            if (removal is { } selected)
            {
                var confirm = ReferenceDialog(selected.Title, ReviewText(selected.Detail));
                confirm.PrimaryButtonText = SettingsDeclaration.Text("aiRemove");
                confirm.DefaultButton = ContentDialogButton.Close;
                if (await confirm.ShowAsync() != ContentDialogResult.Primary)
                    continue;
                change = new SystemReferenceChangeReviewAiAddition(new AiAdditionDecisionRemove(selected.Id));
            }
            if (change is not null)
                await client.ChangeReferenceAsync(change, closing.Token);
            else if (!paging)
                break;
        }
    });

    private readonly SharePresenter sharePresenter = new();

    // Capture the live draft, including unsaved edits and the picker's file override.
    internal void ShareReferences(PickerEntry[] entries, string? file) =>
        SharePack(new HomePackSourceSelection(entries.Select(entry => entry.Row.Id).ToArray()), file, null, true);

    private void SharePack(HomePackSource source, string? file, ComboBox? currentStyle, bool draft = false) =>
        RunWhenReady(async (client, words) =>
    {
        var defaults = model!.PackDefaults;
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        var sets = new List<(HomePackSource Source, string Title)>
        {
            (source, source is HomePackSourceDocument doc ? Path.GetFileName(doc.Path)
                : draft ? words.CurrentDraft : words.ChosenReferences)
        };
        if (file is null)
        {
            if (source is not HomePackSourceDocument && tools is { Items.Length: > 0 })
                sets.Add((new HomePackSourceDocument(tools.Path), Path.GetFileName(tools.Path)));
            if (citedItems.Length > 0 && !(source is HomePackSourceSelection set && set.Items.SequenceEqual(citedItems)))
                sets.Add((new HomePackSourceSelection(citedItems), CitedTitle.Text));
        }
        var selection = new ComboBox { Header = words.ChangeSelection, ItemsSource = sets.Select(set => set.Title).ToArray(), SelectedIndex = 0 };
        if (sets.Count > 1) body.Children.Add(selection);
        else body.Children.Add(ReviewText(sets[0].Title));
        var style = new ComboBox
        {
            Header = words.CitationStyle, ItemsSource = DocumentStyle.ItemsSource,
            DisplayMemberPath = nameof(SettingsCatalogueOption.Label), SelectedIndex = currentStyle?.SelectedIndex ?? 0,
        };
        var format = new ComboBox
        {
            Header = words.PackFormat, ItemsSource = new[] { words.PackZip, words.PackFolder },
            SelectedIndex = defaults.Folder ? 1 : 0,
        };
        var attachments = new CheckBox { Content = words.IncludePdfs, IsChecked = defaults.Pdfs };
        var references = new CheckBox { Content = words.IncludeReferenceFiles, IsChecked = defaults.ReferenceFiles };
        var numbered = new CheckBox { Content = words.PackNumbered, IsChecked = defaults.Numbered };
        body.Children.Add(style);
        body.Children.Add(format);
        body.Children.Add(attachments);
        body.Children.Add(references);
        body.Children.Add(numbered);
        var dialog = ReferenceDialog(words.Share, body);
        dialog.PrimaryButtonText = words.ReviewPack;
        dialog.DefaultButton = ContentDialogButton.Primary;
        while (await dialog.ShowAsync() == ContentDialogResult.Primary && !closing.IsCancellationRequested)
        {
            var options = defaults with
            {
                Pdfs = attachments.IsChecked == true, ReferenceFiles = references.IsChecked == true,
                Numbered = numbered.IsChecked == true, Folder = format.SelectedIndex == 1, Style = StyleId(style),
            };
            var request = new HomeWorkShare(options, sets[selection.SelectedIndex].Source);
            if (await JobAsync(client, request, file) is not HomeResultPack result ||
                !await ReviewPack(client, result.Pack, options.Folder, words))
                return;
        }
    });

    private async Task<bool> ReviewPack(PickerEngine client, HomePack pack, bool folder, HomeWords words)
    {
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        body.Children.Add(ReviewText(pack.Summary));
        foreach (var lines in new[] { pack.Titles, pack.Files, pack.Exclusions })
            if (lines.Length != 0) body.Children.Add(ReviewText(string.Join("\n", lines)));
        var dialog = ReferenceDialog(pack.Filename, body);
        bool edit = false, copy = false;
        var change = new Button { Content = words.EditPack };
        change.Click += (_, _) => { edit = true; dialog.Hide(); };
        body.Children.Add(change);
        var copyButton = new Button { Content = words.CopyPack };
        copyButton.Click += (_, _) => { copy = true; dialog.Hide(); };
        body.Children.Add(copyButton);
        dialog.PrimaryButtonText = words.SavePack;
        dialog.SecondaryButtonText = words.SharePack;
        string? confirmation = null;
        var uploads = new StackPanel { Spacing = DesignTokens.GapRelated };
        foreach (var offer in pack.Uploads)
        {
            var details = new StackPanel { Spacing = DesignTokens.GapRelated };
            details.Children.Add(ReviewText(offer.Review));
            if (offer.Confirmation is { } id)
            {
                var upload = new Button { Content = new TextBlock { Text = offer.Label, TextWrapping = TextWrapping.Wrap } };
                AutomationProperties.SetName(upload, offer.Label);
                upload.Click += (_, _) => { confirmation = id; dialog.Hide(); };
                details.Children.Add(upload);
            }
            uploads.Children.Add(new Expander
            {
                Header = offer.Destination, Content = details,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
            });
        }
        if (pack.Exclusions.Length > 0)
        {
            uploads.Visibility = Visibility.Collapsed;
            copyButton.IsEnabled = dialog.IsPrimaryButtonEnabled = dialog.IsSecondaryButtonEnabled = false;
            var proceed = new CheckBox { Content = words.ContinueWithoutFiles };
            void Update(object sender, RoutedEventArgs args)
            {
                bool accepted = proceed.IsChecked == true;
                copyButton.IsEnabled = dialog.IsPrimaryButtonEnabled = dialog.IsSecondaryButtonEnabled = accepted;
                uploads.Visibility = accepted ? Visibility.Visible : Visibility.Collapsed;
            }
            proceed.Checked += Update;
            proceed.Unchecked += Update;
            body.Children.Insert(body.Children.Count - 2, proceed);
        }
        body.Children.Add(uploads);
        while (!closing.IsCancellationRequested)
        {
            copy = false;
            var choice = await dialog.ShowAsync();
            if (closing.IsCancellationRequested) return false;
            if (confirmation is not null)
            {
                // Each confirmation consumes the review. Keep local Save and Copy available.
                uploads.Children.Clear();
                var receipt = await UploadPack(client, confirmation, words);
                confirmation = null;
                if (closing.IsCancellationRequested) return false;
                change.IsEnabled = engine is not null;
                body.Children.Insert(0, receipt);
                continue;
            }
            if (!copy && choice == ContentDialogResult.None)
                return edit;
            try
            {
                if (choice == ContentDialogResult.Primary)
                {
                    if (folder)
                    {
                        if (LibraryFilePicker.PickFolder(this, words.SavePack) is not { } parent) continue;
                        await Task.Run(() => SaveFolder(pack, parent));
                    }
                    else
                    {
                        if (LibraryFilePicker.SaveNew(this, "zip", words.SavePack, pack.Filename, words.PackZip) is not { } path) continue;
                        await Task.Run(() => File.Copy(pack.Path, path));
                    }
                    ShareReceipt.Message = pack.Filename;
                }
                else
                {
                    uint sequence = ScreenSnip.GetClipboardSequenceNumber();
                    Action<DataPackage> populate;
                    if (copy && pack.Text is { } text)
                    {
                        populate = data =>
                        {
                            data.SetText(text);
                            if (pack.Html is { } html) data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
                        };
                    }
                    else
                    {
                        IStorageItem item = folder ? await StorageFolder.GetFolderFromPathAsync(pack.Path)
                            : await StorageFile.GetFileFromPathAsync(pack.Path);
                        if (closing.IsCancellationRequested) return false;
                        populate = data => data.SetStorageItems([item]);
                    }
                    if (!copy)
                    {
                        if (sharePresenter.Show(this, pack.Filename, populate)) return false;
                        dialog.Title = SettingsDeclaration.Text("requestFailed");
                        continue;
                    }
                    var data = new DataPackage();
                    populate(data);
                    if (sequence != ScreenSnip.GetClipboardSequenceNumber())
                        throw new IOException();
                    Clipboard.SetContent(data);
                    Clipboard.Flush();
                    ShareReceipt.Message = pack.Text is null ? words.FileCopied : words.ListCopied;
                }
                ShareReceipt.IsOpen = true;
                return false;
            }
            catch (Exception error) when (error is COMException or UnauthorizedAccessException or IOException)
            {
                dialog.Title = SettingsDeclaration.Text("requestFailed");
            }
        }
        return false;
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

    private static void SaveFolder(HomePack pack, string parent)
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
