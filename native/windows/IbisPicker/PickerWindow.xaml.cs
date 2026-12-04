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
    private const string EngineConnectionMessage = "Ibis could not connect to the engine. Close and reopen the picker to try again.";

    private readonly CancellationTokenSource closing = new();
    private readonly Queue<Func<PickerEngine, Task>> turns = new();
    private readonly UISettings appearance = new();
    private readonly Dictionary<string, RadioMenuFlyoutItem> formats = new();
    private readonly MenuFlyoutItem usualFormat = new() { Text = "Use default format", IsEnabled = false };
    private readonly Microsoft.UI.Dispatching.DispatcherQueue dispatcher;
    private XamlRoot? layoutRoot;
    private (double Display, double Text) limitsScale;
    private PickerEngine? engine;
    private SettingsWindow? settingsWindow;
    private SettingsResult? savedSettings;
    private bool preferencesChanged;
    private PickerLibrary? library;
    private string? libraryProblem;
    private string? copyConfirmation;
    // The latest showing's capture, and the one the engine last opened for:
    // Return pastes only while they are the same.
    private NativeCapture? capture;
    private NativeCapture? openedFor;
    // The capture a queued reopen is for, so a stale open does not queue another.
    private NativeCapture? reopenFor;
    private bool pasteReady;
    private PickerNotice? notice;
    private PickerPreviewResult? preview;
    private bool running;
    private bool applying;
    private bool active;
    private bool opening = true;
    private bool initialFocusPending = true;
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
        Layout.Loaded += Open;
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
            settingsWindow?.Close();
            turns.Clear();
            engine?.Dispose();
        };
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

    private void Open(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= Open;
        layoutRoot = Layout.XamlRoot;
        if (layoutRoot is not null)
            layoutRoot.Changed += ViewportChanged;
        RefreshSizeLimits();
        ConnectLibrary(initial: true);
    }

    private void ConnectLibrary(bool initial)
    {
        try
        {
            engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true);
            Enqueue(client => OpenLibrary(client, initial));
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
        }
    }

    private async Task OpenLibrary(PickerEngine client, bool initial, SettingsResult? confirmed = null)
    {
        PickerOpenResult? opened = null;
        PickerState? state = null;
        NativeCapture? captured = capture;
        pasteReady = false;
        try
        {
            confirmed ??= await client.ReadSettingsAsync(closing.Token);
            if (closing.IsCancellationRequested)
                return;

            // Only an authoritative Settings reply can distinguish an absent
            // saved library from a settings file that the engine cannot read.
            string? sample = confirmed.Libraries.Length == 0 ? Path.Combine(AppContext.BaseDirectory, "sample.bib") : null;
            openedFor = captured;
            var target = captured?.Target;
            var choice = await CapturePolicy(client, target);
            if (captured is not null)
                NativePaste.Choose(captured, choice);
            opened = await client.OpenAsync(sample, closing.Token, reload: !initial, language: SettingsDeclaration.Language,
                app: target?.App, identity: target?.Identity);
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
            libraryProblem = refusal.Error.Text;
        }
        if (closing.IsCancellationRequested)
            return;

        bool ready = opened?.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready;
        copyConfirmation = opened?.CopyConfirmation;
        if (opened is not null)
        {
            library = opened.Libraries.FirstOrDefault();
            libraryProblem = ready ? null : state?.Screen.Empty?.Title;
        }

        if (captured != capture)
        {
            // A summon since this open began is for another app: its rows and
            // notice come from the open for that app, never from this reply.
            if (reopenFor != capture)
                OpenForTarget();
        }
        else if (ready && opened is not null && state is not null)
        {
            ShowFormats(opened.Formats);
            Show(state, currentInput: true);
            Search.IsEnabled = true;
        }
        else
        {
            ShowScreen(state?.Screen);
            SetNotice(state?.Notice);
            SetStatus(libraryProblem == notice?.Text ? "" : libraryProblem ?? "");
        }

        opening = false;
        UpdateLibrarySettings();
        if (confirmed is not null)
            savedSettings = confirmed;
        if (settingsWindow is { } window)
        {
            if (confirmed is not null)
                window.Show(confirmed);
            else if (libraryProblem is not null)
                window.ShowFailure(libraryProblem);
        }
        else if (initial && initialFocusPending)
            (ready ? (Control)Search : OpenSettingsButton).Focus(FocusState.Programmatic);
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
    private void OpenForTarget()
    {
        reopenFor = capture;
        // The earlier app's rows go now, so a failed open cannot leave them up.
        Results.ItemsSource = Array.Empty<PickerRow>();
        shownQueryRevision = -1;
        queryRevision++;
        inputRevision++;
        InvalidatePreview();
        SetNotice(null);
        inputQuery = "";
        Search.Text = "";
        Preview.Text = "";
        Enqueue(client => OpenLibrary(client, initial: true));
    }

    private void ReloadLibrary()
    {
        if (opening || closing.IsCancellationRequested)
            return;

        BeginLibraryOpen();
        if (engine is null)
            ConnectLibrary(initial: false);
        else
            Enqueue(client => OpenLibrary(client, initial: false));
    }

    private void BeginLibraryOpen()
    {
        opening = true;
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
        Status.Text = "Opening library…";
        UpdateLibrarySettings();
        settingsWindow?.ShowOpening();
    }

    private void UpdateLibrarySettings() =>
        settingsWindow?.ShowLibrary(library, libraryProblem, opening, engine is not null);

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

    private void OpenSettings(Control origin)
    {
        if (closing.IsCancellationRequested)
            return;

        if (settingsWindow is { } open)
        {
            open.Activate();
            return;
        }

        initialFocusPending = false;
        var window = new SettingsWindow(
            (chooser, file) => Enqueue(client => UpdateSettings(client, () => client.ChooseLibraryAsync(file, closing.Token), chooser)),
            (key, value) =>
            {
                preferencesChanged = true;
                Enqueue(client => UpdateSettings(client, () => client.SetPreferenceAsync(key, value, closing.Token)));
            },
            (command, binding) =>
            {
                preferencesChanged = true;
                Enqueue(client => UpdateSettings(client, () => client.SetKeyAsync(command, binding, closing.Token)));
            },
            SearchSettings, ReloadLibrary, shortcutRegistered);
        settingsWindow = window;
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
            bool shown = AppWindow.IsVisible;
            ShowPopup();
            // A picker left open under Settings opens again, so Return and its
            // button follow the preferences just changed.
            if (shown && preferencesChanged && engine is not null)
                OpenForTarget();
            preferencesChanged = false;
            dispatcher.TryEnqueue(() =>
            {
                if (!closing.IsCancellationRequested && settingsWindow is null && !origin.Focus(FocusState.Programmatic))
                    OpenSettingsButton.Focus(FocusState.Programmatic);
            });
        };
        UpdateLibrarySettings();
        if (savedSettings is { } known)
            window.Show(known);
        if (!opening && engine is null)
            window.ShowConnectionFailure();
        else
            window.ShowOpening();
        window.Activate();
        if (!opening && engine is not null)
            Enqueue(client => UpdateSettings(client, () => client.ReadSettingsAsync(closing.Token)));
    }

    /// <summary>Settings rows for typed words, in the engine's order; null when the engine cannot answer.</summary>
    private async Task<SettingsHit[]?> SearchSettings(string query)
    {
        var found = new TaskCompletionSource<SettingsHit[]?>();
        Enqueue(async client =>
        {
            try
            {
                found.TrySetResult((await client.SearchSettingsAsync(query, closing.Token)).Hits);
            }
            catch (PickerRequestException)
            {
                // A refused search finds nothing; the picker's own line is not for Settings.
            }
            finally
            {
                found.TrySetResult(null);
            }
        });
        // A turn the engine never runs, because it failed or the picker closed, finds nothing.
        try
        {
            return await found.Task.WaitAsync(TimeSpan.FromSeconds(5), closing.Token);
        }
        catch (Exception error) when (error is TimeoutException or OperationCanceledException)
        {
            return null;
        }
    }

    private async Task UpdateSettings(PickerEngine client, Func<Task<SettingsResult>> request, SettingsWindow? chooser = null)
    {
        bool libraryRefused = false;
        try
        {
            var state = await request();
            if (closing.IsCancellationRequested)
                return;
            savedSettings = state;
            if (chooser is null)
                settingsWindow?.Show(state);
            else
            {
                chooser.ShowLibraryProblem(null);
                libraryProblem = null;
                BeginLibraryOpen();
                await OpenLibrary(client, initial: false, confirmed: state);
            }
        }
        catch (PickerRequestException refusal)
        {
            if (chooser is null)
                settingsWindow?.ShowFailure(refusal.Error.Text);
            else
            {
                chooser.ShowLibraryProblem(refusal.Error.Text);
                libraryRefused = true;
            }
        }
        finally
        {
            chooser?.FinishLibraryChoice(restoreFocus: libraryRefused);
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
                notificationArea?.Notify(Copied(outcome));
        }
        else if (input == inputRevision && active)
        {
            SetNoticeBar(copyConfirmation, InfoBarSeverity.Success);
            Search.Focus(FocusState.Programmatic);
        }
    }

    /// <summary>The engine's words for a paste that only copied.</summary>
    private string Copied(Delivery outcome)
    {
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

    private void Show(PickerState state, bool currentInput)
    {
        applying = true;
        try
        {
            if (shownQueryRevision != queryRevision)
            {
                shownQueryRevision = queryRevision;
                Results.ItemsSource = state.Rows;
            }

            var rows = (PickerRow[])Results.ItemsSource;
            int selected = Array.FindIndex(rows, row => row.Id == state.Highlight);
            Results.SelectedIndex = selected;
            if (selected >= 0)
                Results.ScrollIntoView(rows[selected]);

            if (currentInput)
            {
                ShowScreen(state.Screen);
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
                SetNotice(state.Notice);
                if (state.Screen.Empty is { } empty)
                    SetStatus(empty.Title);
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
        CopyCitation.IsEnabled = false;
        ClearCopyConfirmation();
    }

    private void SetNotice(PickerNotice? value)
    {
        notice = value;
        ShowNotice();
    }

    private void ShowNotice()
    {
        SetNoticeBar(notice?.Text,
            notice?.Kind == PickerNoticeKind.Problem ? InfoBarSeverity.Warning : InfoBarSeverity.Informational, NoticeButton());
        // Only a notice the engine lets the person turn down has a close button.
        NoticeBar.IsClosable = notice is { Dismissible: true, Prompt: not null };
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
            return;
        }

        NoticeBar.ActionButton = action;
        NoticeBar.IsClosable = false;
        bool changed = NoticeBar.Message != message;
        NoticeBar.Message = message;
        NoticeBar.Severity = severity;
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
        turns.Clear();
        Search.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        InvalidatePreview();
        SetNotice(null);
        Results.ItemsSource = null;
        Preview.Text = "";
        Status.Text = EngineConnectionMessage;
        if (settingsWindow is { } open)
        {
            UpdateLibrarySettings();
            open.ShowConnectionFailure();
        }
        else if (active)
            OpenSettingsButton.Focus(FocusState.Programmatic);
    }
}
