using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private readonly SharePresenter sharePresenter = new();

    private void DocumentShareClicked(object sender, RoutedEventArgs args)
    {
        if (tools?.Pack is { } source)
            ShowShare(source, null, StyleId(DocumentStyle));
    }

    internal void ShareDraft(ItemRef[] items) => ShowShare(new HomePackSourceDraft(items), null, libraryStyle);

    internal Func<CancellationToken, Task<ItemRef[]?>>? ChooseReferences { get; init; }

    private bool sharing;
    private ContentDialog? libraryShareDialog;

    private void ShowShare(HomePackSource source, string? file, string? style, int? generation = null) =>
        RunWhenReady(async client =>
        {
            if (generation is not null && generation != libraryGeneration) return;
            sharing = true;
            ShareReceipt.IsOpen = false;
            try
            {
                if (await JobAsync(client, new HomeWorkShareCard(source, style), file) is HomeResultCard result &&
                    (generation is null || generation == libraryGeneration))
                    await CardAsync(client, result.Card, style);
            }
            finally { sharing = false; libraryShareDialog = null; }
        });

    private async Task<bool> DeliverAsync(PickerEngine client, HomeResultDelivery delivery, string label, int source)
    {
        var payload = delivery.Payload;
        bool Current() => source == libraryGeneration && !closing.IsCancellationRequested;
        Task<string?> Check(HomeShareFile item, string? destination = null, bool replace = false, string? folder = null) =>
            CheckShareAsync(client, item, destination, replace, folder);

        string receipt;
        switch (delivery.Action)
        {
            case CardDelivery.Copy:
                CopyShare(payload);
                receipt = SettingsDeclaration.Text("picker-copied");
                break;
            case CardDelivery.SaveFolder:
                if (LibraryFilePicker.PickFolder(this, label) is not { } parent || !Current()) return false;
                var pack = payload.Files.Single();
                receipt = await Check(pack, folder: parent) ?? throw new IOException();
                break;
            case CardDelivery.Save:
                if (LibraryFilePicker.SaveShare(this, label, payload.Files, closing.Token) is not { } target || !Current())
                    return false;
                await Check(target.File, target.Path, target.Replace);
                receipt = Path.GetFileName(target.Path);
                break;
            default:
                Action<DataPackage> fill;
                if (delivery.Action == CardDelivery.ShareText && payload.Text is { } text)
                    fill = data => Copying.Fill(data, text, payload.Html, payload.Rtf);
                else
                {
                    var items = new List<IStorageItem>();
                    foreach (var item in payload.Files)
                    {
                        items.Add(delivery.Action == CardDelivery.ShareFolder
                            ? await StorageFolder.GetFolderFromPathAsync(item.Path)
                            : await StorageFile.GetFileFromPathAsync(item.Path));
                        await Check(item);
                    }
                    fill = data => data.SetStorageItems(items);
                }
                if (Current() && !sharePresenter.Show(this, delivery.Title, fill)) throw new IOException();
                return true;
        }
        if (Current())
        {
            ShareReceipt.Message = receipt;
            ShareReceipt.IsOpen = true;
        }
        return true;
    }

    private async Task<string?> CheckShareAsync(PickerEngine client, HomeShareFile item, string? destination = null,
        bool replace = false, string? folder = null)
    {
        var result = await client.HomeSaveShareAsync(new(Language: client.InterfaceLanguage,
            Path: item.Path, Replace: replace, Destination: destination, Folder: folder), closing.Token);
        if (result.Problem is { } problem) throw new IOException(problem);
        return result.Filename;
    }

    /// What follows once the card prepared `Filename`: Open With, or a cloud folder to share it from.
    private sealed record FileHandoff(string Filename, HomeCloudFolder? Cloud);

    private void AddFileActions(StackPanel panel, bool folder, bool cloud, Action<HomeCloudFolder?> choose)
    {
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        if (!folder)
        {
            var open = new Button { Content = SettingsDeclaration.Text("home-open-with") };
            AutomationProperties.SetAutomationId(open, "ShareOpenWith");
            open.Click += (_, _) => choose(null);
            actions.Children.Add(open);
        }
        if (cloud && model?.CloudFolders is { Length: > 0 } clouds)
        {
            var menu = new MenuFlyout();
            foreach (var place in clouds)
            {
                var item = new MenuFlyoutItem { Text = place.Name };
                item.Click += (_, _) => choose(place);
                menu.Items.Add(item);
            }
            var link = new DropDownButton { Content = SettingsDeclaration.Text("home-share-link"), Flyout = menu };
            AutomationProperties.SetAutomationId(link, "ShareAsLink");
            actions.Children.Add(link);
        }
        if (actions.Children.Count == 0) return;
        panel.Children.Add(actions);
        if (actions.Children.OfType<DropDownButton>().Any())
            panel.Children.Add(ReviewText(SettingsDeclaration.Text("home-share-link-help")));
    }

    /// Hands on the file the card prepared. True closes the card.
    private async Task<bool> HandOffAsync(PickerEngine client, HomeResultDelivery delivery, FileHandoff handoff, int source)
    {
        bool Current() => source == libraryGeneration && !closing.IsCancellationRequested;
        if (delivery.Action is not (CardDelivery.Save or CardDelivery.SaveFolder) ||
            delivery.Payload.Files.FirstOrDefault() is not { } file || file.Filename != handoff.Filename)
            throw new IOException();
        if (handoff.Cloud is not { } cloud)
        {
            await CheckShareAsync(client, file);
            if (Current()) OpenWith(file.Path);
            return false;
        }
        // A cloud folder that went away meanwhile is not made anew.
        if (!Directory.Exists(cloud.Path)) throw new DirectoryNotFoundException();
        string packs = Path.Combine(cloud.Path, SettingsDeclaration.Text("home-packs-folder"));
        // OneDrive's own folders are reparse points without a target. A link leads elsewhere.
        if (Directory.CreateDirectory(packs).LinkTarget is not null) throw new IOException();
        string name = await CheckShareAsync(client, file, folder: packs) ?? throw new IOException();
        string path = Path.Combine(packs, name);
        if (!Current()) return false;
        ShareReceipt.Message = name;
        ShareReceipt.IsOpen = true;
        IStorageItem item = delivery.Action == CardDelivery.SaveFolder
            ? await StorageFolder.GetFolderFromPathAsync(path)
            : await StorageFile.GetFileFromPathAsync(path);
        if (Current() && !sharePresenter.Show(this, delivery.Title, data => data.SetStorageItems([item]))) throw new IOException();
        return true;
    }

    /// Windows' own Open With, for this one time: it doesn't offer to change the default app.
    private unsafe void OpenWith(string path)
    {
        fixed (char* file = path)
        {
            var info = new OPENASINFO
            {
                pcszFile = file,
                oaifInFlags = OPEN_AS_INFO_FLAGS.OAIF_EXEC | OPEN_AS_INFO_FLAGS.OAIF_HIDE_REGISTRATION,
            };
            var result = PInvoke.SHOpenWithDialog((HWND)WinRT.Interop.WindowNative.GetWindowHandle(this), info);
            if (result.Value != LibraryFilePicker.Cancelled) result.ThrowOnFailure();
        }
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
}
