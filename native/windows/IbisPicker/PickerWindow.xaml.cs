using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Windows.Graphics;
using Windows.System;
using Windows.UI.ViewManagement;

namespace IbisPicker;

public sealed partial class PickerWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    private readonly Queue<Func<PickerEngine, Task>> turns = new();
    private readonly UISettings appearance = new();
    private readonly Dictionary<string, RadioMenuFlyoutItem> formats = new();
    private readonly MenuFlyoutItem usualFormat = new() { Text = "Use default format", IsEnabled = false };
    private readonly Microsoft.UI.Dispatching.DispatcherQueue dispatcher;
    private XamlRoot? layoutRoot;
    private (double Display, double Text) limitsScale;
    private PickerEngine? engine;
    private PickerEmpty? libraryEmpty;
    private string? copyConfirmation;
    // The latest showing's capture, and the one the engine last opened for:
    // Return pastes only while they are the same.
    private NativeCapture? capture;
    private NativeCapture? openedFor;
    // The capture a queued reopen is for, so a stale open does not queue another.
    private NativeCapture? reopenFor;
    private bool pasteReady;
    private PickerLibrary? openedLibrary;
    private PickerPreviewResult? preview;
    private bool running;
    private bool applying;
    private bool active;
    private bool opening;
    private bool menuOpen;
    private string inputQuery = "";
    private long shownQueryRevision = -1;
    private long announcedCountRevision = -1;
    private long queryRevision;
    private long inputRevision;
    private long libraryRevision;

    public PickerWindow()
    {
        InitializeComponent();
        string screenSearchLabel = SettingsDeclaration.Text("searchFromScreen");
        AutomationProperties.SetName(ScreenSearchButton, screenSearchLabel);
        ToolTipService.SetToolTip(ScreenSearchButton, screenSearchLabel);
        dispatcher = DispatcherQueue;
        ConfigurePopup();
        ConfigureCommands();
        SetInitialSize();
        FormatMenu.Opened += (_, _) => menuOpen = true;
        FormatMenu.Closed += (_, _) =>
        {
            menuOpen = false;
            dispatcher.TryEnqueue(HideIfInactive);
        };
        usualFormat.Click += (_, _) => SelectFormat(null);
        Layout.Loaded += LayoutLoaded;
        appearance.TextScaleFactorChanged += TextScaleChanged;
        Activated += (_, args) =>
        {
            active = args.WindowActivationState != WindowActivationState.Deactivated;
            if (!active)
                dispatcher.TryEnqueue(HideIfInactive);
        };
        Closed += (_, _) =>
        {
            closing.Cancel();
            ReleasePopupShortcut();
            appearance.TextScaleFactorChanged -= TextScaleChanged;
            if (layoutRoot is not null)
                layoutRoot.Changed -= ViewportChanged;
            CloseSetupWindows();
            turns.Clear();
            engine?.Dispose();
        };
        StartPollingSettings();
    }

    private void SetInitialSize()
    {
        var handle = WinRT.Interop.WindowNative.GetWindowHandle(this);
        double scale = Math.Max(1, GetDpiForWindow(handle) / 96.0);
        double text = appearance.TextScaleFactor;
        ApplySizeLimits(scale, text);
        AppWindow.ResizeClient(new SizeInt32(Pixels(560, scale), Pixels(ClientHeight(text), scale)));
    }

    private static double ClientHeight(double text) => 284 + 144 * (text - 1);

    private static int Pixels(double effective, double scale) => (int)Math.Ceiling(effective * scale);

    private void ViewportChanged(XamlRoot sender, XamlRootChangedEventArgs args) => RefreshSizeLimits();

    private void TextScaleChanged(UISettings sender, object args) => dispatcher.TryEnqueue(RefreshSizeLimits);

    private void RefreshSizeLimits()
    {
        if (!closing.IsCancellationRequested && layoutRoot is not null)
            ApplySizeLimits(layoutRoot.RasterizationScale, appearance.TextScaleFactor);
    }

    private void ApplySizeLimits(double scale, double text)
    {
        if (limitsScale == (scale, text))
            return;
        limitsScale = (scale, text);

        var window = AppWindow;
        if (window.Presenter is not OverlappedPresenter presenter)
            return;

        // The presenter limits include the native title bar and frame.
        var client = window.ClientSize;
        var frame = window.Size;
        int width = Pixels(360 + 40 * (text - 1), scale);
        int height = Pixels(ClientHeight(text) - 4, scale);
        presenter.PreferredMinimumWidth = width + frame.Width - client.Width;
        presenter.PreferredMinimumHeight = height + frame.Height - client.Height;

        if (window.IsVisible && presenter.State == OverlappedPresenterState.Restored &&
            (client.Width < width || client.Height < height))
            window.ResizeClient(new SizeInt32(Math.Max(width, client.Width), Math.Max(height, client.Height)));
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
        if (!opening)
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
            engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true);
            return true;
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
            return false;
        }
    }

    private async Task OpenLibrary(PickerEngine client, bool initial, bool summoned = false)
    {
        PickerOpenResult? opened = null;
        PickerState? state = null;
        string? problem = null;
        NativeCapture? captured = capture;
        pasteReady = false;
        try
        {
            openedFor = captured;
            var target = captured?.Target;
            var choice = await CapturePolicy(client, target);
            if (captured is not null)
                NativePaste.Choose(captured, choice);
            opened = await client.OpenAsync(null, closing.Token, reload: !initial, language: SettingsDeclaration.Language,
                app: target?.App, identity: target?.Identity, site: target?.Site, summoned: summoned);
            if (closing.IsCancellationRequested)
                return;

            // Return pastes into the app captured for this showing, or the notice says why it copies.
            PickerNoticeCopyReason? reason =
                !opened.PasteEnabled || choice?.Enabled == false ? PickerNoticeCopyReason.PasteOff
                : target is null ? PickerNoticeCopyReason.NoTarget
                : choice is null ? PickerNoticeCopyReason.Unavailable
                : choice.Preference == AppPaste.CopyOnly ? PickerNoticeCopyReason.CopyOnly
                : null;
            pasteReady = reason is null;
            state = opened.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready
                ? await client.SetCopyPresentationAsync(reason, closing.Token, target?.Name ?? target?.App)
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
        bool ready = opened?.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready;
        copyConfirmation = opened?.CopyConfirmation;

        if (captured != capture)
        {
            // A summon since this open began is for another app: its rows and
            // notice come from the open for that app, never from this reply.
            if (reopenFor != capture)
                OpenForTarget();
        }
        else if (opened is not null && state is not null)
        {
            openedLibrary = opened.Libraries.FirstOrDefault();
            ShowFormats(opened.Formats);
            Search.IsEnabled = ready;
            Show(state, currentInput: true, opened.Status.FirstOrDefault(status => status.Fix == PickerFix.LocateLibrary));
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
            ApplyScreenQuery();
            if (active && AppWindow.IsVisible && settingsWindow is null)
                FocusPicker();
        }

        // Read again after opening so the Settings library row can describe what opened.
        UpdateSettingsRows();
        if (welcomeWindow is not null || settingsWindow is not null)
            await ReadSetupSettings(client);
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

    /// <summary>A new showing starts a new search for the app now in front, as on the Mac.</summary>
    private void OpenForTarget(bool summoned = true)
    {
        reopenFor = capture;
        BeginLibraryOpen();
        Enqueue(client => OpenLibrary(client, initial: true, summoned: summoned));
    }

    private void ReloadLibrary()
    {
        if (opening || !EnsureEngine())
            return;

        BeginLibraryOpen();
        Enqueue(client => OpenLibrary(client, initial: false));
    }

    private void BeginLibraryOpen()
    {
        opening = true;
        ShowScreen(null);
        SetLibraryEmpty(null);
        libraryRevision++;
        queryRevision++;
        inputRevision++;
        InvalidatePreview();
        SetNotice(null);
        Search.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        inputQuery = "";
        Search.Text = "";
        Preview.Text = "";
        Results.ItemsSource = null;
        Status.Text = "";
        UpdateSettingsRows();
    }

    private void QueryChanged(object sender, TextChangedEventArgs args)
    {
        if (!Search.IsEnabled || Search.Text == inputQuery)
            return;

        inputQuery = Search.Text;
        queryRevision++;
        SetNotice(null);
        Preview.Text = "";
        SubmitAct(new PickerIntentType(inputQuery));
    }

    private void ApplyScreenQuery()
    {
        if (pendingScreenQuery is not { } query)
            return;
        pendingScreenQuery = null;
        if (query.Length == 0)
            SetNoticeBar(SettingsDeclaration.Text("snipNoText"));
        else
            Search.Text = query;
    }

    private void PickerKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (RunKey(args))
            args.Handled = true;
        else if (Search.FocusState != FocusState.Unfocused && (args.Key is VirtualKey.Up or VirtualKey.Down))
        {
            args.Handled = true;
            int step = args.Key == VirtualKey.Up ? -1 : 1;
            SubmitAct(new PickerIntentMove(step));
        }
    }

    private void ResultSelected(object sender, SelectionChangedEventArgs args)
    {
        if (!applying && shownQueryRevision == queryRevision && Results.SelectedItem is PickerRow row)
            SubmitAct(new PickerIntentHighlight(row.Id));
    }

    private void SettingsClicked(object sender, RoutedEventArgs args) => OpenSettings(OpenSettingsButton);

    private void EmptyPrimaryClicked(object sender, RoutedEventArgs args)
    {
        if (libraryEmpty?.Primary is { } primary && CanRun(primary.Id))
            Run(primary.Id, EmptyPrimary);
    }

    private void LocatePickerLibrary()
    {
        if (openedLibrary?.File is { } missing)
            ChooseLibraryFile(this, missing: missing);
    }

    private void FocusPicker()
    {
        Control focus = EmptyPrimary.IsEnabled && libraryEmpty is not null ? EmptyPrimary :
            Search.IsEnabled ? Search : OpenSettingsButton;
        focus.Focus(FocusState.Programmatic);
    }

    private void SetLibraryEmpty(PickerEmpty? empty)
    {
        libraryEmpty = empty?.Primary?.Id is PickerActionId.ChooseLibrary or PickerActionId.LocateLibrary ? empty : null;
        bool show = libraryEmpty is not null;
        EmptyLibrary.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        SearchArea.Visibility = Results.Visibility = CitationFooter.Visibility = show ? Visibility.Collapsed : Visibility.Visible;
        if (libraryEmpty is { Primary: { } action } screen)
        {
            EmptyTitle.Text = screen.Title;
            EmptyDetail.Text = screen.Detail ?? "";
            EmptyDetail.Visibility = screen.Detail is null ? Visibility.Collapsed : Visibility.Visible;
            EmptyPrimary.Content = action.Label;
            EmptyPrimary.IsEnabled = action.Enabled;
            AutomationProperties.SetName(EmptyPrimary, action.Label);
        }
    }

    private void ShowFormats(PickerFormat[] choices)
    {
        FormatMenu.Items.Clear();
        formats.Clear();
        FormatLabel.Text = "Citation format";
        AutomationProperties.SetName(FormatChooser, "Citation format");
        FormatMenu.Items.Add(usualFormat);
        FormatMenu.Items.Add(new MenuFlyoutSeparator());
        foreach (var choice in choices)
        {
            var item = new RadioMenuFlyoutItem { Text = choice.Name, GroupName = "CitationFormats" };
            item.Click += (_, _) => SelectFormat(choice.Id);
            FormatMenu.Items.Add(item);
            formats.Add(choice.Id, item);
        }
    }

    private void SelectFormat(string? id)
    {
        long source = libraryRevision;
        long query = queryRevision;
        long input = ++inputRevision;
        InvalidatePreview();
        SetNotice(null);
        Preview.Text = "";
        Enqueue(async engine =>
        {
            if (source != libraryRevision)
                return;
            var state = await engine.ActAsync(new PickerIntentUseFormat(id), closing.Token);
            if (!closing.IsCancellationRequested && query == queryRevision && state.Query == Search.Text)
                Show(state, input == inputRevision);
        });
    }

    private void CopyClicked(object sender, RoutedEventArgs args) => SubmitCopy();

    private void SubmitAct(PickerIntent intent)
    {
        long query = queryRevision;
        long input = ++inputRevision;
        InvalidatePreview();
        Enqueue(engine => Act(engine, intent, query, input));
    }

    private async Task Act(PickerEngine engine, PickerIntent intent, long query, long input)
    {
        if (query != queryRevision)
            return;

        var state = await engine.ActAsync(intent, closing.Token);
        if (!closing.IsCancellationRequested && query == queryRevision && state.Query == Search.Text)
            Show(state, input == inputRevision);
    }

    private void SubmitCopy(bool copyOnly = false)
    {
        if (!Search.IsEnabled)
            return;

        long input = inputRevision;
        Enqueue(engine => Copy(engine, input, copyOnly));
    }

    private async Task Copy(PickerEngine engine, long input, bool copyOnly)
    {
        if (input != inputRevision || Search.Text != inputQuery || preview is not { } selected)
            return;

        InvalidatePreview();
        bool copied;
        bool hidden = false;
        Delivery? delivered = null;
        // A summon since the engine opened retargets the picker: until it
        // reopens for the new app, Return only copies.
        bool paste = pasteReady && !copyOnly && openedFor is not null && openedFor == capture;
        uint request = NativePaste.Begin(paste ? openedFor : null);
        string? targetName = paste ? openedFor?.Target is { } t ? t.Name ?? t.App : null : null;
        try
        {
            copied = await engine.DeliverAsync(selected, paste, grant =>
            {
                if (!active || input != inputRevision || Search.Text != inputQuery)
                    return 0;
                uint receipt = NativePaste.Write(request, grant, grant.Paste);
                if (receipt == 0)
                    return 0;

                // The acknowledgement resets the engine's search. Reset the field
                // in this same UI turn so later keys belong to the new search.
                input = ++inputRevision;
                queryRevision++;
                inputQuery = "";
                Search.Text = inputQuery;
                Preview.Text = "";
                if (grant.Paste)
                {
                    // The paste waits for the captured window to come back in front.
                    hidden = true;
                    HidePopup(returnFocus: true);
                }
                return receipt;
            }, async receipt => delivered = await Task.Run(() => NativePaste.Paste(receipt, () => engine.Running)), closing.Token);
        }
        catch (PickerRequestException)
        {
            if (!closing.IsCancellationRequested && input == inputRevision)
            {
                SetNotice(null);
                SetStatus("Nothing was copied. Search again.");
            }
            return;
        }

        if (closing.IsCancellationRequested || input != inputRevision)
            return;

        if (!copied)
        {
            // The engine spent the ticket even though the clipboard refused it.
            await Act(engine, new PickerIntentMove(0), queryRevision, input);
            if (!closing.IsCancellationRequested && input == inputRevision)
                SetStatus("Nothing was copied. Try again.");
            return;
        }

        await Act(engine, new PickerIntentType(inputQuery), queryRevision, input);
        if (closing.IsCancellationRequested)
            return;
        if (hidden)
        {
            // A paste that became a copy says why, though the picker has gone.
            string? held = delivered switch
            {
                Delivery.PastedCtrlHeld => "pasteCtrlHeld",
                Delivery.PastedVHeld => "pasteVHeld",
                Delivery.PastedCtrlAndVHeld => "pasteCtrlAndVHeld",
                _ => null,
            };
            if (held is not null)
                notificationArea?.Notify(SettingsDeclaration.Text(held));
            else if (delivered is { } outcome && outcome != Delivery.Pasted)
                notificationArea?.Notify(Copied(outcome, targetName));
        }
        else if (input == inputRevision && active)
        {
            SetNoticeBar(copyConfirmation, InfoBarSeverity.Success);
            Search.Focus(FocusState.Programmatic);
        }
    }

    /// <summary>The engine's words for a paste that only copied.</summary>
    private string Copied(Delivery outcome, string? targetName = null)
    {
        // An app running as administrator refuses the paste; name it and its key.
        if (outcome == Delivery.ElevatedApp && !string.IsNullOrWhiteSpace(targetName))
            return SettingsDeclaration.Text("copiedElevatedApp").Replace("{IBIS_VALUE}", targetName);
        string confirmation = copyConfirmation ?? SettingsDeclaration.Text("copied");
        string? reason = outcome switch
        {
            Delivery.Copied => null,
            Delivery.ClipboardChanged => null,
            Delivery.PasteOff => "pasteOff",
            Delivery.NoTarget => "pasteNoTarget",
            Delivery.CopyOnly or Delivery.ElevatedApp => "pasteCopyOnly",
            Delivery.TargetChanged => "pasteTargetChanged",
            Delivery.SecureField => "pasteSecureField",
            _ => "pasteUnavailable",
        };
        if (outcome == Delivery.ClipboardChanged)
            return SettingsDeclaration.Text("copiedClipboardChanged");
        if (reason is null)
            return confirmation;

        // The shared words name the Mac's paste key; the copy confirmation
        // carries the engine's Windows key in the same place.
        const string macKey = "⌘V";
        string copied = SettingsDeclaration.Text("copied");
        string withReason = SettingsDeclaration.Text("copiedWithReason").Replace("{IBIS_VALUE}", SettingsDeclaration.Text(reason));
        int at = copied.IndexOf(macKey, StringComparison.Ordinal);
        if (at >= 0 && confirmation.Length >= copied.Length - macKey.Length &&
            confirmation.StartsWith(copied[..at], StringComparison.Ordinal) &&
            confirmation.EndsWith(copied[(at + macKey.Length)..], StringComparison.Ordinal))
        {
            string key = confirmation[at..(confirmation.Length - (copied.Length - at - macKey.Length))];
            return withReason.Replace(macKey, key);
        }
        return SettingsDeclaration.Text(reason) + " " + confirmation;
    }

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

    private void Show(PickerState state, bool currentInput, PickerStatus? libraryRecovery = null)
    {
        applying = true;
        try
        {
            var rows = Results.ItemsSource as PickerRow[];
            if (rows is null || shownQueryRevision != queryRevision ||
                (state.Palette is not null && !rows.Select(PaletteRow).SequenceEqual(state.Rows.Select(PaletteRow))))
            {
                shownQueryRevision = queryRevision;
                rows = state.Rows;
                Results.ItemsSource = rows;
            }

            int selected = Array.FindIndex(rows, row => row.Id == state.Highlight);
            Results.SelectedIndex = selected;
            if (selected >= 0)
                Results.ScrollIntoView(rows[selected]);

            if (currentInput)
            {
                ShowScreen(state);
                if (state.Format is { } id && formats.TryGetValue(id, out var format))
                    format.IsChecked = true;
                FormatLabel.Text = state.Screen.FormatName;
                FormatChooser.IsEnabled = state.Screen.Action(PickerActionId.Format).Enabled;
                ToolTipService.SetToolTip(FormatChooser, state.Screen.FormatContext);
                AutomationProperties.SetName(FormatChooser, state.Screen.FormatAccessibilityLabel);
                // "Paste into <App>" when Return pastes, else "Copy Citation".
                CopyCitation.Content = state.Screen.Action(PickerActionId.Deliver).Label;
                usualFormat.IsEnabled = state.FormatHeld;
                Preview.Text = state.Preview?.Text ?? "";
                SetNotice(state.Notice, libraryRecovery, state.Screen.Empty?.Primary);
                SetLibraryEmpty(state.Screen.Empty);
                if ((state.ReadsAs ?? state.Screen.Empty?.Title) is { } message)
                    SetStatus(message);
                else
                {
                    Status.Text = state.CountLabel ?? "";
                    if (Status.Text.Length > 0 && announcedCountRevision != queryRevision)
                        _ = AnnounceCount(Status.Text, queryRevision);
                }
            }

            preview = currentInput && state.Screen.Action(PickerActionId.Copy).Enabled ? state.Preview : null;
            CopyCitation.IsEnabled = preview is not null;
        }
        finally
        {
            applying = false;
        }
    }

    private static (ItemRef Id, string Title, string? Byline) PaletteRow(PickerRow row) =>
        (row.Id, row.Title, row.Byline);

    private void SetStatus(string message)
    {
        if (Status.Text == message)
            return;

        Status.Text = message;
        if (message.Length > 0 && AppWindow.IsVisible)
            FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private async Task AnnounceCount(string message, long query)
    {
        await Task.Delay(300);
        if (closing.IsCancellationRequested || !AppWindow.IsVisible ||
            query != queryRevision || query == announcedCountRevision || Status.Text != message)
            return;

        announcedCountRevision = query;
        FrameworkElementAutomationPeer.CreatePeerForElement(Status)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private void InvalidatePreview()
    {
        preview = null;
        palette = null;
        CopyCitation.IsEnabled = false;
        ClearCopyConfirmation();
    }

    private void SetNotice(PickerNotice? notice, PickerStatus? libraryRecovery = null, PickerAction? primary = null)
    {
        var previous = this.notice;
        this.notice = notice;
        if (notice is { Prompt: { } prompt } && reportedNotice != (notice.Opening, prompt))
        {
            reportedNotice = (notice.Opening, prompt);
            ulong opening = notice.Opening;
            Enqueue(async client =>
            {
                await client.ActAsync(new PickerIntentNoticeFeedback(NoticeFeedback.Shown, opening, prompt), closing.Token);
            });
        }
        if (notice is { Kind: PickerNoticeKind.Remark } && previous != notice)
        {
            var timer = dispatcher.CreateTimer();
            timer.Interval = TimeSpan.FromSeconds(8);
            timer.IsRepeating = false;
            timer.Tick += (_, _) =>
            {
                if (this.notice == notice)
                    SetNotice(null);
            };
            timer.Start();
        }
        var action = NoticeButton();
        if (notice is null && libraryRecovery is not null && primary is { Id: PickerActionId.LocateLibrary, Enabled: true })
        {
            noticeAction.Content = primary.Label;
            action = noticeAction;
        }
        bool warning = notice?.Kind == PickerNoticeKind.Problem || (notice is null && libraryRecovery is not null);
        SetNoticeBar(notice?.Text ?? libraryRecovery?.Text, warning ? InfoBarSeverity.Warning : InfoBarSeverity.Informational, action);
        NoticeBar.IsClosable = notice is { Dismissible: true }
            && (notice.Prompt is not null || notice.Kind == PickerNoticeKind.OnlineResult);
    }

    private void ClearCopyConfirmation()
    {
        if (NoticeBar.Severity == InfoBarSeverity.Success)
            SetNoticeBar(null);
    }

    private void SetNoticeBar(string? message, InfoBarSeverity severity = InfoBarSeverity.Informational,
        Microsoft.UI.Xaml.Controls.Primitives.ButtonBase? action = null)
    {
        if (message is null)
        {
            NoticeBar.IsOpen = false;
            NoticeBar.ActionButton = null;
            NoticeBar.Visibility = Visibility.Collapsed;
            return;
        }

        NoticeBar.ActionButton = action;
        NoticeBar.IsClosable = false;
        bool changed = NoticeBar.Message != message;
        NoticeBar.Message = message;
        NoticeBar.Severity = severity;
        NoticeBar.Visibility = Visibility.Visible;
        var peer = FrameworkElementAutomationPeer.CreatePeerForElement(NoticeBar);
        // The InfoBar announces its opening. Send replacements through the same activity.
        if (!NoticeBar.IsOpen)
            NoticeBar.IsOpen = true;
        else if (changed && AppWindow.IsVisible)
            peer?.RaiseNotificationEvent(AutomationNotificationKind.Other,
                AutomationNotificationProcessing.CurrentThenMostRecent, message, "InfoBarOpenedActivityId");
    }

    private static bool IsEngineError(Exception error) =>
        error is IOException or Win32Exception or JsonException or OperationCanceledException or ObjectDisposedException;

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
        Search.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        InvalidatePreview();
        ShowScreen(null);
        SetNotice(null);
        Results.ItemsSource = null;
        Preview.Text = "";
        SetLibraryEmpty(null);
        SetStatus(SettingsDeclaration.Text("disconnected"));
        ApplyScreenQuery();
        ShowSettingsReadProblem(Status.Text);
        if (active && settingsWindow is null)
            OpenSettingsButton.Focus(FocusState.Programmatic);
    }
}
