using DispatcherQueueTimer = Microsoft.UI.Dispatching.DispatcherQueueTimer;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using System.Runtime.InteropServices;
using System.ComponentModel;
using Windows.ApplicationModel.DataTransfer;
using Microsoft.UI.Xaml.Automation.Peers;
using Windows.Storage;
using Windows.Storage.Streams;
using Windows.System;
using Windows.UI.Core;

namespace IbisPicker;

public sealed partial class PreviewWindow
{
    private readonly Dictionary<SelectorItem, (PreviewNavigationRow Row, CancellationTokenSource Turn)> sidebarImages = [];
    private readonly SemaphoreSlim thumbnailQueue = new(1);

    private void UpdateSidebar()
    {
        if (document is not { } opened)
            return;
        ClearSidebarImages();
        SidebarItems.ItemsSource = SidebarMode.SelectedIndex switch
        {
            0 => outline?.Entries.Select(entry => new PreviewNavigationRow(
                $"{new string(' ', (int)Math.Min(entry.Level, 12) * 2)}{entry.Title}" +
                (outline.Inferred ? $" · {Word("preview-inferred")}" : ""), entry.Place)).ToArray(),
            1 => Enumerable.Range(1, checked((int)opened.Pages))
                .Select(number => new PreviewNavigationRow(Phrase("preview-pdf-page", ("page", Number(number))),
                    new((uint)number), drawsThumbnail: true)).ToArray(),
            2 => hits.Select((hit, index) => new PreviewNavigationRow(hit.Snippet, hit.Place, match: index)).ToArray(),
            _ => null,
        };
    }

    private void ClearSidebarImages()
    {
        foreach (var (_, (row, turn)) in sidebarImages)
        {
            turn.Cancel();
            turn.Dispose();
            row.Update(row.Title, null);
        }
        sidebarImages.Clear();
    }

