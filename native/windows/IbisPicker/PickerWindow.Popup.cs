using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.Graphics;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private const int OpenPickerHotKey = 1;
    // A new shortcut is registered beside the old one until the engine saves it.
    private const int NextOpenPickerHotKey = 2;
    private const uint HotKeyMessage = 0x0312;
    private const uint NonClientSize = 0x0083; // WM_NCCALCSIZE
    private const uint FrameChanged = 0x0037; // SWP_FRAMECHANGED | NOMOVE | NOSIZE | NOZORDER | NOACTIVATE
    private const uint NearestMonitor = 2;
    private const uint WindowCornerPreference = 33;
    private const uint RoundedCorners = 2;
    private const uint ImmersiveDarkMode = 20;

    private WindowSubclass? popupSubclass;
    private int openingId = OpenPickerHotKey;
    // The registered opening shortcut in the engine's grammar, or null when Windows refused it.
    private string? openingBinding;
    private bool openingTried;
    private bool changingOpening;
    private int holdingOpening;
    private NotificationArea? notificationArea;
    private CancellationTokenSource? screenSearch;
    private string[]? pendingScreenLines;
    private string? screenFailure;
    private readonly Button copiedScreenshotAction = new();
    private CancellationTokenSource? screenReading;
    private nint targetWindow;
    private bool captureSuperseded;

    private nint Handle => WinRT.Interop.WindowNative.GetWindowHandle(this);

    private void ConfigurePopup(bool registerDesktopActions)
    {
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsMaximizable = false;
            presenter.IsMinimizable = false;
            presenter.SetBorderAndTitleBar(false, false);
        }

        if (OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000))
        {
            uint preference = RoundedCorners;
            DwmSetWindowAttribute(Handle, WindowCornerPreference, in preference, sizeof(uint));
        }
        // Windows 10 draws a thin top frame in the system's theme unless told Ibis's.
        PaintFrame();
        Layout.ActualThemeChanged += (_, _) => PaintFrame();

        if (!registerDesktopActions)
            return;

        ConfigureMove();
        WindowSubclass subclass = PopupWindowMessage;
        if (SetWindowSubclass(Handle, subclass, OpenPickerHotKey, 0))
        {
            popupSubclass = subclass;
            SetWindowPos(Handle, 0, 0, 0, 0, 0, FrameChanged);
            if (demo is null) notificationArea = new NotificationArea(Handle, () => OpeningLabel, (command, previous) =>
            {
                if (command.Command == NotificationArea.Command.Open) CancelDelivery();
                var press = command.Command == NotificationArea.Command.Recent ? BeginPress() : null;
                dispatcher.TryEnqueue(() => RunNotificationCommand(command, previous, press));
            });
        }
    }

    private bool ShortcutRegistered => openingBinding is not null;

    /// <summary>The registered opening shortcut as Windows writes it, such as Ctrl+Shift+Y.</summary>
    internal string? OpeningLabel => openingBinding is { } binding ? OpeningShortcut.Shown(binding) : null;

    /// <summary>Registers the saved shortcut, keeping the one in use when Windows refuses it.</summary>
    private void UseOpeningShortcut(string binding)
    {
        if (demo is not null || popupSubclass is null || changingOpening || OpeningShortcut.Same(binding, openingBinding))
            return;
        // A different copy may have quit since Windows last refused this shortcut.
        openingTried = true;
        if (ReserveOpening(binding))
            CommitOpening(binding);
    }

    /// <summary>Registers a shortcut beside the one in use.</summary>
    private bool ReserveOpening(string binding) =>
        OpeningShortcut.Hotkey(binding) is { } hotkey &&
        RegisterHotKey(Handle, SpareOpeningId, hotkey.Modifiers, hotkey.Key);

    private int SpareOpeningId => openingId == OpenPickerHotKey ? NextOpenPickerHotKey : OpenPickerHotKey;

    private void CommitOpening(string binding)
    {
        if (openingBinding is not null)
            UnregisterHotKey(Handle, openingId);
        openingId = SpareOpeningId;
        openingBinding = binding;
    }

    private void DiscardOpening() => UnregisterHotKey(Handle, SpareOpeningId);

    private OpeningShortcutHost OpeningHost => new(() => OpeningLabel, ChangeOpeningShortcut, HoldOpeningShortcut);

    /// <summary>Lets the opening shortcut through to a Settings recorder, then takes it back.</summary>
    private void HoldOpeningShortcut(bool held)
    {
        if (held)
            holdingOpening++;
        else
            holdingOpening = Math.Max(0, holdingOpening - 1);
        if (openingBinding is not { } binding || OpeningShortcut.Hotkey(binding) is not { } hotkey)
            return;
        if (held && holdingOpening == 1)
            UnregisterHotKey(Handle, openingId);
        else if (!held && holdingOpening == 0 && !RegisterHotKey(Handle, openingId, hotkey.Modifiers, hotkey.Key))
            openingBinding = null;
    }

    private void PaintFrame()
    {
        uint dark = Layout.ActualTheme == ElementTheme.Dark ? 1u : 0u;
        DwmSetWindowAttribute(Handle, ImmersiveDarkMode, in dark, sizeof(uint));
    }

    private void ShowPopup(bool forceForeground = false, bool openLibrary = true, nint? pressedIn = null,
        PopupFrame? frame = null, string? writerToken = null, bool fromShortcut = false)
    {
        if (closing.IsCancellationRequested || ReturnFromLibraryCheck())
            return;

        // Every press takes the window in front, so a picker left behind another app closes and opens for it.
        if (pressedIn is not null && AppWindow.IsVisible && NativePaste.PressTakesTarget())
        {
            // A paper under review stays; ReviewAddition reopens for this window. Until then Return only copies.
            if (reviewingAddition)
                TakeTarget(targetWindow = GetForegroundWindow(), pressedIn);
            else
                HidePopup();
        }
        if (!AppWindow.IsVisible)
        {
            editorRequest = null;
            nint foreground = GetForegroundWindow();
            TakeTarget(foreground, pressedIn);
            var shortcut = fromShortcut && pressedIn is { } pressed && pressed != 0 && capture?.Window == foreground &&
                MainWindow(foreground) == pressed && !OwnWindowActive(pressed) ? capture : null;
            PresentPopup(foreground, openLibrary: openLibrary, frame: frame, writerToken: writerToken, shortcut: shortcut);
        }
        else
            Activate();

        if (forceForeground)
            SetForegroundWindow(Handle);
        if (Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>Before the picker shows: the app in front is where Return pastes.</summary>
    /// <param name="pressedIn">The window the opening shortcut was pressed in. If the person has moved on to
    /// another one since, Return only copies.</param>
    private void TakeTarget(nint foreground, nint? pressedIn)
    {
        capture = demo is null ? NativePaste.Capture(Handle) : demo.Capture();
        if (capture is not null && previewWindows.FirstOrDefault(reader =>
            WinRT.Interop.WindowNative.GetWindowHandle(reader) == foreground)?.ActivePage is { } page)
            capture = capture with { Selection = null, Clue = page };
        // Pressed in Ibis itself, the earlier target stays.
        if (pressedIn is { } window && !OwnWindowActive(window) &&
            capture is { Target: not null } taken && MainWindow(taken.Window) != window)
            capture = taken with { Target = null };
        captureSuperseded = false;
    }

    private void PresentPopup(nint foreground, string[]? screenLines = null, bool openLibrary = true,
        PopupFrame? frame = null, string? writerToken = null, NativeCapture? shortcut = null)
    {
        pendingScreenLines = screenLines;
        // NativePaste retains the previous capture when the picker itself is in front.
        if (foreground != Handle)
            targetWindow = foreground;
        showing++;
        // Capture can outlast another foreground change. Keep screen search's explicit source.
        nint displayWindow = frame is null ? foreground : GetForegroundWindow();
        PlacePopup(displayWindow, frame: frame?.Window == foreground && displayWindow == foreground ? frame : null);
        AppWindow.IsShownInSwitchers = true;
        AppWindow.Show();
        if (savedSettings is { } saved && welcomeWindow is null)
            UseOpeningShortcut(saved.Shortcut ?? OpeningShortcut.Default);
        if (openLibrary && EnsureEngine())
            OpenForTarget(writerToken: writerToken, shortcut: shortcut);
    }

    private async void SearchFromScreen(nint previous)
    {
        if (settingsWindow is not null || welcomeWindow is not null || choosingLibraryFile || summonPending ||
            closing.IsCancellationRequested || screenSearch is not null)
            return;
        CancelScreenSearch();

        bool fromPicker = AppWindow.IsVisible && previous == Handle;
        nint sourceWindow = fromPicker ? targetWindow : previous;
        // The tray restores its previous window first. The button keeps the
        // showing's capture, including its window and site.
        NativeCapture? captured = fromPicker ? capture : null;
        if (!fromPicker && previous != 0 && previous != Handle && GetForegroundWindow() == previous)
            captured = NativePaste.Capture(Handle);
        if (AppWindow.IsVisible)
            HidePopup(returnFocus: fromPicker, keepCapture: true);

        using var request = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        screenSearch = request;
        string[]? lines = null;
        string? failure = null;
        try
        {
            lines = await ScreenSnip.ReadAsync(Handle, request.Token);
        }
        catch (Exception) when (request.IsCancellationRequested)
        {
            return;
        }
        catch (ScreenSnip.UnavailableException error)
        {
            failure = error.Word;
        }
        if (request.IsCancellationRequested)
            return;
        screenSearch = null;
        if (!fromPicker && lines is null && failure is null)
        {
            NativePaste.Hidden();
            return;
        }

        // Reuse the live draft on return, including on Escape and missing capabilities.
        capture = captured;
        captureSuperseded = fromPicker && captureSuperseded;
        screenFailure = failure;
        PresentPopup(sourceWindow, lines, openLibrary: !fromPicker);
        if (fromPicker)
            ApplyScreenText();
        ActivateScreenResult(sourceWindow);
        if (!opening)
            FocusPicker();
    }

    private void ScreenFailure(string word)
    {
        copiedScreenshotAction.Content = SettingsDeclaration.Text("useCopiedScreenshot");
        SetNoticeBar(SettingsDeclaration.Text(word), InfoBarSeverity.Informational,
            word == "snipUnavailable" ? copiedScreenshotAction : null);
    }

    /// <summary>Reads the clipboard's screenshot only now that the person picked it. Escape cancels.</summary>
    private async void UseCopiedScreenshot()
    {
        if (screenReading is not null || !Search.IsEnabled || closing.IsCancellationRequested)
            return;
        using var reading = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        screenReading = reading;
        SetNoticeBar(null);
        SetStatus(SettingsDeclaration.Text("readingScreenText"));
        try
        {
            long input = inputRevision;
            var lines = await ScreenSnip.ReadCopiedAsync(reading.Token);
            if (reading.IsCancellationRequested || input != inputRevision)
                return;
            screenReading = null;
            // No screenshot reads as no text, which the engine reports.
            pendingScreenLines = lines;
            ApplyScreenText();
        }
        catch (Exception) when (reading.IsCancellationRequested)
        {
        }
        catch (ScreenSnip.UnavailableException error)
        {
            SetStatus(shownState?.CountLabel ?? "");
            ScreenFailure(error.Word);
        }
        finally
        {
            if (screenReading == reading)
                screenReading = null;
        }
    }

    private bool CancelScreenReading()
    {
        if (screenReading is not { } reading)
            return false;
        screenReading = null;
        reading.Cancel();
        SetStatus(shownState?.CountLabel ?? "");
        return true;
    }

    private void ActivateScreenResult(nint sourceWindow)
    {
        if (SetForegroundWindow(Handle) || sourceWindow == 0 || GetForegroundWindow() != sourceWindow ||
            IsHungAppWindow(sourceWindow))
            return;

        // The overlay's last mouse input can prevent normal activation. Use
        // the original window's input queue briefly if it is still in front.
        uint pickerThread = GetWindowThreadProcessId(Handle, out _);
        uint sourceThread = GetWindowThreadProcessId(sourceWindow, out _);
        if (!AttachThreadInput(pickerThread, sourceThread, true))
            return;
        try
        {
            if (GetForegroundWindow() == sourceWindow)
                SetForegroundWindow(Handle);
        }
        finally
        {
            AttachThreadInput(pickerThread, sourceThread, false);
        }
    }

    private void CancelScreenSearch()
    {
        CancelScreenReading();
        if (screenSearch is not { } request)
            return;
        screenSearch = null;
        request.Cancel();
        NativePaste.Hidden();
    }

    private void PlacePopup(nint foreground, bool reset = false, PopupFrame? frame = null)
    {
        // A new editor request can replace a visible picker. Reset is also a fresh placement.
        openingSize = null;
        openingBounds = null;
        openedBesideLine = frame?.Place.Placement == OpeningPlacement.Sentence;
        if (frame is not null)
        {
            pickerSize = frame.Size;
            var area = frame.Display.Work;
            var normal = FittedSize(LayoutTokens.PickerFrame(pickerSize), frame.Scale,
                area.Right - area.Left, area.Bottom - area.Top);
            RectInt32 bounds;
            if (!openedBesideLine && SavedPosition(frame.Display, frame.Scale, normal) is { } saved)
                bounds = new RectInt32(saved.X, saved.Y, normal.Width, normal.Height);
            else
            {
                var box = frame.Place.Frame;
                openingSize = (frame.Size, (int)box.Width, (int)box.Height);
                bounds = ScreenFrame(box, area, frame.Scale);
                openingBounds = bounds;
            }
            // Let Windows apply a change of DPI before setting the final size.
            if (DisplayScale != frame.Scale)
                AppWindow.Move(new PointInt32(bounds.X, bounds.Y));
            AppWindow.MoveAndResize(bounds);
        }
        else
            PlaceWithoutLine(foreground, reset);
    }

    private async void PlaceWithoutLine(nint foreground, bool reset)
    {
        if (!DisplayFor(foreground != 0 ? foreground : Handle, out var info))
        {
            Resize();
            return;
        }

        var work = info.Work;
        int width = work.Right - work.Left;
        int height = work.Bottom - work.Top;
        // The frame is fitted to the display the picker is on: go there first.
        if (!AppWindow.IsVisible || !reset && foreground != 0 &&
            MonitorFromWindow(Handle, NearestMonitor) != MonitorFromWindow(foreground, NearestMonitor))
            AppWindow.Move(new PointInt32(work.Left, work.Top));
        Resize();
        var popup = AppWindow.Size;
        double scale = DisplayScale;
        PointInt32? saved = null;
        if (!reset)
            saved = SavedPosition(info, scale, popup);
        else if (PositionFile(info) is { } file)
            SavePosition(file, null);
        // Keep the whole window accessible even while the engine starts.
        int search = Pixels(Math.Max(SearchArea.ActualHeight, SearchArea.MinHeight) / 2, scale);
        var initial = saved ?? new PointInt32(
            work.Left + Math.Max(0, (width - popup.Width) / 2),
            work.Top + Math.Max(0, Math.Min(height - popup.Height, height / 4 - search)));
        AppWindow.Move(initial);
        long opening = showing;
        if (!EnsureEngine() || engine is not { } client)
            return;
        long Points(int pixels) => (long)Math.Round(pixels / scale);
        var area = new PickerBox(Points(height), Points(width), 0, 0);
        var box = saved is { } point ? new PickerBox(Points(popup.Height), Points(popup.Width),
            Points(point.X - work.Left), Points(point.Y - work.Top)) : null;
        var request = new PickerPlaceRequest(area, OpeningPlacement.Centre, pickerSize,
            Height: (ulong)Points(popup.Height), Width: (ulong)Points(popup.Width), Saved: box);
        try
        {
            var frame = (await client.PickerPlaceAsync(request, closing.Token)).Frame;
            if (opening != showing || closing.IsCancellationRequested || moveStart is not null ||
                !AppWindow.Position.Equals(initial) || !AppWindow.Size.Equals(popup))
                return;
            AppWindow.Move(new PointInt32(
                work.Left + Math.Clamp(Pixels(frame.X, scale), 0, Math.Max(0, width - popup.Width)),
                work.Top + Math.Clamp(Pixels(frame.Y, scale), 0, Math.Max(0, height - popup.Height))));
            FollowPeek();
        }
        catch (Exception error) when (IsEngineError(error)) { }
    }

    private void HideIfInactive()
    {
        if (moveStart is not null || active || menuOpen || closing.IsCancellationRequested || !AppWindow.IsVisible)
            return;

        nint foreground = GetForegroundWindow();
        if (foreground == Handle || pickerPreview is { } reader && foreground == WinRT.Interop.WindowNative.GetWindowHandle(reader))
            return;

        bool leftForDemo = demo is not null && foreground == demo.Handle;
        if (!handingOff && (leftForDemo || !OwnWindowActive(foreground)))
            CancelDelivery();
        if (screen?.KeepOpen == true && HighlightSuggestion(shownState) is not null)
            SubmitAct(new PickerIntentDismissSuggestion());
        foreach (var rule in screen?.StayRules ?? [])
        {
            bool stay = rule switch
            {
                PickerStayRule.KeepOpen => screen?.KeepOpen == true,
                PickerStayRule.ReviewingAddition => reviewingAddition,
                PickerStayRule.ReadingScreen => screenReading is not null || screenSearch is not null,
                PickerStayRule.ChooserOpen => choosingLibraryFile || pickerDialog is not null,
                PickerStayRule.OwnWindowActive => !leftForDemo && OwnWindowActive(foreground),
            };
            if (stay)
                return;
        }
        DismissPopup();
    }

    private static bool OwnWindowActive(nint foreground)
    {
        GetWindowThreadProcessId(foreground, out uint owner);
        return owner != 0 && owner == (uint)Environment.ProcessId;
    }

    /// <summary>Whether one of this process's windows is the one in front.</summary>
    internal static bool OwnWindowInFront => OwnWindowActive(GetForegroundWindow());

    /// <summary>Lets a process this one started come to the front, as the person asked.</summary>
    internal static void LetComeForward(System.Diagnostics.Process process) => AllowSetForegroundWindow((uint)process.Id);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AllowSetForegroundWindow(uint process);

    /// <summary>The window a menu or dialog belongs to, or the window itself.</summary>
    private static nint MainWindow(nint window) => GetAncestor(window, 3); // GA_ROOTOWNER

    private void ApplyPin(bool keepOpen)
    {
        if (AppWindow.Presenter is OverlappedPresenter presenter && presenter.IsAlwaysOnTop != keepOpen)
        {
            presenter.IsAlwaysOnTop = keepOpen;
            if (!keepOpen)
                dispatcher.TryEnqueue(HideIfInactive);
        }
    }

    /// <summary>The person went on typing in another app, which keeps the keyboard and would cover the picker.
    /// A notice could go unseen: do not disturb hides it.</summary>
    private void RaiseWithoutKeyboard()
    {
        const uint inPlace = 0x13; // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
        SetWindowPos(Handle, -1, 0, 0, 0, 0, inPlace); // HWND_TOPMOST
        if (AppWindow.Presenter is not OverlappedPresenter { IsAlwaysOnTop: true })
            SetWindowPos(Handle, -2, 0, 0, 0, 0, inPlace); // HWND_NOTOPMOST: over the others until one is clicked
    }

    private void DismissPopup(bool returnFocus = false)
    {
        if (ShortcutRegistered || notificationArea?.IsRegistered == true)
            HidePopup(returnFocus: returnFocus);
        else if (notificationArea?.WasRegistered != true)
        {
            // A conflicting shortcut must not leave an unreachable window running.
            Close();
        }
    }

    private void ReopenPinnedPicker()
    {
        if (closing.IsCancellationRequested || AppWindow.IsVisible)
            return;

        // NativePaste spent the showing's generation on the paste. Rearm only the same window and
        // target. If they changed while the picker was hidden, the old showing can still copy.
        if (capture is { Target: not null } previous && capture == openedFor &&
            previous.Window != 0 && previous.Window == targetWindow && GetForegroundWindow() == previous.Window)
        {
            captureSuperseded = true;
            if (NativePaste.Capture(Handle) is { } next && next.Window == previous.Window &&
                next.Target == previous.Target && GetForegroundWindow() == previous.Window)
            {
                NativePaste.Choose(next, openedChoice);
                openedFor = capture = next with { Selection = previous.Selection };
                captureSuperseded = false;
            }
        }

        AppWindow.IsShownInSwitchers = true;
        AppWindow.Show(false);
    }

    /// <summary>Word's COM commands use the active document and selection. Foreground activation
    /// crosses input queues, so hiding the picker alone does not mean Word is ready.</summary>
    private async Task<bool> ReturnToWordAsync()
    {
        var delivered = capture;
        nint word = targetWindow;
        if (captureSuperseded || delivered?.Target is null || delivered != openedFor ||
            word == 0 || word == Handle || !AppWindow.IsVisible)
            return false;

        HidePopup(returnFocus: true);
        // Let WinUI finish handling Return and the hide. Retry only while the invisible
        // picker itself still has the keyboard. Never reclaim it from another window.
        long deadline = Environment.TickCount64 + 1000;
        bool retried = false;
        while (true)
        {
            await Task.Delay(20);
            if (closing.IsCancellationRequested || capture != delivered || AppWindow.IsVisible)
                return false;
            nint foreground = GetForegroundWindow();
            if (foreground == word)
                return true;
            if (foreground != 0 && foreground != Handle)
                return false;
            if (Environment.TickCount64 >= deadline)
            {
                // If Windows refused the handoff, never leave an invisible input owner.
                if (foreground == Handle)
                    ShowPopup();
                return false;
            }
            if (foreground == Handle && !retried)
            {
                retried = true;
                NativePaste.ReturnFocus();
            }
        }
    }

    // An inactive picker gets no deactivation for A -> B -> A. Listen from the press,
    // including while the library is still answering. Out-of-context events arrive on this UI thread.
    private delegate void WinEventProc(nint hook, uint kind, nint window, int obj, int child, uint thread, uint time);
    private WinEventProc? foregroundChanged;
    private nint foregroundHook;

    private bool WatchForeground()
    {
        const uint foreground = 3; // EVENT_SYSTEM_FOREGROUND
        foregroundChanged ??= (hook, _, _, _, _, _, _) =>
        {
            if (foregroundHook == hook)
                ForegroundChanged();
        };
        if (foregroundHook == 0)
            foregroundHook = SetWinEventHook(foreground, foreground, 0, foregroundChanged, 0, 0, 0);
        return foregroundHook != 0;
    }

    private void ForegroundChanged()
    {
        CancelDelivery();
        StopWatchingForeground();
    }

    private void StopWatchingForeground()
    {
        if (foregroundHook != 0)
            UnhookWinEvent(foregroundHook);
        foregroundHook = 0;
    }

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint SetWinEventHook(uint first, uint last, nint module, WinEventProc callback,
        uint process, uint thread, uint flags);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern bool UnhookWinEvent(nint hook);

    private void HidePopup(bool returnFocus = false, bool keepCapture = false, bool forDelivery = false)
    {
        checkingLibrary = false;
        handingOff = forDelivery;
        StopWatchingForeground();
        if (!forDelivery)
            CancelDelivery();
        CancelScreenReading();
        screenFailure = null;
        pendingScreenLines = null;
        pointerOnNotice = false;
        SetNoticePaused(null);
        noticeTimer?.Stop();
        CancelResultAnnouncement();
        bool shown = AppWindow.IsVisible;
        pickerDialog?.Hide();
        openFlyout?.Hide();
        HidePeek();
        ClearSheet();
        bool practice = Practicing;
        EndPractice();
        if (!practice && shown && !forDelivery && !keepCapture)
        {
            long source = libraryRevision;
            Enqueue(async engine =>
            {
                var state = await engine.PickerActAsync(new PickerIntentDismiss(), closing.Token);
                if (source == libraryRevision && !AppWindow.IsVisible)
                {
                    ApplyPin(state.Screen.KeepOpen);
                    ApplyFrame(state.Screen.Size);
                }
            });
        }
        // Before hiding, while the picker still has the keyboard, so the paste
        // never has to take it back from the background.
        if (returnFocus && shown && !practice && !captureSuperseded)
        {
            if (demo is null)
                NativePaste.ReturnFocus();
            else
                demo.Activate();
        }
        AppWindow.IsShownInSwitchers = false;
        earlyKey = null;
        AppWindow.Hide();
        // One end per showing: a paste counts the showing it was copied in.
        if (shown && !keepCapture)
        {
            editorRequest = null;
            NativePaste.Hidden();
        }
    }

    private void ReleasePopupShortcut()
    {
        notificationArea?.Dispose();
        if (ShortcutRegistered)
            UnregisterHotKey(Handle, openingId);
        if (popupSubclass is { } subclass)
            RemoveWindowSubclass(Handle, subclass, OpenPickerHotKey);
    }

    private nint PopupWindowMessage(nint hwnd, uint message, nuint key, nint data, nuint id, nuint reference)
    {
        // WM_ACTIVATEAPP also catches leaving from the PDF window.
        if (message == 0x001C && key == 0 && AppWindow.IsVisible)
            presses.Deactivated(ownWindow: false, handingOff: handingOff);
        if (message == 0x0016 && key != 0) // WM_ENDSESSION, confirmed sign-out or shutdown
        {
            Close();
            return 0;
        }

        if (message == NonClientSize && key != 0)
            // No Win32 frame: without a title bar Windows still draws a 3 px dialog bevel and, on Windows 10, a
            // blank strip above. The client area is the whole window; DWM keeps the shadow and the Windows 11
            // edge and corners.
            return 0;

        // F10 and a lone Alt would enter the menu loop of a window that has no menu, closing any open flyout.
        if (message == 0x0112 && (key & 0xFFF0) == 0xF100) // WM_SYSCOMMAND, SC_KEYMENU
            return 0;

        // A double click on the row that moves the picker would fill the display with it.
        if (message == 0x00A3 || message == 0x0112 && (key & 0xFFF0) == 0xF030) // WM_NCLBUTTONDBLCLK, SC_MAXIMIZE
            return 0;

        if (message == HotKeyMessage && key == (nuint)openingId)
        {
            // Windows grants foreground activation to the registered hotkey handler.
            if (demoHost?.Summon() is not true)
                Summon(fromShortcut: true);
            return 0;
        }

        if (notificationArea is { } area)
        {
            bool hadIcon = area.IsRegistered;
            bool handled = area.HandleMessage(message, key, data);
            if (hadIcon && !area.IsRegistered && !ShortcutRegistered)
                Summon();
            if (handled)
                return 0;
        }

        return DefSubclassProc(hwnd, message, key, data);
    }

    private async Task RefreshTrayAsync(PickerEngine client, NotificationArea tray)
    {
        var token = closing.Token;
        tray.AiStatus = await client.SystemActionAsync(new SystemActionAiStatus(), token) as SystemActionResultAiStatus;
    }

    private void RunTrayChange(Func<PickerEngine, Task<string?>> change)
    {
        if (!EnsureEngine())
        {
            notificationArea?.Notify(SettingsDeclaration.Text("noEngine"));
            return;
        }
        Enqueue(async client =>
        {
            try
            {
                if (await change(client) is { } message)
                    notificationArea?.Notify(message);
            }
            catch (PickerRequestException refusal)
            {
                notificationArea?.Notify(refusal.Error.Text);
            }
        });
    }

    private void RunNotificationCommand(NotificationArea.Selection selection, nint previous, DeliveryPresses.Press? press)
    {
        if (closing.IsCancellationRequested)
            return;

        if (selection.Library is { } expected && notificationArea?.Library != expected)
            return;
        var command = selection.Command;
        switch (command)
        {
            case NotificationArea.Command.Open:
                Summon(forceForeground: true);
                break;
            case NotificationArea.Command.LocateLibrary:
                if (selection.Library?.File is { } missing)
                    ChooseLibraryFile(this, missing: missing);
                break;
            case NotificationArea.Command.ScreenSearch:
                SearchFromScreen(previous);
                break;
            case NotificationArea.Command.ChooseLibrary:
                ShowPopup(forceForeground: true);
                Execute(PickerActionId.ChooseLibrary);
                break;
            case NotificationArea.Command.Settings:
                OpenSettings();
                if (settingsWindow is { } settings)
                    SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(settings));
                break;
            case NotificationArea.Command.ChoosePreviewFile:
                ChoosePreviewFile();
                break;
            case NotificationArea.Command.OpenQuote when selection.Quote is { } choice:
                if (notificationArea?.Quotes?.Take(choice) is { } claim)
                    OpenPreviewWindow(new("quote", Quote: claim));
                break;
            case NotificationArea.Command.OpenLibrary:
                OpenSource(selection.Library?.File);
                break;
            case NotificationArea.Command.ReloadLibrary:
                ReloadLibrary();
                break;
            case NotificationArea.Command.AllowFileAccess:
                Execute(PickerActionId.AllowFileAccess);
                break;
            case NotificationArea.Command.IbisWindow:
                OpenIbisWindow();
                break;
            case NotificationArea.Command.AddReference:
                OpenAddReference();
                break;
            case NotificationArea.Command.ReviewAiAdditions:
                OpenIbisWindow()?.ReviewAiAdditions();
                break;
            case NotificationArea.Command.UndoProjectAppend:
                if (selection.Append is { } append && notificationArea?.ProjectAppend == append)
                    RunTrayChange(async client => (await client.UndoProjectAppendAsync(append, closing.Token)).Message);
                break;
            case NotificationArea.Command.DecideProject when selection.Decide is { } decide:
                // Adding answers with a notice of its own.
                RunTrayChange(async client =>
                {
                    if ((await client.PickerProjectDecideAsync(decide, closing.Token)).Query is { } query)
                        await ShowReference(client, query);
                    return null;
                });
                break;
            case NotificationArea.Command.PausePaste:
            case NotificationArea.Command.ResumePaste:
                RunTrayChange(client => ApplySettingsChange(client, new SettingsChangeRequestSet(SettingsPreference.Paste,
                    new PreferenceValueBoolean(command == NotificationArea.Command.ResumePaste))));
                break;
            case NotificationArea.Command.PauseAi:
            case NotificationArea.Command.ResumeAi:
                RunTrayChange(client => ApplySettingsChange(client,
                    new SettingsChangeRequestPauseAi(command == NotificationArea.Command.PauseAi)));
                break;
            case NotificationArea.Command.Quit:
                Close();
                break;
            case NotificationArea.Command.Preview when selection.Preview is { } preview:
                OpenPreviewWindow(preview.Target, libraryFile: preview.LibraryFile);
                break;
            case NotificationArea.Command.Recent when selection.Copy is { } copy && press is not null:
                RunTrayChange(async client =>
                {
                    var request = new SystemActionRecent(copy);
                    if (await client.SystemActionAsync(request, closing.Token)
                        is not SystemActionResultCitation result)
                        return SettingsDeclaration.Text("requestFailed");
                    if (!presses.Current(press)) return null;
                    var citation = result.Citation;
                    var receipt = await NativePaste.WriteAsync(NativePaste.Begin(null, press.Id), citation.Text, citation.Html,
                        citation.Rtf, false, false, () => presses.Current(press), closing.Token);
                    return receipt == 0 ? SettingsDeclaration.Text("requestFailed") : null;
                });
                break;
            case NotificationArea.Command.Help when selection.Help is { } help:
                RunHelp(help);
                break;
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorRect
    {
        public int Left, Top, Right, Bottom;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct MonitorInfo
    {
        public uint Size;
        public MonitorRect Bounds;
        public MonitorRect Work;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device;
    }

    private delegate nint WindowSubclass(nint hwnd, uint message, nuint key, nint data, nuint id, nuint reference);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint GetForegroundWindow();

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(nint hwnd);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern uint GetWindowThreadProcessId(nint hwnd, out uint process);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint GetAncestor(nint hwnd, uint flags);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsHungAppWindow(nint hwnd);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AttachThreadInput(uint from, uint to, [MarshalAs(UnmanagedType.Bool)] bool attach);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint MonitorFromWindow(nint hwnd, uint flags);

    [DllImport("user32.dll", EntryPoint = "GetMonitorInfoW", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);

    [DllImport("dwmapi.dll", ExactSpelling = true)]
    private static extern int DwmSetWindowAttribute(nint hwnd, uint attribute, in uint value, uint size);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool RegisterHotKey(nint hwnd, int id, uint modifiers, uint key);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnregisterHotKey(nint hwnd, int id);

    [DllImport("comctl32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowSubclass(nint hwnd, WindowSubclass callback, nuint id, nuint reference);

    [DllImport("comctl32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool RemoveWindowSubclass(nint hwnd, WindowSubclass callback, nuint id);

    [DllImport("comctl32.dll", ExactSpelling = true)]
    private static extern nint DefSubclassProc(nint hwnd, uint message, nuint key, nint data);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int width, int height, uint flags);
}
