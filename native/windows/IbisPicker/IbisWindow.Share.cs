using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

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
        async Task<string?> Check(HomeShareFile item, string? destination = null, bool replace = false, string? folder = null)
        {
            var result = await client.HomeSaveShareAsync(new(Language: client.InterfaceLanguage,
                Path: item.Path, Replace: replace, Destination: destination, Folder: folder), closing.Token);
            if (result.Problem is { } problem) throw new IOException(problem);
            return result.Filename;
        }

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
