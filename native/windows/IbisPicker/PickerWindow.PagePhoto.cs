using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using Windows.Graphics.Imaging;
using Windows.Storage;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private async void ReadPagePhoto()
    {
        if (choosingLibraryFile || screenReading is not null || pickerDialog is not null || closing.IsCancellationRequested)
            return;
        long opened = showing;
        using var reading = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        bool Current() => !reading.IsCancellationRequested && showing == opened && AppWindow.IsVisible;
        try
        {
            string title = SettingsDeclaration.Text("readPagePhoto");
            string? path;
            choosingLibraryFile = true;
            try
            {
                await Task.Yield();
                if (!Current())
                    return;
                path = LibraryFilePicker.Pick(this, ["jpg", "jpeg", "png"], null, button: title);
            }
            finally
            {
                choosingLibraryFile = false;
            }
            if (path is null || !Current())
                return;
            screenReading = reading;
            SetStatus(SettingsDeclaration.Text("readingScreenText"));
            var photo = new SoftwareBitmapSource();
            string text;
            var file = await StorageFile.GetFileFromPathAsync(path).AsTask(reading.Token);
            using (var stream = await file.OpenReadAsync().AsTask(reading.Token))
            {
                var lines = await ScreenSnip.RecognizeAsync(stream, reading.Token, async bitmap =>
                {
                    using var pixels = SoftwareBitmap.Convert(bitmap, BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied);
                    await photo.SetBitmapAsync(pixels).AsTask(reading.Token);
                });
                text = string.Join(Environment.NewLine, lines);
            }
            if (!Current())
                return;
            screenReading = null;
            SetStatus(shownState?.CountLabel ?? "");
            if (string.IsNullOrWhiteSpace(text))
            {
                SetStatus(SettingsDeclaration.Text("photoUnreadable"));
                return;
            }
            await ReviewPagePhotoAsync(title, photo, text);
        }
        catch (Exception) when (reading.IsCancellationRequested) { }
        catch (ScreenSnip.UnavailableException error)
        {
            if (Current())
                SetStatus(SettingsDeclaration.Text(error.Word == "ocrLanguage" ? "photoLanguage" : "photoUnreadable"));
        }
        catch (Exception error) when (IsShellError(error) || error is COMException or IOException or UnauthorizedAccessException)
        {
            if (Current())
                SetStatus(SettingsDeclaration.Text("photoUnreadable"));
        }
        finally
        {
            if (screenReading == reading)
                screenReading = null;
        }
    }

    private Task ReviewPagePhotoAsync(string title, SoftwareBitmapSource photo, string text)
    {
        var image = new ScrollViewer { Content = new Image { Source = photo }, Height = 135, ZoomMode = ZoomMode.Enabled };
        var hint = new TextBlock { Text = SettingsDeclaration.Text("photoCheck"), TextWrapping = TextWrapping.Wrap };
        var page = new TextBox { Header = SettingsDeclaration.Text("photoPage"), Text = PhotoWords(text) };
        var editor = new TextBox { Text = text, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap,
            Height = 150, IsSpellCheckEnabled = false, IsTextPredictionEnabled = false };
        AutomationProperties.SetName(editor, hint.Text);
        var body = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { image, hint, page, editor } };
        var dialog = new ContentDialog { Title = title, Content = new ScrollViewer { Content = body },
            CloseButtonText = SettingsDeclaration.Text("cancel"), PrimaryButtonText = SettingsDeclaration.Text("photoCopy") };
        dialog.PrimaryButtonClick += (_, args) =>
        {
            string quote = PhotoWords(editor.SelectedText.ReplaceLineEndings(Environment.NewLine), page.Text);
            if (quote.Length != 0 && Copying.Put(quote))
                return;
            args.Cancel = true;
            hint.Text = SettingsDeclaration.Text(quote.Length == 0 ? "photoInvalid" : "requestFailed");
            hint.StartBringIntoView();
        };
        return ShowReviewAsync(dialog);
    }

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct PhotoText(nint Data, nuint Length);

    [DllImport("ibis_native_ffi", ExactSpelling = true)]
    private static extern nuint ibis_native_page_photo(PhotoText text, PhotoText page, PhotoText prefix,
        [Out] byte[] output, nuint capacity);

    private static unsafe string PhotoWords(string text, string? page = null)
    {
        byte[] input = Encoding.UTF8.GetBytes(text);
        byte[] label = Encoding.UTF8.GetBytes(page ?? "");
        byte[] prefix = page is null ? [] : Encoding.UTF8.GetBytes(SettingsDeclaration.Text("photoPrefix"));
        var output = new byte[input.Length + prefix.Length + 96];
        fixed (byte* words = input, number = label, marker = prefix)
        {
            nuint length = ibis_native_page_photo(new((nint)words, (nuint)input.Length),
                new((nint)number, (nuint)label.Length), new((nint)marker, (nuint)prefix.Length), output, (nuint)output.Length);
            return Encoding.UTF8.GetString(output, 0, (int)length);
        }
    }
}
