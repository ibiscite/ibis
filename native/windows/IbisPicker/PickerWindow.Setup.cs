using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private WelcomeWindow? welcomeWindow;
    private SettingsWindow? settingsWindow;
    private DispatcherQueueTimer? settingsPoll;
    private SettingsResult? savedSettings;
    private string? settingsReadProblem;
    private bool summonPending;
    private bool preferencesChanged;

    internal void Summon(bool fromShortcut = false)
    {
        if (closing.IsCancellationRequested || summonPending)
            return;

        if (!EnsureEngine())
        {
            ShowPopup(fromShortcut);
            return;
        }

        summonPending = true;
        Enqueue(async client =>
        {
            try
            {
                var state = await client.ReadSettingsAsync(closing.Token);
                if (closing.IsCancellationRequested)
                    return;

                ConfirmSettings(state);
                if (state.Libraries.Length == 0)
                    ShowWelcome(fromShortcut);
                else
                    ShowSavedLibrary(fromShortcut);
            }
            catch (PickerRequestException refusal)
            {
                ShowSettingsReadProblem(refusal.Error.Text);
                ShowSavedLibrary(fromShortcut);
            }
            catch (Exception error) when (IsEngineError(error))
            {
                ShowSavedLibrary(fromShortcut);
                throw;
            }
            finally
            {
                summonPending = false;
            }
        });
    }

    private void ShowSavedLibrary(bool fromShortcut)
    {
        welcomeWindow?.Close();
        if (settingsWindow is { } settings)
            BringForward(settings, fromShortcut);
        else
            ShowPopup(fromShortcut);
    }

    private static void BringForward(Window window, bool fromShortcut)
    {
        window.Activate();
        if (fromShortcut)
            SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(window));
    }

    private void ShowWelcome(bool fromShortcut)
    {
        if (AppWindow.IsVisible)
            HidePopup();
        if (welcomeWindow is { } open)
        {
            BringForward(open, fromShortcut);
            return;
        }

        var window = new WelcomeWindow(SubmitSettingsChange, ReloadLibrary, shortcutRegistered, () =>
        {
            welcomeWindow?.Close();
            ShowPopup(forceForeground: true);
        });
        welcomeWindow = window;
        window.Closed += (_, _) =>
        {
            welcomeWindow = null;
            StopPollingWhenClosed();
        };
        UpdateSettingsRows();
        BringForward(window, fromShortcut);
        StartPollingSettings();
    }

    private void OpenSettings(Control? origin = null)
    {
        if (closing.IsCancellationRequested)
            return;
        if (settingsWindow is { } open)
        {
            open.Activate();
            return;
        }

        Control? returnFocus = AppWindow.IsVisible ? origin : null;
        var window = new SettingsWindow(SubmitSettingsChange, ReloadLibrary, shortcutRegistered);
        settingsWindow = window;
        window.Activated += (_, args) =>
        {
            if (args.WindowActivationState == WindowActivationState.Deactivated)
                dispatcher.TryEnqueue(HideIfInactive);
        };
        window.Closed += (_, _) =>
        {
            settingsWindow = null;
            StopPollingWhenClosed();
            if (closing.IsCancellationRequested)
                return;

            bool reopen = AppWindow.IsVisible && preferencesChanged;
            preferencesChanged = false;
            if (returnFocus is null)
            {
                if (!AppWindow.IsVisible)
                    welcomeWindow?.Activate();
                return;
            }

            ShowPopup();
            if (reopen && engine is not null)
                OpenForTarget();
            dispatcher.TryEnqueue(() =>
            {
                if (!closing.IsCancellationRequested && settingsWindow is null && !returnFocus.Focus(FocusState.Programmatic))
                    FocusPicker();
            });
        };
        UpdateSettingsRows();
        window.Activate();
        StartPollingSettings();
    }

    private void StartPollingSettings()
    {
        if (settingsPoll is null)
        {
            settingsPoll = dispatcher.CreateTimer();
            settingsPoll.Interval = TimeSpan.FromSeconds(2);
            settingsPoll.Tick += (_, _) =>
            {
                if (!running)
                    ReadSettings();
            };
        }
        if (!settingsPoll.IsRunning)
            settingsPoll.Start();
        ReadSettings();
    }

    private void StopPollingWhenClosed()
    {
        if (welcomeWindow is null && settingsWindow is null)
            settingsPoll?.Stop();
    }

    private void CloseSetupWindows()
    {
        settingsPoll?.Stop();
        welcomeWindow?.Close();
        settingsWindow?.Close();
    }

    private void ReadSettings()
    {
        if (EnsureEngine())
            Enqueue(client => ReadSetupSettings(client, discover: true));
    }

    private async Task ReadSetupSettings(PickerEngine client, bool discover = false)
    {
        try
        {
            ConfirmSettings(await client.ReadSettingsAsync(closing.Token, discover), discovered: discover);
        }
        catch (PickerRequestException refusal)
        {
            ShowSettingsReadProblem(refusal.Error.Text);
        }
    }

    private void ConfirmSettings(SettingsResult state, bool discovered = false)
    {
        if (closing.IsCancellationRequested)
            return;
        savedSettings = state;
        if (settingsReadProblem is not null)
        {
            settingsReadProblem = null;
            settingsWindow?.Rows.ShowProblem(null);
            welcomeWindow?.Rows.ShowProblem(null);
        }
        UpdateSettingsRows(discovered);
    }

    private void UpdateSettingsRows(bool discovered = false)
    {
        bool canEdit = !opening && engine is not null && settingsReadProblem is null;
        settingsWindow?.Rows.Show(savedSettings, canEdit, engine is not null, discovered);
        welcomeWindow?.Rows.Show(savedSettings, canEdit, engine is not null, discovered);
        if (savedSettings is { } state)
            settingsWindow?.ShowVersion(state);
    }

    private void ShowSettingsReadProblem(string? problem)
    {
        settingsReadProblem = problem;
        settingsWindow?.Rows.ShowProblem(problem);
        welcomeWindow?.Rows.ShowProblem(problem);
        UpdateSettingsRows();
    }

    private void SubmitSettingsChange(SettingsRows origin, SettingsChangeRequest request)
    {
        if (request is SettingsChangeRequestSet && ReferenceEquals(settingsWindow?.Rows, origin))
            preferencesChanged = true;
        Enqueue(async client =>
        {
            string? problem = null;
            try
            {
                var state = await client.ChangeSettingsAsync(request, closing.Token);
                ConfirmSettings(state);
                if (request is not SettingsChangeRequestSet && !closing.IsCancellationRequested)
                {
                    BeginLibraryOpen();
                    await OpenLibrary(client, initial: false);
                }
            }
            catch (PickerRequestException refusal)
            {
                problem = refusal.Error.Text;
            }
            finally
            {
                origin.Complete(request, problem);
            }
        });
    }
}
