using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.IO.Compression;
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
                var path = LibraryFilePicker.SaveNew(this, "bib", words.StartReferences, words.ReferencesFilename, words.ExportBibtex);
                if (path is null)
                    continue;
                if (await JobAsync(client, new HomeWorkStartReferences(path)) is not HomeResultLibrary library)
                    return;
                await client.ChangeSettingsAsync(new SettingsChangeRequestChooseFile(library.Path), closing.Token);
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

    internal void ShareReferences(PickerEntry[] entries, string? file) => RunWhenReady(async (client, words) =>
    {
        var source = new HomePackSourceSelection(entries.Select(entry => entry.Row.Id).ToArray());
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        foreach (var entry in entries)
            body.Children.Add(ReviewText(entry.Row.Title));
        var attachments = new CheckBox { Content = words.IncludePdfs, IsChecked = true };
        var references = new CheckBox { Content = words.IncludeReferenceFiles };
        var numbered = new CheckBox { Content = SettingsDeclaration.Text("packNumbered") };
        body.Children.Add(attachments);
        body.Children.Add(references);
        body.Children.Add(numbered);
        var dialog = ReferenceDialog(words.Share, body);
        dialog.PrimaryButtonText = words.CopyPack;
        dialog.SecondaryButtonText = words.SavePack;
        dialog.DefaultButton = ContentDialogButton.Primary;
        var choice = await dialog.ShowAsync();
        if (choice == ContentDialogResult.None || closing.IsCancellationRequested)
            return;

        bool copy = choice == ContentDialogResult.Primary;
        bool pdfs = attachments.IsChecked == true;
        bool files = references.IsChecked == true;
        uint sequence = ScreenSnip.GetClipboardSequenceNumber();
        FileInfo? stage = null;
        try
        {
            if (copy)
            {
                var folder = Directory.CreateTempSubdirectory("ibis-");
                stage = new FileInfo(Path.Combine(folder.FullName, words.ReferencesFilename + ".zip"));
            }
            string? path = stage?.FullName ?? LibraryFilePicker.SaveNew(this, "zip", words.SavePack, words.ReferencesFilename, words.PackZip);
            if (path is null)
                return;
            var work = new HomeWorkShare(pdfs, source, path, Numbered: numbered.IsChecked == true, ReferenceFiles: files);
            if (await JobAsync(client, work, file) is not HomeResultReport { Report: var report })
                return;
            string message = report.Message;
            if (copy && report.Saved == path)
            {
                var data = new DataPackage();
                if (pdfs || files)
                    data.SetStorageItems([await StorageFile.GetFileFromPathAsync(path)]);
                else
                {
                    using var zip = ZipFile.OpenRead(path);
                    // These are the engine's fixed archive paths (service/share.rs).
                    using var plain = new StreamReader((zip.GetEntry("Reading list.txt") ?? throw new InvalidDataException()).Open());
                    using var html = new StreamReader((zip.GetEntry("Reading list.html") ?? throw new InvalidDataException()).Open());
                    data.SetText(await plain.ReadToEndAsync(closing.Token));
                    data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(await html.ReadToEndAsync(closing.Token)));
                }
                // Never replace a newer clipboard while the engine was preparing the pack.
                if (sequence != ScreenSnip.GetClipboardSequenceNumber())
                {
                    ShowProblem(SettingsDeclaration.Text("requestFailed"));
                    return;
                }
                Clipboard.SetContent(data);
                Clipboard.Flush();
                DiscardPack(stagedPack);
                stagedPack = null;
                if (pdfs || files)
                {
                    stagedSequence = ScreenSnip.GetClipboardSequenceNumber();
                    stagedPack = stage;
                    stage = null;
                }
                message = pdfs || files ? SettingsDeclaration.Text("citations-editor-copied") + " · " + message : words.ListCopied;
            }
            ShareReceipt.Message = message;
            ShareReceipt.IsOpen = true;
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException or InvalidDataException or IOException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
        finally
        {
            DiscardPack(stage);
        }
    });

    // A file on the clipboard must survive closing the window. Retain only the last copied pack.
    private static FileInfo? stagedPack;
    private static uint stagedSequence;

    internal static void ReleaseCopiedPack(bool exiting = false)
    {
        if (stagedPack is null || (!exiting && ScreenSnip.GetClipboardSequenceNumber() == stagedSequence))
            return;
        DiscardPack(stagedPack);
        stagedPack = null;
    }

    private static void DiscardPack(FileInfo? file)
    {
        if (file is null)
            return;
        try
        {
            file.Delete();
            file.Directory?.Delete();
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { }
    }
}
