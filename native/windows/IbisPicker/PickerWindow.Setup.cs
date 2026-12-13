using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private WelcomeWindow? welcomeWindow;
    private SettingsWindow? settingsWindow;
    private DispatcherQueueTimer? settingsPoll;
    private SettingsResult? savedSettings;
    private ulong toldNewerSettings;
    private string? settingsReadProblem;
    private bool summonPending;
    private bool preferencesChanged;
    private bool choosingLibraryFile;

    private SettingsLibrary? MissingLibrary => savedSettings?.Libraries.FirstOrDefault() is
        { Fix.Id: PickerFix.LocateLibrary, File: not null } library ? library : null;

    internal void Summon(bool fromShortcut = false, bool forceForeground = false)
    {
        if (closing.IsCancellationRequested || summonPending || choosingLibraryFile ||
            (screenSearch is not null && ScreenSnip.IsSnippingWindow(GetForegroundWindow())))
            return;
        CancelScreenSearch();
        forceForeground |= fromShortcut;
        if (welcomeWindow is { } welcome)
        {
            // Welcome's practice pages: the real shortcut opens the practice picker over sample papers.
            if (fromShortcut && welcome.WaitingForShortcut)
            {
                welcome.PracticeOpened();
                WelcomePractice();
            }
            else
                BringForward(welcome, forceForeground);
            return;
        }

        if (!EnsureEngine())
        {
            ShowPopup(forceForeground);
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
                    ShowWelcome(forceForeground);
                else
                    ShowSavedLibrary(forceForeground);
            }
            catch (PickerRequestException refusal)
            {
                ShowSettingsReadProblem(refusal.Error.Text);
                ShowSavedLibrary(forceForeground);
            }
            catch (Exception error) when (IsEngineError(error))
            {
                ShowSavedLibrary(forceForeground);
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

        var window = new WelcomeWindow(SubmitSettingsChange, ChooseLibraryFile, ReloadLibrary, OpeningHost, WelcomePractice, ShowZoteroWeb);
        welcomeWindow = window;
        ApplyAppearance(window);
        window.Closed += (_, _) => welcomeWindow = null;
        UpdateSettingsRows();
        BringForward(window, fromShortcut);
        ReadSettings(discover: true);
    }

    private void OpenSettings(Control? origin = null)
    {
        if (closing.IsCancellationRequested)
            return;
        CancelScreenSearch();
        if (settingsWindow is { } open)
        {
            open.Activate();
            return;
        }

        Control? returnFocus = AppWindow.IsVisible ? origin : null;
        var window = new SettingsWindow(SubmitSettingsChange, ChooseLibraryFile, ReloadLibrary, OpeningHost, SearchSettings, OpenSettingsFile,
            CopyDiagnostics, saved => ConfirmSettings(saved));
        window.ShowPreviewKeys(previewKeys);
        window.Rows.Quit = Close;
        settingsWindow = window;
        ApplyAppearance(window);
        window.Activated += (_, args) =>
        {
            if (args.WindowActivationState == WindowActivationState.Deactivated)
                dispatcher.TryEnqueue(HideIfInactive);
        };
        window.Closed += (_, _) =>
        {
            settingsWindow = null;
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
                OpenForTarget(summoned: false);
            dispatcher.TryEnqueue(() =>
            {
                if (!closing.IsCancellationRequested && settingsWindow is null && !returnFocus.Focus(FocusState.Programmatic))
                    FocusPicker();
            });
        };
        UpdateSettingsRows();
        window.Activate();
        ReadSettings(discover: true);
    }

    private void StartPollingSettings()
    {
        settingsPoll = dispatcher.CreateTimer();
        settingsPoll.Interval = TimeSpan.FromSeconds(2);
        settingsPoll.Tick += (_, _) =>
        {
            IbisWindow.ReleaseCopiedPack();
            if (!running)
                ReadSettings(discover: welcomeWindow is not null || settingsWindow is not null);
        };
        settingsPoll.Start();
    }

    private void CloseSetupWindows()
    {
        settingsPoll?.Stop();
        IbisWindow.ReleaseCopiedPack(exiting: true);
        welcomeWindow?.Close();
        settingsWindow?.Close();
        ibisWindow?.Close();
    }

    private void ReadSettings(bool discover)
    {
        if (EnsureEngine())
            Enqueue(async client =>
            {
                await ReadSetupSettings(client, discover);
                if (notificationArea is { } tray && !AppWindow.IsVisible && !closing.IsCancellationRequested)
                    await RefreshTrayAsync(client, tray);
                if (!closing.IsCancellationRequested && !opening && !choosingLibraryFile && AppWindow.IsVisible &&
                    settingsReadProblem is null && openedLibrary is { File: { } file } opened &&
                    savedSettings?.Libraries.FirstOrDefault() is { } saved && saved.File == file &&
                    saved.Missing != (opened.Condition == PickerLibraryCondition.Missing))
                {
                    BeginLibraryOpen();
                    await OpenLibrary(client, reload: true, summoned: false);
                }
            });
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

    private async Task<SettingsHit[]?> SearchSettings(string query)
    {
        if (engine is null || closing.IsCancellationRequested)
            return null;

        var found = new TaskCompletionSource<SettingsHit[]?>(TaskCreationOptions.RunContinuationsAsynchronously);
        Enqueue(async client =>
        {
            try
            {
                found.TrySetResult((await client.SearchSettingsAsync(query, closing.Token)).Hits);
            }
            catch (PickerRequestException)
            {
                // A refused search has no results.
            }
            finally
            {
                found.TrySetResult(null);
            }
        });
        try
        {
            return await found.Task.WaitAsync(TimeSpan.FromMilliseconds(EngineMethods.SettingsSearch.DeadlineMs), closing.Token);
        }
        catch (Exception error) when (error is TimeoutException or OperationCanceledException)
        {
            return null;
        }
    }

    private Appearance appearanceChoice = Appearance.System;

    /// <summary>Light, Dark or the system's choice, for the picker and its windows.</summary>
    private void SetAppearance(Appearance choice)
    {
        if (appearanceChoice == choice)
            return;
        appearanceChoice = choice;
        ApplyAppearance(this);
        if (settingsWindow is { } settings)
            ApplyAppearance(settings);
        if (welcomeWindow is { } welcome)
            ApplyAppearance(welcome);
        if (ibisWindow is { } ibis)
            ApplyAppearance(ibis);
    }

    /// <summary>Settings > Accent, for the picker and its windows.</summary>
    private void SetAccent(Accent choice)
    {
        if (Application.Current is not App app || !app.UseAccent(choice))
            return;
        // Theme brushes read the accent again only when the theme changes, so each window flips and back.
        foreach (var window in new Window?[] { this, settingsWindow, welcomeWindow })
            if (window?.Content is FrameworkElement root)
            {
                var requested = root.RequestedTheme;
                root.RequestedTheme = root.ActualTheme == ElementTheme.Dark ? ElementTheme.Light : ElementTheme.Dark;
                root.RequestedTheme = requested;
            }
    }

    private void ApplyAppearance(Window window)
    {
        if (window.Content is FrameworkElement root)
            root.RequestedTheme = appearanceChoice switch
            {
                Appearance.Light => ElementTheme.Light,
                Appearance.Dark => ElementTheme.Dark,
                _ => ElementTheme.Default,
            };
        if (AppWindowTitleBar.IsCustomizationSupported())
            window.AppWindow.TitleBar.PreferredTheme = appearanceChoice switch
            {
                Appearance.Light => TitleBarTheme.Light,
                Appearance.Dark => TitleBarTheme.Dark,
                _ => TitleBarTheme.UseDefaultAppMode,
            };
    }

    private void ConfirmSettings(SettingsResult state, bool discovered = false)
    {
        if (closing.IsCancellationRequested)
            return;
        savedSettings = state;
        SetAppearance(state.Preferences.Appearance);
        SetAccent(state.Preferences.Accent);
        ApplyLook(state.Preferences.TextSize, state.Preferences.Density, state.Preferences.PickerSize);
        showItemType = state.Preferences.ShowItemType;
        if (previewPanel != state.Preferences.PreviewPanel)
        {
            previewPanel = state.Preferences.PreviewPanel;
            peekOverride = null;
            UpdatePeek();
        }
        UseOpeningShortcut(state.Shortcut ?? OpeningShortcut.Default);
        if (settingsReadProblem is not null)
        {
            settingsReadProblem = null;
            settingsWindow?.Rows.ShowProblem(null);
            welcomeWindow?.Rows.ShowProblem(null);
        }
        UpdateSettingsRows(discovered);
        TellNewerSettings(state);
    }

    // Newer settings in the backup folder are only offered, never applied: say so
    // once per saved copy, and the Backup folder page shows the before/after list.
    private void TellNewerSettings(SettingsResult state)
    {
        if (state.BackupFolder?.Offer is not { } offer || offer.SavedAt == toldNewerSettings)
            return;
        toldNewerSettings = offer.SavedAt;
        notificationArea?.Notify(offer.Text);
    }

    private void UpdateSettingsRows(bool discovered = false)
    {
        bool canEdit = !opening && !choosingLibraryFile && engine is not null && settingsReadProblem is null;
        if (notificationArea is { } area)
            area.FindLibraryLabel = engine is not null && MissingLibrary is { } missing
                ? SettingsDeclaration.Text("findLibrary").Replace("{IBIS_VALUE}", missing.Name) : null;
        if (notificationArea is { } tray)
        {
            tray.PasteEnabled = savedSettings?.Preferences.Paste;
            tray.AiPaused = savedSettings?.PauseAi == true;
            tray.CanOpenLibrary = engine is not null && savedSettings?.Libraries.FirstOrDefault() is { Missing: false };
            tray.RecentLabels = savedSettings?.RecentPickerCitations?.Select(citation => citation.Label).ToArray() ?? [];
        }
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
        if (request is (SettingsChangeRequestSet or SettingsChangeRequestSetEditorEndpoint or SettingsChangeRequestSetKey or SettingsChangeRequestSetAppDelivery or
            SettingsChangeRequestResetAll or SettingsChangeRequestUndoReset or SettingsChangeRequestClearHistory)
            && ReferenceEquals(settingsWindow?.Rows, origin))
            preferencesChanged = true;
        Enqueue(async client =>
        {
            string? problem = null;
            try
            {
                problem = await ApplySettingsChange(client, request);
                if (problem is null && request is SettingsChangeRequestResetAll && savedSettings?.ResetUndo is { } undo)
                    origin.ShowUndo(undo);
            }
            finally
            {
                origin.Complete(request, problem);
            }
        });
    }

    /// <summary>Registers the new opening shortcut beside the old one, then keeps whichever the engine saved.</summary>
    private void ChangeOpeningShortcut(SettingsRows origin, string? binding)
    {
        string wanted = binding ?? OpeningShortcut.Default;
        if (OpeningShortcut.Refusal(wanted, savedSettings?.Keys.SelectMany(key => key.Keys).Select(PickerKeys.Written) ?? []) is { } refusal)
        {
            origin.CompleteOpening(SettingsDeclaration.Text(refusal));
            return;
        }
        bool same = OpeningShortcut.Same(wanted, openingBinding);
        if (changingOpening || (!same && !ReserveOpening(wanted)))
        {
            origin.CompleteOpening(SettingsDeclaration.Text("shortcutInUse"));
            return;
        }

        changingOpening = true;
        string? saveAs = OpeningShortcut.Same(wanted, OpeningShortcut.Default) ? null : wanted;
        Enqueue(async client =>
        {
            string? problem = null;
            bool saved = false;
            try
            {
                problem = await ApplySettingsChange(client, new SettingsChangeRequestSetShortcut(saveAs));
                saved = problem is null && savedSettings?.Shortcut == saveAs;
            }
            finally
            {
                changingOpening = false;
                if (!same && saved)
                    CommitOpening(wanted);
                else if (!same)
                    DiscardOpening();
                openingTried = null;
                if (!saved)
                    problem ??= SettingsDeclaration.Text("shortcutNotSaved");
                origin.CompleteOpening(problem);
                UpdateSettingsRows();
            }
        });
    }

    private void OpenSettingsFile(SettingsRows origin)
    {
        Enqueue(async client =>
        {
            try
            {
                var file = await client.SettingsFileAsync(closing.Token);
                if (origin.IsClosed)
                    return;
                var item = await Windows.Storage.StorageFile.GetFileFromPathAsync(file.Path);
                if (await Windows.System.Launcher.LaunchFileAsync(item))
                {
                    origin.ShowProblem(file.Note);
                    return;
                }
            }
            catch (Exception error) when (error is IOException or COMException or UnauthorizedAccessException)
            {
                origin.ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : SettingsDeclaration.Text("settings-open-failed"));
                return;
            }
            origin.ShowProblem(SettingsDeclaration.Text("settings-open-failed"));
        });
    }

    private void ChooseLibraryFile(Window owner, SettingsRows? origin = null, string? missing = null)
    {
        if (!CanChooseLibraryFile || savedSettings is not { LibraryExtensions.Length: > 0 } state)
            return;

        QueueLibraryChoice(() => LibraryFilePicker.Pick(owner, state.LibraryExtensions, missing), origin);
    }

    private bool CanChooseLibraryFile => !choosingLibraryFile && !opening && engine is not null &&
        settingsReadProblem is null && !closing.IsCancellationRequested;

    private bool CanDropLibrary => CanChooseLibraryFile && AppWindow.IsVisible && !menuOpen &&
        !Practicing && !editorDelivering;

    private void LibraryDragOver(object sender, DragEventArgs args)
    {
        if (args.DataView.Contains(StandardDataFormats.StorageItems))
        {
            args.AcceptedOperation = CanDropLibrary ? DataPackageOperation.Copy : DataPackageOperation.None;
            args.Handled = true;
        }
    }

    private async void LibraryDropped(object sender, DragEventArgs args)
    {
        if (!CanDropLibrary || !args.DataView.Contains(StandardDataFormats.StorageItems))
            return;

        args.Handled = true;
        var deferral = args.GetDeferral();
        string? path = null;
        try
        {
            var items = await args.DataView.GetStorageItemsAsync();
            if (items.Count == 1 && items[0] is StorageFile { Path.Length: > 0 } file)
                path = file.Path;
        }
        catch (OperationCanceledException)
        {
        }
        catch (Exception error) when (error is IOException or COMException or UnauthorizedAccessException)
        {
            if (CanDropLibrary)
                SetNoticeBar(SettingsDeclaration.Text("requestFailed"), InfoBarSeverity.Warning);
        }
        finally
        {
            deferral.Complete();
        }

        if (path is not null && CanDropLibrary)
        {
            ShowPopup(forceForeground: true);
            QueueLibraryChoice(() => path);
        }
    }

    private void QueueLibraryChoice(Func<string?> selectFile, SettingsRows? origin = null)
    {
        CancelScreenSearch();
        choosingLibraryFile = true;
        UpdateSettingsRows();
        Enqueue(async client =>
        {
            string? problem = null;
            try
            {
                // Let the button invocation return before the shell starts its modal loop.
                await Task.Yield();
                if (closing.IsCancellationRequested || origin?.IsClosed == true)
                    return;

                string? file = selectFile();
                if (file is not null && !closing.IsCancellationRequested && origin?.IsClosed != true)
                    problem = await ApplySettingsChange(client, new SettingsChangeRequestChooseFile(file), showPicker: origin is null);
            }
            catch (Exception error) when (error is COMException or UnauthorizedAccessException)
            {
                problem = SettingsDeclaration.Text("requestFailed");
            }
            finally
            {
                choosingLibraryFile = false;
                if (!closing.IsCancellationRequested)
                {
                    UpdateSettingsRows();
                    if (origin is not null)
                        origin.FinishLibraryChoice(problem);
                    else if (AppWindow.IsVisible)
                    {
                        if (problem is not null)
                            SetNoticeBar(problem, InfoBarSeverity.Warning);
                        if (active)
                            FocusPicker();
                    }
                    else if (problem is not null)
                        notificationArea?.Notify(problem);
                }
            }
        });
    }

    private async Task<string?> ApplySettingsChange(PickerEngine client, SettingsChangeRequest request, bool showPicker = false)
    {
        try
        {
            ConfirmSettings(await client.ChangeSettingsAsync(request, closing.Token));
        }
        catch (PickerRequestException refusal)
        {
            return refusal.Error.Text;
        }
        if (request is SettingsChangeRequestPauseAi or SettingsChangeRequestSet or SettingsChangeRequestSetEditorEndpoint or SettingsChangeRequestSetKey or
            SettingsChangeRequestSetShortcut or SettingsChangeRequestSetAppDelivery or
            SettingsChangeRequestResetAll or SettingsChangeRequestUndoReset or SettingsChangeRequestClearHistory || closing.IsCancellationRequested)
            return null;

        if (showPicker && !AppWindow.IsVisible)
            ShowPopup(forceForeground: true);
        else
        {
            BeginLibraryOpen();
            await OpenLibrary(client, reload: true, summoned: false);
        }
        return null;
    }
}
