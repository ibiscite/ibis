using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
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
    private const string SettingsConnectionMessage = "Ibis is disconnected. Reconnect from Library to edit settings.";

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
    private PickerSettings? savedSettings;
    private string libraryName = "";
    private string? libraryProblem;
    private PickerPreview? preview;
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

    public PickerWindow()
    {
        InitializeComponent();
        dispatcher = DispatcherQueue;
        SystemBackdrop = new MicaBackdrop();
        if (AppWindowTitleBar.IsCustomizationSupported())
            AppWindow.TitleBar.PreferredTheme = TitleBarTheme.UseDefaultAppMode;
        SetInitialSize();
        FormatMenu.Opened += (_, _) => formatMenuOpen = true;
        FormatMenu.Closed += (_, _) => formatMenuOpen = false;
        usualFormat.Click += (_, _) => SelectFormat(null);
        Layout.Loaded += Open;
        appearance.TextScaleFactorChanged += TextScaleChanged;
        Activated += (_, args) => active = args.WindowActivationState != WindowActivationState.Deactivated;
        Closed += (_, _) =>
        {
            closing.Cancel();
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

    private static double ClientHeight(double text) => 232 + 128 * (text - 1);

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
            engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: false);
            Enqueue(client => OpenSample(client, initial));
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
        }
    }

    private async Task OpenSample(PickerEngine client, bool initial)
    {
        PickerOpen? opened = null;
        try
        {
            opened = await client.OpenAsync(
                Path.Combine(AppContext.BaseDirectory, "sample.bib"), closing.Token, reload: !initial);
        }
        catch (PickerRequestException error)
        {
            libraryProblem = error.Message;
        }
        if (closing.IsCancellationRequested)
            return;

        bool ready = opened?.Library?.Condition == "ready";
        if (opened is not null)
        {
            libraryName = opened.Library?.Name ?? "";
            libraryProblem = ready ? null : opened.Status.FirstOrDefault()?.Text ?? "The sample library could not be opened.";
            ShowSearchGlyph(opened.SearchGlyph);
        }

        if (ready && opened is not null)
        {
            ShowFormats(opened.Formats);
            Show(opened.State, currentInput: true);
            Search.IsEnabled = true;
        }
        else
            Status.Text = libraryProblem ?? "";

        opening = false;
        UpdateLibrarySettings();
        if (settingsWindow is not null)
            Enqueue(connected => ApplySettings(connected, null));
        else if (initial && initialFocusPending)
            (ready ? (Control)Search : OpenSettingsButton).Focus(FocusState.Programmatic);
    }

    private void ReloadLibrary()
    {
        if (opening || closing.IsCancellationRequested)
            return;

        opening = true;
        queryRevision++;
        inputRevision++;
        InvalidatePreview();
        Search.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        inputQuery = "";
        Search.Text = "";
        Preview.Text = "";
        Results.ItemsSource = null;
        Status.Text = "Opening the sample library…";
        UpdateLibrarySettings();
        settingsWindow?.ShowOpening();
        if (engine is null)
            ConnectLibrary(initial: false);
        else
            Enqueue(client => OpenSample(client, initial: false));
    }

    private void UpdateLibrarySettings() =>
        settingsWindow?.ShowLibrary(libraryName, libraryProblem, opening, engine is not null);

    private void QueryChanged(object sender, TextChangedEventArgs args)
    {
        if (!Search.IsEnabled || Search.Text == inputQuery)
            return;

        inputQuery = Search.Text;
        queryRevision++;
        Preview.Text = "";
        SubmitAct(new { intent = "type", query = inputQuery });
    }

    private void PickerKeyDown(object sender, KeyRoutedEventArgs args)
    {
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
            OpenSettingsButton.FocusState == FocusState.Unfocused && !formatMenuOpen)
        {
            args.Handled = true;
            SubmitCopy();
        }
        else if (Search.FocusState != FocusState.Unfocused && (args.Key is VirtualKey.Up or VirtualKey.Down))
        {
            args.Handled = true;
            int step = args.Key == VirtualKey.Up ? -1 : 1;
            SubmitAct(new { intent = "move", step });
        }
    }

    private void ResultSelected(object sender, SelectionChangedEventArgs args)
    {
        if (!applying && shownQueryRevision == queryRevision && Results.SelectedItem is PickerRow row)
            SubmitAct(new { intent = "highlight", item = row.Id });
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
        var window = new SettingsWindow(glyph => Enqueue(client => ApplySettings(client, glyph)), ReloadLibrary);
        settingsWindow = window;
        window.Closed += (_, _) =>
        {
            settingsWindow = null;
            if (closing.IsCancellationRequested)
                return;
            Activate();
            dispatcher.TryEnqueue(() =>
            {
                if (!closing.IsCancellationRequested && settingsWindow is null && !origin.Focus(FocusState.Programmatic))
                    OpenSettingsButton.Focus(FocusState.Programmatic);
            });
        };
        UpdateLibrarySettings();
        if (savedSettings is { } known)
            window.Show(known);
        if (opening)
            window.ShowOpening();
        else if (engine is null)
            window.ShowConnectionFailure(SettingsConnectionMessage);
        window.Activate();
        if (!opening && engine is not null)
            Enqueue(client => ApplySettings(client, null));
    }

    private async Task ApplySettings(PickerEngine client, string? glyph)
    {
        try
        {
            var state = await client.SettingsAsync(glyph, closing.Token);
            if (closing.IsCancellationRequested)
                return;
            savedSettings = state;
            ShowSearchGlyph(state.SearchGlyph);
            settingsWindow?.Show(state);
        }
        catch (PickerRequestException error)
        {
            settingsWindow?.ShowFailure(error.Message);
        }
    }

    private void ShowSearchGlyph(string glyph)
    {
        IbisSearchMark.Visibility = glyph == "bird" ? Visibility.Visible : Visibility.Collapsed;
        MagnifyingGlass.Visibility = glyph == "magnifier" ? Visibility.Visible : Visibility.Collapsed;
        Search.Padding = new Thickness(glyph == "none" ? 10 : 40, 6, 10, 6);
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

        FormatChooser.IsEnabled = choices.Length > 0;
    }

    private void SelectFormat(string? id)
    {
        long query = queryRevision;
        long input = ++inputRevision;
        InvalidatePreview();
        Preview.Text = "";
        Enqueue(async engine =>
        {
            var state = await engine.ActAsync(new { intent = "use-format", id }, closing.Token);
            if (!closing.IsCancellationRequested && query == queryRevision && state.Query == Search.Text)
                Show(state, input == inputRevision);
        });
    }

    private void CopyClicked(object sender, RoutedEventArgs args) => SubmitCopy();

    private void SubmitAct(object intent)
    {
        long query = queryRevision;
        long input = ++inputRevision;
        InvalidatePreview();
        Enqueue(engine => Act(engine, intent, query, input));
    }

    private async Task Act(PickerEngine engine, object intent, long query, long input)
    {
        if (query != queryRevision)
            return;

        var state = await engine.ActAsync(intent, closing.Token);
        if (!closing.IsCancellationRequested && query == queryRevision && state.Query == Search.Text)
            Show(state, input == inputRevision);
    }

    private void SubmitCopy()
    {
        if (!Search.IsEnabled)
            return;

        long input = inputRevision;
        Enqueue(engine => Copy(engine, input));
    }

    private async Task Copy(PickerEngine engine, long input)
    {
        if (input != inputRevision || Search.Text != inputQuery || preview is not { } selected)
            return;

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
        catch (PickerRequestException)
        {
            if (!closing.IsCancellationRequested && input == inputRevision)
                Status.Text = "Nothing was copied. Search again.";
            return;
        }

        if (closing.IsCancellationRequested || input != inputRevision)
            return;

        if (!copied)
        {
            // The engine spent the ticket even though the clipboard refused it.
            await Act(engine, new { intent = "move", step = 0 }, queryRevision, input);
            if (!closing.IsCancellationRequested && input == inputRevision)
                Status.Text = "Nothing was copied. Try again.";
            return;
        }

        await Act(engine, new { intent = "type", query = inputQuery }, queryRevision, input);
        if (!closing.IsCancellationRequested && input == inputRevision)
        {
            Status.Text = "Copied citation.";
            if (active)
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
                catch (PickerRequestException error)
                {
                    if (!closing.IsCancellationRequested)
                        Status.Text = error.Message;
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
            int selected = Array.FindIndex(rows, row => row.Matches(state.Highlight));
            Results.SelectedIndex = selected;
            if (selected >= 0)
                Results.ScrollIntoView(rows[selected]);

            if (currentInput)
            {
                if (formats.TryGetValue(state.Format, out var format))
                {
                    format.IsChecked = true;
                    FormatLabel.Text = format.Text;
                    AutomationProperties.SetName(FormatChooser, $"Citation format, {format.Text}");
                }
                usualFormat.IsEnabled = state.FormatHeld;
                Preview.Text = state.Preview?.Text ?? "";
            }

            preview = selected >= 0 && currentInput ? state.Preview : null;
            CopyCitation.IsEnabled = preview is not null;
            Status.Text = state.Status.FirstOrDefault()?.Text ?? state.CountLabel ?? "";
        }
        finally
        {
            applying = false;
        }
    }

    private void InvalidatePreview()
    {
        preview = null;
        CopyCitation.IsEnabled = false;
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
        InvalidatePreview();
        Results.ItemsSource = null;
        Preview.Text = "";
        Status.Text = EngineConnectionMessage;
        if (settingsWindow is { } open)
        {
            UpdateLibrarySettings();
            open.ShowConnectionFailure(SettingsConnectionMessage);
        }
        else if (active)
            OpenSettingsButton.Focus(FocusState.Programmatic);
    }
}
