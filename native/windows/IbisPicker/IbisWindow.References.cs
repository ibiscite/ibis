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

    /// <summary>An addition that still waits for a yes is asked about first. The ones made since are a list of the Library.</summary>
    internal void ReviewAiAdditions()
    {
        var list = new HomeLibraryListIdAddedByAi();
        if (model is null) libraryQuery = new(0, "", list);
        RunWhenReady(async (client, _) =>
        {
            await ConfirmAdditionsAsync(client);
            await ShowLibraryListAsync(client, list);
        });
    }

    private async Task ConfirmAdditionsAsync(PickerEngine client)
    {
        string? problem = null;
        while (!closing.IsCancellationRequested &&
            await client.SystemActionAsync(new SystemActionAiAdditions(0), closing.Token) is
                SystemActionResultAiAdditions { State: { Confirmation: { } request } state })
        {
            var body = new StackPanel { Spacing = DesignTokens.GapGroup };
            body.Children.Add(ReviewText(request.Explanation));
            if ((problem ?? state.ZoteroStatus) is { } status) body.Children.Add(ReviewText(status));
            var dialog = ReferenceDialog(request.Title, body);
            dialog.PrimaryButtonText = SettingsDeclaration.Text("aiConfirmAdd");
            dialog.SecondaryButtonText = SettingsDeclaration.Text("aiDontAdd");
            AiAdditionDecision decision;
            switch (await dialog.ShowAsync())
            {
                case ContentDialogResult.Primary: decision = new AiAdditionDecisionAdd(request.Id); break;
                case ContentDialogResult.Secondary: decision = new AiAdditionDecisionDontAdd(request.Id); break;
                default: return;
            }
            problem = null;
            // What could not be written still waits, so it is asked about again with the reason.
            try { await client.SystemReferenceChangeAsync(new SystemReferenceChangeReviewAiAddition(decision), closing.Token); }
            catch (PickerRequestException refusal) when (!refusal.ClosesConnection) { problem = refusal.Error.Text; }
        }
    }

    private readonly SharePresenter sharePresenter = new();

    // Capture the live draft, including unsaved edits and the picker's file override.
    internal void ShareReferences(PickerEntry[] entries, string? file)
    {
        if (entries.Length > 0)
            SharePack(new HomePackSourceDraft(entries.Select(entry => entry.Row.Id).ToArray()), file, null, null);
    }

    private void SharePack(HomePackSource source, string? file, string? title, string? currentStyle) =>
        RunWhenReady(async (client, words) =>
    {
        var defaults = model!.PackDefaults;
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        body.Children.Add(ReviewText(title ?? words.CurrentDraft));
        var style = new ComboBox
        {
            Header = words.CitationStyle, ItemsSource = DocumentStyle.ItemsSource,
            DisplayMemberPath = nameof(SettingsCatalogueOption.Label), SelectedValuePath = nameof(SettingsCatalogueOption.Id),
            SelectedValue = currentStyle ?? "",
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
            var request = new HomeWorkShare(options, source);
            if (await JobAsync(client, request, file) is not HomeResultPack result ||
                !await ReviewPack(client, result.Pack, options.Folder, words))
                return;
        }
    });

    private async Task<bool> ReviewPack(PickerEngine client, HomePack review, bool folder, HomeWords words)
    {
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        body.Children.Add(ReviewText(review.Summary));
        foreach (var lines in new[] { review.Titles, review.Files, review.Exclusions })
            if (lines.Length != 0) body.Children.Add(ReviewText(string.Join("\n", lines)));
        var dialog = ReferenceDialog(review.Filename, body);
        bool edit = false, copy = false;
        var change = new Button { Content = words.EditPack };
        change.Click += (_, _) => { edit = true; dialog.Hide(); };
        body.Children.Add(change);
        if (review.Acknowledge is { } revision)
        {
            dialog.PrimaryButtonText = words.ContinueWithoutFiles;
            dialog.DefaultButton = ContentDialogButton.Close;
            if (await dialog.ShowAsync() != ContentDialogResult.Primary || closing.IsCancellationRequested)
                return edit;
            if (await JobAsync(client, new HomeWorkAcknowledgePack(revision)) is not HomeResultPack released)
                return false;
            return await ReviewPack(client, released.Pack, folder, words);
        }
        if (review.Handoff is not { } pack) return false;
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
                    if (sequence != ScreenSnip.GetClipboardSequenceNumber() || !Copying.Put(populate))
                        throw new IOException();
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

    private static void SaveFolder(HomeHandoff pack, string parent)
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
