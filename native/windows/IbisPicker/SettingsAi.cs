using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

internal sealed class SettingsAiPane
{
    internal StackPanel View { get; } = new() { Spacing = 4 };
    internal Button Refresh { get; } = new() { Content = Text("ai-apps-refresh") };
    private readonly StackPanel rows = new() { Spacing = 4 };
    private readonly SettingsCard header;
    private readonly string help;
    private bool busy;

    internal SettingsAiPane(SettingsRow row)
    {
        help = Text(row.HelpLine);
        header = new SettingsCard { Header = Text(row.Label), Description = help, Content = Refresh };
        View.Children.Add(header);
        View.Children.Add(rows);
        View.Loaded += async (_, _) => await Show();
        Refresh.Click += async (_, _) => await Show();
    }

    private async Task Show(SettingsAiChangeRequest? change = null)
    {
        if (busy)
            return;
        busy = true;
        Refresh.IsEnabled = false;
        foreach (var card in rows.Children.OfType<SettingsCard>())
            if (card.Content is Button button)
                button.IsEnabled = false;
        header.Description = Text("ai-apps-checking");

        SettingsAiResult? result = null;
        string? problem = null;
        try
        {
            result = await Send(change);
        }
        catch (Exception error) when (EngineError(error))
        {
            problem = error is PickerRequestException refusal ? refusal.Error.Text :
                Text(change is null ? "ai-apps-read-failed" : "ai-apps-change-failed");
            if (change is not null)
            {
                // The engine may already have saved the change.
                try { result = await Send(null); }
                catch (Exception readError) when (EngineError(readError)) { }
            }
        }
        finally
        {
            busy = false;
            Refresh.IsEnabled = true;
        }
        Render(result, problem);
    }

    private void Render(SettingsAiResult? result, string? problem)
    {
        rows.Children.Clear();
        header.Description = problem ?? result?.Outcome ?? help;
        if (result is null)
            return;
        if (result.Apps.Length == 0)
            rows.Children.Add(new SettingsCard { Header = Text("ai-apps-empty") });
        foreach (var app in result.Apps)
        {
            var card = new SettingsCard
            {
                Header = app.Name,
                Description = app.Preview is { } preview ? app.Status + "\n" + preview : app.Status,
            };
            if (app.Action is { } action)
            {
                var button = new Button { Content = action.Label };
                AutomationProperties.SetName(button, $"{action.Label} · {app.Name}");
                button.Click += async (_, _) => await Show(action.Request);
                card.Content = button;
            }
            rows.Children.Add(card);
        }
        var copy = new Button { Content = Text("ai-apps-copy"), IsEnabled = result.Setup is not null };
        var manual = new SettingsCard
        {
            Header = Text("ai-apps-manual-setup"),
            Description = Text(result.Setup is null ? "ai-apps-setup-unavailable" : "ai-apps-setup-description"),
            Content = copy,
        };
        if (result.Setup is { } setup)
            copy.Click += (_, _) =>
            {
                try
                {
                    var data = new DataPackage();
                    data.SetText(setup);
                    Clipboard.SetContent(data);
                    manual.Description = Text("ai-apps-copied");
                }
                catch (Exception error) when (error is COMException or UnauthorizedAccessException)
                {
                    manual.Description = Text("ai-apps-copy-failed");
                }
            };
        rows.Children.Add(manual);
    }

    private static async Task<SettingsAiResult> Send(SettingsAiChangeRequest? change)
    {
        using var engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true);
        return await engine.AiSettingsAsync(change, CancellationToken.None);
    }

    private static bool EngineError(Exception error) =>
        error is IOException or Win32Exception or OperationCanceledException or JsonException;

    private static string Text(string id) => SettingsDeclaration.Text(id);
}
