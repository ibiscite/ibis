using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;

namespace IbisPicker;

public sealed partial class PickerWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    private readonly Queue<Func<PickerEngine, Task>> turns = new();
    private PickerEngine? engine;
    private PickerPreview? preview;
    private bool running;
    private bool applying;
    private bool active;
    private string inputQuery = "";
    private long shownQueryRevision = -1;
    private long queryRevision;
    private long inputRevision;

    public PickerWindow()
    {
        InitializeComponent();
        SystemBackdrop = new MicaBackdrop();
        Layout.Loaded += Open;
        Activated += (_, args) => active = args.WindowActivationState != WindowActivationState.Deactivated;
        Closed += (_, _) =>
        {
            closing.Cancel();
            turns.Clear();
            engine?.Dispose();
        };
    }

    private async void Open(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= Open;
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
        if (args.Key == VirtualKey.Enter)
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

            preview = selected >= 0 && currentInput ? state.Preview : null;
            CopyCitation.IsEnabled = preview is not null;
            Preview.Text = state.Preview?.Text ?? "";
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
        InvalidatePreview();
        Results.ItemsSource = null;
        Preview.Text = "";
        Status.Text = "Ibis could not connect to the engine. Close and reopen the picker to try again.";
    }
}
