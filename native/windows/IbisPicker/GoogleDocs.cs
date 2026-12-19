using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System.Diagnostics;
using System.Text.Json;

namespace IbisPicker;

internal static class GoogleDocs
{
    // Until there is a published deployment, only a pinned test origin starts the listener.
    internal static async Task ServeAsync()
    {
        if (string.IsNullOrEmpty(Environment.GetEnvironmentVariable("IBIS_GOOGLE_DOCS_ORIGIN")))
            return;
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
            while (await server.StandardOutput.ReadLineAsync() is { } line)
            {
                using var json = JsonDocument.Parse(line);
                string PairingField(string key) => json.RootElement.GetProperty(key).GetString()!;
                var window = new Window { Title = SettingsDeclaration.Text("settings-google-docs") };
                var panel = new Grid();
                window.Content = panel;
                window.AppWindow.Resize(new Windows.Graphics.SizeInt32(520, 340));
                window.Activate();
                var notice = new ContentDialog
                {
                    XamlRoot = panel.XamlRoot,
                    Title = PairingField("title"),
                    Content = PairingField("origin"),
                    PrimaryButtonText = PairingField("allow"),
                    CloseButtonText = PairingField("cancel"),
                    DefaultButton = ContentDialogButton.Close,
                };
                var allow = await notice.ShowAsync() == ContentDialogResult.Primary;
                window.Close();
                await server.StandardInput.WriteLineAsync(JsonSerializer.Serialize(new { id = PairingField("id"), allow }));
            }
        }
        catch (Exception error) when (error is IOException or InvalidOperationException or JsonException
            or System.ComponentModel.Win32Exception or System.Runtime.InteropServices.COMException)
        {
            // A stopped server or closed dialog gives no permission.
        }
    }
}
