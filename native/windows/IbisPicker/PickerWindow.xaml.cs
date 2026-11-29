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
    private readonly CancellationTokenSource closing = new();
    private readonly Queue<Func<PickerEngine, Task>> turns = new();
    private readonly UISettings appearance = new();
    private readonly Dictionary<string, RadioMenuFlyoutItem> formats = new();
    private readonly MenuFlyoutItem usualFormat = new() { Text = "Use default format", IsEnabled = false };
    private readonly Microsoft.UI.Dispatching.DispatcherQueue dispatcher;
    private XamlRoot? layoutRoot;
    private (double Display, double Text) limitsScale;
    private PickerEngine? engine;
    private PickerPreview? preview;
    private bool running;
    private bool applying;
    private bool active;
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
        Layout.Loaded += Open;
        appearance.TextScaleFactorChanged += TextScaleChanged;
        Activated += (_, args) => active = args.WindowActivationState != WindowActivationState.Deactivated;
        Closed += (_, _) =>
        {
            closing.Cancel();
            appearance.TextScaleFactorChanged -= TextScaleChanged;
            if (layoutRoot is not null)
                layoutRoot.Changed -= ViewportChanged;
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

    private async void Open(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= Open;
        layoutRoot = Layout.XamlRoot;
        if (layoutRoot is not null)
            layoutRoot.Changed += ViewportChanged;
        RefreshSizeLimits();
        try
        {
            string folder = AppContext.BaseDirectory;
            engine = new PickerEngine(Path.Combine(folder, "ibis.exe"), useDaemon: false);
            var opened = await engine.OpenAsync(Path.Combine(folder, "sample.bib"), closing.Token);
            if (closing.IsCancellationRequested)
                return;

            if (opened.Library?.Condition != "ready")
            {
                Status.Text = opened.Status.FirstOrDefault()?.Text ?? "The sample library could not be opened.";
                return;
            }

            ShowFormats(opened.Formats);
            Show(opened.State, currentInput: true);
            Search.IsEnabled = true;
            Search.Focus(FocusState.Programmatic);
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
        }
    }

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
        if (args.Key == VirtualKey.Enter &&
            FormatChooser.FocusState == FocusState.Unfocused && !formatMenuOpen)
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

    private void ShowFormats(PickerFormat[] choices)
    {
        usualFormat.Click += (_, _) => SelectFormat(null);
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
        if (engine is null || !Search.IsEnabled || closing.IsCancellationRequested)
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
        turns.Clear();
        Search.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        InvalidatePreview();
        Results.ItemsSource = null;
        Preview.Text = "";
        Status.Text = "Ibis could not connect to the engine. Close and reopen the picker to try again.";
    }
}
