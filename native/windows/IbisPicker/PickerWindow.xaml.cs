using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Windows.UI.ViewManagement;

namespace IbisPicker;

public sealed partial class PickerWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    internal CancellationToken Lifetime => closing.Token;
    private readonly Queue<Func<PickerEngine, Task>> turns = new();
    private readonly UISettings appearance = new();
    private readonly Windows.UI.ViewManagement.AccessibilitySettings accessibility = new();
    private readonly Microsoft.UI.Dispatching.DispatcherQueue dispatcher;
    private XamlRoot? layoutRoot;
    private (double Display, double Text, double Preference) limitsScale;
    private PickerEngine? engine;
    // The latest showing's capture, and the one the engine last opened for:
    // Return pastes only while they are the same.
    private NativeCapture? capture;
    private NativeCapture? openedFor;
    private PickerHistoryDocument? openedDocument;
    private string? openedWriterToken;
    // Counts the times the picker was shown: work begun in one showing never lands in the next.
    private long showing;
    private PasteChoice? openedChoice;
    // The capture a queued reopen is for, so a stale open does not queue another.
    private NativeCapture? reopenFor;
    private PickerLibrary? openedLibrary;
    private PickerOpenResult? catalog;
    private bool running;
    private bool active;
    private bool handingOff;

    // What the engine calls this opening, or 0 while it opens. What is typed waits for it.
    private ulong session;
    private bool opening;
    private PickerScene? scene;
    // News of an opening can overtake the answer that names it.
    private readonly List<Event> early = [];
    private readonly List<string> initialTyping = [];
    private PickerTouch? openingFact;
    private nint capturedEdit;
    private CitationField? citationField;
    private PickerDocumentWord? offeredWord;
    private WordPane.Reader? wordReader;
    private ulong typed;
    // The search text the engine knows: what was sent last, or what it put there itself.
    private string fieldText = "";
    private ulong? appliedText;
    /// An input method, such as Japanese or Chinese, is composing text that is not committed yet.
    private bool composing;
    // What the window itself has to say, until the person goes on.
    private string? remark;
    private long libraryRevision;

    public PickerWindow() : this(connectServices: true) { }

    /// <summary>The Demo's picker: its documents are the only app it sees, and it takes no tray or shortcut.</summary>
    internal PickerWindow(DemoWindow demo) : this(connectServices: true, demo) { }

    private readonly DemoWindow? demo;

    private PickerWindow(bool connectServices, DemoWindow? demo = null)
    {
        this.demo = demo;
        InitializeComponent();
        Preview.IsTextTrimmedChanged += (_, _) => UpdateExpandedCitation();
        SettingsDeclaration.Mirror(this);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        Title = SettingsDeclaration.Text("pickerWindow");
        Search.PlaceholderText = SettingsDeclaration.Text("search");
        AutomationProperties.SetName(Search, Search.PlaceholderText);
        AutomationProperties.SetName(Results, SettingsDeclaration.Text("searchResults"));
        dispatcher = DispatcherQueue;
        ConfigurePopup(connectServices);
        ConfigureScene();
        ConfigureLook();
        // The search box and results handle their own drag events. File drops belong to the picker.
        Layout.AddHandler(UIElement.DragOverEvent, new DragEventHandler(FilesDragOver), handledEventsToo: true);
        Layout.AddHandler(UIElement.DropEvent, new DragEventHandler(FilesDropped), handledEventsToo: true);
        Resize();
        Layout.Loaded += LayoutLoaded;
        appearance.TextScaleFactorChanged += TextScaleChanged;
        appearance.ColorValuesChanged += ContrastChanged;
        Activated += (_, args) =>
        {
            ActivationChanged(args.WindowActivationState != WindowActivationState.Deactivated,
                OwnWindowActive(GetForegroundWindow()));
            if (!active)
            {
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
        if (activated && !active) wordReader?.Baseline();
        active = activated;
        if (!active)
        {
            ClearMenuChoice();
            ShowNumbers(false);
        }
        // ReturnFocus can deactivate synchronously or after Hide. A pinned picker may never hide.
        if (active)
        {
            handingOff = leftWindow = false;
            if (suspended) ReportFront(false);
        }
        // WM_ACTIVATEAPP distinguishes leaving Ibis from moving to Preview,
        // even while GetForegroundWindow still reports no window.
        else if (popupSubclass is null)
            Deactivated(ownWindow);
    }

    // The picker owns the tray even when hidden. WinUI exits when this last window closes.
    private void Shutdown()
    {
        CancelDelivery();
        closing.Cancel();
        refreshing?.TrySetResult(false);
        CancelResultAnnouncement();
        appearance.TextScaleFactorChanged -= TextScaleChanged;
        appearance.ColorValuesChanged -= ContrastChanged;
        if (layoutRoot is not null)
            layoutRoot.Changed -= ViewportChanged;

        foreach (var preview in previewWindows.ToArray())
            preview.Close();
        CloseSetupWindows();
        pdfShare.Dispose();
        demoHost?.Close();
        turns.Clear();
        engine?.Dispose();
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
        if (AppWindow.IsVisible)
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
            replies = new();
            Subscribe(engine);
            var origin = engine;
            origin.Changed += change => dispatcher.TryEnqueue(() => Heard(origin, change));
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
        if (editorRequest is not null || choosingLibraryFile || !EnsureEngine())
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
            catch (PickerRequestException)
            {
                notificationArea?.Notify(SettingsDeclaration.Text("requestFailed"));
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
        Search.Text = search;
        await OpenLibrary(client, reload: false, summoned: true, resume: false);
    }

    private async Task OpenLibrary(PickerEngine client, bool reload, bool summoned, bool resume = true,
        string? writerToken = null, NativeCapture? shortcut = null)
    {
        PickerOpenResult? opened = null;
        string? problem = null;
        NativeCapture? captured = capture;
        string? editor = editorRequest;
        var reader = summoned && demo is null && editor is null && writerToken is null
            ? previewWindows.FirstOrDefault(w => WinRT.Interop.WindowNative.GetWindowHandle(w) == targetWindow) : null;
        var page = reader?.ReaderPage;
        PickerTouch? zotero = null;
        long source = libraryRevision;
        opening = true;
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
            if (summoned && !searchScreenOnOpen && demo is null && editor is null && writerToken is null && choice?.Enabled == true &&
                captured is { Window: not 0 } && !captureSuperseded && capture == captured &&
                string.Equals(target?.App, "zotero.exe", StringComparison.OrdinalIgnoreCase))
            {
                string[] titles = await ZoteroTitles(captured.Window);
                zotero = titles.Length == 0 ? new PickerTouchManager(true, ZoteroPresence.Available)
                    : new PickerTouchZoteroRows(titles);
            }
            if (captured is not null && demo is null)
                NativePaste.Choose(captured, choice);
            CopyReason? reason = target is null ? CopyReason.NoTarget :
                target.Refusal ?? (choice is null ? CopyReason.PasteUnavailable : null);
            bool offerLogin = demo is null && editor is null && practice is null &&
                await WindowsLoginItem.UpdateAsync() is { IsOn: false, CanToggle: true };
            var presentation = new PickerPresentation(CopyFile: true, ShareFile: true, Copy: reason, TargetName: target?.Name, Text: target?.Text,
                OfferLogin: offerLogin, UpdateReady: SettingsUpdates.ReadyVersion, CrashReport: crashReport?.Written,
                PasteReady: reason is null);
            bool HistoryEnabled() => !captureSuperseded && captured == capture && settingsReadProblem is null &&
                savedSettings?.Preferences.RecentCitations is true;
            bool Shortcut() => HistoryEnabled() && savedSettings?.CanSuggestManuscript is true &&
                summoned && resume && openedWriterToken is null &&
                captured == capture && captured == shortcut && captured is { Selection: null } && Search.Text.Length == 0;
            bool canRead = demo is null && WordHistory.CanRead(captured, targetWindow, HistoryEnabled(), editor);
            var saved = continuing is null && canRead ? await WordHistory.CaptureAsync(targetWindow) : null;
            if (closing.IsCancellationRequested || source != libraryRevision)
                return;
            openedDocument = canRead && HistoryEnabled() ? continuing ?? saved?.History : null;
            if (summoned)
            {
                citationField = null;
                offeredWord = null;
                wordReader?.Dispose();
                wordReader = null;
                if (choice?.Enabled is true && reason is null && demo is null && editor is null && writerToken is null &&
                    practice is null && !searchScreenOnOpen && captured is { Window: not 0 } &&
                    captured.Window == targetWindow && capture == captured && !captureSuperseded && AppWindow.IsVisible)
                {
                    PickerDocument? fact = null;
                    CitationField? field = null;
                    WordPane.Reader? held = null;
                    if (WordHistory.CanRead(captured, targetWindow, savedSettings?.Preferences.WordFields == true, editor))
                    {
                        held = await WordPane.ReadAsync(targetWindow, openedDocument?.Identity, closing.Token);
                        fact = held?.Document ?? new PickerDocumentUnavailable();
                        // Selected words are searched for. Only a cursor opens on its citation.
                        if (captured.Selection is not null && fact is PickerDocumentWord word)
                            fact = word with { Citation = null };
                    }
                    else if (captured.Selection is null && capturedEdit != 0 && CitationField.IsEdit(capturedEdit) && !target!.App.Equals("winword.exe", StringComparison.OrdinalIgnoreCase))
                    {
                        field = await CitationField.ReadAsync(capturedEdit);
                        fact = field is null ? new PickerDocumentUnavailable() : field.Context();
                    }
                    if (source != libraryRevision || closing.IsCancellationRequested)
                    {
                        held?.Dispose();
                        return;
                    }
                    if (capture != captured || captureSuperseded || !AppWindow.IsVisible)
                        held?.Dispose();
                    else
                    {
                        wordReader = held;
                        offeredWord = fact as PickerDocumentWord;
                        citationField = field;
                        presentation = presentation with { Document = fact };
                    }
                }
            }
            if (Shortcut() && saved is not null)
                presentation = presentation with { ForegroundDocument = saved.Url };
            opened = await client.OpenAsync(null, closing.Token, reload: reload, language: SettingsDeclaration.Language,
                app: target?.App, identity: target?.Identity, site: target?.Site,
                choose: shareChoice is null ? null : PickerChoose.Many, resume: resume && shareChoice is null, summoned: summoned, editor: editor,
                presentation: editor is null ? presentation : null, historyDocument: openedDocument, writerToken: openedWriterToken);
        }
        catch (PickerRequestException refusal)
        {
            problem = refusal.Error.Text;
        }
        if (closing.IsCancellationRequested || source != libraryRevision)
            return;

        opening = false;
        if (editor is not null)
        {
            if (editor != editorRequest || opened is null)
            {
                ResetScene();
                if (editor == editorRequest) HidePopup();
                return;
            }
        }

        if (captured != capture)
        {
            // A summon since this open began is for another app: its scenes
            // come from the open for that app, never from this one.
            if (reopenFor != capture)
                OpenForTarget();
        }
        else if (opened is not null)
        {
            ConfirmOpening(opened);
            if (summoned && demo is null && editor is null && writerToken is null && !captureSuperseded)
            {
                openingFact = reader is not null
                    ? page is not null && previewWindows.Contains(reader) && page == reader.ReaderPage ? new PickerTouchPage(page) : null
                    : captured is { Target: not null, Selection: { Length: > 0 } selection }
                    ? new PickerTouchSelected(selection) : openedChoice?.Enabled is true && captured is { Target: not null, Browser: { Length: > 0 } url }
                    ? new PickerTouchBrowser(url) : null;
                if (zotero is not null) openingFact = zotero;
            }
            SetAppearance(opened.Appearance);
            SetAccent(opened.Accent);
            ApplyLook(opened.Density);
            ShowSearchMark(opened.SearchIcon);
            showItemType = opened.ShowItemType;
            Opened(client, opened.Revision);
            if (openedLibrary?.Condition == PickerLibraryCondition.Loading && client.LibraryChange is { } change)
                _ = ShowLibraryChange(client, change, source, opened.Revision);
            if (active && AppWindow.IsVisible && settingsWindow is null)
                FocusPicker();
        }
        else
        {
            ResetScene();
            openedLibrary = null;
            SetStatus(problem ?? "");
        }

        // Read again after opening so the Settings library row can describe what opened.
        UpdateSettingsRows();
        if (welcomeWindow is not null || settingsWindow is not null)
            await ReadSetupSettings(client);
    }

    /// <summary>The engine named this opening. What was typed meanwhile goes first, then the news that came early.</summary>
    private void Opened(PickerEngine client, ulong revision)
    {
        session = revision;
        foreach (string text in initialTyping)
            SendText(text);
        initialTyping.Clear();
        Type();
        var news = early.ToArray();
        early.Clear();
        foreach (var change in news)
            Heard(client, change);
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
                || opened.Revision != revision || catalog?.Revision != revision)
                return;
            ConfirmOpening(opened);
            ShowProgress();
            UpdateSettingsRows();
            if (welcomeWindow is not null || settingsWindow is not null)
                Enqueue(ReadSetupSettings);
        }
        catch (OperationCanceledException) { }
        catch (IOException)
        {
            if (!closing.IsCancellationRequested && client == engine && source == libraryRevision)
                ShowFailure();
        }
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
        // A reconnect or a settings refresh continues the search in the open window.
        BeginLibrarySwitch(summoned ? "" : Search.Text);
        Enqueue(client => OpenLibrary(client, reload: false, summoned: summoned, writerToken: writerToken, shortcut: shortcut));
    }

    private TaskCompletionSource<bool>? refreshing;

    private void ReloadLibrary() => _ = TryReloadLibrary();

    private Task<bool> TryReloadLibrary()
    {
        if (practice is not null || opening || composing || closing.IsCancellationRequested || !EnsureEngine())
            return Task.FromResult(false);

        BeginLibrarySwitch(Search.Text);
        var result = refreshing = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        Enqueue(async client =>
        {
            if (result != refreshing) return;
            try
            {
                await OpenLibrary(client, reload: true, summoned: false);
                result.TrySetResult(result == refreshing && catalog is not null);
            }
            finally
            {
                result.TrySetResult(false);
                if (result == refreshing) refreshing = null;
            }
        });
        return result.Task;
    }

    /// <summary>The search stays open meanwhile, and what is typed is sent once the engine names the opening.</summary>
    private void BeginLibraryOpen()
    {
        ResetScene();
        opening = true;
        ShowProgress();
        libraryRevision++;
        Search.Text = "";
        SetStatus("");
        UpdateSettingsRows();
    }

    /// <summary>What was typed since the choice is searched in the library that opens.</summary>
    private void BeginLibrarySwitch(string text)
    {
        BeginLibraryOpen();
        if (text.Length == 0)
            return;
        Search.Text = text;
        Search.Select(text.Length, 0);
    }

    private void CompositionStarted(TextBox sender, TextCompositionStartedEventArgs args)
    {
        composing = true;
        ClearMenuChoice();
        CancelDelivery();
        Press(new PickerTouchComposing());
    }

    // The committed text searches once the composition ends; TextChanged may come before or after.
    private void CompositionEnded(TextBox sender, TextCompositionEndedEventArgs args)
    {
        composing = false;
        dispatcher.TryEnqueue(() =>
        {
            Type();
            SendFilter();
            if (scene is { } current) SetField(current.Field);
        });
    }

    private void QueryChanged(TextBox sender, TextBoxTextChangingEventArgs args) => Type();

    /// <summary>Only committed text is sent, so half-typed readings never flash results.</summary>
    private void Type()
    {
        if (composing) return;
        if (session == 0)
        {
            if (opening && Search.Text != (initialTyping.LastOrDefault() ?? ""))
                initialTyping.Add(Search.Text);
            return;
        }
        if (Search.Text != fieldText) SendText(Search.Text);
    }

    private void SendText(string text)
    {
        fieldText = text;
        lastTap = null;
        remark = null;
        CancelResultAnnouncement();
        Tell(EngineMethods.PickerTyped, new PickerTyped(++typed, session, fieldText));
        if (practice is not null && !practiceTyped && text.Length > 0)
        {
            practiceTyped = true;
            welcomeWindow?.Progress(new WelcomeActionTyped());
        }
    }

    private readonly record struct Gesture(ulong Opening, ulong Scene, PickerGuard? Guard);
    private Gesture? Drawn() => scene is { } shown ? new(shown.Opening, shown.Number, CaptureGuard()) : null;

    private void Press(PickerTouch what) => Press(Drawn(), what);

    private void Press(Gesture? start, PickerTouch what)
    {
        if (start is not { } at || session == 0 || at.Opening != session) return;
        Type();
        remark = null;
        Tell(EngineMethods.PickerPress, new PickerPress(at.Opening, at.Scene, what, ClipboardGuard: at.Guard?.Value));
        if (scene?.Number == at.Scene && what is PickerTouchButton button && Named(button.Id)?.Off is { } reason)
            SetStatus(reason);
    }

    private void PressButton(string id, PickerSpot? on = null) => Press(new PickerTouchButton(id, on));

    private void Tell<T>(EngineMethod<T, PickerHeard> method, T message)
    {
        if (engine is { } client && !closing.IsCancellationRequested)
            _ = Told(client, method, message);
    }

    // The message is on its way before the first wait, so they leave in the order of the calls.
    private async Task Told<T>(PickerEngine client, EngineMethod<T, PickerHeard> method, T message)
    {
        try
        {
            await client.TellAsync(method, message, closing.Token);
        }
        catch (PickerRequestException refusal)
        {
            if (client == engine && !closing.IsCancellationRequested)
            {
                if (refusal.ClosesConnection) ShowFailure();
                else SetStatus(refusal.Error.Text);
            }
        }
        catch (Exception error) when (IsEngineError(error))
        {
            if (client == engine)
                ShowFailure();
        }
    }

    private void Heard(PickerEngine origin, Event change)
    {
        if (!ReferenceEquals(engine, origin) || closing.IsCancellationRequested)
            return;
        if (opening && change is EventScene or EventTask)
        {
            early.Add(change);
            return;
        }
        switch (change)
        {
            case EventScene { Scene: var next } when session != 0 && next.Opening == session && (scene is null || next.Number > scene.Number):
                Draw(next);
                break;
            case EventTask { Task: var news }:
                Carry(origin, news);
                break;
        }
    }

    private void FocusPicker()
    {
        // Focus set on open shows no keyboard ring until a key is used.
        var field = scene?.Panel is PickerPanelMenu ? MenuFilter : Search;
        if (field.FocusState == FocusState.Unfocused)
            field.Focus(FocusState.Programmatic);
    }

    /// <summary>Openings, settings and the reader's requests, one after another. Typing and presses never wait here.</summary>
    private async void Enqueue(Func<PickerEngine, Task> turn)
    {
        if (engine is null || closing.IsCancellationRequested)
            return;
        turns.Enqueue(turn);
        if (running)
            return;

        running = true;
        try
        {
            while (!closing.IsCancellationRequested && engine is { } connected && turns.TryDequeue(out var next))
            {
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
        remark = message.Length > 0 ? message : null;
        ShowStatusLine();
    }

    /// <summary>What the engine or Windows can refuse at any time: said on screen, never the end of Ibis.</summary>
    internal static bool IsEngineError(Exception error) =>
        error is IOException or UnauthorizedAccessException or Win32Exception or JsonException or OperationCanceledException
            or ObjectDisposedException or COMException;

    internal static bool IsShellError(Exception error) =>
        IsEngineError(error) || error is InvalidCastException or InvalidOperationException or ArgumentException or NotSupportedException;

    private void ResetScene()
    {
        pickerReview?.Hide();
        refreshing?.TrySetResult(false);
        refreshing = null;
        session = typed = 0;
        opening = false;
        scene = null;
        CancelDelivery();
        openingFact = null;
        searchScreenOnOpen = false;
        suspended = false;
        initialTyping.Clear();
        if (engine is { } client)
            foreach (var task in early.OfType<EventTask>()) Carry(client, task.Task);
        early.Clear();
        CancelMenuInput();
        fieldText = "";
        appliedText = null;
        remark = null;
        catalog = null;
        CancelResultAnnouncement();
        ShowScene(null);
        foreach (var reader in previewWindows) reader.PickerChanged();
    }

    private void ShowFailure()
    {
        if (closing.IsCancellationRequested)
            return;

        engine?.Dispose();
        engine = null;
        openedLibrary = null;
        choosingLibraryFile = false;
        summonPending = false;
        turns.Clear();
        tasks.Clear();
        libraryRevision++;
        CancelDelivery();
        if (!EndPractice()) ResetScene();
        SetStatus(SettingsDeclaration.Text("disconnected"));
        ShowSettingsReadProblem(SettingsDeclaration.Text("disconnected"));
    }
}
