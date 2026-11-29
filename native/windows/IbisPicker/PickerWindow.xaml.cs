using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System.ComponentModel;
using System.Text.Json;
using Windows.System;

namespace IbisPicker;

public sealed partial class PickerWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    private readonly SemaphoreSlim turns = new(1);
    private PickerEngine? engine;
    private bool applying;
    private string? shownQuery;

    public PickerWindow()
    {
        InitializeComponent();
        SystemBackdrop = new MicaBackdrop();
        Layout.Loaded += Open;
        Closed += (_, _) =>
        {
            closing.Cancel();
            engine?.Dispose();
        };
    }

    private async void Open(object sender, RoutedEventArgs args)
    {
        Layout.Loaded -= Open;
        try
        {
            string folder = AppContext.BaseDirectory;
            engine = new PickerEngine(Path.Combine(folder, "ibis.exe"), useDaemon: true);
            var opened = await engine.OpenAsync(Path.Combine(folder, "sample.bib"), closing.Token);
            if (closing.IsCancellationRequested)
                return;

            if (opened.Library?.Condition != "ready")
            {
                Status.Text = opened.Status.FirstOrDefault()?.Text ?? "The sample library could not be opened.";
                return;
            }

            Show(opened.State);
            Search.IsEnabled = true;
            Search.Focus(FocusState.Programmatic);
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
        }
    }

    private async void QueryChanged(object sender, TextChangedEventArgs args)
    {
        if (engine is null || !Search.IsEnabled)
            return;

        string query = Search.Text;
        Preview.Text = "";
        await Act(() => Search.Text == query ? new { intent = "type", query } : null);
    }

    private async void SearchKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key is not (VirtualKey.Up or VirtualKey.Down))
            return;

        args.Handled = true;
        int step = args.Key == VirtualKey.Up ? -1 : 1;
        await Act(() => new { intent = "move", step });
    }

    private async void ResultSelected(object sender, SelectionChangedEventArgs args)
    {
        if (applying || Results.SelectedItem is not PickerRow row)
            return;

        string? selectedQuery = shownQuery;
        await Act(() => Search.Text == selectedQuery ? new { intent = "highlight", item = row.Id } : null);
    }

    private async Task Act(Func<object?> intent)
    {
        if (engine is null || !Search.IsEnabled)
            return;

        await turns.WaitAsync();
        try
        {
            if (closing.IsCancellationRequested || !Search.IsEnabled || intent() is not { } parameters)
                return;

            var state = await engine.ActAsync(parameters, closing.Token);
            if (!closing.IsCancellationRequested && state.Query == Search.Text)
                Show(state);
        }
        catch (PickerRequestException error)
        {
            if (!closing.IsCancellationRequested)
                Status.Text = error.Message;
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ShowFailure();
        }
        finally
        {
            turns.Release();
        }
    }

    private void Show(PickerState state)
    {
        applying = true;
        try
        {
            if (shownQuery != state.Query)
            {
                shownQuery = state.Query;
                Results.ItemsSource = state.Rows;
            }

            var rows = (PickerRow[])Results.ItemsSource;
            int selected = Array.FindIndex(rows, row => row.Matches(state.Highlight));
            Results.SelectedIndex = selected;
            if (selected >= 0)
                Results.ScrollIntoView(rows[selected]);

            Preview.Text = state.Preview?.Text ?? "";
            Status.Text = state.Status.FirstOrDefault()?.Text ?? state.CountLabel ?? "";
        }
        finally
        {
            applying = false;
        }
    }

    private static bool IsEngineError(Exception error) =>
        error is IOException or Win32Exception or JsonException or OperationCanceledException or ObjectDisposedException;

    private void ShowFailure()
    {
        if (closing.IsCancellationRequested)
            return;

        engine?.Dispose();
        engine = null;
        Search.IsEnabled = false;
        Results.ItemsSource = null;
        Preview.Text = "";
        Status.Text = "Ibis could not connect to the engine. Close and reopen the picker to try again.";
    }
}
