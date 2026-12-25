using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>Settings and Welcome use the same engine controls. Only the app owns the Word server.</summary>
internal static class IntegrationCards
{
    internal static async Task<IntegrationResult> Ask(IntegrationAction action)
    {
        try
        {
            using var engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                interfaceLanguage: SettingsDeclaration.Language);
            return await engine.SystemIntegrationAsync(new(action, SettingsDeclaration.Language), CancellationToken.None);
        }
        catch (PickerRequestException refusal)
        {
            return new IntegrationResult(Status: refusal.Error.Text, Vaults: []);
        }
        catch (Exception error) when (error is IOException or System.ComponentModel.Win32Exception
            or OperationCanceledException or System.Text.Json.JsonException or UnauthorizedAccessException)
        {
            return new IntegrationResult(Status: SettingsDeclaration.Text("requestFailed"), Vaults: []);
        }
    }

    internal static Button Card(SettingsCard card, Window window, string label, string helpLine, IntegrationAction read)
    {
        var help = new TextBlock { Text = helpLine, TextWrapping = TextWrapping.Wrap };
        var state = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var button = new Button { Visibility = Visibility.Collapsed };
        AutomationProperties.SetName(button, label);
        bool busy = false;
        IntegrationButton? due = null;

        async Task Show(IntegrationButton? chosen = null)
        {
            if (busy)
                return;
            busy = true;
            button.IsEnabled = false;
            if (chosen?.Progress is { } progress)
                state.Text = progress;
            switch (chosen?.Before)
            {
                case WordEffect.StopServer: WordPane.StopServer(); break;
                case WordEffect.RestartServer: WordPane.RestartServer(); break;
            }
            if (chosen?.Open is { } page && !await PickerWindow.LaunchAsync(page))
            {
                state.Text = SettingsDeclaration.Text("requestFailed");
                button.IsEnabled = true;
                busy = false;
                return;
            }
            var result = await Ask(chosen?.Action ?? read);
            if (result.WordServer == WordServerChange.Stop)
                WordPane.StopServer();
            if (result.WordServer == WordServerChange.Start)
            {
                await WordPane.StartAndWaitAsync();
                var refreshed = await Ask(read);
                result = refreshed with { Problem = result.Problem ?? refreshed.Problem };
            }
            state.Text = result.Problem is { } problem ? $"{result.Status}\n{problem}" : result.Status;
            due = result.Button;
            button.Content = due?.Label;
            AutomationProperties.SetName(button, due?.Label ?? label);
            button.Visibility = due is null ? Visibility.Collapsed : Visibility.Visible;
            button.IsEnabled = true;
            busy = false;
        }

        button.Click += async (_, _) => await Show(due);
        card.Loaded += async (_, _) => await Show();
        void Activated(object sender, WindowActivatedEventArgs args)
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated && card.IsLoaded)
                _ = Show();
        }
        window.Activated += Activated;
        window.Closed += (_, _) => window.Activated -= Activated;
        card.Description = new StackPanel { Spacing = DesignTokens.GapTight, Children = { help, state } };
        card.Content = button;
        return button;
    }
}
