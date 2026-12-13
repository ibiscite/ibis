using System.Diagnostics;
using System.Text.Json;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>
/// The Ibis plugin in Obsidian's vaults, as the Mac's Citing pane and GNOME's Settings have it:
/// one line per vault Obsidian lists, a switch that puts the plugin in or takes it out, and
/// Update for an old copy. The bundled <c>ibis obsidian</c> does the work, so nobody needs a
/// terminal; this only draws its answers.
/// </summary>
internal static class ObsidianVaults
{
    private static readonly string Program = System.IO.Path.Combine(AppContext.BaseDirectory, "ibis.exe");

    private static string Text(string id) => SettingsDeclaration.Text(id);

    /// <summary>One vault as <c>ibis --json obsidian status</c> lists it.</summary>
    private sealed record Vault(string Path, bool Installed, bool Current, bool Enabled)
    {
        /// <summary>The declared state: an old plugin waits for an update, and one Obsidian turned off says so.</summary>
        internal string State => (Installed, Current, Enabled) switch
        {
            (false, _, _) => "off",
            (true, false, _) => "outdated",
            (true, true, true) => "on",
            _ => "disabled",
        };

        internal string Name =>
            System.IO.Path.GetFileName(Path.TrimEnd('\\', '/')) is { Length: > 0 } name ? name : Path;
    }

    /// <summary>Settings' Obsidian card: it opens the vaults, read only when the person looks.</summary>
    internal static Button Card(SettingsCard card, Window window, string label, string helpLine,
        SettingsStatusState[] states)
    {
        // A card with no control is left out of the page, so the vaults open from a button,
        // as Microsoft Word's details do on the same page.
        var open = new Button { Content = Text("settings-connection-open") };
        AutomationProperties.SetName(open, Text("settings-connection-open"));
        open.Click += (_, _) => Open(window, label, helpLine, states);
        card.Content = open;
        return open;
    }

