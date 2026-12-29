using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System.Diagnostics;
using System.Text.Json;

namespace IbisPicker;

internal static class GoogleDocs
{
    private static readonly JsonSerializerOptions Wire = new(JsonSerializerDefaults.Web);
    private sealed record Notice(string Id, string Title, string Detail, string Allow, string Cancel);

    private static bool running;

    // The listener ends by itself where Google Docs is turned off.
    internal static async Task ServeAsync()
    {
        if (running || WindowsLoginItem.TestProfile)
            return;
        running = true;
        var start = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "ibis.exe"))
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8,
            ArgumentList = { "gdocs", "serve", "--language", LanguageConverter.Wire(SettingsDeclaration.Language) },
        };
        try
        {
            using var server = Process.Start(start);
            if (server is null) return;
            using var input = server.StandardInput;
            while (await server.StandardOutput.ReadLineAsync() is { } line)
            {
                if (JsonSerializer.Deserialize<Notice>(line, Wire) is not { } prompt)
                    break;
                var window = new Window { Title = SettingsDeclaration.Text("settings-google-docs") };
                var panel = new Grid();
                window.Content = panel;
                window.AppWindow.Resize(new Windows.Graphics.SizeInt32(520, 340));
                window.Activate();
                var notice = new ContentDialog
                {
                    XamlRoot = panel.XamlRoot,
                    FlowDirection = SettingsDeclaration.Flow,
                    Title = prompt.Title,
                    Content = prompt.Detail,
                    PrimaryButtonText = prompt.Allow,
                    CloseButtonText = prompt.Cancel,
                    DefaultButton = ContentDialogButton.Close,
                };
                try
                {
                    var allow = await notice.ShowAsync() == ContentDialogResult.Primary;
                    await input.WriteLineAsync(JsonSerializer.Serialize(new { id = prompt.Id, allow }));
                }
                finally { window.Close(); }
            }
        }
        catch (Exception error) when (error is IOException or InvalidOperationException or JsonException
            or System.ComponentModel.Win32Exception or System.Runtime.InteropServices.COMException)
        {
            // A stopped server or closed dialog gives no permission.
        }
        finally { running = false; }
    }
}
