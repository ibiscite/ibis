using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Windows.ApplicationModel.DataTransfer;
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
    private PickerLibrary? library;
    private string? libraryProblem;
    private string? copyConfirmation;
    private PickerNotice? notice;
    private PickerPreviewResult? preview;
    private bool running;
    private bool applying;
    private bool active;
    private bool opening = true;
    private bool initialFocusPending = true;
    private bool formatMenuOpen;
    private string inputQuery = "";
    private long shownQueryRevision = -1;
    private long queryRevision;
    private long inputRevision;
    private long libraryRevision;

    public PickerWindow()
    {
        InitializeComponent();
        dispatcher = DispatcherQueue;
        ConfigurePopup();
        SetInitialSize();
        FormatMenu.Opened += (_, _) => formatMenuOpen = true;
        FormatMenu.Closed += (_, _) =>
        {
            formatMenuOpen = false;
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
        try
        {
            confirmed ??= await client.ReadSettingsAsync(closing.Token);
            if (closing.IsCancellationRequested)
                return;

            // Only an authoritative Settings reply can distinguish an absent
            // saved library from a settings file that the engine cannot read.
            string? sample = confirmed.Libraries.Length == 0 ? Path.Combine(AppContext.BaseDirectory, "sample.bib") : null;
            opened = await client.OpenAsync(sample, closing.Token, reload: !initial, language: SettingsDeclaration.Language);
            if (closing.IsCancellationRequested)
                return;

            // This shell always copies. Report the capability once per engine opening.
            var reason = opened.PasteEnabled ? PickerNoticeCopyReason.CopyOnly : PickerNoticeCopyReason.PasteOff;
            state = opened.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready
                ? await client.SetCopyPresentationAsync(reason, closing.Token)
                : opened.State;
        }
        catch (PickerRequestException)
        {
            opened = null;
            libraryProblem = SettingsDeclaration.Text("requestFailed");
        }
        if (closing.IsCancellationRequested)
            return;

        bool ready = opened?.Libraries.FirstOrDefault()?.Condition == PickerLibraryCondition.Ready;
        copyConfirmation = opened?.CopyConfirmation;
        if (opened is not null)
        {
            library = opened.Libraries.FirstOrDefault();
            libraryProblem = ready ? null : state?.Screen.Empty?.Title;
            ShowSearchGlyph(opened.SearchGlyph);
        }

        if (ready && opened is not null && state is not null)
        {
            ShowFormats(opened.Formats);
            Show(state, currentInput: true);
            Search.IsEnabled = true;
        }
        else
        {
            SetNotice(state?.Notice);
            Status.Text = libraryProblem == notice?.Text ? "" : libraryProblem ?? "";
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
        CloseLibraryChooser(focus: false);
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
        if (HandleLibraryChooserKey(args))
            return;

        const VirtualKey comma = (VirtualKey)0xBC; // VK_OEM_COMMA
        if (args.Key == comma && !formatMenuOpen &&
            Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
                .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down))
        {
            args.Handled = true;
            OpenSettings(FocusManager.GetFocusedElement(Layout.XamlRoot) as Control ?? OpenSettingsButton);
        }
        else if (args.Key == VirtualKey.Enter &&
            FormatChooser.FocusState == FocusState.Unfocused &&
            OpenSettingsButton.FocusState == FocusState.Unfocused && !formatMenuOpen &&
            FocusManager.GetFocusedElement(Layout.XamlRoot) is not Button { DataContext: PickerRow })
        {
            args.Handled = true;
            SubmitCopy();
        }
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
            glyph => Enqueue(client => UpdateSettings(client, () => client.SetPreferenceAsync(SettingsPreference.SearchGlyph, new PreferenceValueString(SearchGlyphConverter.Wire(glyph)), closing.Token))),
            (chooser, file) => Enqueue(client => UpdateSettings(client, () => client.ChooseLibraryAsync(file, closing.Token), chooser)),
            ReloadLibrary, shortcutRegistered);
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
            ShowPopup();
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

    private async Task UpdateSettings(PickerEngine client, Func<Task<SettingsResult>> request, SettingsWindow? chooser = null)
    {
        bool libraryRefused = false;
        try
        {
            var state = await request();
            if (closing.IsCancellationRequested)
                return;
            savedSettings = state;
            ShowSearchGlyph(state.Preferences.SearchGlyph);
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
        catch (PickerRequestException)
        {
            if (chooser is null)
                settingsWindow?.ShowFailure(SettingsDeclaration.Text("requestFailed"));
            else
            {
                chooser.ShowLibraryProblem(SettingsDeclaration.Text("requestFailed"));
                libraryRefused = true;
            }
        }
        finally
        {
            chooser?.FinishLibraryChoice(restoreFocus: libraryRefused);
        }
    }

    private void ShowSearchGlyph(SearchGlyph glyph)
    {
        IbisSearchMark.Visibility = glyph == SearchGlyph.Bird ? Visibility.Visible : Visibility.Collapsed;
        MagnifyingGlass.Visibility = glyph == SearchGlyph.Magnifier ? Visibility.Visible : Visibility.Collapsed;
        Search.Padding = new Thickness(glyph == SearchGlyph.None ? 10 : 40, 6, 10, 6);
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

    private void SubmitCopy()
    {
        if (libraryChooser is not null)
        {
            SelectLibrary();
            return;
        }

        if (!Search.IsEnabled)
            return;

        long input = inputRevision;
        Enqueue(engine => Copy(engine, input));
    }

    private async Task Copy(PickerEngine engine, long input)
    {
        if (!IsCurrentInput(input) || preview is not { } selected)
            return;

        if (PickerLibraryChooser.Choices(selected).FirstOrDefault() is { } choice)
        {
            if (AppWindow.IsVisible)
                ShowLibraryChooser(choice, finishDelivery: true);
            return;
        }

        InvalidatePreview();
        bool copied;
        try
        {
            copied = await engine.CopyAsync(selected, text =>
            {
                if (!active || input != inputRevision || Search.Text != inputQuery || !PutOnClipboard(text))
                    return false;

                // The acknowledgement resets the engine's search. Reset the field
                // in this same UI turn so later keys belong to the new search.
                input = ++inputRevision;
                queryRevision++;
                inputQuery = "";
                Search.Text = inputQuery;
                Preview.Text = "";
                return true;
            }, closing.Token);
        }
        catch (PickerRequestException error)
        {
            if (!IsCurrentInput(input))
                return;
            if (error.CitationError == CitationError.ChangedItem)
            {
                var state = await engine.ActAsync(new PickerIntentType(inputQuery), closing.Token);
                if (IsCurrentInput(input))
                {
                    Show(state, currentInput: true);
                    if (AppWindow.IsVisible && PickerLibraryChooser.Choices(state.Preview).FirstOrDefault() is { } next)
                        ShowLibraryChooser(next, finishDelivery: true);
                }
            }
            else
            {
                SetNotice(null);
                Status.Text = "Nothing was copied. Search again.";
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
                Status.Text = "Nothing was copied. Try again.";
            return;
        }

        await Act(engine, new PickerIntentType(inputQuery), queryRevision, input);
        if (!closing.IsCancellationRequested && input == inputRevision && active)
        {
            SetNoticeBar(copyConfirmation, InfoBarSeverity.Success);
            Search.Focus(FocusState.Programmatic);
        }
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
                catch (PickerRequestException)
                {
                    if (!closing.IsCancellationRequested)
                        Status.Text = SettingsDeclaration.Text("requestFailed");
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
                if (state.Format is { } id && formats.TryGetValue(id, out var format))
                    format.IsChecked = true;
                FormatLabel.Text = state.Screen.FormatName;
                formatAvailable = state.Screen.Action(PickerActionId.Format).Enabled;
                FormatChooser.IsEnabled = formatAvailable && libraryChooser is null;
                ToolTipService.SetToolTip(FormatChooser, state.Screen.FormatContext);
                AutomationProperties.SetName(FormatChooser, state.Screen.FormatAccessibilityLabel);
                actionLabel = state.Screen.Action(PickerActionId.Copy).Label;
                usualFormat.IsEnabled = state.FormatHeld;
                Preview.Text = state.Preview?.Text ?? "";
                SetNotice(state.Notice);
                Status.Text = state.Screen.Empty?.Title ?? state.CountLabel ?? "";
            }

            preview = currentInput && state.Screen.Action(PickerActionId.Copy).Enabled ? state.Preview : null;
            UpdateCopyButton();
        }
        finally
        {
            applying = false;
        }
    }

    private void InvalidatePreview()
    {
        preview = null;
        UpdateCopyButton();
        ClearCopyConfirmation();
    }

    private void SetNotice(PickerNotice? value)
    {
        notice = value;
        ShowNotice();
    }

    private void ShowNotice() => SetNoticeBar(notice?.Text,
        notice?.Kind == PickerNoticeKind.Problem ? InfoBarSeverity.Warning : InfoBarSeverity.Informational);

    private void ClearCopyConfirmation()
    {
        if (NoticeBar.Severity == InfoBarSeverity.Success)
            SetNoticeBar(null);
    }

    private void SetNoticeBar(string? message, InfoBarSeverity severity = InfoBarSeverity.Informational)
    {
        if (message is null)
        {
            NoticeBar.IsOpen = false;
            return;
        }

        if (NoticeBar.IsOpen && NoticeBar.Message == message && NoticeBar.Severity == severity)
            return;

        // Opening the InfoBar announces its content, including a replacement message.
        NoticeBar.IsOpen = false;
        NoticeBar.Message = message;
        NoticeBar.Severity = severity;
        NoticeBar.IsOpen = true;
    }

    private static bool PutOnClipboard(string text)
    {
        try
        {
            var data = new DataPackage();
            data.SetText(text);
            if (!Clipboard.SetContentWithOptions(data, null!))
                return false;
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException)
        {
            return false;
        }

        try
        {
            Clipboard.Flush();
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException)
        {
            // The clipboard already owns the text. Flushing keeps it after exit.
        }
        return true;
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
        formatAvailable = false;
        CloseLibraryChooser(focus: false);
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