    private static async void Open(Window window, string label, string helpLine, SettingsStatusState[] states)
    {
        if (window.Content is not FrameworkElement { XamlRoot: { } root } content)
            return;
        var list = new StackPanel { Spacing = DesignTokens.GapTight };
        var help = new TextBlock { Text = helpLine, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 0, DesignTokens.GapRelated) };
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            RequestedTheme = content.ActualTheme,
            FlowDirection = SettingsDeclaration.Flow,
            Title = label,
            Content = new StackPanel { Children = { help, list } },
            // A dialog closes with Done, as Windows Settings' own dialogs do.
            CloseButtonText = Text(SettingsDeclaration.Onboarding.Done),
            DefaultButton = ContentDialogButton.Close,
        };
        var shown = new Shown(list, states.ToDictionary(state => state.Id, state => Text(state.Text)));
        _ = shown.Ask(["status"], null);
        await dialog.ShowAsync();
    }

    private sealed class Shown(StackPanel list, Dictionary<string, string> states)
    {
        private readonly List<Control> controls = [];
        /// <summary>What happened to a vault last, by its path: reopen it, or why it failed.</summary>
        private readonly Dictionary<string, string> notes = [];
        private bool busy;

        /// <summary>
        /// Runs the command, then draws the vaults it lists. <paramref name="vault"/> is the one a
        /// setup, removal or update is for, noted with its outcome.
        /// </summary>
        internal async Task Ask(string[] arguments, (string Path, bool On)? vault)
        {
            if (busy)
                return;
            busy = true;
            foreach (var control in controls)
                control.IsEnabled = false;
            var (vaults, reason) = await RunAsync(arguments);
            busy = false;
            if (vault is { } changed)
            {
                notes.Remove(changed.Path);
                if (reason is not null)
                    notes[changed.Path] = Failed(reason);
                else if (changed.On)
                    notes[changed.Path] = Text("settings-obsidian-reopen");
                // A setup or removal answers without the list: read it again.
                await Ask(["status"], null);
                return;
            }
            if (vaults is null)
            {
                Draw([], Failed(reason ?? ""));
                return;
            }
            Draw(vaults, vaults.Length == 0 ? Text("settings-obsidian-none") : null);
        }

        private void Draw(Vault[] vaults, string? empty)
        {
            list.Children.Clear();
            controls.Clear();
            if (empty is not null)
                list.Children.Add(new TextBlock { Text = empty, TextWrapping = TextWrapping.Wrap });
            foreach (var vault in vaults)
            {
                string state = states.GetValueOrDefault(vault.State, "");
                string description = notes.TryGetValue(vault.Path, out var note) ? $"{state}\n{note}" : state;
                var card = new SettingsCard { Header = vault.Name, Description = description };
                // A dialog is narrower than Settings: keep the switch beside the name, never under it.
                card.Resources["SettingsCardWrapThreshold"] = 0d;
                card.Resources["SettingsCardWrapNoIconThreshold"] = 0d;
                ToolTipService.SetToolTip(card, vault.Path);
                var toggle = new ToggleSwitch { IsOn = vault.Installed, OnContent = "", OffContent = "", MinWidth = 0 };
                AutomationProperties.SetName(toggle, vault.Name);
                toggle.Toggled += (_, _) =>
                    _ = Ask([toggle.IsOn ? "setup" : "remove", "--vault", vault.Path], (vault.Path, toggle.IsOn));
                controls.Add(toggle);
                if (vault.Installed && !vault.Current)
                {
                    var update = new Button { Content = Text("settings-obsidian-update"), VerticalAlignment = VerticalAlignment.Center };
                    AutomationProperties.SetName(update, $"{Text("settings-obsidian-update")} {vault.Name}");
                    update.Click += (_, _) => _ = Ask(["update"], (vault.Path, false));
                    controls.Add(update);
                    card.Content = new StackPanel
                    {
                        Orientation = Orientation.Horizontal,
                        Spacing = DesignTokens.GapGroup,
                        Children = { update, toggle },
                    };
                }
                else
                {
                    card.Content = toggle;
                }
                list.Children.Add(card);
            }
        }
    }

    /// <summary>Why a vault could not change, with the command's own reason beneath.</summary>
    private static string Failed(string reason) =>
        reason.Length == 0 ? Text("settings-obsidian-failed") : $"{Text("settings-obsidian-failed")}\n{reason}";

    private static Vault[] Parse(string output)
    {
        try
        {
            using var document = JsonDocument.Parse(output);
            if (!document.RootElement.TryGetProperty("vaults", out var vaults) || vaults.ValueKind != JsonValueKind.Array)
                return [];
            return vaults.EnumerateArray()
                .Select(vault => new Vault(
                    vault.TryGetProperty("path", out var path) && path.ValueKind == JsonValueKind.String ? path.GetString()! : "",
                    Flag(vault, "installed"), Flag(vault, "current"), Flag(vault, "enabled")))
                .Where(vault => vault.Path.Length > 0)
                .ToArray();
        }
        catch (JsonException)
        {
            return [];
        }

        static bool Flag(JsonElement vault, string name) =>
            vault.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.True;
    }

    /// <summary>
    /// What <c>ibis --json obsidian ARGS</c> answered: the vaults, or the command's reason. The
    /// command words its reason in English (decision 0080), so it stays a detail under ours.
    /// </summary>
    private static async Task<(Vault[]? Vaults, string? Reason)> RunAsync(string[] arguments)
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
            start.ArgumentList.Add("--json");
            start.ArgumentList.Add("obsidian");
            foreach (string argument in arguments)
                start.ArgumentList.Add(argument);
            using var process = Process.Start(start);
            if (process is null)
                return (null, "");
            process.StandardInput.Close();
            var output = process.StandardOutput.ReadToEndAsync();
            var errors = process.StandardError.ReadToEndAsync();
            await process.WaitForExitAsync();
            if (process.ExitCode != 0)
            {
                string? last = (await errors).Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
                    .LastOrDefault();
                return (null, last is null ? "" : last.StartsWith("ibis: ", StringComparison.Ordinal) ? last[6..] : last);
            }
            return (Parse(await output), null);
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or IOException or InvalidOperationException)
        {
            return (null, "");
        }
    }
}
