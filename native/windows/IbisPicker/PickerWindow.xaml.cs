using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System.ComponentModel;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.InteropServices;
using System.Text.Json;
using Windows.Graphics;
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
    private PasteChoice? openedChoice;
    // The capture a queued reopen is for, so a stale open does not queue another.
    private NativeCapture? reopenFor;
    private PickerLibrary? openedLibrary;
    private PickerOpenResult? catalog;
    private PickerState? shownState;
    private PickerPreviewResult? preview;
    private bool running;
    private bool applying;
    private bool active;
    private bool opening;
    private string inputQuery = "";
    /// An input method, such as Japanese or Chinese, is composing text that is not committed yet.
    private bool composing;
    private PickerRequestException? searchRefusal;
    private long shownInputRevision = -1;
    private long inputRevision;
    private long libraryRevision;
    private bool InputPending => shownInputRevision != inputRevision;

    public PickerWindow() : this(connectServices: true) { }

    private PickerWindow(bool connectServices)
    {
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
        ActionsButton.Content = SettingsDeclaration.Text("actionsTitle");
        AutomationProperties.SetName(ActionsButton, (string)ActionsButton.Content);
        CopyCitation.Content = SettingsDeclaration.Text("editCopy");
        dispatcher = DispatcherQueue;
        ConfigurePopup(connectServices);
        ConfigureCommands();
        ConfigureRows();
        ConfigureCitation();
        ConfigureFormats();
        ConfigureLook();
        // The search box and results handle their own drag events. File drops belong to the picker.
        Layout.AddHandler(UIElement.DragOverEvent, new DragEventHandler(LibraryDragOver), handledEventsToo: true);
        Layout.AddHandler(UIElement.DropEvent, new DragEventHandler(LibraryDropped), handledEventsToo: true);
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
            active = args.WindowActivationState != WindowActivationState.Deactivated;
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
            _ = ObserveDesktop();
            _ = LoadPreviewKeys();
        }
    }

    // The picker owns the tray even when hidden. WinUI exits when this last window closes.
    private void Shutdown()
    {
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
            if (!closing.IsCancellationRequested)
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
        if (closing.IsCancellationRequested)
            return false;
        if (engine is not null)
            return true;

        try
        {
            engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                interfaceLanguage: SettingsDeclaration.Language);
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
                    is not SystemActionResultText result || closing.IsCancellationRequested)
                    return;
                CancelScreenSearch();
                ShowPopup(forceForeground: true, openLibrary: false);
                reopenFor = capture;
                BeginLibraryOpen();
                await OpenLibrary(client, reload: false, summoned: true, reference: result.Text);
            }
            catch (PickerRequestException refusal)
            {
                notificationArea?.Notify(refusal.Error.Text);
            }
        });
    }

    private async Task OpenLibrary(PickerEngine client, bool reload, bool summoned, string? reference = null)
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
            openedFor = captured;
            var target = captured?.Target;
            var choice = await CapturePolicy(client, target);
            openedChoice = choice;
            if (captured is not null)
                NativePaste.Choose(captured, choice);
            CopyReason? reason = target is null ? CopyReason.NoTarget :
                target.Refusal ?? (choice is null ? CopyReason.PasteUnavailable : null);
            var presentation = new PickerPresentation(Copy: reason, TargetName: target?.Name,
                PasteReady: reason is null);
            opened = await client.OpenAsync(null, closing.Token, reload: reload, language: SettingsDeclaration.Language,
                app: target?.App, identity: target?.Identity, site: target?.Site, resume: reference is null, summoned: summoned, editor: editor,
                presentation: editor is null ? presentation : null);
            if (closing.IsCancellationRequested)
                return;
            if (source != libraryRevision)
                return;
            state = reference is not null
                ? await client.ActAsync(new PickerIntentType(reference), closing.Token)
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
            showItemType = opened.ShowItemType;
            previewPanel = opened.PreviewPanel;
            if (summoned || shownState is null)
                peekOverride = null;
            Search.IsEnabled = ready || openedLibrary?.Condition == PickerLibraryCondition.Loading;
            if (reference is null && !ReferenceEquals(state, opened.State))
                AnnounceState(opened.State, noticeOpened: false);
            ApplyReply(state, source, input, restoreQuery: summoned);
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
            // A short line selected in the app seeds the search, as on the Mac.
            if (screenFailure is null && pendingScreenLines is null && captured?.Selection is { Length: > 0 } selected && Search.IsEnabled && Search.Text.Length == 0)
                Search.Text = selected;
            else if (summoned && Search.IsEnabled && input == inputRevision && editor is null && captured?.Clue is { } clue &&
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
            if ((shownState is null || opened.State.Revision > shownState.Revision) && opened.State.Query == inputQuery)
                ApplyReply(opened.State, source, inputRevision);
            FinishHeldReturn();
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
        var sources = await client.ReadSettingsAsync(closing.Token, discover: true);
        return await client.ActAsync(new PickerIntentPresentation(presentation with {
            HasPreviousZotero = sources.PreviousNightlyZotero is not null, ZoteroPresence = sources.ZoteroPresence
        }), closing.Token);
    }

    private async Task<PasteChoice?> CapturePolicy(PickerEngine client, PasteTarget? target)
    {
        if (target is null)
            return null;
        try
        {
            return await client.CapturePolicyAsync(target.App, target.Identity, closing.Token);
        }
        catch (PickerRequestException)
        {
            return null;
        }
    }

    /// <summary>Open for the app now in front and let the engine restore a recently dismissed draft.</summary>
    private void OpenForTarget(bool summoned = true)
    {
        reopenFor = capture;
        if (summoned)
            highlightCardHidden = false;
        BeginLibraryOpen(keepTyping: summoned);
        Enqueue(client => OpenLibrary(client, reload: false, summoned: summoned));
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

    private void CompositionStarted(TextBox sender, TextCompositionStartedEventArgs args)
    {
        composing = true;
        // Even a cancelled composition retires a Return already in flight.
        heldReturn = null;
        if (!InputPending)
            shownInputRevision++;
        inputRevision++;
    }

    // The committed text searches once the composition ends; TextChanged may come before or after.
    private void CompositionEnded(TextBox sender, TextCompositionEndedEventArgs args)
    {
        composing = false;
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

        CloseDetails();
        inputQuery = Search.Text;
        ShowSearchTools();
        CancelResultAnnouncement();
        if (!highlightCardHidden)
        {
            highlightCardHidden = true;
            ShowHighlightCard(null);
        }
        long input = ++inputRevision;
        InvalidatePreview();
        long source = libraryRevision;
        var intent = new PickerIntentType(inputQuery);
        long? started = PickerEngine.TimingStart();
        Enqueue(client => Act(client, intent, source, input, started), intent);
    }

    private void SetSearchText(string text, bool restoreQuery = false)
    {
        inputQuery = text;
        if (formatOpen || Search.Text == text)
            return;
        // Only a query restored into an empty field is replaceable. A later reply
        // echoing the person's first keystrokes must leave the caret alone.
        bool select = restoreQuery && Search.Text.Length == 0;
        Search.Text = text;
        if (select)
            Search.SelectAll();
        else
            Search.Select(text.Length, 0);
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
        long input = ++inputRevision;
        InvalidatePreview();
        Enqueue(engine => Act(engine, new PickerIntentScreenText(lines), source, input));
    }

    private void ResultSelected(object sender, SelectionChangedEventArgs args)
    {
        if (!applying && shownState?.Query == Search.Text && Results.SelectedItem is PickerResult result)
            SubmitAct(new PickerIntentHighlight(result.Row.Id));
    }

    private void EmptyActionClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: PickerAction action } button && CanRun(action.Id))
            Run(action.Id, button);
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
        EmptySymbol.Glyph = empty.Kind switch
        {
            PickerEmptyKind.NoMatches => "\uE721",
            PickerEmptyKind.Missing or PickerEmptyKind.Unreadable => "\uE7BA",
            PickerEmptyKind.NewLibrary or PickerEmptyKind.Loading => "\uE8F1",
            PickerEmptyKind.PracticeOffer or PickerEmptyKind.PracticeSearch => "\uE7BE",
        };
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

    /// <summary>Alt with a click copies instead of pasting, as the button's tooltip says.</summary>
    private void CopyClicked(object sender, RoutedEventArgs args) => SubmitCopy(copyOnly:
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Menu).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down));

    private long BeginInput()
    {
        heldReturn = null;
        InvalidatePreview();
        return ++inputRevision;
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
        Enqueue(engine => Act(engine, intent, source, input), intent);
    }

    private async Task Act(PickerEngine engine, PickerIntent intent, long source, long input, long? searchStarted = null)
    {
        if (Practicing)
        {
            await ActInPractice(intent, source, input);
            return;
        }
        // A refused search or move leaves the previous highlight in the engine. A queued
        // Add and Toggle wait for a new search or a fresh reply.
        if (searchRefusal is { } refused && intent is PickerIntentAdd or PickerIntentToggle or PickerIntentToggleHighlighted
            or PickerIntentMove or PickerIntentHighlight)
        {
            await RecoverPicker(engine, source, input, refused);
            return;
        }
        try
        {
            var state = await engine.ActAsync(intent, closing.Token);
            if (intent is PickerIntentType or PickerIntentScreenText or PickerIntentClearSearch or PickerIntentStartOver)
                searchRefusal = null;
            ApplyReply(state, source, input);
            if (IsCurrent(source, input) && AppWindow.IsVisible)
            {
                PickerEngine.Timing("input-to-rows", searchStarted,
                    openedFor?.Target?.App.Equals("winword.exe", StringComparison.OrdinalIgnoreCase) == true);
                if (state.Effect is { } effect and not PickerEffectRun)
                    await PerformEffect(effect);
            }
        }
        catch (PickerRequestException refusal)
        {
            if (intent is PickerIntentType or PickerIntentScreenText or PickerIntentClearSearch or PickerIntentStartOver
                or PickerIntentMove or PickerIntentHighlight)
                searchRefusal = refusal;
            await RecoverPicker(engine, source, input, refusal);
        }
    }

    /// <summary>The one executor for what a reply asks, apart from running a command, which
    /// needs the palette's context: copy, open a link or file at its page, reveal, save a copy.</summary>
    private async Task PerformEffect(PickerEffect effect)
    {
        switch (effect)
        {
            case PickerEffectCopyCitation citation:
                var package = new Windows.ApplicationModel.DataTransfer.DataPackage();
                SetCitationContent(package, citation.Content);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(package);
                break;
            case PickerEffectCopy copy:
                CopyText(copy.Text);
                break;
            case PickerEffectOpen open:
                if (!await LaunchAsync(open.Uri, open.Page))
                    SetStatus(SettingsDeclaration.Text("requestFailed"));
                break;
            case PickerEffectQuickLook preview:
                await QuickLookPdfAsync(preview.Uris);
                break;
            case PickerEffectPreview preview:
                OpenPreviewFor(preview.Item, preview.Printed);
                break;
            case PickerEffectReveal reveal:
                if (!Reveal(reveal.Uri))
                    SetStatus(SettingsDeclaration.Text("requestFailed"));
                break;
            case PickerEffectSaveCopy save:
                // The dialog asks before replacing a file; the engine then copies.
                if (LibraryFilePicker.SaveCopy(this, save.Name) is { } destination)
                    SubmitAct(new PickerIntentSavePdfCopy(destination, save.Item));
                break;
        }
    }

    private async Task RecoverPicker(PickerEngine engine, long source, long input, PickerRequestException refusal)
    {
        if (IsCurrent(source, input))
        {
            // Restore the engine's query and controls if an optimistic edit was refused.
            var state = await engine.ReadPickerAsync(closing.Token);
            ApplyReply(state, source, input);
            if (IsCurrent(source, input))
            {
                searchRefusal = null;
                if (formatOpen)
                {
                    FormatError.Message = refusal.Error.Text;
                    FormatError.IsOpen = true;
                }
                else
                    SetStatus(refusal.Error.Text);
            }
        }
    }

    private void SubmitCopy(bool copyOnly = false)
    {
        if (Practicing)
        {
            CompletePractice();
            return;
        }
        if (!Search.IsEnabled)
            return;

        long input = inputRevision;
        long source = libraryRevision;
        // The highlight counts as seen only when the rows shown are for the typed text.
        var seen = InputPending ? null : shownState?.Highlight;
        var shownPlan = shownState?.Screen.DeliveryPlan;
        string query = inputQuery;
        long? started = PickerEngine.TimingStart();
        Enqueue(engine => Copy(engine, source, input, query, copyOnly, seen, shownPlan, started: started));
    }

    private async Task<bool> ValidateDeliveryInput(PickerEngine engine, long source, long input, string query)
    {
        // Recovery can restore the prior query without advancing the input revision.
        if (composing || !IsCurrent(source, input) || query != inputQuery || !AppWindow.IsVisible)
            return false;
        if (searchRefusal is not { } refused)
            return true;
        await RecoverPicker(engine, source, input, refused);
        return false;
    }

    private async Task Copy(PickerEngine engine, long source, long input, string query, bool copyOnly, ItemRef? seen,
        DeliveryPlan? shownPlan, ItemRef? clicked = null, long? started = null)
    {
        if (!await ValidateDeliveryInput(engine, source, input, query))
            return;
        // The engine formats the citation and decides whether Enter delivers it: a decided
        // citation, or one that cites the highlight already shown when Enter was pressed.
        var answer = await engine.ActAsync(new PickerIntentEnter(RunAction: false, Clicked: clicked, Seen: seen), closing.Token);
        ApplyReply(answer, source, input);
        await DeliverEnter(engine, answer, source, input, shownPlan, copyOnly ? PickerActionId.Copy : PickerActionId.Deliver, started);
    }

    private (ulong Press, long Source, long Input, DeliveryPlan? Plan, PickerActionId Action, long? Started)? heldReturn;

    private Task DeliverEnter(PickerEngine client, PickerState answer, long source, long input,
        DeliveryPlan? plan, PickerActionId action, long? started)
    {
        if (answer.HeldReturn is { } press && IsCurrent(source, input))
        {
            heldReturn = (press, source, input, plan, action, started);
            FinishHeldReturn();
        }
        return answer.Deliver && answer.Screen.Preview is { } selected
            ? DeliverPreview(client, source, input, selected, plan, action, started)
            : Task.CompletedTask;
    }

    // The opening event and the Enter reply can reach the dispatcher in either order.
    private void FinishHeldReturn()
    {
        if (heldReturn is not { } held || openedLibrary?.Condition == PickerLibraryCondition.Loading)
            return;
        heldReturn = null;
        if (catalog?.State is { Deliver: true, Screen.Preview: { } selected } state && state.HeldReturn == held.Press)
            Enqueue(client => DeliverPreview(client, held.Source, held.Input, selected, held.Plan, held.Action, held.Started));
    }

    private async Task DeliverPreview(PickerEngine engine, long source, long input, PickerPreviewResult selected,
        DeliveryPlan? shownPlan, PickerActionId action, long? started = null)
    {
        if (composing || !AppWindow.IsVisible || !IsCurrent(source, input) || preview?.Ticket != selected.Ticket)
            return;

        InvalidatePreview();
        DeliveryReceipt? delivered;
        bool hidden = false;
        bool heldForWord = false;
        bool toEditor = editorRequest is not null;
        // A summon since the engine opened retargets the picker: until it
        // reopens for the new app, Return only copies.
        bool sameCapture = !captureSuperseded && openedFor is not null && openedFor == capture;
        var openingCapture = sameCapture ? openedFor : null;
        CopyReason? refusal = sameCapture || toEditor ? null : CopyReason.TargetChanged;
        var shown = shownPlan?.Action ?? DeliveryAction.Copy;
        DeliveryIntent intent = action switch
        {
            PickerActionId.Copy => new DeliveryIntentCopy(),
            PickerActionId.DeliverBibliography => new DeliveryIntentReturnBibliography(
                Refusal: refusal, Shown: shown, ShownReason: shownPlan?.Reason),
            _ => new DeliveryIntentReturn(Refusal: refusal, Shown: shown, ShownReason: shownPlan?.Reason),
        };
        uint request = toEditor ? 0 : NativePaste.Begin(openingCapture);
        try
        {
            delivered = await engine.DeliverAsync(selected, intent, grant =>
            {
                if (!active || !IsCurrent(source, input))
                    return 0;
                bool pasting = grant.Plan.Action == DeliveryAction.Paste;
                // An app that took the citation itself (LibreOffice, LyX) gets the keyboard back, as after a paste.
                bool sent = grant.DestinationSend is not null;
                if (grant.Editor is { } editor)
                {
                    editorDelivering = true;
                    uint copied = editor.Copy ? NativePaste.Write(NativePaste.Begin(null), grant, paste: false) : 0u;
                    uint accepted = grant.Plan.Action == DeliveryAction.SendToEditor ? 1u : copied;
                    if (accepted != 0)
                        RememberAppend(grant.ProjectAppend);
                    return accepted;
                }
                // Word may take it as a live citation: the clipboard waits.
                heldForWord = pasting && grant.Word is not null;
                uint receipt = heldForWord ? WordPane.Held : NativePaste.Write(request, grant, pasting);
                if (receipt == 0 && !sent)
                    return 0;

                RememberAppend(grant.ProjectAppend);
                // A held Word grant keeps the draft until the write's outcome is known.
                // Advance the revision in either case so a queued Return cannot reuse this turn.
                input = BeginInput();
                if (!heldForWord)
                {
                    SetSearchText("");
                    ShowCitation(null);
                }
                if (pasting || sent || screen?.KeepOpen == true)
                {
                    // Delivery gives the captured window focus. A pinned picker comes back unfocused.
                    hidden = true;
                    HidePopup(returnFocus: true, forDelivery: true);
                }
                return receipt;
            }, receipt => Task.Run(() => NativePaste.Paste(receipt, () => engine.Running)), closing.Token,
            async (grant, token) =>
            {
                if (openingCapture is not { Window: var window } || window == 0 || grant.Word is not { } citation)
                    return new DeliveryEffectWriteFailed();
                // Activation crosses the input queue. Wait only while the picker is giving
                // up focus, and never reclaim it from a different window.
                long deadline = Environment.TickCount64 + 1000;
                while (capture == openingCapture && !captureSuperseded && !AppWindow.IsVisible &&
                    IsCurrent(source, input) && engine.Running)
                {
                    token.ThrowIfCancellationRequested();
                    nint foreground = GetForegroundWindow();
                    if (foreground == window)
                        return await WordPane.InsertAsync(citation, window, token) ?? new DeliveryEffectWriteFailed();
                    if ((foreground != 0 && foreground != Handle) || Environment.TickCount64 >= deadline)
                        break;
                    await Task.Delay(20, token);
                }
                // The receipt offers Copy after an explicit refusal. A failed check
                // never writes to the clipboard and never sends Ctrl+V.
                return new DeliveryEffectWriteFailed();
            }, started);
        }
        catch (PickerRequestException refusalReply)
        {
            if (editorDelivering)
            {
                editorRequest = null;
                if (IsCurrent(source, input))
                    ApplyReply(await engine.ActAsync(new PickerIntentType(inputQuery), closing.Token), source, input);
            }
            if (!closing.IsCancellationRequested && input == inputRevision)
                SetStatus(refusalReply.Error.Text);
            return;
        }
        finally
        {
            editorDelivering = false;
            if (hidden && IsCurrent(source, input))
                ReopenPinnedPicker();
        }

        // The engine publishes the outcome on the delivery stream. A hidden
        // picker must never forward the citation or target to a tray balloon.
        if (hidden && delivered is { Show: true, NeedsAttention: false } && !closing.IsCancellationRequested &&
            (!AppWindow.IsVisible || delivered.Effect is not DeliveryEffectCopied))
        {
            FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseNotificationEvent(
                    AutomationNotificationKind.ActionCompleted, AutomationNotificationProcessing.CurrentThenMostRecent,
                    delivered.Text, "Delivery");
        }
        // The tray's recent citations follow the delivery, as on the Mac and GNOME.
        if (delivered is not null && delivered.Effect is not DeliveryEffectWriteFailed && !closing.IsCancellationRequested)
            Enqueue(ReadSetupSettings);
        if (!IsCurrent(source, input))
            return;
        if (delivered is null)
        {
            HidePopup(forDelivery: true);
            return;
        }

        if (delivered.Effect is DeliveryEffectWriteFailed)
        {
            // The engine spent the ticket even though the clipboard refused it.
            ApplyReply(await engine.ReadPickerAsync(closing.Token), source, input);
            if (!closing.IsCancellationRequested && input == inputRevision)
                SetStatus(delivered.Text);
            return;
        }

        if (heldForWord)
        {
            SetSearchText("");
            ShowCitation(null);
        }
        ApplyReply(await engine.ActAsync(new PickerIntentType(inputQuery), closing.Token), source, input);
        if (closing.IsCancellationRequested)
            return;
        if (!hidden && input == inputRevision && active)
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The engine sent the rows and left the highlighted citation to format next.</summary>
    private bool PreviewPending => !Practicing && shownState?.Screen.PreviewPending == true;

    /// <summary>
    /// Once the typed and moved turns are done, ask for the citation they left pending, so fast typing
    /// and arrowing never wait on citation formatting.
    /// </summary>
    private bool NextPreviewTurn([NotNullWhen(true)] out Func<PickerEngine, Task>? turn)
    {
        turn = null;
        if (!PreviewPending || askedForPreview)
            return false;
        askedForPreview = true;
        long source = libraryRevision;
        long input = inputRevision;
        turn = engine => Act(engine, new PickerIntentPreview(), source, input);
        return true;
    }

    private bool askedForPreview;

    private async void Enqueue(Func<PickerEngine, Task> turn, PickerIntent? intent = null)
    {
        if (engine is null || closing.IsCancellationRequested)
            return;

        if (turns.Last is { } tail && tail.Value.Intent is { } previous && intent?.ReplacesAdjacent(previous) == true)
            tail.Value = (turn, intent);
        else
            turns.AddLast((turn, intent));
        if (running)
            return;

        running = true;
        try
        {
            while (!closing.IsCancellationRequested && engine is { } connected)
            {
                Func<PickerEngine, Task>? next;
                if (turns.First is { } first)
                {
                    next = first.Value.Run;
                    turns.RemoveFirst();
                    askedForPreview = false;
                }
                else if (!NextPreviewTurn(out next))
                    break;
                try
                {
                    await next(connected);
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
        }
    }

    // WinUI can change Text before TextChanged records its input revision.
    private bool IsCurrent(long source, long input) => !closing.IsCancellationRequested &&
        source == libraryRevision && input == inputRevision && (formatOpen || Search.Text == inputQuery);

    private void ApplyReply(PickerState state, long source, long input, bool restoreQuery = false)
    {
        if (closing.IsCancellationRequested || source != libraryRevision)
            return;

        if (!Practicing && shownState is { } shown && state.Revision < shown.Revision)
            return;
        bool noticeOpened = false;
        if (IsCurrent(source, input))
        {
            shownState = state;
            shownInputRevision = input;
            applying = true;
            try
            {
                SetSearchText(state.Query, restoreQuery);
                ShowResults(state);
                ShowScreen(state);
                ShowFormat(state);
                ShowCitation(state);
                UpdatePeek();
                ReadsAs.Text = state.ReadsAs ?? "";
                ReadsAs.Visibility = ReadsAs.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
                var deliver = state.Screen.Action(PickerActionId.Deliver);
                CopyCitation.Content = deliver.Label;
                AutomationProperties.SetHelpText(CopyCitation, deliver.Refusal?.Text ?? "");
                SetLibraryEmpty(state.Screen.Empty);
                ShowHighlightCard(state);
                bool wasOpen = NoticeBar.IsOpen;
                SetNotice(state.Screen.Notice);
                noticeOpened = !wasOpen && NoticeBar.IsOpen;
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
            ApplyHeightStep(state.Screen);
            if (state.Screen.Addition?.Review is { } review)
                _ = ReviewAddition(review, source, input);

        }
        AnnounceState(state, noticeOpened);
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
        }
        if (formatOpen)
            Search.Text = "";
        ShowSearchPrompt();
        FormatArea.Visibility = formatOpen ? Visibility.Visible : Visibility.Collapsed;
        CitationDetailsArea.Visibility = detailsOpen ? Visibility.Visible : Visibility.Collapsed;
        SuggestionArea.Visibility = mode == PickerMode.Results ? Visibility.Visible : Visibility.Collapsed;
        Grid.SetRow(PreviewStrip, detailsOpen ? 0 : 2);
        ShelfChevron.Glyph = detailsOpen ? "\uE70E" : "\uE70D";
        ShowResultsArea();
        ShowFooter();
        ShowPreviewStrip();
        if (!detailsOpen && active && Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
        return true;
    }

    private void ShowFooter()
    {
        static Visibility Show(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;
        bool references = mode == PickerMode.Results;
        CitationFooter.Visibility = Show(!references || Practicing || screen?.ShowActionRow == true);
        FormatChooser.Visibility = Show(references && !Practicing);
        ActionsButton.Visibility = Show(references);
        DetailsAdd.Visibility = Show(detailsOpen);
        DetailsCopy.Visibility = Show(detailsOpen && screen?.DeliveryPlan.Action != DeliveryAction.Copy);
        DetailsCopy.IsEnabled = CanRun(PickerActionId.Copy);
        FormatBack.Visibility = FormatOptions.Visibility = FormatOnce.Visibility = Show(formatOpen);
        if (!formatOpen)
            FormatRemember.Visibility = Visibility.Collapsed;
        if (!Practicing)
            CopyCitation.Visibility = Show(!formatOpen && screen?.EnterAction == PickerEnterAction.Deliver &&
                (preview is not null || PreviewPending));
    }

    /// <summary>The strip shows while it has a citation or a status, never over a library screen or the palette.</summary>
    private void ShowPreviewStrip()
    {
        PreviewStrip.Visibility = !LibraryScreen && palette is null && !formatOpen &&
            (CitationPreviewButton.Visibility == Visibility.Visible || Status.Visibility == Visibility.Visible)
            ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>The results, or the engine's empty state in their place; the open citation covers both.</summary>
    private void ShowResultsArea()
    {
        bool empty = libraryEmpty is not null;
        bool covered = mode != PickerMode.Results;
        EmptyLibrary.Visibility = empty && !covered ? Visibility.Visible : Visibility.Collapsed;
        Results.Visibility = !empty && !covered ? Visibility.Visible : Visibility.Collapsed;
    }

    private void InvalidatePreview()
    {
        preview = null;
        palette = null;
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
            var intent = new PickerIntentNoticeFeedback(NoticeFeedback.Shown, notice.Opening, prompt);
            long source = libraryRevision;
            long input = inputRevision;
            Enqueue(client => Act(client, intent, source, input), intent);
        }
        SetNoticeTimer(notice);
        var action = NoticeButton();
        string? message = notice?.Text;
        string? subject = notice?.Status?.Subject;
        if (action is not null)
            AutomationProperties.SetHelpText(action, subject ?? "");
        var severity = notice?.Kind switch
        {
            PickerNoticeKind.Problem => InfoBarSeverity.Warning,
            PickerNoticeKind.Copy => notice?.Status?.Fix is null ? InfoBarSeverity.Success : InfoBarSeverity.Warning,
            _ => InfoBarSeverity.Informational,
        };
        string? title = subject is not null && message?.Contains(subject, StringComparison.CurrentCulture) == false ? subject : null;
        // A library screen's body owns its message; the bar would only repeat it.
        var visibleMessage = LibraryScreen ? null : message;
        SetNoticeBar(visibleMessage, severity, action, title, announceReplacement: false);
        // A tip is a "Did you know?", not news: a neutral bulb instead of the accent-filled info badge.
        if (notice?.Kind == PickerNoticeKind.Tip)
            NoticeBar.IconSource = TipIcon;
        NoticeBar.IsClosable = notice?.Dismissible == true;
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
                    RefreshNotice(new PickerIntentRefreshNotice());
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
            notice is { } shown && (shown.RemainingMs is not null || pausedNotice == shown.Id)
            ? shown.Id : null);
    }

    private void SetNoticePaused(ulong? next)
    {
        if (next == pausedNotice)
            return;
        if (pausedNotice is { } previous)
            RefreshNotice(new PickerIntentNoticeInteraction(previous, false));
        pausedNotice = next;
        if (next is { } current)
            RefreshNotice(new PickerIntentNoticeInteraction(current, true));
        SetNoticeTimer(notice);
    }

    private void RefreshNotice(PickerIntent intent)
    {
        long source = libraryRevision;
        Enqueue(async client =>
        {
            if (source != libraryRevision || Practicing)
                return;
            long input = inputRevision;
            var state = await client.ActAsync(intent, closing.Token);
            if (!opening)
                ApplyReply(state, source, input);
        });
    }

    // Segoe Fluent Icons' Lightbulb.
    private static readonly FontIconSource TipIcon = new() { Glyph = "\uEA80" };

    private void SetNoticeBar(string? message, InfoBarSeverity severity = InfoBarSeverity.Informational,
        Microsoft.UI.Xaml.Controls.Primitives.ButtonBase? action = null, string? title = null, bool announceReplacement = true)
    {
        if (message is null)
        {
            NoticeBar.IsOpen = false;
            NoticeBar.ActionButton = null;
            NoticeBar.Visibility = Visibility.Collapsed;
            return;
        }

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

    internal static bool IsEngineError(Exception error) =>
        error is IOException or Win32Exception or JsonException or OperationCanceledException or ObjectDisposedException;

    private void ResetPickerState()
    {
        shownState = null;
        SetMode(PickerMode.Results);
        ClosePeek();
        catalog = null;
        searchRefusal = null;
        CancelResultAnnouncement();
        ClearResults();
        ShowCitation(null);
        ReadsAs.Text = "";
        ReadsAs.Visibility = Visibility.Collapsed;
    }

    private void ShowFailure()
    {
        if (closing.IsCancellationRequested)
            return;

        engine?.Dispose();
        engine = null;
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
