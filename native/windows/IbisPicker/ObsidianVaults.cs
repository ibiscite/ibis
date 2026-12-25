using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

internal static class ObsidianVaults
{
    private static string Text(string id) => SettingsDeclaration.Text(id);

    /// <summary>Settings' Obsidian card: it opens the vaults, read only when the person looks.</summary>
    internal static Button Card(SettingsCard card, Window window, string label, string helpLine, Action<Func<Task>> runDialog)
    {
        // A card with no control is left out of the page, so the vaults open from a button,
        // as Microsoft Word's details do on the same page.
        var open = new Button { Content = Text("settings-connection-open") };
        AutomationProperties.SetName(open, Text("settings-connection-open"));
        open.Click += (_, _) => runDialog(() => Open(window, label, helpLine));
        card.Content = open;
        return open;
    }

    private static async Task Open(Window window, string label, string helpLine)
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
            Content = new ScrollViewer { Content = new StackPanel { Children = { help, list } } },
            // A dialog closes with Done, as Windows Settings' own dialogs do.
            CloseButtonText = Text("settings-welcome-finish"),
            DefaultButton = ContentDialogButton.Close,
        };
        var shown = new Shown(list);
        _ = shown.Ask(new IntegrationActionObsidianStatus());
        await dialog.ShowAsync();
    }

    private sealed class Shown(StackPanel list)
    {
        internal async Task Ask(IntegrationAction action)
        {
            if (!list.IsHitTestVisible)
                return;
            list.IsHitTestVisible = false;
            foreach (var child in list.Children.OfType<Control>())
                child.IsEnabled = false;
            var result = await IntegrationCards.Ask(action);
            list.Children.Clear();
            list.IsHitTestVisible = true;
            foreach (var line in new[] { result.Problem, result.Status })
                if (!string.IsNullOrEmpty(line))
                    list.Children.Add(new TextBlock { Text = line, TextWrapping = TextWrapping.Wrap });
            foreach (var vault in result.Vaults)
            {
                var card = new SettingsCard { Header = vault.Name, Description = $"{vault.Path}\n{vault.Status}" };
                // A dialog is narrower than Settings: keep the switch beside the name, never under it.
                card.Resources["SettingsCardWrapThreshold"] = 0d;
                card.Resources["SettingsCardWrapNoIconThreshold"] = 0d;
                ToolTipService.SetToolTip(card, vault.Path);
                var toggle = new ToggleSwitch { IsOn = vault.Installed, OnContent = "", OffContent = "", MinWidth = 0 };
                AutomationProperties.SetName(toggle, vault.Name);
                toggle.Toggled += (_, _) => _ = Ask(vault.Toggle);
                if (vault.Update is { } due)
                {
                    var update = new Button { Content = due.Label, VerticalAlignment = VerticalAlignment.Center };
                    AutomationProperties.SetName(update, $"{due.Label} {vault.Name}");
                    update.Click += (_, _) => _ = Ask(due.Action);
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
}
