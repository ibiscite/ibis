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

        WindowChrome.ApplyBackdrop(this, transient: true);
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
            NativePaste.ClipboardMessage(Handle, 0, 0, 0);
            SetWindowPos(Handle, 0, 0, 0, 0, 0, FrameChanged);
            if (demo is null) notificationArea = new NotificationArea(Handle, () => OpeningLabel, (command, previous) =>
            {
                if (command.Command == NotificationArea.Command.Open) CancelDelivery();
                // The clipboard counts from the press, not from when the menu has gone.
                var guard = CaptureGuard();
                dispatcher.TryEnqueue(() => RunNotificationCommand(command, previous, guard));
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
            HidePopup();
        if (!AppWindow.IsVisible)
        {
            editorRequest = null;
            nint foreground = GetForegroundWindow();
            if (shareChoice is null) TakeTarget(foreground, pressedIn);
            else capture = null;
            var shortcut = fromShortcut && pressedIn is { } pressed && pressed != 0 && capture?.Window == foreground &&
                MainWindow(foreground) == pressed && !OwnWindowActive(pressed) ? capture : null;
            PresentPopup(foreground, openLibrary: openLibrary, frame: frame, writerToken: writerToken, shortcut: shortcut);
        }
        else
            Activate();

        if (forceForeground)
            SetForegroundWindow(Handle);
        FocusPicker();
    }

    /// <summary>Before the picker shows: the app in front is where Return pastes.</summary>
    /// <param name="pressedIn">The window the opening shortcut was pressed in. If the person has moved on to
    /// another one since, Return only copies.</param>
    private void TakeTarget(nint foreground, nint? pressedIn)
    {
        capture = demo is null ? NativePaste.Capture(Handle) : demo.Capture();
        // Pressed in Ibis itself, the earlier target stays.
        if (pressedIn is { } window && !OwnWindowActive(window) &&
            capture is { Target: not null } taken && MainWindow(taken.Window) != window)
            capture = taken with { Target = null };
        captureSuperseded = false;
        capturedEdit = capture is { Target.Refusal: null, Selection: null } && capture.Window == foreground
            ? FocusedField(foreground) : 0;
    }

    private void PresentPopup(nint foreground, bool openLibrary = true,
        PopupFrame? frame = null, string? writerToken = null, NativeCapture? shortcut = null)
    {
        // NativePaste retains the previous capture when the picker itself is in front.
        if (foreground != Handle)
            targetWindow = foreground;
        showing++;
        // Capture can outlast another foreground change. Keep screen search's explicit source.
        nint displayWindow = frame is null ? foreground : GetForegroundWindow();
        PlacePopup(displayWindow, frame: frame?.Window == foreground && displayWindow == foreground ? frame : null);
        ShowInSwitchers(true);
        AppWindow.Show();
        if (savedSettings is { } saved && welcomeWindow is null)
            UseOpeningShortcut(saved.Shortcut ?? OpeningShortcut.Default);
        if (openLibrary && EnsureEngine())
            OpenForTarget(writerToken: writerToken, shortcut: shortcut);
    }

    private bool searchScreenOnOpen;

    private void SearchFromScreen(nint previous)
    {
        if (settingsWindow is not null || welcomeWindow is not null || choosingLibraryFile || summonPending ||
            closing.IsCancellationRequested || screenSearch is not null)
            return;
        if (AppWindow.IsVisible) HidePopup();
        capture = previous != 0 && previous != Handle && GetForegroundWindow() == previous
            ? NativePaste.Capture(Handle) : null;
        captureSuperseded = false;
        PresentPopup(previous);
        searchScreenOnOpen = true;
        FocusPicker();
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
            shownSize = pickerSize = frame.Size;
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
        if (handingOff || moveStart is not null || active || menuOpen || closing.IsCancellationRequested || !AppWindow.IsVisible)
            return;

        nint foreground = GetForegroundWindow();
        if (foreground == Handle) return;
        if (OwnWindowActive(foreground) && demo is null && !choosingLibraryFile)
        {
            ReportFront(true);
            return;
        }

        // One of Ibis's own windows is no other app, but the Demo stands in for one.
        if (OwnWindowActive(foreground) && !(demo is not null && foreground == demo.Handle) ||
            choosingLibraryFile || screenSearch is not null)
            return;
        CancelDelivery();
        if (scene?.Stays is true)
        {
            // Returning to the same HWND can still switch documents or tabs.
            if (!captureSuperseded && (wordReader is null || foreground != targetWindow))
            {
                captureSuperseded = true;
                ReportFront(false);
            }
            SayLeft();
            return;
        }
        DismissPopup();
    }

    private bool suspended;

    private void ReportFront(bool suspend)
    {
        if (scene is null || practice is not null || demo is not null || editorRequest is not null) return;
        if (suspend) CancelDelivery();
        suspended = suspend;
        CopyReason? reason = suspend || captureSuperseded || openedFor != capture ? CopyReason.TargetChanged :
            openedFor?.Target is not { } target ? CopyReason.NoTarget :
            target.Refusal ?? (openedChoice is null ? CopyReason.PasteUnavailable : null);
        Press(new PickerTouchFront(PasteReady: reason is null, Copy: reason));
    }

    private bool leftWindow;

    /// <summary>Once for each time the person goes to another window.</summary>
    private void SayLeft()
    {
        if (leftWindow)
            return;
        leftWindow = true;
        Press(new PickerTouchLeave());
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

    private void DismissPopup(bool returnFocus = false)
    {
        if (EndPractice()) return;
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
        if (!captureSuperseded && capture is { Target: not null } previous && capture == openedFor &&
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

        else if (capture is not null)
            captureSuperseded = true;
        ShowInSwitchers(true);
        AppWindow.Show(false);
        // Shown without the keyboard it lies under the app that has it, and its message with it.
        if (AppWindow.Presenter is not OverlappedPresenter { IsAlwaysOnTop: true })
        {
            const uint noSizeMoveOrActivate = 0x13;
            SetWindowPos(Handle, -1, 0, 0, 0, 0, noSizeMoveOrActivate); // HWND_TOPMOST
            SetWindowPos(Handle, -2, 0, 0, 0, 0, noSizeMoveOrActivate); // HWND_NOTOPMOST
        }
        if (captureSuperseded) ReportFront(false);
    }

    private void ShowInSwitchers(bool show)
    {
        // Desktops without a task switcher can still show and dismiss the picker.
        try { AppWindow.IsShownInSwitchers = show; }
        catch (NotImplementedException) { }
    }

    private void HidePopup(bool returnFocus = false, bool forDelivery = false)
    {
        capturedEdit = 0;
        citationField = null;
        offeredWord = null;
        wordReader?.Dispose();
        wordReader = null;
        // A chooser has no paste destination. Never reactivate an earlier editor.
        if (shareChoice is not null) returnFocus = false;
        shareChoice?.TrySetResult(null);
        shareChoice = null;
        pickerReview?.Hide();
        checkingLibrary = false;
        handingOff = forDelivery;
        if (!forDelivery)
            CancelDelivery();
        pendingDrop = null;
        CancelMenuInput();
        CancelResultAnnouncement();
        bool shown = AppWindow.IsVisible;
        openFlyout?.Hide();
        HidePeek();
        referenceChoice = null;
        referencesOpen = false;
        if (shown && !forDelivery)
            SayLeft();
        // Before hiding, while the picker still has the keyboard, so the paste
        // never has to take it back from the background.
        if (returnFocus && shown && !captureSuperseded)
        {
            if (demo is null)
                NativePaste.ReturnFocus();
            else
                demo.Activate();
        }
        ShowInSwitchers(false);
        AppWindow.Hide();
        // One end per showing: a paste counts the showing it was copied in.
        if (shown)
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
        {
            NativePaste.ClipboardMessage(Handle, 0x0306, 0, 0);
            RemoveWindowSubclass(Handle, subclass, OpenPickerHotKey);
        }
    }

    private nint PopupWindowMessage(nint hwnd, uint message, nuint key, nint data, nuint id, nuint reference)
    {
        // WM_RENDERFORMAT, WM_RENDERALLFORMATS and WM_DESTROYCLIPBOARD.
        if (message is 0x0305 or 0x0306 or 0x0307)
        {
            uint reader = 0;
            if (message == 0x0305 && GetOpenClipboardWindow() is var window && window != 0)
                GetWindowThreadProcessId(window, out reader);
            NativePaste.ClipboardMessage(hwnd, message, (uint)key, reader);
            return 0;
        }
        // WM_ACTIVATEAPP also catches leaving from the PDF window.
        if (message == 0x001C && key == 0 && AppWindow.IsVisible)
        {
            Deactivated(ownWindow: false);
            dispatcher.TryEnqueue(HideIfInactive);
        }
        // WM_QUERYENDSESSION: Windows asks before it signs out, and shows this reason.
        if (message == 0x0011 && OpenForms.Hold())
        {
            ShutdownBlockReasonCreate(Handle, SettingsDeclaration.Text("home-form-open"));
            return 0;
        }
        if (message == 0x0016 && key == 0) ShutdownBlockReasonDestroy(Handle);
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
            // Summoning again would cancel the delivery whose reply we still need.
            if (waitingForWord)
            {
                notificationArea?.Notify(SettingsDeclaration.Text("waitingForWord"));
                return 0;
            }
            // Windows grants foreground activation to the registered hotkey handler.
            if (wordReader is { } reader && GetForegroundWindow() == Handle)
            {
                if (reader.Refreshed && !captureSuperseded) OpenForTarget();
                else DismissPopup(returnFocus: true);
            }
            else if (demoHost?.Summon() is not true)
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
            catch (PickerRequestException)
            {
                notificationArea?.Notify(SettingsDeclaration.Text("requestFailed"));
            }
        });
    }

    private void RunNotificationCommand(NotificationArea.Selection selection, nint previous, PickerGuard? guard)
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
                ChooseLibrary();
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
                OpenHelpLink("ms-settings:privacy-broadfilesystemaccess");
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
                    RunTrayChange(async client => (await client.UndoProjectAppendAsync(append, closing.Token)).Undone
                        ? SettingsDeclaration.Text("claim-addition-back")
                        : SettingsDeclaration.Text("picker-project-notice"));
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
                Quit();
                break;
            case NotificationArea.Command.Preview when selection.Preview is { } preview:
                OpenPreviewWindow(preview.Target, libraryFile: preview.LibraryFile);
                break;
            case NotificationArea.Command.Recent when selection.Copy is { } copy:
                if (guard is not { } mark) break;
                bool Current() => mark.Current(Interlocked.Read(ref deliveryTurn)) && !closing.IsCancellationRequested;
                RunTrayChange(async client =>
                {
                    if (await client.SystemActionAsync(new SystemActionRecent(copy), closing.Token)
                        is not SystemActionResultCitation { Citation: var citation })
                        return SettingsDeclaration.Text("requestFailed");
                    return await WriteCopy(citation.Text, citation.Html, citation.Rtf, mark, Current) is DeliveryEffectWriteFailed
                        ? SettingsDeclaration.Text("requestFailed") : null;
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

    [DllImport("user32.dll")]
    private static extern nint GetOpenClipboardWindow();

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

    [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShutdownBlockReasonCreate(nint hwnd, string reason);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShutdownBlockReasonDestroy(nint hwnd);

    [DllImport("comctl32.dll", ExactSpelling = true)]
    private static extern nint DefSubclassProc(nint hwnd, uint message, nuint key, nint data);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int width, int height, uint flags);
}
