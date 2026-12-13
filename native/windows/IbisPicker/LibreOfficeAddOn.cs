using System.Diagnostics;
using System.Text.Json;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>
/// The Ibis add-on in LibreOffice: its state in the engine's words, and Add to LibreOffice while it
/// is due. The bundled <c>ibis libreoffice</c> does the work, so nobody needs a terminal: setup hands
/// the add-on to LibreOffice, which asks the person before installing it.
/// </summary>
internal static class LibreOfficeAddOn
{
    private static readonly string Program = System.IO.Path.Combine(AppContext.BaseDirectory, "ibis.exe");

    private static string Text(string id) => SettingsDeclaration.Text(id);

    internal static Button Card(SettingsCard card, Window window, string label, string helpLine,
        SettingsStatusState[] states)
    {
        // The state line sits under the description, where it wraps, as the Word pane's does.
        var help = new TextBlock { Text = helpLine, TextWrapping = TextWrapping.Wrap };
        var state = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var action = new Button { Visibility = Visibility.Collapsed };
        AutomationProperties.SetName(action, label);
        bool busy = false;

        async Task Ask(string argument)
        {
            if (busy)
                return;
            busy = true;
            action.IsEnabled = false;
            var (shown, problem) = await RunAsync(argument);
            busy = false;
            action.IsEnabled = true;
            var found = states.FirstOrDefault(candidate => candidate.Id == shown)
                ?? states.First(candidate => candidate.Id == "needed");
            state.Text = problem is { Length: > 0 } ? $"{Text(found.Text)}\n{problem}" : Text(found.Text);
            action.Content = found.Action is { } due ? Text(due.Label) : null;
            action.Visibility = found.Action is null ? Visibility.Collapsed : Visibility.Visible;
        }

        action.Click += async (_, _) => await Ask("setup");
        // Read when the page shows, and again when Settings comes back to the front, as after
        // LibreOffice's own prompt.
        card.Loaded += async (_, _) => await Ask("status");
        void Activated(object sender, WindowActivatedEventArgs args)
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated && card.IsLoaded)
                _ = Ask("status");
        }
        window.Activated += Activated;
        window.Closed += (_, _) => window.Activated -= Activated;
        card.Description = new StackPanel { Spacing = DesignTokens.GapTight, Children = { help, state } };
        card.Content = action;
        return action;
    }

    /// <summary>The state <c>ibis --json libreoffice ARGUMENT</c> names, or the command's reason.</summary>
    private static async Task<(string? State, string? Problem)> RunAsync(string argument)
    {
        try
        {
            var start = new ProcessStartInfo(Program)
            {
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            foreach (string part in new[] { "--json", "libreoffice", argument })
                start.ArgumentList.Add(part);
            using var process = Process.Start(start);
            if (process is null)
                return (null, "");
            process.StandardInput.Close();
            var output = process.StandardOutput.ReadToEndAsync();
            var errors = process.StandardError.ReadToEndAsync();
            await process.WaitForExitAsync();
            if (process.ExitCode != 0)
            {
                // The command words its reason in English (decision 0080), so it stays a detail under ours.
                string? last = (await errors).Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
                    .LastOrDefault();
                return (null, last is null ? "" : last.StartsWith("ibis: ", StringComparison.Ordinal) ? last[6..] : last);
            }
            using var document = JsonDocument.Parse(await output);
            return (document.RootElement.TryGetProperty("state", out var state) ? state.GetString() : null, null);
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or IOException
            or InvalidOperationException or JsonException)
        {
            return (null, "");
        }
    }
}