    private async void SidebarRowChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        var container = args.ItemContainer;
        if (sidebarImages.Remove(container, out var previous))
        {
            previous.Turn.Cancel();
            previous.Turn.Dispose();
            previous.Row.Update(previous.Row.Title, null);
        }
        if (args.InRecycleQueue || args.Item is not PreviewNavigationRow { DrawsThumbnail: true } row ||
            document is not { } opened || accessibility.HighContrast)
            return;
        var source = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        sidebarImages[container] = (row, source);
        var token = source.Token;
        try
        {
            // Wait for the sidebar to settle; recycling cancels pages passed while scrolling.
            await Task.Delay(180, token);
            await thumbnailQueue.WaitAsync(token);
            try
            {
                uint number = row.Place.Page;
                var info = await engine.Page(opened.Doc, number, token);
                row.Update(info.Indicator, row.Thumbnail);
                uint scale = ThumbnailScale(info, 140, 150, rasterScale ?? 1);
                var thumbnail = await engine.Tile(opened.Doc, number, scale, null, token, prefetch: true);
                if (!token.IsCancellationRequested)
                    row.Update(row.Title, thumbnail); // The number may have changed while this drew.
            }
            finally { thumbnailQueue.Release(); }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error) || error is COMException) { }
    }

    internal static uint ThumbnailScale(WinPreviewPage info, double width, double height, double rasterScale) =>
        (uint)Math.Clamp(Math.Min(width * 1_000_000 / Math.Max(1, info.Width),
            height * 1_000_000 / Math.Max(1, info.Height)) * rasterScale, 1, 4000);

    private void SidebarModeChanged(object sender, SelectionChangedEventArgs args) => UpdateSidebar();

    private void SidebarItemClicked(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is not PreviewNavigationRow row)
            return;
        if (row.Match is { } index)
            ChooseMatch(index);
        else
            NavigateTo(row.Place);
    }

    private static bool Held(VirtualKey key) =>
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    private WinPreviewShortcut[] shortcuts = [];
    private PreviewWireCommand[] commands = [];
    private Dictionary<string, string> templates = [];

    private string Phrase(string id, params (string Name, string Value)[] values)
    {
        string text = templates.GetValueOrDefault(id) ?? Word(id);
        foreach (var (name, value) in values)
            text = text.Replace($"{{${name}}}", value).Replace($"{{{name}}}", value);
        return text;
    }

    private async Task ReadShortcuts()
    {
        try
        {
            var known = await engine.Keys(lifetime.Token);
            shortcuts = known.Shortcuts;
            commands = known.Commands;
            templates = (await engine.Words(lifetime.Token)).Words.ToDictionary(word => word.Id, word => word.Text);
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
    }

    private void PreviewKeyDown(object sender, KeyRoutedEventArgs args)
    {
        bool control = Held(VirtualKey.Control);
        bool alt = Held(VirtualKey.Menu);
        if (dialogOpen || control && alt)
            return;
        if (cancelPageField is not null)
        {
            if (args.Key == VirtualKey.Escape)
            {
                if (FindBar.Visibility == Visibility.Visible)
                    HideFind();
                else
                    cancelPageField();
                args.Handled = true;
            }
            return;
        }
        if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is { } pressed &&
            shortcuts.FirstOrDefault(key => key.Id != "open-preview" && PickerKeys.Has([key.Key], pressed)) is { } shortcut &&
            RunShortcut(shortcut.Id))
        {
            args.Handled = true;
            return;
        }
        if (args.Key == VirtualKey.Escape)
        {
            if (FindBar.Visibility == Visibility.Visible)
                HideFind();
            else
                Close();
        }
        else if (control && args.Key == VirtualKey.C && selection is not null)
            _ = RunAction("copy");
        else if (args.Key == VirtualKey.Enter && FindField.FocusState != FocusState.Unfocused)
            MoveMatch(Held(VirtualKey.Shift) ? -1 : 1);
        else if (FindField.FocusState != FocusState.Unfocused || document is not { } opened)
            return;
        else if (args.Key is VirtualKey.PageUp or VirtualKey.PageDown || alt && args.Key is VirtualKey.Up or VirtualKey.Down)
            NavigateTo(new(args.Key is VirtualKey.PageUp or VirtualKey.Up
                ? Math.Max(1, place.Page - 1) : Math.Min(opened.Pages, place.Page + 1)));
        else if (args.Key == VirtualKey.Home)
            NavigateTo(new(1));
        else if (args.Key == VirtualKey.End)
            NavigateTo(new(opened.Pages));
        else
            return;
        args.Handled = true;
    }

    private bool RunShortcut(string id)
    {
        switch (id)
        {
            case "open-preview": return false;
            case "find": ShowFind(); break;
            case "next-match": MoveMatch(1); break;
            case "previous-match": MoveMatch(-1); break;
            case "go-to-page": _ = GoToPage(); break;
            case "zoom-in": ZoomTo(Viewport.ZoomFactor * 1.25); break;
            case "zoom-out": ZoomTo(Viewport.ZoomFactor * 0.8); break;
            case "zoom-reset": FitWidth(); break;
            case "cite-page" when CanCite: _ = RunAction("cite"); break;
            case "cite-through-page" when CanCite: _ = RunAction("cite-through"); break;
            case "sidebar": ToggleSidebar(); break;
            case "print" when print.IsEnabled: _ = Print(); break;
            case "back": MoveHistory(back, forward); break;
            case "forward": MoveHistory(forward, back); break;
            default: return false;
        }
        return true;
    }

    private readonly PreviewScale zoom = new();

    private void ZoomTo(double factor)
    {
        zoom.ManualZoom();
        float to = (float)Math.Clamp(factor, 0.25, 4);
        double middle = Viewport.ViewportWidth / 2;
        ShowPlace((Viewport.HorizontalOffset + middle) / Viewport.ZoomFactor * to - middle, to);
    }

    private bool resizing;

    /// <summary>Changes the size and keeps the reader at the same line of the same page.</summary>
    private void ShowPlace(double x, float factor)
    {
        if (document is null)
            return;
        double y = (PageTop(place.Page) - PageGap + place.Y * DipPerMillipoint) * factor;
        resizing = Viewport.ChangeView(Math.Max(0, x), Math.Max(0, y), factor, disableAnimation: true);
    }

    private void FitWidth()
    {
        if (page is null || document is null || Viewport.ViewportWidth <= 2 * PageGap)
            return;
        var factor = zoom.FitWidth(Viewport.ViewportWidth - 2 * PageGap, PageWidth(place.Page));
        ShowPlace((Strip.Width * factor - Viewport.ViewportWidth) / 2, factor);
    }

    private void StepPage(int delta)
    {
        if (document is { Pages: > 0 } opened && !navigating)
        {
            uint next = (uint)Math.Clamp((long)place.Page + delta, 1, opened.Pages);
            if (next != place.Page)
                NavigateTo(new(next));
        }
    }

    private void ToggleSidebar() => Sidebar.Visibility =
        Sidebar.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;

    private async Task ShowShortcuts()
    {
        var entries = new StackPanel { Spacing = DesignTokens.GapRelated };
        foreach (var shortcut in shortcuts)
        {
            var line = new Grid { ColumnSpacing = DesignTokens.GapSection };
            line.ColumnDefinitions.Add(new ColumnDefinition());
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var label = new TextBlock { Text = shortcut.Title, TextWrapping = TextWrapping.Wrap };
            var key = new TextBlock { Text = shortcut.Label, FlowDirection = FlowDirection.LeftToRight };
            line.Children.Add(label);
            Grid.SetColumn(key, 1);
            line.Children.Add(key);
            entries.Children.Add(line);
        }
        await ShowDialog(new ContentDialog
        {
            Title = Word("preview-shortcuts"), CloseButtonText = Word("done"),
            Content = new ScrollViewer { Content = entries, MaxHeight = 450 },
        });
    }

    private bool ShowFind()
    {
        if (document is null)
        {
            if (RecoveryActions.Children.FirstOrDefault() is not Button recovery || !recovery.Focus(FocusState.Programmatic))
                SetNotice(Problem.Text);
            return false;
        }
        FindBar.Visibility = Visibility.Visible;
        FindField.Focus(FocusState.Programmatic);
        FindField.SelectAll();
        return true;
    }

    private string? anchoredFind;
    private bool moveToFirstMatch;

    private void ApplyFind(string? query, PreviewWireAnchor? anchor)
    {
        if (string.IsNullOrWhiteSpace(query) || !ShowFind())
            return;
        if (FindField.Text == query)
        {
            if (anchor is null)
                ChooseMatch(0);
            return;
        }
        anchoredFind = anchor is null ? null : query;
        FindField.Text = query;
    }

    private void HideFind()
    {
        FindBar.Visibility = Visibility.Collapsed;
        FindField.Text = "";
        Viewport.Focus(FocusState.Programmatic);
    }

    private void CloseFindClicked(object sender, RoutedEventArgs args) => HideFind();
    private void PreviousMatchClicked(object sender, RoutedEventArgs args) => MoveMatch(-1);
    private void NextMatchClicked(object sender, RoutedEventArgs args) => MoveMatch(1);

    private async void FindChanged(object sender, TextChangedEventArgs args)
    {
        search?.Cancel();
        hits.Clear();
        matchIndex = -1;
        MatchCount.Text = "";
        DrawMarks();
        UpdateActions();
        if (SidebarMode.SelectedIndex == 2)
            UpdateSidebar();
        moveToFirstMatch = FindField.Text != anchoredFind;
        anchoredFind = null;
        string query = FindField.Text.Trim();
        if (query.Length == 0 || document is not { } opened)
            return;
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        search = operation;
        var token = operation.Token;
        try
        {
            await Task.Delay(250, token);
            uint from = 0;
            do
            {
                var batch = await engine.Find(opened.Doc, query, from, token);
                if (token.IsCancellationRequested)
                    return;
                hits.AddRange(batch.Hits);
                if (moveToFirstMatch && matchIndex < 0 && hits.Count > 0)
                    MoveMatch(1);
                else
                    UpdateMatchCount(batch.Done);
                if (SidebarMode.SelectedIndex == 2)
                    UpdateSidebar();
                DrawMarks();
                if (batch.Done || batch.SearchedPages <= from)
                    break;
                from = batch.SearchedPages;
            } while (!token.IsCancellationRequested);
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (!token.IsCancellationRequested)
                MatchCount.Text = Word("requestFailed");
        }
        finally { if (ReferenceEquals(search, operation)) search = null; }
    }

    private void MoveMatch(int step)
    {
        if (hits.Count == 0)
            return;
        int current = matchIndex < 0 && step < 0 ? 0 : matchIndex;
        ChooseMatch((current + hits.Count + step) % hits.Count);
    }

    private void ChooseMatch(int index)
    {
        if (index < 0 || index >= hits.Count)
            return;
        matchIndex = index;
        NavigateTo(hits[matchIndex].Place);
        UpdateMatchCount(true);
    }

    private void UpdateMatchCount(bool done)
    {
        MatchCount.Text = hits.Count == 0
            ? (done ? Word("reader-no-matches") : "")
            : Phrase("preview-match-count", ("index", Number(matchIndex + 1)), ("count", Number(hits.Count)));
        if (done)
            FrameworkElementAutomationPeer.CreatePeerForElement(MatchCount)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        UpdateActions();
    }

    private static string Number(long value) => value.ToString(SettingsDeclaration.Culture);
    private bool dialogOpen;

    private Action? cancelPageField;

    private async Task GoToPage()
    {
        if (document is { } opened && cancelPageField is null &&
            await ChoosePrintedPage(opened, "preview-go-to-page", allowPhysical: true) is { } destination)
            NavigateTo(destination);
    }

    private async Task<WinPreviewPlace?> ChoosePrintedPage(WinPreviewDoc opened, string title, bool allowPhysical)
    {
        return await AskPageField(Word(title), Word(title)) is { } printed
            ? await ResolvePrintedPage(opened, title, printed, allowPhysical)
            : null;
    }

    private async Task<WinPreviewPlace?> ResolvePrintedPage(WinPreviewDoc opened, string title, string printed, bool allowPhysical)
    {
        using var lookup = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        var cancel = new Button { Content = Word("cancel") };
        Action cancelLookup = () =>
        {
            ClearPageField();
            lookup.Cancel();
        };
        cancel.Click += (_, _) => cancelLookup();
        SetPageField(Word(title), cancelLookup, new ProgressRing { IsActive = true, Width = 20, Height = 20 }, cancel);
        cancel.Focus(FocusState.Programmatic);
        List<WinPreviewPlace> choices;
        try
        {
            choices = await FindPrintedPages(opened.Doc, printed, lookup.Token);
        }
        catch (OperationCanceledException) { return null; }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (!lifetime.IsCancellationRequested)
                SetNotice(Word("requestFailed"));
            return null;
        }
        finally
        {
            if (ReferenceEquals(cancelPageField, cancelLookup))
                ClearPageField();
        }

        if (lifetime.IsCancellationRequested || lookup.IsCancellationRequested)
            return null;
        if (choices.Count == 1)
            return choices[0];
        if (choices.Count > 1)
            return await OfferPages(Word(title), choices, "preview-pdf-page");

        if (allowPhysical && uint.TryParse(printed, out uint physical) && physical > 0 && physical <= opened.Pages)
            return await OfferPages(Phrase("preview-no-printed-page", ("page", printed)), [new(physical)], "preview-go-to-pdf-page");

        SetNotice(Phrase("preview-no-printed-page", ("page", printed)));
        return null;
    }

    private async Task<List<WinPreviewPlace>> FindPrintedPages(ulong doc, string printed, CancellationToken token)
    {
        List<WinPreviewPlace> choices = [];
        uint searched = 0;
        do
        {
            var answer = await engine.Find(doc, printed, searched, token, PreviewWireFindMode.PrintedPage);
            choices.AddRange(answer.Hits.Select(hit => hit.Place));
            if (answer.Done || answer.SearchedPages <= searched)
                break;
            searched = answer.SearchedPages;
        } while (!token.IsCancellationRequested);
        token.ThrowIfCancellationRequested();
        return choices;
    }

    private Task<WinPreviewPlace?> OfferPages(string message, IReadOnlyList<WinPreviewPlace> choices, string choiceLabel)
    {
        var result = new TaskCompletionSource<WinPreviewPlace?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var answer = new ListView
        {
            MaxHeight = 230,
            ItemsSource = choices.Select(choice => Phrase(choiceLabel, ("page", Number(choice.Page)))).ToArray(),
            SelectionMode = ListViewSelectionMode.Single,
            IsItemClickEnabled = true,
            SelectedIndex = 0,
        };
        var cancel = new Button { Content = Word("cancel") };
        cancel.Click += (_, _) => Finish(null);
        answer.ItemClick += (_, args) =>
        {
            int index = answer.Items.IndexOf(args.ClickedItem);
            if (index >= 0)
                Finish(choices[index]);
        };
        answer.KeyDown += (_, args) =>
        {
            if (args.Key == VirtualKey.Enter && answer.SelectedIndex >= 0)
            {
                Finish(choices[answer.SelectedIndex]);
                args.Handled = true;
            }
        };
        SetPageField(message, () => Finish(null), answer, cancel);
        answer.Focus(FocusState.Programmatic);
        return result.Task;

        void Finish(WinPreviewPlace? choice)
        {
            ClearPageField();
            result.TrySetResult(choice);
        }
    }

    private Task<string?> AskPageField(string message, string action)
    {
        if (cancelPageField is not null || lifetime.IsCancellationRequested)
            return Task.FromResult<string?>(null);
        var result = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var field = new TextBox
        {
            PlaceholderText = Word("reader-printed-page"), MinWidth = 120, MaxLength = 128,
        };
        AutomationProperties.SetName(field, Word("reader-printed-page"));
        var submit = new Button { Content = action, IsEnabled = false };
        var cancel = new Button { Content = Word("cancel") };
        field.TextChanged += (_, _) => submit.IsEnabled = !string.IsNullOrWhiteSpace(field.Text);
        submit.Click += (_, _) => Finish(field.Text.Trim());
        cancel.Click += (_, _) => Finish(null);
        field.KeyDown += (_, args) =>
        {
            if (args.Key == VirtualKey.Enter && submit.IsEnabled)
            {
                Finish(field.Text.Trim());
                args.Handled = true;
            }
        };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated, Children = { field, submit, cancel } };
        SetPageField(message, () => Finish(null), row);
        field.Focus(FocusState.Programmatic);
        return result.Task;

        void Finish(string? value)
        {
            ClearPageField();
            result.TrySetResult(value);
        }
    }

    private void SetPageField(string message, Action cancel, params UIElement[] controls)
    {
        cancelPageField = cancel;
        PageField.Children.Clear();
        var question = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap };
        AutomationProperties.SetLiveSetting(question, AutomationLiveSetting.Polite);
        PageField.Children.Add(question);
        foreach (var control in controls)
            PageField.Children.Add(control);
        PageField.Visibility = Visibility.Visible;
        FrameworkElementAutomationPeer.CreatePeerForElement(question)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private void ClearPageField()
    {
        cancelPageField = null;
        if (lifetime.IsCancellationRequested)
            return;
        PageField.Visibility = Visibility.Collapsed;
        PageField.Children.Clear();
        Viewport.Focus(FocusState.Programmatic);
    }

    private async Task<ContentDialogResult> ShowDialog(ContentDialog dialog)
    {
        if (dialogOpen || lifetime.IsCancellationRequested)
            return ContentDialogResult.None;
        dialogOpen = true;
        dialog.XamlRoot = Layout.XamlRoot;
        try { return await dialog.ShowAsync(); }
        finally { dialogOpen = false; }
    }

    private WinPreviewPoint PointOnPaper(PointerRoutedEventArgs args, uint? onlyPage = null)
    {
        var where = args.GetCurrentPoint(Strip).Position;
        uint number = onlyPage ?? PageAt(where.Y);
        return new(number, (int)Math.Clamp((where.X - PageLeft(number)) / DipPerMillipoint, 0, PageWidth(number) / DipPerMillipoint),
            (int)Math.Clamp((where.Y - PageTop(number)) / DipPerMillipoint, 0, PageHeight(number) / DipPerMillipoint));
    }

    private int selectionTurn;
    private PreviewWireSelectionMode selectionMode;
    private (int Count, ulong At, Windows.Foundation.Point Where) press;

    /// <summary>One, two or three presses in the same place, by this computer's double-click speed.</summary>
    private int Presses(Microsoft.UI.Input.PointerPoint point)
    {
        var where = point.Position;
        ulong wait = new Windows.UI.ViewManagement.UISettings().DoubleClickTime * 1000UL;
        bool again = point.Timestamp - press.At <= wait
            && Math.Abs(where.X - press.Where.X) <= 4 && Math.Abs(where.Y - press.Where.Y) <= 4;
        press = (again ? press.Count % 3 + 1 : 1, point.Timestamp, where);
        return press.Count;
    }

    private DispatcherQueueTimer? dragScroll;
    private double dragY;

    private void SelectionStarted(object sender, PointerRoutedEventArgs args)
    {
        if (pageTops.Length < 3 || !args.GetCurrentPoint(Strip).Properties.IsLeftButtonPressed
            || args.Pointer.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse)
            return;
        selectionTurn++;
        selection = null;
        DrawMarks();
        int presses = Presses(args.GetCurrentPoint(Viewport));
        selectionMode = Held(VirtualKey.Menu) ? PreviewWireSelectionMode.Region
            : presses == 2 ? PreviewWireSelectionMode.Word
            : presses == 3 ? PreviewWireSelectionMode.Line : PreviewWireSelectionMode.Text;
        if (!Strip.CapturePointer(args.Pointer))
            return;
        selectionOrigin = PointOnPaper(args);
        dragY = args.GetCurrentPoint(Viewport).Position.Y;
        if (dragScroll is null)
        {
            dragScroll = DispatcherQueue.CreateTimer();
            dragScroll.Interval = TimeSpan.FromMilliseconds(45);
            dragScroll.Tick += (_, _) => ScrollSelection();
        }
        dragScroll.Start();
        args.Handled = true;
    }

    private void SelectionMoved(object sender, PointerRoutedEventArgs args)
    {
        if (selectionOrigin is not null)
            dragY = args.GetCurrentPoint(Viewport).Position.Y;
    }

    private void ScrollSelection()
    {
        if (selectionOrigin is null || navigating)
            return;
        const double edge = 24;
        double step = dragY < edge ? -edge : dragY > Viewport.ActualHeight - edge ? edge : 0;
        if (step == 0)
            return;
        double offset = Math.Clamp(Viewport.VerticalOffset + step, 0, Viewport.ScrollableHeight);
        if (Math.Abs(offset - Viewport.VerticalOffset) >= 1)
        {
            Viewport.ChangeView(null, offset, null, disableAnimation: true);
            return;
        }

    }

    private void CancelDrag()
    {
        selectionOrigin = null;
        dragScroll?.Stop();
    }

    private void SelectionCancelled(object sender, PointerRoutedEventArgs args) => CancelDrag();

    private async void SelectionFinished(object sender, PointerRoutedEventArgs args)
    {
        if (selectionOrigin is not { } from || document is not { } opened)
            return;
        CancelDrag();
        Strip.ReleasePointerCapture(args.Pointer);
        var to = PointOnPaper(args, selectionMode is PreviewWireSelectionMode.Region ? from.Page : null);
        int selectedTurn = selectionTurn;
        var mode = selectionMode;
        bool clicked = mode is PreviewWireSelectionMode.Word or PreviewWireSelectionMode.Line;
        args.Handled = true;
        try
        {
            selection = null;
            if (clicked || from.Page != to.Page || Math.Abs(from.X - to.X) + Math.Abs(from.Y - to.Y) >= 3000)
            {
                var selected = await engine.Select(opened.Doc, from, to, mode, lifetime.Token);
                if (selectedTurn != selectionTurn || lifetime.IsCancellationRequested)
                    return;
                selection = selected;
            }
            DrawMarks();
            _ = Remember();
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { ShowProblem(Word("requestFailed")); }
    }

    private PreviewWireSelectionPage[] savedMarks = [];

    private void DrawMarks()
    {
        foreach (var (number, view) in visiblePages)
            DrawPageMarks(number, view.Marks);
    }

    private void DrawPageMarks(uint number, Canvas surface)
    {
        surface.Children.Clear();
        var system = new Windows.UI.ViewManagement.UISettings();
        var ink = new SolidColorBrush(accessibility.HighContrast
            ? system.UIElementColor(Windows.UI.ViewManagement.UIElementType.Highlight)
            : system.GetColorValue(Windows.UI.ViewManagement.UIColorType.Accent));
        for (int index = 0; index < hits.Count; index++)
        {
            var hit = hits[index];
            if (hit.Place.Page != number)
                continue;
            foreach (var rect in hit.Rects)
                Draw(rect, index == matchIndex ? 0.48 : 0.22);
        }
        foreach (var mark in savedMarks.Where(mark => mark.Page == number))
            foreach (var rect in mark.Rects)
                Draw(PreviewEngine.Rect(rect), 0.24);
        if ((handoff ?? document?.Anchor)?.Hit is { } anchor && anchor.Place.Page == number)
            foreach (var rect in PreviewEngine.Hit(anchor).Rects)
                Draw(rect, 0.48);
        if (selection?.RectsByPage.FirstOrDefault(group => group.Page == number) is { } group)
            foreach (var rect in group.Rects)
                Draw(rect, accessibility.HighContrast ? 0.8 : 0.42);

        void Draw(WinPreviewRect rect, double opacity) => DrawMark(surface, rect, ink, opacity);
    }

    private static void DrawMark(Canvas surface, WinPreviewRect rect, Brush ink, double opacity)
    {
        if (rect.Right <= rect.Left || rect.Bottom <= rect.Top)
            return;
        var shape = new Rectangle
        {
            Width = (rect.Right - rect.Left) * DipPerMillipoint,
            Height = (rect.Bottom - rect.Top) * DipPerMillipoint, Fill = ink, Opacity = opacity,
        };
        Canvas.SetLeft(shape, rect.Left * DipPerMillipoint);
        Canvas.SetTop(shape, rect.Top * DipPerMillipoint);
        surface.Children.Add(shape);
    }

    internal static Viewbox PeekImage(ImageSource source, WinPreviewPage page, PreviewWireHit? hit)
    {
        var paper = new Grid
        {
            FlowDirection = FlowDirection.LeftToRight,
            Width = page.Width * DipPerMillipoint,
            Height = page.Height * DipPerMillipoint,
        };
        paper.Children.Add(new Image { Source = source, Stretch = Stretch.Fill });
        if (hit is not null && hit.Place.Page == page.Page)
        {
            var marks = new Canvas();
            var system = new Windows.UI.ViewManagement.UISettings();
            var ink = new SolidColorBrush(system.UIElementColor(Windows.UI.ViewManagement.UIElementType.Highlight));
            foreach (var rect in PreviewEngine.Hit(hit).Rects)
                DrawMark(marks, rect, ink, 0.48);
            paper.Children.Add(marks);
        }
        return new Viewbox { Child = paper, MaxHeight = 240, Stretch = Stretch.Uniform };
    }

    private void SelectionContext(object sender, ContextRequestedEventArgs args)
    {
        if (document is null || commands.Length == 0)
            return;
        var menu = new MenuFlyout();
        bool passage = false;
        foreach (var command in commands)
        {
            bool selects = command.Needs is PreviewWireCommandNeeds.Selection or PreviewWireCommandNeeds.Text;
            if (command.Needs is PreviewWireCommandNeeds.Zotero && document is not { Zotero: true })
                continue;
            if (passage && !selects)
                menu.Items.Add(new MenuFlyoutSeparator());
            passage = selects;
            var item = new MenuFlyoutItem
            {
                Text = command.Title,
                IsEnabled = (!command.Cites || CanCite) && (!selects || selection is not null)
                    && (command.Needs is not PreviewWireCommandNeeds.Text || selection is { Text.Length: > 0 }),
            };
            item.Click += (_, _) => _ = command.Action is PreviewWireAction.Print ? Print()
                : RunAction(PreviewWireActionConverter.Wire(command.Action));
            menu.Items.Add(item);
        }
        if (args.TryGetPosition(Strip, out var point))
            menu.ShowAt(Strip, point);
        else
            menu.ShowAt(Strip);
        args.Handled = true;
    }

    private Task Share() => RunAction("share");

    /// Shows the page numbers an answer changed, in the page, footer and sidebar.
    private void Relabel(PreviewWirePageReply[] pages)
    {
        var rows = SidebarMode.SelectedIndex == 1 ? SidebarItems.ItemsSource as PreviewNavigationRow[] : null;
        foreach (var refreshed in pages.Select(PreviewEngine.Page))
        {
            uint number = refreshed.Page;
            // A page only the sidebar has read is laid out once the document reaches it.
            if (pageInfo.ContainsKey(number))
                pageInfo[number] = refreshed;
            if (page?.Page == number)
            {
                page = refreshed;
                UpdateIndicator(refreshed.Indicator);
            }
            if (visiblePages.TryGetValue(number, out var displayed))
            {
                AutomationProperties.SetName(displayed.Paper, refreshed.Indicator);
                AutomationProperties.SetHelpText(displayed.Paper, refreshed.Description);
            }
            if (rows is not null && number <= rows.Length)
                rows[number - 1].Update(refreshed.Indicator, rows[number - 1].Thumbnail);
        }
    }

    private async Task RunAction(string action, uint? toPage = null, bool quiet = false)
    {
        if (document is not { Doc: > 0 } opened || cancelPageField is not null)
            return;
        try
        {
            if (action == "highlight" && selection is { } selected)
            {
                await ReviewPassage(opened, selected.Id, null);
                return;
            }
            int revision = openRequests.Revision;
            uint physical = toPage ?? place.Page;
            ulong? selectionId = action is "copy" or "copy-with-citation" or "cite-selection" or "share" ? selection?.Id : null;
            var reply = await engine.ActionReply(opened.Doc, action, physical, null, selectionId, lifetime.Token);
            if (lifetime.IsCancellationRequested || !opened.SameHandle(document))
                return;
            if (reply is PreviewWireReplyLinked linked && linked.Doc == opened.Doc)
            {
                ApplyLink(opened, linked);
                return;
            }
            if (reply is PreviewWireReplyLink proposal && proposal.Value.Doc == opened.Doc)
            {
                await LinkToReference(opened, proposal.Value);
                return;
            }
            if (reply is not PreviewWireReplyEffect { Value: { } answer } first)
                throw new IOException(Word("invalidFrame"));
            Relabel(first.Relabeled);
            while (answer is PreviewWireEffectAsk ask)
            {
                if (revision != openRequests.Revision)
                    return;
                uint unknown = checked((uint)ask.Page);
                // The number is read off that page, so it has to be in view.
                if (place.Page != unknown)
                    await Navigate(new(unknown), jump: true);
                if (revision != openRequests.Revision)
                    return;
                string question = ask.Problem is { } problem ? $"{problem}\n{ask.Question}" : ask.Question;
                if (await AskPageField(question, Word("preview-use-printed-page")) is not { } printed ||
                    revision != openRequests.Revision)
                    return;
                var next = await engine.ActionReply(opened.Doc, "answer-page", unknown, printed, null, lifetime.Token);
                if (lifetime.IsCancellationRequested || !opened.SameHandle(document))
                    return;
                if (next is not PreviewWireReplyEffect { Value: { } led } effect)
                    throw new IOException(Word("invalidFrame"));
                Relabel(effect.Relabeled);
                answer = led;
            }
            switch (answer)
            {
                case PreviewWireEffectCopy shared when action == "share":
                    await ShareText(shared.Text);
                    break;
                case PreviewWireEffectCopy { Text: { Length: > 0 } text } copy:
                    var data = new DataPackage();
                    data.SetText(text);
                    if (copy.Html is { } html)
                        data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
                    if (copy.Rtf is { } rtf)
                        data.SetRtf(rtf);
                    Clipboard.SetContent(data);
                    Clipboard.Flush();
                    SetNotice(Word("preview-copied"));
                    break;
                case PreviewWireEffectAdded:
                    refreshPicker?.Invoke();
                    break;
                case PreviewWireEffectUri link:
                    if (!await PickerWindow.LaunchAsync(link.Uri, action == "open" ? physical : null))
                        ShowProblem(Word("requestFailed"));
                    break;
                case PreviewWireEffectPrint print:
                    try { await PrintAsync(print.Path); }
                    catch (OperationCanceledException) { }
                    catch (Win32Exception error) when (error.NativeErrorCode == 1223) { }
                    catch (Exception error) when (error is ExternalException or System.Drawing.Printing.InvalidPrinterException
                        or IOException or InvalidOperationException or UnauthorizedAccessException or ArgumentException)
                    {
                        SetNotice(Word("preview-error-print"));
                    }
                    finally { await engine.Release(opened.Doc, print.Lease); }
                    break;
                case PreviewWireEffectReview review:
                    await ReviewPassage(opened, review.Id, review);
                    break;
                case PreviewWireEffectPassages passages:
                    savedMarks = passages.Pages;
                    DrawMarks();
                    if (!quiet)
                    {
                        var dialog = new ContentDialog
                        {
                            Title = Word("preview-passages"), CloseButtonText = Word("cancel"),
                            Content = new ScrollViewer { MaxHeight = 360, Content = new TextBlock {
                                Text = passages.Text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true } },
                        };
                        if (passages.Pages.Length > 0)
                            dialog.PrimaryButtonText = Word("preview-export-passages");
                        if (await ShowDialog(dialog) == ContentDialogResult.Primary && opened.SameHandle(document))
                            await RunAction("export-passages");
                    }
                    break;
                case PreviewWireEffectFile file:
                    await ShareFile(file.Path, file.Name);
                    break;
                case PreviewWireEffectNone when action == "zotero":
                    if (document is { } current)
                        document = current with { Zotero = false };
                    UpdateActions();
                    SetNotice(Word("preview-error-unavailable"));
                    break;
                case PreviewWireEffectNone or PreviewWireEffectAsk or PreviewWireEffectCopy:
                    break;
                default:
                    ShowProblem(Word("requestFailed"));
                    break;
            }
        }
        catch (OperationCanceledException) { }
        catch (PreviewFailure error) { ShowProblem(Word(error.Failure.Error), recovery: error.Failure.RecoveryUri); }
        catch (PickerRequestException error) { ShowProblem(error.Error.Text); }
        catch (Exception error) when (PickerWindow.IsEngineError(error) || error is COMException or UnauthorizedAccessException)
        {
            ShowProblem(Word("requestFailed"));
        }
    }

    private async Task ReviewPassage(WinPreviewDoc opened, ulong id, PreviewWireEffectReview? review)
    {
        var note = new TextBox { Header = Word("preview-note"), AcceptsReturn = true, MaxHeight = 100,
            TextWrapping = TextWrapping.Wrap };
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        var dialog = new ContentDialog { Title = Word("preview-highlight"), Content = body,
            PrimaryButtonText = Word("preview-highlight"), CloseButtonText = Word("cancel") };
        TextBox? field = null;
        if (review is not null)
        {
            dialog.Title = Word(review.Scanned ? "preview-review-scan" : "preview-page-text");
            field = new TextBox { Text = review.Text, IsReadOnly = !review.Scanned, AcceptsReturn = true,
                TextWrapping = TextWrapping.Wrap, MaxHeight = 320, MinWidth = 320 };
            AutomationProperties.SetName(field, (string)dialog.Title);
            dialog.IsPrimaryButtonEnabled = false;
            field.SelectionChanged += (_, _) => dialog.IsPrimaryButtonEnabled = field.SelectionLength > 0;
            body.Children.Add(field);
        }
        body.Children.Add(note);
        if (await ShowDialog(dialog) != ContentDialogResult.Primary || !opened.SameHandle(document))
            return;
        PreviewWireReview? range = field is null ? null : new(Start: (ulong)field.SelectionStart,
            End: (ulong)(field.SelectionStart + field.SelectionLength), Correction: review!.Scanned ? field.Text : null);
        if (await engine.ActionReply(opened.Doc, "highlight", null, null, id, lifetime.Token, note.Text, range)
            is PreviewWireReplyEffect result && opened.SameHandle(document))
        {
            Relabel(result.Relabeled);
            if (result.Value is PreviewWireEffectPassages passages)
            {
                savedMarks = passages.Pages;
                DrawMarks();
            }
        }
    }

    private async Task ShareText(string text)
    {
        var dialog = new ContentDialog
        {
            Title = Word("preview-share"), Content = new ScrollViewer { MaxHeight = 300, Content = new TextBlock {
                Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true } },
            PrimaryButtonText = Word("preview-share"), SecondaryButtonText = Word("preview-copy"),
            CloseButtonText = Word("cancel"),
        };
        if (await ReviewShare(dialog, ReferenceTitle.Text, data => data.SetText(text)) == ContentDialogResult.Secondary)
            AboutDialog.CopyText(text);
    }

    private async Task ShareFile(string path, string? suggestedName)
    {
        var file = await StorageFile.GetFileFromPathAsync(path);
        string name = string.IsNullOrWhiteSpace(suggestedName) ? file.Name : suggestedName;
        var label = new TextBlock { Text = name, TextWrapping = TextWrapping.Wrap, CanDrag = true };
        label.DragStarting += (_, args) => args.Data.SetStorageItems([file]);
        var copy = new Button { Content = Word("preview-copy"), HorizontalAlignment = HorizontalAlignment.Left };
        var body = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { label } };
        Action<DataPackage> populate = package => package.SetStorageItems([file]);
        if (file.ContentType.StartsWith("image/", StringComparison.Ordinal))
        {
            using var input = await file.OpenReadAsync();
            var memory = new InMemoryRandomAccessStream();
            await RandomAccessStream.CopyAsync(input, memory);
            memory.Seek(0);
            var bitmap = new BitmapImage();
            await bitmap.SetSourceAsync(memory);
            memory.Seek(0);
            var transferable = RandomAccessStreamReference.CreateFromStream(memory);
            populate = package => package.SetBitmap(transferable);
            body.Children.Add(new Image { Source = bitmap, MaxHeight = 300, MaxWidth = 440, Stretch = Stretch.Uniform });
        }
        else if (file.FileType.Equals(".txt", StringComparison.OrdinalIgnoreCase) && new FileInfo(path).Length <= 256 * 1024)
        {
            string text = await File.ReadAllTextAsync(path, lifetime.Token);
            populate = package => package.SetText(text);
            body.Children.Add(new ScrollViewer { MaxHeight = 230, Content = new TextBlock
            {
                Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true,
            } });
        }
        body.Children.Add(copy);
        var dialog = new ContentDialog
        {
            Title = Word("preview-share"), Content = body, PrimaryButtonText = Word("preview-share"),
            SecondaryButtonText = Word("preview-save-as"), CloseButtonText = Word("cancel"),
        };
        copy.Click += (_, _) =>
        {
            try { CopyExport(populate); dialog.Hide(); }
            catch (Exception error) when (error is COMException or UnauthorizedAccessException)
            {
                label.Text = Word("requestFailed");
            }
        };
        if (await ReviewShare(dialog, name, populate) == ContentDialogResult.Secondary &&
            LibraryFilePicker.SaveCopy(this, name) is { } destination)
            File.Copy(path, destination, overwrite: true);
    }

    private async Task<ContentDialogResult> ReviewShare(ContentDialog dialog, string title, Action<DataPackage> populate)
    {
        var choice = ContentDialogResult.None;
        await ReaderShare.Review(async failed =>
        {
            if (failed)
                dialog.Title = Word("requestFailed");
            choice = await ShowDialog(dialog);
            return choice == ContentDialogResult.Primary;
        }, () => sharePresenter.Show(this, title, populate));
        return choice;
    }

    private static void CopyExport(Action<DataPackage> populate)
    {
        var data = new DataPackage();
        populate(data);
        Clipboard.SetContent(data);
        Clipboard.Flush();
    }

    private readonly SharePresenter sharePresenter = new();
}

public sealed class PreviewNavigationRow : INotifyPropertyChanged
{
    internal PreviewNavigationRow(string title, WinPreviewPlace place, bool drawsThumbnail = false, int? match = null)
    {
        Title = title;
        Place = place;
        DrawsThumbnail = drawsThumbnail;
        Match = match;
    }

    public string Title { get; private set; }
    public ImageSource? Thumbnail { get; private set; }
    public Visibility ThumbnailVisibility => Thumbnail is null ? Visibility.Collapsed : Visibility.Visible;
    internal WinPreviewPlace Place { get; }
    internal bool DrawsThumbnail { get; }
    internal int? Match { get; }
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void Update(string title, ImageSource? image)
    {
        Title = title;
        Thumbnail = image;
        PropertyChanged?.Invoke(this, new(nameof(Title)));
        PropertyChanged?.Invoke(this, new(nameof(Thumbnail)));
        PropertyChanged?.Invoke(this, new(nameof(ThumbnailVisibility)));
    }
}
