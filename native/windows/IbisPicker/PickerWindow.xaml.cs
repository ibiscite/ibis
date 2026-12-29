using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Windows.UI.ViewManagement;

namespace IbisPicker;

public sealed partial class PickerWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    internal CancellationToken Lifetime => closing.Token;
    private readonly LinkedList<(Func<PickerEngine, Task> Run, PickerIntent? Intent)> turns = new();
    private readonly UISettings appearance = new();
    private readonly Windows.UI.ViewManagement.AccessibilitySettings accessibility = new();
    private readonly Microsoft.UI.Dispatching.DispatcherQueue dispatcher;
    private XamlRoot? layoutRoot;
    private (double Display, double Text, double Preference) limitsScale;
    private PickerEngine? engine;
    private PickerEmpty? libraryEmpty;
    // The latest showing's capture, and the one the engine last opened for:
    // Return pastes only while they are the same.
    private NativeCapture? capture;
    private NativeCapture? openedFor;
    private PickerHistoryDocument? openedDocument;
    private string? openedWriterToken;
    // Counts the times the picker was shown: work begun in one showing never lands in the next.
    private long showing;
    private ulong? reportedSearchHint;
    private PasteChoice? openedChoice;
    // The capture a queued reopen is for, so a stale open does not queue another.
    private NativeCapture? reopenFor;
    private PickerLibrary? openedLibrary;
    private PickerOpenResult? catalog;
    private PickerState? shownState;
    private PickerPreviewResult? preview;
    private bool running;
    private PickerIntent? runningIntent;
    private bool applying;
    private bool active;
    private readonly DeliveryPresses presses = new();
    internal void CancelDelivery() => presses.Cancel();
    private bool handingOff;

    private bool opening;
    private string inputQuery = "";
    /// An input method, such as Japanese or Chinese, is composing text that is not committed yet.
    private bool composing;
    private long shownInputRevision = -1;
    private long inputRevision;
    private long lastTyped;
    private long libraryRevision;
    private bool InputPending => shownInputRevision != inputRevision;

    public PickerWindow() : this(connectServices: true) { }

    /// <summary>The Demo's picker: its documents are the only app it sees, and it takes no tray or shortcut.</summary>
    internal PickerWindow(DemoWindow demo) : this(connectServices: true, demo) { }

    private readonly DemoWindow? demo;

    private PickerWindow(bool connectServices, DemoWindow? demo = null)
    {
        this.demo = demo;
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        Title = SettingsDeclaration.Text("pickerWindow");
        Search.PlaceholderText = SettingsDeclaration.Text("search");
        AutomationProperties.SetName(Search, Search.PlaceholderText);
        AutomationProperties.SetName(Results, SettingsDeclaration.Text("searchResults"));
        // The engine's screen replaces these once it arrives; until then they name each control.
        FormatLabel.Text = SettingsDeclaration.Text("formatLabel");
        AutomationProperties.SetName(FormatChooser, FormatLabel.Text);
        ActionsLabel.Text = SettingsDeclaration.Text("actionsTitle");
        AutomationProperties.SetName(ActionsButton, ActionsLabel.Text);
        DeliveryLabel.Text = SettingsDeclaration.Text("editCopy");
        dispatcher = DispatcherQueue;
        ConfigurePopup(connectServices);
        ConfigureCommands();
        ConfigureRows();
        ConfigureCitation();
        ConfigureFormats();
        ConfigureLook();
        // The search box and results handle their own drag events. File drops belong to the picker.
        Layout.AddHandler(UIElement.DragOverEvent, new DragEventHandler(FilesDragOver), handledEventsToo: true);
        Layout.AddHandler(UIElement.DropEvent, new DragEventHandler(FilesDropped), handledEventsToo: true);
        Resize();
        Layout.Loaded += LayoutLoaded;
        // The recovery button can replace Search after the library finishes
        // opening. It cannot take focus until WinUI has arranged it.
        EmptyPrimary.SizeChanged += (_, args) =>
        {
            if (args.PreviousSize.Width == 0 && args.NewSize.Width > 0 && LibraryScreen &&
                active && AppWindow.IsVisible && settingsWindow is null)
                FocusPicker();
        };
        appearance.TextScaleFactorChanged += TextScaleChanged;
        appearance.ColorValuesChanged += ContrastChanged;
        Activated += (_, args) =>
        {
            ActivationChanged(args.WindowActivationState != WindowActivationState.Deactivated,
                OwnWindowActive(GetForegroundWindow()));
            if (!active)
            {
                HoldNumbers(false);
                CancelResultAnnouncement();
                dispatcher.TryEnqueue(HideIfInactive);
            }
        };
        Closed += (_, _) => Shutdown();
        if (connectServices)
        {
            StartSettingsWatch();
            if (demo is null)
                _ = ObserveDesktop();
        }
    }

    private void ActivationChanged(bool activated, bool ownWindow = false)
    {
        active = activated;
        // ReturnFocus can deactivate synchronously or after Hide. A pinned picker may never hide.
        if (active)
        {
            handingOff = false;
            if (foregroundHook != 0)
                ForegroundChanged();
        }
        // WM_ACTIVATEAPP distinguishes leaving Ibis from moving to Preview,
        // even while GetForegroundWindow still reports no window.
        else if (popupSubclass is null)
            presses.Deactivated(ownWindow, handingOff);
    }

    // The picker owns the tray even when hidden. WinUI exits when this last window closes.
    private void Shutdown()
    {
        CancelDelivery();
        StopWatchingForeground();
        closing.Cancel();
        noticeTimer?.Stop();
        HoldNumbers(false);
        CancelResultAnnouncement();
        appearance.TextScaleFactorChanged -= TextScaleChanged;
        appearance.ColorValuesChanged -= ContrastChanged;
        if (layoutRoot is not null)
            layoutRoot.Changed -= ViewportChanged;

        foreach (var preview in previewWindows.ToArray())
            preview.Close();
        CloseSetupWindows();
        demoHost?.Close();
        turns.Clear();
        engine?.Dispose();
        practiceEngine?.Dispose();
        ReleasePopupShortcut();
    }

    private static int Pixels(double effective, double scale) => (int)Math.Ceiling(effective * scale);

    private void ViewportChanged(XamlRoot sender, XamlRootChangedEventArgs args) => RefreshSizeLimits();

    private void TextScaleChanged(UISettings sender, object args) => dispatcher.TryEnqueue(RefreshSizeLimits);

    private void ContrastChanged(UISettings sender, object args) =>
        dispatcher.TryEnqueue(() =>
        {
            if (closing.IsCancellationRequested)
                return;
            SetAccent(savedSettings?.Preferences.Accent ?? catalog?.Accent ?? Accent.System);
        });

    private void RefreshSizeLimits()
    {
        if (!closing.IsCancellationRequested && layoutRoot is not null)
            ApplySizeLimits(layoutRoot.RasterizationScale, appearance.TextScaleFactor);
    }

    /// <summary>A new display scale or Windows text size refits the frame; the person cannot resize it.</summary>
    private void ApplySizeLimits(double scale, double text)
    {
        if (limitsScale == (scale, text, TextFactor))
            return;
        limitsScale = (scale, text, TextFactor);
        if (AppWindow.Presenter is OverlappedPresenter presenter)
            presenter.IsResizable = false;
        ReflowRows();
        ShowSearchTools();
        ReflowFormatSample();
        Resize();
    }
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern uint GetDpiForWindow(nint hwnd);

    private void LayoutLoaded(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= LayoutLoaded;
        layoutRoot = Layout.XamlRoot;
        if (layoutRoot is not null)
            layoutRoot.Changed += ViewportChanged;
        RefreshSizeLimits();
        // Focusing a hidden picker makes it the foreground window before we capture the editor.
        if (!opening && AppWindow.IsVisible)
            FocusPicker();
    }

    private bool EnsureEngine()
    {
#if DEBUG
        // Even placement can open a live engine during the offline command checks.
        if (Application.Current is App { CheckingPickerCommands: true })
            return false;
#endif
        if (closing.IsCancellationRequested)
            return false;
        if (engine is not null)
            return true;

        try
        {
            engine = SettingsDeclaration.OpenEngine();
            Subscribe(engine);
            var origin = engine;
            completedSuggestion = null;
            origin.Changed += change => dispatcher.TryEnqueue(() => ApplyPickerChange(origin, change));
            return true;
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
            return false;
        }
    }

    internal void OpenDesktopReference(string id)
    {
        if (Practicing || editorRequest is not null || choosingLibraryFile || !EnsureEngine())
            return;
        Enqueue(async client =>
        {
            try
            {
                // Resolve again here. A result can outlive its record or its library grant.
                if (await client.SystemActionAsync(new SystemActionSpotlightOpen(id), closing.Token)
                    is SystemActionResultText result && !closing.IsCancellationRequested)
                    await ShowReference(client, result.Text);
            }
            catch (PickerRequestException refusal)
            {
                notificationArea?.Notify(refusal.Error.Text);
            }
        });
    }

    /// <summary>Open the picker with a search that finds one reference.</summary>
    private async Task ShowReference(PickerEngine client, string search)
    {
        CancelScreenSearch();
        ShowPopup(forceForeground: true, openLibrary: false);
        reopenFor = capture;
        BeginLibraryOpen();
        SetSearchText(search);
        await OpenLibrary(client, reload: false, summoned: true, reference: search);
    }

    private async Task OpenLibrary(PickerEngine client, bool reload, bool summoned, string? reference = null,
        string? writerToken = null, NativeCapture? shortcut = null)
    {
        PickerOpenResult? opened = null;
        PickerState? state = null;
        string? problem = null;
        NativeCapture? captured = capture;
        string? editor = editorRequest;
        // Keys typed while it opens are newer than the open's reply, which then gives way to their search.
        long input = inputRevision;
        long source = libraryRevision;
        try
        {
            // Keep this showing's identity on a library reload. A new
            // summons must establish its own, even over the same window.
            var continuing = !summoned && openedFor == captured ? openedDocument : null;
            openedWriterToken = summoned ? writerToken : openedFor == captured ? openedWriterToken : null;
            openedFor = captured;
            openedDocument = null;
            var target = captured?.Target;
            var choice = await CapturePolicy(client, target);
            openedChoice = choice;
            if (captured is not null && demo is null)
                NativePaste.Choose(captured, choice);
            CopyReason? reason = target is null ? CopyReason.NoTarget :
                target.Refusal ?? (choice is null ? CopyReason.PasteUnavailable : null);
            var presentation = new PickerPresentation(Copy: reason, TargetName: target?.Name,
                PasteReady: reason is null);
            bool HistoryEnabled() => !captureSuperseded && captured == capture && settingsReadProblem is null &&
                savedSettings?.Preferences.RecentCitations is true;
            bool Shortcut() => HistoryEnabled() && savedSettings?.CanSuggestManuscript is true &&
                summoned && reference is null && openedWriterToken is null &&
                captured == capture && captured == shortcut && captured is { Selection: null, Clue: null } && input == inputRevision;
            bool canRead = demo is null && WordHistory.CanRead(captured, targetWindow, HistoryEnabled(), editor);
            var saved = continuing is null && canRead ? await WordHistory.CaptureAsync(targetWindow) : null;
            if (closing.IsCancellationRequested || source != libraryRevision)
                return;
            openedDocument = canRead && HistoryEnabled() ? continuing ?? saved?.History : null;
            if (Shortcut() && saved is not null)
                presentation = presentation with { ForegroundDocument = saved.Url };
            opened = await client.OpenAsync(null, closing.Token, reload: reload, language: SettingsDeclaration.Language,
                app: target?.App, identity: target?.Identity, site: target?.Site, resume: reference is null, summoned: summoned, editor: editor,
                presentation: editor is null ? presentation : null, historyDocument: openedDocument, writerToken: openedWriterToken);
            if (closing.IsCancellationRequested)
                return;
            if (source != libraryRevision)
                return;
            state = reference is not null
                ? await client.PickerActAsync(new PickerIntentType(reference), closing.Token)
                : editor is null && AppWindow.IsVisible && opened.FirstRun
                ? await PresentWithoutLibrary(client, presentation)
                : opened.State;
        }
        catch (PickerRequestException refusal)
        {
            opened = null;
            problem = refusal.Error.Text;
        }
        if (closing.IsCancellationRequested)
            return;

        opening = false;
        if (editor is not null)
        {
            if (editor != editorRequest)
                return;
            if (opened is null)
            {
                HidePopup();
                return;
            }
        }
        bool ready = opened?.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready;

        if (captured != capture)
        {
            // A summon since this open began is for another app: its rows and
            // notice come from the open for that app, never from this reply.
            if (reopenFor != capture)
                OpenForTarget();
        }
        else if (opened is not null && state is not null)
        {
            ConfirmOpening(opened);
            SetAppearance(opened.Appearance);
            SetAccent(opened.Accent);
            ApplyLook(opened.TextSize, opened.Density);
            ShowSearchMark(opened.SearchIcon);
            showItemType = opened.ShowItemType;
            previewPanel = opened.PreviewPanel;
            if (summoned || shownState is null)
                peekOverride = null;
            Search.IsEnabled = ready || openedLibrary?.Condition == PickerLibraryCondition.Loading;
            if (reference is null && !ReferenceEquals(state, opened.State))
                AnnounceState(opened.State, noticeOpened: false);
            ApplyReply(state, source, input);
            if (openedLibrary?.Condition == PickerLibraryCondition.Loading && client.LibraryChange is { } change)
                _ = ShowLibraryChange(client, change, source, opened.Revision);
        }
        else
        {
            openedLibrary = null;
            ShowScreen(null);
            SetNotice(null);
            SetStatus(problem ?? "");
        }

        if (captured == capture)
        {
            if (summoned && reference is null && editor is null && opened is not null && openedChoice is not null &&
                captured is { Window: var word and not 0, Target: { Refusal: null } from } &&
                from.App.Equals("winword.exe", StringComparison.OrdinalIgnoreCase))
                _ = OfferCitationHere(client, word, openedDocument?.Identity, opened.Revision, captured);
            // Typed since then is newer than what was selected.
            if (summoned && screenFailure is null && pendingScreenLines is null && input == inputRevision && editor is null &&
                openedChoice?.Enabled == true && captured?.Selection is { Length: > 0 } selected && Search.IsEnabled)
                SubmitAct(new PickerIntentSelected(selected));
            else if (summoned && Search.IsEnabled && input == inputRevision && editor is null && captured?.Clue is { } clue &&
                     (clue is PickerIntentSuggestReaderPage || openedChoice?.Enabled == true) &&
                     screenFailure is null && pendingScreenLines is null && AppWindow.IsVisible && Search.Text.Length == 0)
                SubmitAct(clue);
            ApplyScreenText();
            if (active && AppWindow.IsVisible && settingsWindow is null)
                FocusPicker();
        }

        // Read again after opening so the Settings library row can describe what opened.
        UpdateSettingsRows();
        if (welcomeWindow is not null || settingsWindow is not null)
            await ReadSetupSettings(client);
    }

    private void ConfirmOpening(PickerOpenResult opened)
    {
        catalog = opened;
        openedLibrary = opened.Libraries.FirstOrDefault();
        if (notificationArea is { } tray)
        {
            tray.Paste = opened.TrayPaste;
            if (openedLibrary?.Condition != PickerLibraryCondition.Loading)
                tray.Library = opened.TrayLibrary;
        }
    }

    // Outside the turn queue, so typing and a replacement open remain live.
    private async Task ShowLibraryChange(PickerEngine client, Task<PickerOpenResult> change, long source, ulong revision)
    {
        try
        {
            var opened = await change;
            if (closing.IsCancellationRequested || client != engine || source != libraryRevision
                || opened.Revision != revision || catalog?.Revision != revision || Practicing)
                return;
            ConfirmOpening(opened);
            Search.IsEnabled = openedLibrary?.Condition == PickerLibraryCondition.Ready;
            // A search typed meanwhile brings its own reply. An empty Search has none coming, and would stay blank.
            if (inputQuery.Length == 0 || opened.State.Query == inputQuery)
                ApplyReply(opened.State, source, inputRevision);
            UpdateSettingsRows();
            if (welcomeWindow is not null || settingsWindow is not null)
                Enqueue(current => ReadSetupSettings(current));
        }
        catch (OperationCanceledException) { }
        catch (IOException)
        {
            if (!closing.IsCancellationRequested && client == engine && source == libraryRevision)
                ShowFailure();
        }
    }

    /// <summary>With no library, the engine offers practice only when no Zotero library is waiting to be used.</summary>
    private async Task<PickerState> PresentWithoutLibrary(PickerEngine client, PickerPresentation presentation)
    {
        var sources = await client.SettingsReadAsync(new SettingsReadRequestDiscover(), closing.Token);
        return await client.PickerActAsync(new PickerIntentPresentation(presentation with {
            HasPreviousZotero = sources.PreviousNightlyZotero is not null, ZoteroPresence = sources.ZoteroPresence
        }), closing.Token);
    }

    private async Task<PasteChoice?> CapturePolicy(PickerEngine client, PasteTarget? target)
    {
        if (target is null)
            return null;
        try
        {
            return await client.PickerCapturePolicyAsync(new(target.App, target.Identity), closing.Token);
        }
        catch (PickerRequestException)
        {
            return null;
        }
    }

    /// <summary>Open for the app now in front and let the engine restore a recently dismissed draft.</summary>
    private void OpenForTarget(bool summoned = true, string? writerToken = null, NativeCapture? shortcut = null)
    {
        reopenFor = capture;
        if (summoned)
            highlightCardHidden = false;
        BeginLibraryOpen(keepTyping: summoned);
        Enqueue(client => OpenLibrary(client, reload: false, summoned: summoned, writerToken: writerToken, shortcut: shortcut));
    }

    private void ReloadLibrary()
    {
        if (opening || !EnsureEngine())
            return;

        BeginLibraryOpen();
        Enqueue(client => OpenLibrary(client, reload: true, summoned: false));
    }

    /// <summary>
    /// A summon over a ready library keeps search open, so keys typed while the engine reopens reach it in
    /// order; they are searched once the open is shown.
    /// </summary>
    private void BeginLibraryOpen(bool keepTyping = false)
    {
        opening = true;
        ShowScreen(null);
        SetLibraryEmpty(null);
        libraryRevision++;
        BeginInput();
        ResetPickerState();
        SetNotice(null);
        Search.IsEnabled = keepTyping && Search.IsEnabled && openedLibrary?.Condition == PickerLibraryCondition.Ready;
        FormatChooser.IsEnabled = false;
        SetSearchText("");
        SetStatus("");
        UpdateSettingsRows();
    }

    /// <summary>What was typed since the choice is searched in the library that opens.</summary>
    private void BeginLibrarySwitch(string typed)
    {
        BeginLibraryOpen(keepTyping: true);
        if (!Search.IsEnabled || typed.Length == 0)
            return;
        Search.Text = typed;
        Search.Select(typed.Length, 0);
    }

    private void CompositionStarted(TextBox sender, TextCompositionStartedEventArgs args)
    {
        composing = true;
        ShowReturnKey();
        // Even a cancelled composition retires a Return already in flight.
        if (!InputPending)
            shownInputRevision++;
        inputRevision++;
    }

    // The committed text searches once the composition ends; TextChanged may come before or after.
    private void CompositionEnded(TextBox sender, TextCompositionEndedEventArgs args)
    {
        composing = false;
        ShowReturnKey();
        long source = libraryRevision, input = inputRevision;
        DispatcherQueue.TryEnqueue(() =>
        {
            if (composing || input != inputRevision || source != libraryRevision)
                return;
            // A cancelled composition may have hidden the previous input's reply.
            if (!formatOpen && Search.Text == inputQuery && InputPending && !Practicing)
                Enqueue(client => Act(client, new PickerIntentPreview(), source, input));
            else
                QueryChanged(Search, null);
        });
    }

    private void QueryChanged(object sender, TextChangedEventArgs? args)
    {
        // Only committed text searches, so half-typed readings never flash results.
        if (composing || !Search.IsEnabled)
            return;
        if (formatOpen)
        {
            LoadFormats();
            return;
        }
        if (Search.Text == inputQuery)
            return;

        ShowScopes(null, 0);
        CloseDetails();
        inputQuery = Search.Text;
        ShowEmptySearchHint(null);
        ShowSearchTools();
        CancelResultAnnouncement();
        if (!highlightCardHidden)
        {
            highlightCardHidden = true;
            ShowHighlightCard(null);
        }
        long input = lastTyped = ++inputRevision;
        InvalidatePreview();
        long source = libraryRevision;
        var intent = new PickerIntentType(inputQuery);
        long? started = PickerEngine.TimingStart();
        Enqueue(client => Act(client, intent, source, input, started), intent);
    }

    private void SetSearchText(string text, bool select = false)
    {
        inputQuery = text;
        if (formatOpen || Search.Text == text)
            return;
        Search.Text = text;
        if (select)
            Search.SelectAll();
        else
            Search.Select(text.Length, 0);
        searchSelectionIsSeeded = select;
    }

    /// <summary>The engine turns the snip's lines into a search, or says it found no text.</summary>
    private void ApplyScreenText()
    {
        if (screenFailure is { } failure)
        {
            screenFailure = null;
            if (Search.IsEnabled)
                ScreenFailure(failure);
            return;
        }
        if (pendingScreenLines is not { } lines)
            return;
        pendingScreenLines = null;
        if (!Search.IsEnabled)
            return;

        long source = libraryRevision;
        long input = lastTyped = ++inputRevision;
        InvalidatePreview();
        Enqueue(engine => Act(engine, new PickerIntentScreenText(lines), source, input));
    }

    private void ChooseResult(PickerResult result)
    {
        if (!applying && palette is null && Search.IsEnabled && shownState?.Query == Search.Text &&
            (InputPending || result.Row.Id != shownState.Highlight) && resultGroups.Any(group => group.Contains(result)))
            SubmitAct(new PickerIntentHighlight(result.Row.Id));
    }

    private void EmptyActionClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: PickerAction action } button && CanRun(action.Id))
        {
            if (action.Intent is PickerIntentType search)
                Search.Text = search.Query;
            else
                Run(action.Id, button);
        }
    }

    private void LocatePickerLibrary()
    {
        if (openedLibrary?.File is { } missing)
            ChooseLibraryFile(this, missing: missing);
    }

    private void FocusPicker()
    {
        Control focus = EmptyPrimary.IsEnabled && LibraryScreen ? EmptyPrimary :
            Search.IsEnabled ? Search : ActionsButton;
        // Focus set on open shows no keyboard ring until a key is used.
        if (focus.FocusState == FocusState.Unfocused)
            focus.Focus(focus == Search ? FocusState.Programmatic : FocusState.Pointer);
    }

    /// <summary>Keep Search visible while a library is loading.</summary>
    private bool LibraryScreen => libraryEmpty?.Kind is PickerEmptyKind.PracticeOffer
        or PickerEmptyKind.Missing or PickerEmptyKind.Unreadable;

    /// <summary>
    /// The engine's empty state where the results go, with its own actions, as on the Mac. A search with
    /// nothing to show keeps the search and the footer; a library screen stands alone.
    /// </summary>
    private void SetLibraryEmpty(PickerEmpty? empty)
    {
        string? shown = libraryEmpty?.Title;
        libraryEmpty = empty;
        ShowResultsArea();
        ShowBands();
        ShowStatusLine();
        if (empty is null)
            return;
        EmptyTitle.Text = empty.Title;
        ToolTipService.SetToolTip(EmptyTitle, empty.Title);
        ToolTipService.SetToolTip(EmptyDetail, empty.Detail);
        EmptyDetail.Text = empty.Detail ?? "";
        EmptyDetail.Visibility = empty.Detail is null ? Visibility.Collapsed : Visibility.Visible;
        EmptyPrimary.Style = (Style)Application.Current.Resources[
            screen?.EnterAction == PickerEnterAction.Recovery && empty.Primary is not null
                ? "AccentButtonStyle" : "DefaultButtonStyle"];
        ShowEmptyAction(EmptyPrimary, empty.Primary ?? empty.Secondary);
        ShowEmptyAction(EmptySecondary, empty.Primary is null ? null : empty.Secondary);
        // The engine already announces the result count for a typed search.
        if (!LibraryScreen && shownState?.CountLabel is null && shown != empty.Title && AppWindow.IsVisible)
            FrameworkElementAutomationPeer.CreatePeerForElement(EmptyTitle)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private static void ShowEmptyAction(Button button, PickerAction? action)
    {
        button.Tag = action;
        button.Visibility = action is null ? Visibility.Collapsed : Visibility.Visible;
        if (action is null)
            return;
        button.Content = action.Label;
        button.IsEnabled = action.Enabled;
        Hint(button, action);
    }

    private void CopyClicked(object sender, RoutedEventArgs args) => Press(runAction: screen?.LookupLine is not null);

    private long BeginInput()
    {
        InvalidatePreview();
        return ++inputRevision;
    }

    private bool PickerHasFocus => active || OwnWindowActive(GetForegroundWindow());

    private DeliveryPresses.Press BeginPress(bool allowInactive = false)
    {
        StopWatchingForeground();
        nint? background = null;
        if (allowInactive && AppWindow.IsVisible && !PickerHasFocus)
            background = WatchForeground() ? GetForegroundWindow() : 0;
        var press = presses.Begin(inputRevision, editorRequest, background);
        NativePaste.Pressed(Handle, press.Id);
        return press;
    }

    private bool Wanted(DeliveryPresses.Press attempt) =>
        presses.Current(attempt) && attempt.Editor == editorRequest;

    // The paste worker must not read window state after the picker gives away focus.
    private Func<bool> PastePermission(DeliveryPresses.Press attempt, Func<bool> running) =>
        () => presses.Current(attempt) && running();

    private bool WaitingForWord(DeliveryPresses.Press attempt, NativeCapture target, long source) =>
        Wanted(attempt) && source == libraryRevision && !closing.IsCancellationRequested &&
        capture == target && !captureSuperseded && !AppWindow.IsVisible;

    /// Opens on the citation the cursor in Word is in. The engine drops it once the person did anything else.
    private async Task OfferCitationHere(PickerEngine client, nint word, string? document, ulong opening, NativeCapture captured)
    {
        try
        {
            using var deadline = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
            deadline.CancelAfter(PublicDeadlines.Fields);
            if (await WordPane.CitationHereAsync(word, document, deadline.Token) is { } citation &&
                captured == capture && captured == openedFor && AppWindow.IsVisible && ReferenceEquals(engine, client))
                Enqueue(engine => Act(engine, new PickerIntentCitationHere(citation, opening), libraryRevision, inputRevision));
        }
        catch (OperationCanceledException)
        {
            // Word took too long, or Ibis is closing: the picker stays as it opened.
        }
    }

    private void SubmitAct(PickerIntent intent, bool clearSearch = false)
    {
        // History can replace all details of an entry that keeps the same occurrence.
        if (mode == PickerMode.Editor && intent is PickerIntentUndo or PickerIntentRedo)
            CloseDetails();
        long input = BeginInput();
        long source = libraryRevision;
        if (clearSearch)
            SetSearchText("");
        var copy = intent is PickerIntentRowAction row && row.Action.Copies() ? BeginPress() : null;
        Enqueue(engine => Act(engine, intent, source, input, copy: copy), intent);
    }

    private async Task Act(PickerEngine engine, PickerIntent intent, long source, long input, long? searchStarted = null,
        DeliveryPresses.Press? copy = null)
    {
        if (Practicing)
        {
            await ActInPractice(intent, source, input);
            return;
        }
        try
        {
            var state = await engine.PickerActAsync(intent, closing.Token);
            ApplyReply(state, source, input);
            if (copy is not null && state.Effect is PickerEffectCopyCitation or PickerEffectCopy)
            {
                bool Current() => Wanted(copy) && source == libraryRevision && AppWindow.IsVisible &&
                    PickerHasFocus && ReferenceEquals(this.engine, engine) && engine.Running;
                if (!Current()) return;
                var data = state.Effect is PickerEffectCopyCitation rich ? rich.Content :
                    new PickerDragResult(((PickerEffectCopy)state.Effect).Text);
                var receipt = await NativePaste.WriteAsync(NativePaste.Begin(null, copy.Id), data.Text, data.Html, data.Rtf,
                    false, false, Current, closing.Token);
                if (receipt is uint written && Current() && (written == 0 ? SettingsDeclaration.Text("requestFailed") :
                    !NativePaste.CopyCurrent(written) ? SettingsDeclaration.Text("deliveryClipboardChanged") :
                    savedSettings?.CopyConfirmation) is { } message)
                    SetStatus(message);
                return;
            }
            if (IsCurrent(source, input) && AppWindow.IsVisible)
            {
                PickerEngine.Timing("input-to-rows", searchStarted,
                    openedFor?.Target?.App.Equals("winword.exe", StringComparison.OrdinalIgnoreCase) is true);
                if (state.Effect is { } effect and not PickerEffectRun)
                    await PerformEffect(effect);
            }
            else if (state.Effect is PickerEffectReading { Value.Turned: false })
            {
                // Forget a stale opening before another queued Read can replace it.
                await engine.PickerActAsync(new PickerIntentCloseReading(), closing.Token);
            }
        }
        catch (PickerRequestException refusal)
        {
            await RecoverPicker(engine, source, input, refusal);
        }
    }

    /// <summary>The one executor for what a reply asks, apart from running a command, which
    /// needs the palette's context: copy, open a link or file at its page, reveal, save a copy.</summary>
    private async Task PerformEffect(PickerEffect effect)
    {
        switch (effect)
        {
            case PickerEffectCopyCitation or PickerEffectCopy:
                return; // Only a row action has the clipboard mark.
            case PickerEffectOpen open:
                if (!await LaunchAsync(open.Uri, open.Page))
                    SetStatus(SettingsDeclaration.Text("requestFailed"));
                break;
            case PickerEffectHighlights highlights:
                await ShowHighlightsAsync(highlights.Value);
                break;
            case PickerEffectReading reading:
                // The view asks for its next part through this same queue, so don't hold it.
                _ = ShowReadingAsync(reading.Value);
                break;
            case PickerEffectQuickLook preview:
                await QuickLookPdfAsync(preview.Uris);
                break;
            case PickerEffectPreview preview:
                OpenPreviewFor(preview.Item, preview.Printed, words: preview.Words);
                break;
            case PickerEffectReveal reveal:
                if (!Reveal(reveal.Uri))
                    SetStatus(SettingsDeclaration.Text("requestFailed"));
                break;
            case PickerEffectAttachments choices:
                ShowAttachments(choices);
                break;
            case PickerEffectSaveCopy save:
                SaveFileCopy(save.Item, save.Name);
                break;
        }
    }

    private void SaveFileCopy(ItemRef item, string name, string? attachment = null)
    {
        try
        {
            if (LibraryFilePicker.SaveCopy(this, name) is not { } destination) return;
            long input = BeginInput();
            long source = libraryRevision;
            // Check after any earlier requests in the queue have finished.
            Enqueue(client => destination.Confirm(closing.Token) is { } target
                ? Act(client, attachment is null
                    ? new PickerIntentSavePdfCopy(target.Path, item, target.Replace)
                    : new PickerIntentSaveAttachment(attachment, target.Path, item, target.Replace), source, input)
                : Task.CompletedTask);
        }
        catch (Exception error) when (IsShellError(error))
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
        }
    }

    /// <summary>Show what the engine kept after it refused an input, unless the person has typed since.
    /// Whatever they pressed meanwhile meant the search that is going away.</summary>
    private async Task RecoverPicker(PickerEngine engine, long source, long input, PickerRequestException refusal)
    {
        if (!IsCurrent(source, input))
            return;
        string refused = Search.Text;
        var state = await engine.PickerFormatAsync(new(), closing.Token);
        if (!IsCurrent(source, formatOpen ? input : inputRevision) || Search.Text != refused)
            return;
        SetSearchText(state.Query, state.QuerySelected);
        ApplyReply(state, source, BeginInput());
        if (formatOpen)
        {
            FormatError.Message = refusal.Error.Text;
            FormatError.IsOpen = true;
        }
        else
            SetStatus(refusal.Error.Text);
    }

    /// <summary>Return, the main button, or a clicked command. The engine knows what each screen showed and
    /// decides whether this delivers, now or once the library is read.</summary>
    private void Press(DeliveryVariant variant = DeliveryVariant.Primary, ItemRef? clicked = null, bool copy = false,
        bool runAction = false, Control? origin = null)
    {
        if (Practicing)
        {
            CompletePractice();
            return;
        }
        // Return can arrive after the text changes but before TextChanged.
        QueryChanged(Search, null);
        long input = inputRevision, source = libraryRevision;
        var attempt = BeginPress(allowInactive: true);
        var intent = new PickerIntentEnter(RunAction: runAction, Clicked: clicked, Copy: copy, Press: attempt.Id,
            Shown: shownState?.Revision, Variant: variant);
        Enqueue(async engine =>
        {
            if (!Wanted(attempt) || !AppWindow.IsVisible || closing.IsCancellationRequested || source != libraryRevision)
                return;
            try
            {
                var state = await engine.PickerActAsync(intent, closing.Token);
                if (!Wanted(attempt))
                    return;
                ApplyReply(state, source, input);
                if (!Wanted(attempt) || !IsCurrent(source, input) || !AppWindow.IsVisible)
                    return;
                if (state.Effect is PickerEffectRun { Action: var action })
                    Run(action, origin);
                else if (state.Effect is { } effect)
                    await PerformEffect(effect);
            }
            catch (PickerRequestException refusal)
            {
                if (Wanted(attempt))
                    await RecoverPicker(engine, source, input, refusal);
            }
        });
    }

    private async Task Deliver(PickerEngine engine, long source, PickerDelivery press, DeliveryPresses.Press attempt)
    {
        long input = attempt.Input;
        bool StillWanted() => Wanted(attempt) && source == libraryRevision && !closing.IsCancellationRequested;
        if (!StillWanted() || !AppWindow.IsVisible)
            return;

        if (IsCurrent(source, input)) InvalidatePreview();
        DeliveryReceipt? delivered = null;
        bool hidden = false;
        bool reopen = false;
        bool heldForWord = false;
        bool toEditor = attempt.Editor is not null;
        // A summon since the engine opened retargets the picker: until it
        // reopens for the new app, Return only copies.
        bool sameCapture = !captureSuperseded && openedFor is not null && openedFor == capture;
        var openingCapture = sameCapture ? openedFor : null;
        var document = openedDocument;
        // Word can change documents without changing processes. A pinned
        // showing must still belong to its original document at delivery.
        async Task<bool> SameDocument(bool checkedByHelper = false)
        {
            if (document is null) return true;
            if (openingCapture is not { } target || savedSettings?.Preferences.RecentCitations is not true)
                return false;
            var current = await WordHistory.ReadAsync(target.Window);
            if (current is not null) return current == document;
            // Only the Word helper independently verifies this exact digest
            // before it edits. Plain paste needs a positive answer here.
            if (checkedByHelper) return true;
            await Task.Delay(40);
            return await WordHistory.ReadAsync(target.Window) == document;
        }
        var shownOver = capture;
        bool shownSuperseded = captureSuperseded;
        void HandBack()
        {
            if (IsCurrent(source, input))
            {
                input = BeginInput();
                if (!heldForWord)
                {
                    SetSearchText("");
                    ShowCitation(null);
                }
            }
            hidden = true;
            HidePopup(returnFocus: true, forDelivery: true);
        }
        CopyReason? refusal = sameCapture || toEditor ? null : CopyReason.TargetChanged;
        uint request = demo is null ? NativePaste.Begin(toEditor ? null : openingCapture, attempt.Id) : 0;
        using var answered = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        if (press.Waiting is { } waiting)
            _ = SayWaiting(waiting, source, input, attempt, answered.Token);
        try
        {
            bool Current(PickerDeliverResult grant) => StillWanted() && AppWindow.IsVisible &&
                capture == shownOver && captureSuperseded == shownSuperseded && ReferenceEquals(this.engine, engine) &&
                engine.Running && toEditor == (grant.Editor is not null) &&
                (attempt.Background is null ? PickerHasFocus :
                    !active && presses.AllowsInactiveCopy(attempt, GetForegroundWindow(), press.Intent, grant));
            delivered = await engine.DeliverAsync(press, refusal, Current, async (grant, token) =>
            {
                bool CanWrite() => Current(grant);
                if (demo is not null)
                {
                    // The document takes the citation itself, so nothing is copied or pasted.
                    if (token.IsCancellationRequested || !CanWrite()) return null;
                    HandBack();
                    demo.Insert(grant);
                    return 1;
                }
                if (grant.Editor is { } editor)
                    return await AnswerEditor(attempt, grant.Plan.Action, CanWrite, editor.Copy
                        ? () => NativePaste.WriteAsync(request, grant.Text, grant.Html, grant.Rtf, false, false, CanWrite, token)
                        : null);
                bool pasting = grant.Plan.Action == DeliveryAction.Paste;
                if (pasting && !await SameDocument(checkedByHelper: grant.Word is not null))
                {
                    if (CanWrite())
                    {
                        HidePopup();
                        notificationArea?.Notify(SettingsDeclaration.Text("picker-word-not-done"));
                    }
                    return null;
                }
                if (token.IsCancellationRequested || !CanWrite()) return null;
                heldForWord = pasting && grant.Word is not null;
                uint? receipt = heldForWord ? WordPane.Held : await NativePaste.WriteAsync(request,
                    grant.Text, grant.Html, grant.Rtf, pasting, grant.GiveBack, CanWrite, token);
                if (receipt is null || !CanWrite())
                    return receipt is > 0 && !heldForWord ? receipt : null;
                if (receipt == 0 && grant.DestinationSend is null)
                    return receipt;

                reopen = grant.Reopen is true;
                if (pasting || grant.DestinationSend is not null)
                    HandBack();
                return receipt;
            }, async receipt =>
            {
                if (demo is not null)
                    return new DeliveryEffectPasteSent();
                bool same = await SameDocument();
                return await Task.Run(() => NativePaste.Paste(receipt,
                    PastePermission(attempt, () => same && hidden && engine.Running)));
            }, demo is null ? NativePaste.CopyCurrent : _ => true, closing.Token,
            async (grant, token) =>
            {
                if (!StillWanted()) return null;
                if (openingCapture is not { Window: var window } || window == 0 || grant.Word is not { } citation)
                    return new WordInsertionRefused(WordRefusal.NotInFront);
                // Activation crosses the input queue. Wait only while the picker is giving
                // up focus, and never reclaim it from a different window.
                long deadline = Environment.TickCount64 + 1000;
                while (WaitingForWord(attempt, openingCapture, source) && engine.Running)
                {
                    token.ThrowIfCancellationRequested();
                    nint foreground = GetForegroundWindow();
                    if (foreground == window)
                    {
                        if (!await SameDocument(checkedByHelper: true) || !WaitingForWord(attempt, openingCapture, source) ||
                            !engine.Running || GetForegroundWindow() != window)
                            return StillWanted() ? new WordInsertionRefused(WordRefusal.NotInFront) : null;
                        return await WordPane.InsertAsync(citation, window, document?.Identity, token);
                    }
                    if ((foreground != 0 && foreground != Handle) || Environment.TickCount64 >= deadline)
                        break;
                    await Task.Delay(20, token);
                }
                // A failed check never writes to the clipboard and never sends Ctrl+V.
                return StillWanted() ? new WordInsertionRefused(WordRefusal.NotInFront) : null;
            }, attempt.Started);
            if (!hidden && delivered?.Effect is DeliveryEffectCopied && StillWanted())
                HandBack();
        }
        catch (PickerRequestException refusalReply) when (refusalReply.Error.Reason == ErrorReason.NotTaken)
        {
            answered.Cancel();
            if (!AppWindow.IsVisible || !IsCurrent(source, input))
                notificationArea?.Notify(refusalReply.Error.Text);
            if (StillWanted() && AppWindow.IsVisible && IsCurrent(source, input))
                await RefreshTicket();
            return;
        }
        catch (PickerRequestException refusalReply)
        {
            if (editorDelivering && editorRequest == attempt.Editor)
            {
                editorRequest = null;
                if (IsCurrent(source, input) && AppWindow.IsVisible)
                {
                    ulong refresh = presses.Revision;
                    var state = await engine.PickerActAsync(new PickerIntentType(inputQuery), closing.Token);
                    if (refresh == presses.Revision && IsCurrent(source, input))
                        ApplyReply(state, source, input);
                }
            }
            if (presses.Current(attempt) && !closing.IsCancellationRequested && input == inputRevision)
                SetStatus(refusalReply.Error.Text);
            return;
        }
        finally
        {
            answered.Cancel();
            editorDelivering = false;
            if (attempt.Background is not null && presses.Current(attempt))
                StopWatchingForeground();
            if (reopen && StillWanted() && delivered is not { KeepDraft: true } && IsCurrent(source, input))
                ReopenPinnedPicker();
        }

        // A stopped write spent its ticket. Refresh the visible draft independently of the retired press.
        async Task RefreshTicket()
        {
            ulong refresh = presses.Revision;
            var state = await engine.PickerFormatAsync(new(), closing.Token);
            if (refresh == presses.Revision && IsCurrent(source, input))
                ApplyReply(state, source, input);
        }

        if (delivered?.Effect is DeliveryEffectStopped)
        {
            if (AppWindow.IsVisible && IsCurrent(source, input))
                await RefreshTicket();
            return;
        }

        // The citation may be in the document. The person looks there, and Return can't send it again.
        // The lost connection may already have ended this input, but this opening is still on screen.
        if (StillWanted() && !hidden && delivered is { Effect: DeliveryEffectUnknown { Uncertainty: PasteUncertainty.NoAnswer } } &&
            !closing.IsCancellationRequested && AppWindow.IsVisible &&
            capture == shownOver && captureSuperseded == shownSuperseded &&
            (IsCurrent(source, input) || !ReferenceEquals(this.engine, engine)))
        {
            input = BeginInput();
            SetSearchText("");
            ShowCitation(null);
            hidden = true;
            HidePopup(returnFocus: true, forDelivery: true);
        }

        // Only the original Word window may get a focused retry. A newer
        // summon already owns the keyboard and its own capture.
        if (hidden && delivered is { SayOutside: true } && !AppWindow.IsVisible && !closing.IsCancellationRequested)
        {
            if (delivered.Effect is DeliveryEffectWriteFailed && heldForWord && StillWanted() && IsCurrent(source, input) &&
                openingCapture is { Window: var original } && original != 0 && GetForegroundWindow() == original)
            {
                ShowPopup(forceForeground: true, pressedIn: original);
                if (GetForegroundWindow() != Handle)
                    RaiseWithoutKeyboard();
                return;
            }
            if (notificationArea?.Notify(delivered.Text) is not true && delivered.Effect is DeliveryEffectWriteFailed &&
                IsCurrent(source, input))
                ReopenPinnedPicker(); // No Explorer icon. Show the notice without taking focus.
        }
        else if ((!hidden || !StillWanted()) && delivered is { Effect: DeliveryEffectDestinationSent or DeliveryEffectWordInserted } &&
            !closing.IsCancellationRequested)
            notificationArea?.Notify(delivered.Text);
        else if (hidden && delivered is { Show: true, NeedsAttention: false } && !closing.IsCancellationRequested &&
            (!AppWindow.IsVisible || delivered.Effect is not DeliveryEffectCopied))
        {
            FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseNotificationEvent(
                    AutomationNotificationKind.ActionCompleted, AutomationNotificationProcessing.CurrentThenMostRecent,
                    delivered.Text, "Delivery");
        }
        // The tray's recent citations follow the delivery, as on the Mac and GNOME.
        if (delivered is not null && !delivered.KeepDraft && !closing.IsCancellationRequested)
        {
            Enqueue(ReadSetupSettings);
            ibisWindow?.CitedChanged();
        }
        if (!StillWanted())
            return;
        if (delivered is null)
        {
            HidePopup(forDelivery: true);
            return;
        }
        if (!IsCurrent(source, input))
            return;

        if (delivered.KeepDraft)
        {
            // The engine keeps the reason and issues a fresh ticket for Try Again.
            await RefreshTicket();
            return;
        }

        if (heldForWord)
        {
            SetSearchText("");
            ShowCitation(null);
        }
        var refreshed = await engine.PickerActAsync(new PickerIntentType(inputQuery), closing.Token);
        if (!StillWanted())
            return;
        ApplyReply(refreshed, source, input);
        if (!hidden && input == inputRevision && active)
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The engine sent the rows and left the highlighted citation to format next.</summary>
    private bool PreviewPending => !Practicing && shownState?.Screen.PreviewPending is true;

    private async void Enqueue(Func<PickerEngine, Task> turn, PickerIntent? intent = null, bool next = false)
    {
        if (engine is null || closing.IsCancellationRequested)
            return;

        // Never send a queued practice search to the person's library after Escape.
        if (intent is not null && practiceEngine is { } practice)
        {
            var send = turn;
            turn = client => practiceEngine == practice ? send(client) : Task.CompletedTask;
        }
        if (next)
            turns.AddFirst((turn, intent));
        else if (turns.Last is { } tail && tail.Value.Intent is { } previous && intent?.ReplacesAdjacent(previous) is true)
            tail.Value = (turn, intent);
        else
            turns.AddLast((turn, intent));
        if (running)
            return;

        running = true;
        try
        {
            while (!closing.IsCancellationRequested && engine is { } connected && turns.First is { } first)
            {
                turns.RemoveFirst();
                runningIntent = first.Value.Intent;
                try
                {
                    await first.Value.Run(connected);
                }
                catch (PickerRequestException refusal)
                {
                    if (!closing.IsCancellationRequested)
                        SetStatus(refusal.Error.Text);
                }
            }
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
        }
        finally
        {
            running = false;
            runningIntent = null;
        }
    }

    /// <summary>Commands start with an empty Search at once: what is typed from here on looks for a command.</summary>
    private void OpenCommands()
    {
        // A second press while they open must not take back what was typed since the first.
        if (runningIntent is PickerIntentOpenPalette || turns.Any(turn => turn.Intent is PickerIntentOpenPalette))
            return;

        // WinUI can show the last letters before TextChanged. Give the engine
        // that search to restore before reusing the box for command names.
        QueryChanged(Search, null);
        SubmitAct(new PickerIntentOpenPalette(FocusedCitation()), clearSearch: true);
    }

    // WinUI can change Text before TextChanged records its input revision.
    private bool IsCurrent(long source, long input) => !closing.IsCancellationRequested &&
        source == libraryRevision && input == inputRevision && (formatOpen || Search.Text == inputQuery);

    private string SearchAfterUndo(long input, string prior) => formatOpen || (input >= lastTyped && Search.Text == prior) ? "" : Search.Text;

    private void ApplyReply(PickerState state, long source, long input)
    {
        if (closing.IsCancellationRequested || source != libraryRevision)
            return;
        demo?.Observe(state);
        // The library's arrival can answer a press after a later reply is already drawn.
        if (Practicing || shownState is not { } shown || state.Revision >= shown.Revision)
        {
            // Only typing keeps the search from the engine: a later press, such as Down, draws its own reply.
            if (state.QuerySet && input >= lastTyped && (formatOpen || Search.Text == inputQuery))
                SetSearchText(state.Query, state.QuerySelected);
            DrawReply(state, source, input);
        }
        // Undo took a library switch back. Typing since then changes nothing about that.
        if (state.Effect is PickerEffectReopenLibrary && AppWindow.IsVisible)
        {
            reopenFor = capture;
            BeginLibrarySwitch(SearchAfterUndo(input, state.Query));
            Enqueue(client => OpenLibrary(client, reload: false, summoned: false));
        }
        // The first turn after this reply, so nothing queued behind it changes what was shown.
        if (state.Deliver is { } press && presses.Answer(press.Press) is { } attempt)
            Enqueue(client => Deliver(client, source, press, attempt), next: true);
    }

    private void DrawReply(PickerState state, long source, long input)
    {
        bool noticeOpened = false;
        if (IsCurrent(source, input))
        {
            if (shownState?.Revision != state.Revision)
                foreach (var reader in previewWindows) reader.PickerChanged();
            // An effect is carried out once. It can hold a file's text, so the shown state never keeps it.
            shownState = state with { Effect = null };
            shownInputRevision = input;
            applying = true;
            try
            {
                ShowResults(state);
                ShowScreen(state);
                ShowFormat(state);
                ShowCitation(state);
                UpdatePeek();
                UpdateSheet();
                ShowScopes(state.Screen.ScopeSuggestions, state.Revision);
                ShowFilters(state.Screen.Filters, state.Query);
                ReadsAs.Text = state.ReadsAs ?? "";
                ReadsAs.Visibility = ReadsAs.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
                var deliver = state.Screen.Action(PickerActionId.Deliver);
                bool lookup = state.Screen.LookupLine is not null;
                DeliveryLabel.Text = lookup ? state.Screen.Action(PickerActionId.LookupOnline).ShortLabel : deliver.Label;
                AutomationProperties.SetName(CopyCitation, DeliveryLabel.Text);
                AutomationProperties.SetHelpText(CopyCitation, state.Screen.LookupLine ?? deliver.Refusal?.Text ?? "");
                SetLibraryEmpty(state.Screen.Empty);
                ShowHighlightCard(state);
                bool wasOpen = NoticeBar.IsOpen;
                SetNotice(state.Screen.Notice);
                noticeOpened = !wasOpen && NoticeBar.IsOpen;
                ShowEmptySearchHint(state.Screen.EmptySearchHint);
                if (state.Screen.Empty is { } empty && LibraryScreen)
                    SetStatus(empty.Title);
                else
                {
                    Status.Text = state.CountLabel ?? "";
                    ShowStatusLine();
                }

                preview = state.Screen.Action(PickerActionId.Copy).Enabled ? state.Screen.Preview : null;
                // With nothing to deliver there is no primary at all, never a disabled one. A citation
                // still being formatted keeps the button, and Return waits for it.
                ShowFooter();
                ShowPreviewStrip();
            }
            finally
            {
                applying = false;
            }
            ApplyPin(state.Screen.KeepOpen);
            ApplyFrame(state.Screen.Size);
            if (state.Screen.Addition?.Review is { } review)
                _ = ReviewAddition(review, source, input);
        }
        AnnounceState(state, noticeOpened);
    }

    private void ShowEmptySearchHint(PickerSearchHint? hint)
    {
        ShowDocumentCheck(catalog?.DocumentExtensions, DocumentAtOpening);
        if (mode != PickerMode.Results || palette is not null || LibraryScreen ||
            inputQuery.Length != 0 || ReadsAs.Text.Length != 0 || NoticeBar.IsOpen)
            hint = null;
        // Keep the caption's height over results. An empty picker has no group to carry it.
        var first = resultGroups.FirstOrDefault();
        bool inGroup = libraryEmpty is null && first?.HintVisibility == Visibility.Visible;
        first?.ShowHint(inGroup ? hint?.Text : null);
        EmptySearchKeys.Text = !inGroup && hint is not null ? hint.Text : "";
        EmptySearchKeys.Visibility = EmptySearchKeys.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        ToolTipService.SetToolTip(Search, hint?.Text);
        if (hint is not null && reportedSearchHint != hint.Opening && active && AppWindow.IsVisible)
        {
            reportedSearchHint = hint.Opening;
            Speak([hint.Text], "PickerSearchHint");
            ReportShown(hint.Opening, NoticePrompt.FirstKeysTip);
        }
    }

    /// <summary>The app takes the citation itself and is slow to: say what the picker waits for.</summary>
    private async Task SayWaiting(string words, long source, long input, DeliveryPresses.Press attempt, CancellationToken answered)
    {
        try { await Task.Delay(500, answered); }
        catch (OperationCanceledException) { return; }
        if (!answered.IsCancellationRequested && Wanted(attempt) && IsCurrent(source, input) && AppWindow.IsVisible)
            SetStatus(words);
    }

    internal void ReportRequestFailure()
    {
        if (closing.IsCancellationRequested)
            return;
        string message = SettingsDeclaration.Text("requestFailed");
        if (!AppWindow.IsVisible && notificationArea?.Notify(message) is true)
            return;
        ReopenPinnedPicker();
        SetStatus(message);
    }

    private void SetStatus(string message)
    {
        if (Status.Text == message)
            return;

        Status.Text = message;
        ShowStatusLine();
        if (message.Length > 0 && AppWindow.IsVisible)
            FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    /// <summary>
    /// The status line sits where the citation goes, so the footer stays one band. A result count gives way to
    /// the citation and to an empty state, which say more; anything else, such as a refusal, shows.
    /// </summary>
    private void ShowStatusLine()
    {
        bool count = Status.Text == shownState?.CountLabel;
        bool covered = CitationPreviewButton.Visibility == Visibility.Visible || EmptyLibrary.Visibility == Visibility.Visible;
        // The practice's line names the sample papers, which its citation already says.
        Status.Visibility = Status.Text.Length > 0 && !((count || Practicing) && covered) ? Visibility.Visible : Visibility.Collapsed;
        ShowPreviewStrip();
    }

    /// <summary>A library screen stands alone; palette mode keeps search and the list, and Enter runs the command.</summary>
    private void ShowBands()
    {
        if (LibraryScreen || palette is not null)
            SetMode(PickerMode.Results);
        SearchArea.Visibility = LibraryScreen ? Visibility.Collapsed : Visibility.Visible;
        ShowFooter();
        ShowPreviewStrip();
    }

    private enum PickerMode { Results, References, Editor, Formats }
    private PickerMode mode;
    private bool detailsOpen => mode is PickerMode.References or PickerMode.Editor;
    private bool formatOpen => mode == PickerMode.Formats;

    private bool SetMode(PickerMode next)
    {
        if (mode == next)
            return false;
        var previous = mode;
        mode = next;
        if (previous == PickerMode.Formats)
        {
            formatMenuRequest = null;
            formatList.Items.Clear();
            FormatError.IsOpen = false;
            ClearFormatPreview();
            SetSearchText(inputQuery);
        }
        if (mode != PickerMode.Editor)
        {
            editor = null;
            requestedForms = null;
        }
        if (!detailsOpen)
        {
            CitationDetailsContent.Children.Clear();
            CitationOptions.Visibility = Visibility.Collapsed;
            OrderControls.Visibility = Visibility.Collapsed;
        }
        if (formatOpen)
            Search.Text = "";
        ShowSearchPrompt();
        ShowSearchMark(searchIcon);
        ShowEmptySearchHint(screen?.EmptySearchHint);
        FormatArea.Visibility = formatOpen ? Visibility.Visible : Visibility.Collapsed;
        CitationDetailsArea.Visibility = detailsOpen ? Visibility.Visible : Visibility.Collapsed;
        HighlightArea.Visibility = SuggestionArea.Visibility = mode == PickerMode.Results ? Visibility.Visible : Visibility.Collapsed;
        Grid.SetRow(PreviewStrip, detailsOpen ? 0 : FooterRow(PickerFooterBand.Citation));
        ShelfChevron.Glyph = detailsOpen ? "\uE70E" : "\uE70D";
        ShowResultsArea();
        ShowFooter();
        ShowPreviewStrip();
        UpdatePeek();
        UpdateSheet();
        if (!detailsOpen && active && Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
        return true;
    }

    private void ShowFooter()
    {
        static Visibility Show(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;
        bool references = mode == PickerMode.Results;
        bool actions = screen is { ShowActionRow: true };
        CitationFooter.Visibility = Show(!references || Practicing || actions);
        FormatChooser.Visibility = SheetCite.Visibility =
            Show(references && !Practicing && palette is null && actions);
        ActionsButton.Visibility = Show(references);
        DetailsAdd.Visibility = Show(detailsOpen);
        DetailsCopy.Visibility = Show(detailsOpen && screen?.DeliveryPlan.Action != DeliveryAction.Copy);
        DetailsCopy.IsEnabled = CanRun(PickerActionId.Copy);
        FormatBack.Visibility = FormatOptions.Visibility = FormatOnce.Visibility = Show(formatOpen);
        if (!formatOpen)
            FormatRemember.Visibility = Visibility.Collapsed;
        ShowReturnKey();
        if (!Practicing)
            CopyCitation.Visibility = Show(!formatOpen && (screen?.LookupLine is not null ||
                screen?.EnterAction == PickerEnterAction.Deliver && (preview is not null || PreviewPending)));
    }

    private void ShowPreviewStrip()
    {
        bool citation = CitationPreviewButton.Visibility == Visibility.Visible;
        bool visible = !LibraryScreen && palette is null && !formatOpen &&
            (citation || LookupLine.Visibility == Visibility.Visible || Status.Visibility == Visibility.Visible);
        CitationLine.Visibility = citation ? Visibility.Visible : Visibility.Collapsed;
        PreviewStrip.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>The results, or the engine's empty state in their place; the open citation covers both.</summary>
    private void ShowResultsArea()
    {
        bool empty = libraryEmpty is not null;
        bool covered = mode != PickerMode.Results;
        EmptyLibrary.Visibility = empty && !covered ? Visibility.Visible : Visibility.Collapsed;
        Results.Visibility = !empty && !covered ? Visibility.Visible : Visibility.Collapsed;
        Grid.SetRow(NoticeBar, Results.Visibility == Visibility.Visible ? Grid.GetRow(Results) : FooterRow(PickerFooterBand.Notice));
    }

    private void InvalidatePreview()
    {
        preview = null;
        palette = null;
    }

    private void ReportShown(ulong opening, NoticePrompt prompt)
    {
        var intent = new PickerIntentNoticeFeedback(NoticeFeedback.Shown, opening, prompt);
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(client => Act(client, intent, source, input), intent);
    }

    private void SetNotice(PickerNotice? notice)
    {
        if (this.notice?.Id != notice?.Id)
            SetNoticePaused(null);
        this.notice = notice;
        if (AppWindow.IsVisible && !LibraryScreen && notice is { Prompt: { } prompt } &&
            reportedNotice != (notice.Opening, prompt))
        {
            reportedNotice = (notice.Opening, prompt);
            ReportShown(notice.Opening, prompt);
        }
        SetNoticeTimer(notice);
        var action = NoticeButton();
        string? message = notice?.Text;
        string? subject = notice?.Status?.Subject;
        if (action is not null)
            AutomationProperties.SetHelpText(action, subject ?? "");
        var severity = notice?.Kind switch
        {
            PickerNoticeKind.Problem when notice?.Status?.Cause == PickerProblemKind.LibraryWarnings => InfoBarSeverity.Informational,
            PickerNoticeKind.Problem => InfoBarSeverity.Warning,
            PickerNoticeKind.Copy => notice?.Status?.Fix is null ? InfoBarSeverity.Success : InfoBarSeverity.Warning,
            _ => InfoBarSeverity.Informational,
        };
        string? title = subject is not null && message?.Contains(subject, StringComparison.CurrentCulture) is false ? subject : null;
        // A library screen's body owns its message; the bar would only repeat it. Undo is still offered there.
        var visibleMessage = LibraryScreen && notice?.Kind != PickerNoticeKind.Undo ? null : message;
        SetNoticeBar(visibleMessage, severity, action, title, announceReplacement: false);
        if (visibleMessage is not null && notice?.Copies is { } copies)
        {
            var choices = new StackPanel();
            foreach (var link in copies.Links)
            {
                var button = new HyperlinkButton
                {
                    Content = new TextBlock { Text = link.Label, TextWrapping = TextWrapping.Wrap },
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Left,
                };
                AutomationProperties.SetName(button, link.Label);
                ToolTipService.SetToolTip(button, link.Url);
                button.Click += async (_, _) =>
                {
                    if (!await LaunchAsync(link.Url))
                        SetStatus(SettingsDeclaration.Text("requestFailed"));
                };
                choices.Children.Add(button);
            }
            NoticeBar.Content = choices;
        }
        // A tip is a "Did you know?", not news: a neutral bulb instead of the accent-filled info badge.
        if (notice?.Kind == PickerNoticeKind.Tip)
            NoticeBar.IconSource = TipIcon;
        NoticeBar.IsClosable = notice is { Dismissible: true };
        if (!NoticeBar.IsOpen)
            pointerOnNotice = false;
        NoticeInteractionChanged();
    }

    private DispatcherQueueTimer? noticeTimer;
    private ulong? pausedNotice;
    private bool pointerOnNotice;

    private void SetNoticeTimer(PickerNotice? current)
    {
        noticeTimer?.Stop();
        if (closing.IsCancellationRequested || !AppWindow.IsVisible || current?.RemainingMs is not { } ms || pausedNotice == current.Id)
            return;

        if (noticeTimer is null)
        {
            noticeTimer = dispatcher.CreateTimer();
            noticeTimer.IsRepeating = false;
            noticeTimer.Tick += (_, _) =>
            {
                // A queued tick can outlive the picker's AppWindow.
                if (!closing.IsCancellationRequested && notice is { } shown && pausedNotice != shown.Id && AppWindow.IsVisible)
                    SubmitPassive(new PickerIntentRefreshNotice());
            };
        }
        noticeTimer.Interval = TimeSpan.FromMilliseconds(Math.Max(1UL, ms));
        noticeTimer.Start();
    }

    private void NoticeInteractionChanged()
    {
        if (closing.IsCancellationRequested)
            return;
        bool focused = false;
        if (Layout.XamlRoot is { } root)
        {
            for (var node = FocusManager.GetFocusedElement(root) as DependencyObject; node is not null;
                node = VisualTreeHelper.GetParent(node))
            {
                if (node != NoticeBar)
                    continue;
                focused = true;
                break;
            }
        }
        SetNoticePaused(AppWindow.IsVisible && NoticeBar.IsOpen && (pointerOnNotice || focused) &&
            notice is { } shown && shown.Command != PickerActionId.OpenSource &&
            (shown.RemainingMs is not null || pausedNotice == shown.Id)
            ? shown.Id : null);
    }

    private void SetNoticePaused(ulong? next)
    {
        if (next == pausedNotice)
            return;
        if (pausedNotice is { } previous)
            SubmitPassive(new PickerIntentNoticeInteraction(previous, false));
        pausedNotice = next;
        if (next is { } current)
            SubmitPassive(new PickerIntentNoticeInteraction(current, true));
        SetNoticeTimer(notice);
    }

    private void SubmitPassive(PickerIntent intent)
    {
        long source = libraryRevision;
        Enqueue(async client =>
        {
            if (source != libraryRevision || Practicing)
                return;
            long input = inputRevision;
            var state = await client.PickerActAsync(intent, closing.Token);
            if (!opening)
                ApplyReply(state, source, input);
        });
    }

    // Segoe Fluent Icons' Lightbulb.
    private static readonly FontIconSource TipIcon = new() { Glyph = "\uEA80" };

    private void SetNoticeBar(string? message, InfoBarSeverity severity = InfoBarSeverity.Informational,
        Microsoft.UI.Xaml.Controls.Primitives.ButtonBase? action = null, string? title = null, bool announceReplacement = true)
    {
        NoticeBar.Content = null;
        if (message is null)
        {
            NoticeBar.IsOpen = false;
            NoticeBar.ActionButton = null;
            NoticeBar.Visibility = Visibility.Collapsed;
            return;
        }

        ShowEmptySearchHint(null);
        NoticeBar.ActionButton = action;
        NoticeBar.IconSource = null;
        NoticeBar.IsClosable = false;
        bool changed = NoticeBar.Message != message || NoticeBar.Title != (title ?? "");
        NoticeBar.Message = message;
        NoticeBar.Title = title ?? "";
        NoticeBar.Severity = severity;
        NoticeBar.Visibility = Visibility.Visible;
        var peer = FrameworkElementAutomationPeer.CreatePeerForElement(NoticeBar);
        // The InfoBar announces its opening. Send replacements through the same activity.
        if (!NoticeBar.IsOpen)
            NoticeBar.IsOpen = true;
        else if (changed && announceReplacement && AppWindow.IsVisible)
            peer?.RaiseNotificationEvent(AutomationNotificationKind.Other,
                AutomationNotificationProcessing.CurrentThenMostRecent,
                title is null ? message : $"{title}, {message}", "InfoBarOpenedActivityId");
    }

    /// <summary>What the engine or Windows can refuse at any time: said on screen, never the end of Ibis.</summary>
    internal static bool IsEngineError(Exception error) =>
        error is IOException or UnauthorizedAccessException or Win32Exception or JsonException or OperationCanceledException
            or ObjectDisposedException or COMException;

    internal static bool IsShellError(Exception error) =>
        IsEngineError(error) || error is InvalidCastException or InvalidOperationException or ArgumentException or NotSupportedException;

    private void ResetPickerState()
    {
        shownState = null;
        foreach (var reader in previewWindows) reader.PickerChanged();
        SetMode(PickerMode.Results);
        ClosePeek();
        catalog = null;
        CancelResultAnnouncement();
        ClearResults();
        ShowCitation(null);
        ShowScopes(null, 0);
        ShowFilters([], "");
        ReadsAs.Text = "";
        ReadsAs.Visibility = Visibility.Collapsed;
        ShowEmptySearchHint(null);
    }

    private void ShowFailure()
    {
        if (closing.IsCancellationRequested)
            return;

        engine?.Dispose();
        engine = null;
        reportedSearchHint = null;
        opening = false;
        openedLibrary = null;
        choosingLibraryFile = false;
        summonPending = false;
        turns.Clear();
        libraryRevision++;
        Search.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        BeginInput();
        ResetPickerState();
        ShowScreen(null);
        SetNotice(null);
        SetLibraryEmpty(null);
        SetStatus(SettingsDeclaration.Text("disconnected"));
        ApplyScreenText();
        ShowSettingsReadProblem(Status.Text);
        if (active && settingsWindow is null)
            ActionsButton.Focus(FocusState.Programmatic);
    }
}
