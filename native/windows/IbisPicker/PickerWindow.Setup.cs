using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private WelcomeWindow? welcomeWindow;
    private readonly WelcomeSession welcomeSession = new();
    private bool offeredWelcome;
    private SettingsWindow? settingsWindow;
    private SettingsResult? savedSettings;
    private SettingsResult? libraryDiscovery;
    private string? toldNewerSettings;
    private string? settingsReadProblem;
    private bool summonPending;
    private bool preferencesChanged;
    private bool choosingLibraryFile;

    internal void Summon(bool fromShortcut = false, bool forceForeground = false, string? pickerLink = null, string? writerToken = null)
    {
        CancelDelivery();
        if (closing.IsCancellationRequested || (summonPending && pickerLink is null) || choosingLibraryFile)
            return;
        if (pickerLink is null)
            CancelScreenSearch();
        forceForeground |= fromShortcut || pickerLink is not null;
        if (welcomeWindow is { } welcome)
        {
            if (practice is not null)
                BringForward(this, true);
            else if (fromShortcut && welcome.WaitingForShortcut)
                welcome.PracticeFromShortcut();
            else
                BringForward(welcome, forceForeground);
            return;
        }

        if (!EnsureEngine())
        {
            ShowPopup(forceForeground);
            return;
        }

        // The settings are read first, and the person can move on to another window meanwhile.
        nint foreground = GetForegroundWindow();
        nint? pressedIn = fromShortcut ? MainWindow(foreground) : null;
        summonPending = true;
        Enqueue(async client =>
        {
            try
            {
                string? query = null;
                if (pickerLink is not null)
                {
                    try
                    {
                        if (await client.SystemActionAsync(new SystemActionPickerLink(pickerLink), closing.Token)
                            is not SystemActionResultText link) return;
                        query = link.Text;
                    }
                    catch (PickerRequestException) { return; }
                }
                // One session answers in order. Queue placement first, but never wait for its
                // UI continuation if settings have already arrived.
                var known = savedSettings?.Preferences;
                var placement = query is null && known is not null && settingsWindow is null &&
                    (!AppWindow.IsVisible || fromShortcut && !OwnWindowActive(foreground)) &&
                    foreground != 0 && foreground == GetForegroundWindow()
                    ? OpeningFrame(client, known, foreground) : null;
                var state = await client.SettingsReadAsync(new SettingsReadRequestRead(), closing.Token);
                if (closing.IsCancellationRequested)
                    return;

                ConfirmSettings(state);
                if (query is null && !offeredWelcome && !fromShortcut && state.FirstRun)
                {
                    OpenIbisWindow();
                    ShowWelcome(forceForeground, firstRun: state.FirstRun);
                }
                else if (query is null)
                {
                    var frame = placement is { IsCompletedSuccessfully: true } && known is not null &&
                        known.PickerPlacement == state.Preferences.PickerPlacement && known.PickerSize == state.Preferences.PickerSize
                        ? placement.Result : null;
                    ShowSavedLibrary(forceForeground, pressedIn, frame, writerToken, fromShortcut);
                }
                else if (editorRequest is null && !composing)
                {
                    CancelScreenSearch();
                    ShowPopup(forceForeground: true);
                    // The queued library open restores its draft first. The link's words replace it.
                    Enqueue(_ =>
                    {
                        if (AppWindow.IsVisible)
                            Search.Text = query;
                        return Task.CompletedTask;
                    });
                }
            }
            catch (PickerRequestException refusal)
            {
                ShowSettingsReadProblem(refusal.Error.Text);
                ShowSavedLibrary(forceForeground, pressedIn);
            }
            catch (Exception error) when (IsEngineError(error))
            {
                ShowSavedLibrary(forceForeground, pressedIn);
                throw;
            }
            finally
            {
                summonPending = false;
            }
        });
    }

    private void ShowSavedLibrary(bool forceForeground, nint? pressedIn, PopupFrame? frame = null,
        string? writerToken = null, bool fromShortcut = false)
    {
        welcomeWindow?.Close();
        if (settingsWindow is { } settings)
            BringForward(settings, forceForeground);
        else
            ShowPopup(forceForeground, pressedIn: pressedIn, frame: frame, writerToken: writerToken, fromShortcut: fromShortcut);
    }

    private static void BringForward(Window window, bool fromShortcut)
    {
        window.Activate();
        if (fromShortcut)
            SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(window));
    }

    private void ShowWelcome(bool fromShortcut, bool firstRun = false)
    {
        if (AppWindow.IsVisible)
            HidePopup();
        if (welcomeWindow is { } open)
        {
            BringForward(open, fromShortcut);
            return;
        }

        offeredWelcome = true;
        var window = new WelcomeWindow(welcomeSession, firstRun, SubmitSettingsChange, ChooseLibraryFile, ReloadLibrary, OpeningHost,
            EnableWelcomeShortcut);
        window.Rows.ZoteroWeb = () => ShowLibraryDetail(new SettingsDetailTargetZoteroWeb());
        welcomeWindow = window;
        window.Practice = StartPractice;
        window.Activated += (_, change) =>
        {
            if (change.WindowActivationState != WindowActivationState.Deactivated)
                DiscoverLibraries();
        };
        ApplyAppearance(window);
        window.Closed += (_, _) =>
        {
            welcomeWindow = null;
            if (practice is not null)
            {
                practice = null;
                HidePopup();
                ResetScene();
            }
            // Skipping the practice page must not leave the shortcut off.
            if (!closing.IsCancellationRequested)
                EnableWelcomeShortcut();
        };
        UpdateSettingsRows(discovered: libraryDiscovery is not null);
        BringForward(window, fromShortcut);
    }

    private PickerPracticeOpenRequest? practice;
    private bool practiceTyped;

    private void StartPractice(PickerPracticeOpenRequest request)
    {
        if (practice is not null || welcomeWindow is not { } welcome || !EnsureEngine()) return;
        practice = request;
        practiceTyped = false;
        welcome.Content.IsHitTestVisible = false;
        openedLibrary = null;
        capture = openedFor = null;
        editorRequest = null;
        PresentPopup(WinRT.Interop.WindowNative.GetWindowHandle(welcome), openLibrary: false);
        BringForward(this, true);
        FocusPicker();
        BeginLibraryOpen();
        Enqueue(async client =>
        {
            if (!ReferenceEquals(practice, request)) return;
            try
            {
                var opened = await client.LibraryOpenAsync(new PickerOpenRequest(Language: request.Language, Practice: request), closing.Token);
                if (!ReferenceEquals(practice, request)) return;
                opening = false;
                catalog = opened;
                ApplyLook(opened.Density);
                ShowSearchMark(opened.SearchIcon);
                showItemType = opened.ShowItemType;
                welcome.Progress(new WelcomeActionOpened());
                Opened(client, opened.Revision);
            }
            catch (Exception error) when (IsEngineError(error))
            {
                if (ReferenceEquals(practice, request)) EndPractice();
                throw;
            }
        });
    }

    private bool EndPractice(PickerTaskPracticeComplete? completed = null, bool ownLibrary = false)
    {
        if (practice is null || welcomeWindow is not { } welcome) return false;
        practice = null;
        HidePopup(forDelivery: true);
        ResetScene();
        welcome.Content.IsHitTestVisible = true;
        welcome.Progress(ownLibrary ? new WelcomeActionSkip() : completed is null ? new WelcomeActionCancelPractice() :
            new WelcomeActionLand(completed.Items, completed.Citation));
        BringForward(welcome, true);
        return true;
    }

    internal void ShowUpdateSettings() => ShowSettingsPage(SettingsPageId.General);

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
            CopyDiagnostics, saved => ConfirmSettings(saved), () =>
            {
                // A screen reader can queue a press just before the last proposal disappears.
                if (additionsLabel is not null)
                    OpenIbisWindow()?.ReviewAiAdditions();
            });
        window.ShowAiAdditions(additionsLabel);
        window.Rows.Quit = () => Quit();
        settingsWindow = window;
        ApplyAppearance(window);
        window.Activated += (_, args) =>
        {
            if (args.WindowActivationState == WindowActivationState.Deactivated)
                dispatcher.TryEnqueue(HideIfInactive);
            else
                DiscoverLibraries();
        };
        window.DiscoveryPageChanged += DiscoverLibraries;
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
        UpdateSettingsRows(discovered: libraryDiscovery is not null);
        window.Activate();
    }

    private void StartSettingsWatch()
    {
        _ = FollowSettings();
    }

    // Discovery also finds paths outside the selected library. Read them each time
    // Welcome or the Libraries page comes to the front.
    private void DiscoverLibraries()
    {
        if (closing.IsCancellationRequested || welcomeWindow is null && settingsWindow?.ShowsLibrarySetup != true ||
            !EnsureEngine())
            return;
        Enqueue(async client =>
            ApplyLibraryDiscovery(await client.SettingsReadAsync(new SettingsReadRequestDiscover(), closing.Token)));
    }

    private async Task FollowSettings()
    {
        while (!closing.IsCancellationRequested)
        {
            if (EnsureEngine() && engine is { } client)
            {
                // The connection was lost with the picker open, so it opens again on the new one.
                if (AppWindow.IsVisible && session == 0 && !opening)
                    OpenForTarget(summoned: false);
                await client.Disconnected;
                if (client == engine) ShowFailure();
            }
            if (!await RetryWatch(closing.Token)) break;
        }
    }

    private bool privateEngineAnnounced;

    private void Subscribe(PickerEngine client)
    {
        int queued = 0;
        client.SettingsChanged += () =>
        {
            if (Interlocked.Exchange(ref queued, 1) != 0) return;
            dispatcher.TryEnqueue(() =>
            {
                if (client != engine) return;
                Enqueue(async current =>
                {
                    Interlocked.Exchange(ref queued, 0);
                    // The change carries preferences. Ask for the native view
                    // (including tray actions) in order with local writes.
                    await ReadSetupSettings(current);
                    SettingsUpdated();
                });
            });
        };
        Enqueue(async current =>
        {
            await current.EnsureSubscribedAsync(closing.Token);
            if (current.IsPrivate && !privateEngineAnnounced)
            {
                string notice = SettingsDeclaration.Text("picker-private-engine");
                if (notificationArea?.Notify(notice) != true) SetStatus(notice);
                privateEngineAnnounced = true;
            }
        });
    }

    private static async Task<bool> RetryWatch(CancellationToken cancellation)
    {
        try
        {
            await Task.Delay(TimeSpan.FromSeconds(2), cancellation);
            return true;
        }
        catch (OperationCanceledException)
        {
            return false;
        }
    }

    /// <summary>What is being saved is nowhere else yet, so Quit waits for it. If it can't be saved, it stays on screen and so does Ibis.
    /// What was typed in a form is saved or cancelled first.</summary>
    /// <param name="last">Runs just before Ibis closes. False keeps it open.</param>
    /// <param name="replaced">An update or the installer asks. It waits for any open form.</param>
    internal async void Quit(Func<bool>? last = null, bool replaced = false)
    {
        if (quitting) return;
        quitting = true;
        bool form = false;
        int failed = PickerEngine.FailedSaves;
        while (ibisWindow is { Saving: true } || PickerEngine.Saving)
        {
            form |= ibisWindow is { Saving: true };
            await Task.Delay(100);
        }
        quitting = false;
        if (closing.IsCancellationRequested || form && ibisWindow is { Unsaved: true } || failed != PickerEngine.FailedSaves
            || OpenForms.Hold() || replaced && ibisWindow?.ShowForm() == true || last?.Invoke() == false) return;
        Close();
    }

    private void CloseSetupWindows()
    {
        welcomeWindow?.Close();
        settingsWindow?.Close();
        ibisWindow?.Close();
    }

    private void SettingsUpdated()
    {
        if (notificationArea is { } tray && !AppWindow.IsVisible)
            Enqueue(client => RefreshTrayAsync(client, tray));
        LibrarySettingsChanged();
    }

    private void ApplyLibraryDiscovery(SettingsResult discovery)
    {
        libraryDiscovery = discovery;
        // Discovery can finish after a settings write. Apply only the source details and
        // refresh the selected library's status if the selection is still the same.
        if (savedSettings is { } current &&
            current.Libraries.Select(library => (library.File, library.Name))
                .SequenceEqual(discovery.Libraries.Select(library => (library.File, library.Name))))
        {
            savedSettings = current with { Libraries = discovery.Libraries, TrayLibrary = discovery.TrayLibrary };
            if (notificationArea is { } tray)
                tray.Library = discovery.TrayLibrary;
        }
        UpdateSettingsRows(discovered: true);
        LibrarySettingsChanged();
    }

    private void LibrarySettingsChanged()
    {
        if (!opening && !choosingLibraryFile && AppWindow.IsVisible &&
            settingsReadProblem is null && openedLibrary is { File: { } file } opened &&
            savedSettings?.Libraries.FirstOrDefault() is { } saved && saved.File == file &&
            saved.Missing != (opened.Condition == PickerLibraryCondition.Missing))
        {
            BeginLibraryOpen();
            Enqueue(client => OpenLibrary(client, reload: true, summoned: false));
        }
    }

    private async Task ReadSetupSettings(PickerEngine client)
    {
        try
        {
            ConfirmSettings(await client.SettingsReadAsync(new SettingsReadRequestRead(), closing.Token));
        }
        catch (PickerRequestException refusal)
        {
            ShowSettingsReadProblem(refusal.Error.Text);
        }
    }

    private async Task<SettingsHit[]?> SearchSettings(string query, Func<bool> current)
    {
        if (engine is null || closing.IsCancellationRequested)
            return null;

        var found = new TaskCompletionSource<SettingsHit[]?>(TaskCreationOptions.RunContinuationsAsynchronously);
        Enqueue(async client =>
        {
            try
            {
                // Skip superseded reads waiting behind a save. Once sent, always consume the reply.
                if (current()) found.TrySetResult((await client.SettingsSearchAsync(new(query), closing.Token)).Hits);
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
        foreach (var reader in previewWindows)
            ApplyAppearance(reader);
    }

    /// <summary>Settings > Accent, for the picker and its windows.</summary>
    private void SetAccent(Accent choice)
    {
        if (Application.Current is not App app || !app.UseAccent(accessibility.HighContrast ? Accent.System : choice))
            return;
        // Theme brushes read the accent again only when the theme changes, so each window flips and back.
        foreach (var window in new Window?[] { this, settingsWindow, welcomeWindow, ibisWindow }.Concat(previewWindows))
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

    private void ConfirmSettings(SettingsResult state)
    {
        if (closing.IsCancellationRequested)
            return;
        bool firstSnapshot = savedSettings is null;
        bool librariesChanged = savedSettings is null || !savedSettings.Libraries.SequenceEqual(state.Libraries);
        if (librariesChanged && !firstSnapshot)
            ibisWindow?.LibrarySourcesChanged();
        if (notificationArea is { } tray)
        {
            if (librariesChanged)
                tray.Library = state.TrayLibrary;
            tray.Paste = state.TrayPaste;
            tray.AiPaused = state.PauseAi;
            tray.Recent = state.RecentCopies ?? [];
        }
        savedSettings = state;
        if (ibisWindow is { } home)
            home.Shortcuts = state.HomeShortcuts;
        SetAppearance(state.Preferences.Appearance);
        SetAccent(state.Preferences.Accent);
        ApplyLook(state.Preferences.Density);
        ShowSearchMark(state.Preferences.SearchIcon);
        if (showItemType != state.Preferences.ShowItemType)
        {
            showItemType = state.Preferences.ShowItemType;
            foreach (var row in resultGroups.SelectMany(group => group))
            {
                row.ShowItemType = showItemType;
                // The new line replaced the one whose found words were marked.
                MarkFound(((Results.ContainerFromItem(row) as ListViewItem)?.ContentTemplateRoot as FrameworkElement)?.FindName("RowByline"));
            }
        }
        if (!state.FirstRun || openingTried || ShortcutRegistered || (AppWindow.IsVisible && welcomeWindow is null))
            UseOpeningShortcut(state.Shortcut ?? OpeningShortcut.Default);
        if (settingsReadProblem is not null)
        {
            settingsReadProblem = null;
            settingsWindow?.Rows.ShowProblem(null);
            welcomeWindow?.Rows.ShowProblem(null);
        }
        UpdateSettingsRows(discovered: firstSnapshot && libraryDiscovery is not null);
        TellNewerSettings(state);
    }

    private void EnableWelcomeShortcut()
    {
        UseOpeningShortcut(savedSettings?.Shortcut ?? OpeningShortcut.Default);
        UpdateSettingsRows();
    }

    // Newer settings in the backup folder are only offered, never applied: say so
    // once per saved copy, and the Backup folder page shows the before/after list.
    private void TellNewerSettings(SettingsResult state)
    {
        if (state.BackupFolder?.Offer is not { } offer || offer.CopyFingerprint == toldNewerSettings)
            return;
        toldNewerSettings = offer.CopyFingerprint;
        notificationArea?.Notify(offer.Text);
    }

    private void UpdateSettingsRows(bool discovered = false)
    {
        bool canSave = engine is not null && settingsReadProblem is null;
        bool canEdit = canSave && !opening && !choosingLibraryFile;
        SettingsResult? rows = savedSettings;
        if (rows is { } current && libraryDiscovery is { } discovery)
        {
            var sources = discovery.LibrarySources;
            if (current.Libraries.Length > 0 && sources is not null)
                sources = sources with
                {
                    Sources = sources.Sources.Where(source => source.Id != SettingsLibrarySourceId.PreviousZotero).ToArray(),
                };
            rows = current with
            {
                FoundLibraries = discovery.FoundLibraries,
                LibrarySources = sources,
                ZoteroPresence = discovery.ZoteroPresence,
            };
        }
        settingsWindow?.Rows.Show(rows, canEdit, engine is not null, canSave, discovered);
        welcomeWindow?.Rows.Show(rows, canEdit, engine is not null, canSave, discovered);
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
        if (request is SettingsChangeRequestFinishWelcome && !EnsureEngine())
        {
            origin.Complete(request, SettingsDeclaration.Text("disconnected"));
            return;
        }
        if (request is not SettingsChangeRequestFinishWelcome && !ChoosesLibrary(request)
            && ReferenceEquals(settingsWindow?.Rows, origin))
            preferencesChanged = true;
        Enqueue(async client =>
        {
            string? problem = SettingsDeclaration.Text("requestFailed");
            try
            {
                problem = await ApplySettingsChange(client, request);
                if (problem is null && request is SettingsChangeRequestResetAll && savedSettings?.ResetUndo is { } undo)
                    origin.ShowUndo(undo);
            }
            finally
            {
                origin.Complete(request, problem);
                if (request is SettingsChangeRequestChooseZotero or SettingsChangeRequestRestoreNightly)
                    ShowLibraryUndo(origin, problem);
            }
        });
    }

    /// <summary>A library switched in Settings can be taken back there, as in the picker.</summary>
    private void ShowLibraryUndo(SettingsRows origin, string? problem)
    {
        if (problem is null && ReferenceEquals(settingsWindow?.Rows, origin) && savedSettings?.ResetUndo is { } undo)
            origin.ShowUndo(undo);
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
                openingTried = false;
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
                var file = await client.SettingsFileAsync(new(), closing.Token);
                if (origin.IsClosed)
                    return;
                if (await LaunchAsync(file.Path))
                {
                    origin.ShowProblem(file.Note);
                    return;
                }
            }
            catch (Exception error) when (IsEngineError(error))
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

        QueueLibraryChoice(() => LibraryFilePicker.Pick(owner, state.LibraryExtensions, missing) is { } file
            ? new SettingsChangeRequestChooseFile(file) : null, origin);
    }

    /// <summary>A folder of PDFs, in which Ibis writes the .bib that lists them.</summary>
    private void ChooseLibraryFolder(Window owner, SettingsRows? origin = null)
    {
        if (CanChooseLibraryFile)
            QueueLibraryChoice(() => LibraryFilePicker.PickFolder(owner, SettingsDeclaration.Text("intake-folder").TrimEnd('…')) is { } folder
                ? new SettingsChangeRequestChooseFile(folder) : null, origin);
    }

    private void ChooseLibraryFile(Window owner, SettingsRows origin, SettingsLibrarySourceId? source)
    {
        if (source is null)
            ChooseLibraryFolder(owner, origin);
        else if (source == SettingsLibrarySourceId.NewFile)
            StartLibraryFile(owner, origin);
        else
            ChooseLibraryFile(owner, origin);
    }

    private bool ChoiceClosed(Window? owner, SettingsRows? origin) =>
        closing.IsCancellationRequested || origin?.IsClosed == true || owner is IbisWindow && !ReferenceEquals(owner, ibisWindow);

    /// <summary>A new, empty .bib where the person says. The engine writes it and chooses it.</summary>
    private void StartLibraryFile(Window owner, SettingsRows? origin = null)
    {
        if (!CanChooseLibraryFile)
            return;
        Enqueue(async client =>
        {
            if (ChoiceClosed(owner, origin))
                return;
            SettingsLibrarySources? offered;
            try
            {
                offered = (libraryDiscovery ?? await client.SettingsReadAsync(new SettingsReadRequestDiscover(), closing.Token)).LibrarySources;
            }
            catch (PickerRequestException refusal)
            {
                if (!ChoiceClosed(owner, origin))
                    TellLibraryProblem(owner, origin, refusal.Error.Text);
                return;
            }
            if (ChoiceClosed(owner, origin) || !CanChooseLibraryFile ||
                offered?.Sources.FirstOrDefault(source => source.Id == SettingsLibrarySourceId.NewFile) is not { } start)
                return;
            QueueLibraryChoice(() => LibraryFilePicker.SaveNew(owner, "bib", start.Label, offered.NewFile, "BibTeX") is { } file
                ? new SettingsChangeRequestStartFile(file) : null, origin, owner);
        });
    }

    private void TellLibraryProblem(Window owner, SettingsRows? origin, string problem)
    {
        if (origin is not null)
            origin.ShowProblem(problem);
        else if (ReferenceEquals(owner, ibisWindow))
            ibisWindow?.ShowProblem(problem);
        else if (AppWindow.IsVisible)
            SetStatus(problem);
        else
            notificationArea?.Notify(SettingsDeclaration.Text("requestFailed"));
    }

    private bool CanChooseLibraryFile => !choosingLibraryFile && !opening && engine is not null &&
        settingsReadProblem is null && !closing.IsCancellationRequested;

    private bool CanDropFiles => !draggingOut && practice is null && CanChooseLibraryFile && AppWindow.IsVisible && !menuOpen;

    private void FilesDragOver(object sender, DragEventArgs args)
    {
        if (!args.Handled && (args.DataView.Contains(StandardDataFormats.StorageItems) || args.DataView.Contains(StandardDataFormats.Text)))
        {
            args.AcceptedOperation = CanDropFiles ? DataPackageOperation.Copy : DataPackageOperation.None;
            args.Handled = true;
        }
    }

    private async void FilesDropped(object sender, DragEventArgs args)
    {
        if (!CanDropFiles || args.Handled && !args.DataView.Contains(StandardDataFormats.StorageItems)) return;
        var at = Drawn();
        args.Handled = true;
        if (!args.DataView.Contains(StandardDataFormats.StorageItems))
        {
            if (!args.DataView.Contains(StandardDataFormats.Text)) return;
            try
            {
                var text = await args.DataView.GetTextAsync().AsTask(closing.Token);
                if (CanDropFiles) Press(at, new PickerTouchDrop(new PickerDroppedText(text)));
            }
            catch (Exception error) when (IsShellError(error)) { SetStatus(SettingsDeclaration.Text("requestFailed")); }
            return;
        }
        // Escape takes the drop back, also when the picker is open again by the time an answer comes.
        long drop = showing;
        var (paths, _) = await DroppedPaths.ReadAsync(args);
        if (!CanDropFiles || showing != drop || paths is { Length: 0 })
            return;
        if (paths is null)
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        ShowPopup(forceForeground: true);
        Enqueue(async client =>
        {
            var dropped = await DroppedPaths.UseAsync(client, DropPlace.Picker, paths, closing.Token);
            if (!CanDropFiles || showing != drop)
                return;
            switch (dropped)
            {
                case DroppedFilesOpenLibrary library:
                    QueueLibraryChoice(() => AppWindow.IsVisible && showing == drop
                        ? new SettingsChangeRequestChooseFile(library.Path) : null);
                    break;
                case DroppedFilesLookUpPdf pdf:
                    Press(at, new PickerTouchDrop(new PickerDroppedFile(pdf.Path)));
                    break;
                case DroppedFilesOpenDocument document:
                    OpenIbisWindow()?.OpenDocument(document.Path);
                    break;
                case DroppedFilesRefused refused:
                    SetStatus(refused.Text);
                    break;
            }
        });
    }

    private void QueueLibraryChoice(Func<SettingsChangeRequest?> choose, SettingsRows? origin = null, Window? owner = null)
    {
        // Settings, Welcome and the Ibis window keep the person where they are.
        bool picker = origin is null && owner is not IbisWindow;
        CancelScreenSearch();
        choosingLibraryFile = true;
        UpdateSettingsRows();
        Enqueue(async client =>
        {
            string? problem = null;
            bool changed = false;
            try
            {
                // Let the button invocation return before the shell starts its modal loop.
                await Task.Yield();
                if (ChoiceClosed(owner, origin))
                    return;

                if (choose() is { } request && !ChoiceClosed(owner, origin))
                {
                    // What is typed from here on is a search in the chosen library.
                    if (picker)
                        Search.Text = "";
                    problem = await ApplySettingsChange(client, request, showPicker: picker);
                    changed = true;
                }
            }
            catch (Exception error) when (IsShellError(error))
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
                    {
                        origin.FinishLibraryChoice(problem);
                        if (changed)
                            ShowLibraryUndo(origin, problem);
                    }
                    else if (!ChoiceClosed(owner, origin))
                    {
                        if (problem is not null)
                            TellLibraryProblem(owner ?? this, null, problem);
                        if (AppWindow.IsVisible && active)
                            FocusPicker();
                    }
                }
            }
        });
    }

    /// <summary>The changes after which the picker opens another library; every other one only saves.</summary>
    private static bool ChoosesLibrary(SettingsChangeRequest request) => request is SettingsChangeRequestChooseFile or
        SettingsChangeRequestStartFile or SettingsChangeRequestChooseZotero or SettingsChangeRequestRestoreNightly;

    private async Task<string?> ApplySettingsChange(PickerEngine client, SettingsChangeRequest request, bool showPicker = false)
    {
        bool shown = AppWindow.IsVisible;
        try
        {
            ConfirmSettings(await client.SettingsChangeAsync(request, closing.Token));
        }
        catch (PickerRequestException refusal)
        {
            return refusal.Error.Text;
        }
        if (practice is not null || !ChoosesLibrary(request) || closing.IsCancellationRequested)
            return null;

        // Escape while the choice was being saved: the library opens, the picker stays away.
        if (shown && !AppWindow.IsVisible)
            showPicker = false;
        if (showPicker && !AppWindow.IsVisible)
        {
            ShowPopup(forceForeground: true, openLibrary: false);
            // Only a summon searches what is selected in the app behind.
            capture = capture is null ? null : capture with { Selection = null };
            OpenForTarget();
        }
        else
        {
            if (showPicker)
                BeginLibrarySwitch(Search.Text);
            else
                BeginLibraryOpen();
            bool reload = savedSettings?.Libraries.FirstOrDefault()?.ReloadAfterSettings == true;
            await OpenLibrary(client, reload: reload, summoned: false);
        }
        return null;
    }
}
