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

    /// The lists the sidebar can show, in their order.
    private enum Section { Contents, Pages, Highlights, Matches }

    private Section? Shown => (SidebarMode.SelectedItem as ComboBoxItem)?.Tag as Section?;

    private void ShowSection(Section section) => SidebarMode.SelectedItem = SidebarMode.Items
        .OfType<ComboBoxItem>().FirstOrDefault(item => item.Tag is Section tag && tag == section);

    /// Names a list only while it holds something.
    private void OfferSection(Section section, string word, bool offered)
    {
        var items = SidebarMode.Items.OfType<ComboBoxItem>().ToList();
        int at = items.FindIndex(item => item.Tag is Section tag && tag == section);
        if (offered == at >= 0)
            return;
        if (offered)
        {
            SidebarMode.Items.Insert(items.Count(item => item.Tag is Section tag && tag < section),
                new ComboBoxItem { Content = Word(word), Tag = section });
            return;
        }
        if (Shown == section)
            ShowSection(outline?.Entries.Length > 0 ? Section.Contents : Section.Pages);
        SidebarMode.Items.RemoveAt(at);
    }

    private void UpdateSidebar()
    {
        if (document is not { } opened)
            return;
        ClearSidebarImages();
        Inferred.Visibility = Shown == Section.Contents && outline is { Inferred: true, Entries.Length: > 0 }
            ? Visibility.Visible : Visibility.Collapsed;
        // Only the pages have one that is current. The other lists are just pressed.
        SidebarItems.SelectionMode = Shown == Section.Pages ? ListViewSelectionMode.Single : ListViewSelectionMode.None;
        SidebarItems.ItemsSource = Shown switch
        {
            Section.Contents => outline?.Entries.Select(entry => new PreviewNavigationRow(
                $"{new string(' ', (int)Math.Min(entry.Level, 12) * 2)}{entry.Title}", entry.Place)).ToArray(),
            Section.Pages => Enumerable.Range(1, checked((int)opened.Pages))
                .Select(number => new PreviewNavigationRow(Phrase("preview-pdf-page", ("page", Number(number))),
                    new((uint)number), drawsThumbnail: true)).ToArray(),
            Section.Highlights => savedMarks.Select(mark => new PreviewNavigationRow(
                mark.Detail is null ? mark.Title : $"{mark.Title}\n{mark.Detail}", mark.Place is null ? null : PreviewEngine.Place(mark.Place))).ToArray(),
            Section.Matches => hits.Select((hit, index) => new PreviewNavigationRow(hit.Snippet, hit.Place, match: index)).ToArray(),
            _ => null,
        };
        ShowPageInSidebar();
    }

    private void ShowPageInSidebar()
    {
        if (Shown != Section.Pages || SidebarItems.ItemsSource is not PreviewNavigationRow[] rows ||
            place.Page < 1 || place.Page > rows.Length)
            return;
        SidebarItems.SelectedIndex = (int)place.Page - 1;
        SidebarItems.ScrollIntoView(SidebarItems.SelectedItem);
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
                uint number = row.Place!.Page;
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
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            if (!token.IsCancellationRequested)
                SetNotice(Word("requestFailed"));
        }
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
        else if (row.Place is { } place)
            NavigateTo(place);
        else
            return;
        Viewport.Focus(FocusState.Programmatic);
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
                cancelPageField();
                args.Handled = true;
            }
            return;
        }
        if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is { } pressed &&
            shortcuts.FirstOrDefault(key => PickerKeys.Has([key.Key], pressed)) is { } shortcut &&
            RunShortcut(shortcut.Id, args.KeyStatus.WasKeyDown))
        {
            args.Handled = true;
            return;
        }
        bool typing = pages.FocusState != FocusState.Unfocused;
        if (args.Key == VirtualKey.Escape)
        {
            if (typing)
                Viewport.Focus(FocusState.Programmatic);
            else if (FindBar.Visibility == Visibility.Visible)
                HideFind();
        }
        else if (typing && args.Key == VirtualKey.Enter && !control && !alt && CanCite)
            SubmitPages(args.KeyStatus.WasKeyDown);
        else if (typing)
            return;
        else if (args.Key == VirtualKey.Enter && FindField.FocusState != FocusState.Unfocused)
            MoveMatch(Held(VirtualKey.Shift) ? -1 : 1);
        else if (FindField.FocusState != FocusState.Unfocused || document is not { } opened)
            return;
        else if (control && args.Key == VirtualKey.C && passage.Allows(text: true))
            _ = RunAction("copy");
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

    private void SubmitPages(bool repeated)
    {
        if (repeated || pageSubmission is { IsCompleted: false }) return;
        if (pagePrompt is { } prompt && (prompt.Navigation != navigationTurn || prompt.Selection != passage.Turn))
            DismissPages();
        else
            pageSubmission = RunAction(pagePrompt is null ? "cite" : "resume");
    }

    private bool RunShortcut(string id, bool repeated)
    {
        switch (id)
        {
            case "open-preview": break; // The key that opened this window does nothing in it.
            case "find": ShowFind(); break;
            case "next-match": MoveMatch(1); break;
            case "previous-match": MoveMatch(-1); break;
            case "go-to-page": _ = GoToPage(); break;
            case "zoom-in": ZoomTo(Viewport.ZoomFactor * 1.25); break;
            case "zoom-out": ZoomTo(Viewport.ZoomFactor * 0.8); break;
            case "zoom-reset": FitWidth(); break;
            // A field, button or list with the keyboard keeps its own Enter, and one held press cites once.
            case "cite-page" when CanCite && Viewport.FocusState != FocusState.Unfocused:
                if (!repeated)
                    _ = RunAction("cite");
                break;
            case "cite-through-page" when CanCite:
                if (!repeated)
                    _ = RunAction("cite-through");
                break;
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
        if (page is null || document is null || Viewport.ViewportWidth <= 2 * LayoutTokens.ReaderPageMargin)
            return;
        var factor = zoom.FitWidth(Viewport.ViewportWidth, PageWidth(place.Page));
        ShowPlace((Strip.Width * factor - Viewport.ViewportWidth) / 2, factor);
        zoom.ObserveZoom(Viewport.ZoomFactor, settled: false);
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
            Title = Word("preview-shortcuts"), CloseButtonText = Word("onboarding-card-close"),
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

    private string? findNotice;

    private async void FindChanged(object sender, TextChangedEventArgs args)
    {
        search?.Cancel();
        hits.Clear();
        findNotice = null;
        matchIndex = -1;
        MatchCount.Text = "";
        DrawMarks();
        UpdateActions();
        if (Shown == Section.Matches)
            UpdateSidebar();
        moveToFirstMatch = FindField.Text != anchoredFind;
        anchoredFind = null;
        string query = FindField.Text.Trim();
        OfferSection(Section.Matches, "preview-matches", query.Length > 0);
        if (query.Length == 0 || document is not { } opened)
            return;
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        search = operation;
        FindProgress.IsActive = true;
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
                findNotice = batch.Notice ?? findNotice;
                int previousCount = hits.Count;
                hits.AddRange(batch.Hits);
                if (batch.Review && previousCount == 0 && hits.Count > 0)
                {
                    ShowSection(Section.Matches);
                    Sidebar.Visibility = Visibility.Visible;
                }
                else if (!batch.Review && previousCount < 2 && hits.Count > 1)
                    ShowSection(Section.Matches);
                bool done = batch.Done || batch.SearchedPages <= from;
                if (!batch.Review && moveToFirstMatch && matchIndex < 0 && hits.Count > 0)
                    ChooseMatch(0, done);
                else
                    UpdateMatchCount(done);
                if (Shown == Section.Matches)
                    UpdateSidebar();
                DrawMarks();
                if (done)
                    break;
                from = batch.SearchedPages;
            } while (!token.IsCancellationRequested);
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (!token.IsCancellationRequested)
            {
                findNotice = Word(hits.Count == 0 ? "requestFailed" : "preview-find-incomplete");
                UpdateMatchCount(true);
            }
        }
        finally
        {
            if (ReferenceEquals(search, operation))
            {
                FindProgress.IsActive = false;
                search = null;
            }
        }
    }

    private void MoveMatch(int step)
    {
        if (hits.Count == 0)
            return;
        int current = matchIndex < 0 && step < 0 ? 0 : matchIndex;
        ChooseMatch((current + hits.Count + step) % hits.Count);
    }

    private void ChooseMatch(int index, bool done = true)
    {
        if (index < 0 || index >= hits.Count)
            return;
        matchIndex = index;
        NavigateTo(hits[matchIndex].Place);
        UpdateMatchCount(done);
    }

    private void UpdateMatchCount(bool done)
    {
        MatchCount.Text = hits.Count == 0
            ? (done ? findNotice ?? Word("reader-no-matches") : "")
            : Phrase("preview-match-count", ("index", Number(matchIndex + 1)), ("count", Number(hits.Count)));
        if (hits.Count > 0 && findNotice is not null)
            MatchCount.Text += " · " + findNotice;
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
            await AskPageField(page is null ? Word("preview-go-to-page") : $"{page.Indicator} {page.Description}", Word("preview-go-to-page")) is { } printed &&
            await ResolvePrintedPage(opened, printed) is { } destination)
            NavigateTo(destination);
    }

    private async Task<WinPreviewPlace?> ResolvePrintedPage(WinPreviewDoc opened, string printed)
    {
        using var lookup = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        var cancel = new Button { Content = Word("cancel") };
        Action cancelLookup = () =>
        {
            ClearPageField();
            lookup.Cancel();
        };
        cancel.Click += (_, _) => cancelLookup();
        SetPageField(Word("preview-go-to-page"), cancelLookup, new ProgressRing { IsActive = true, Width = 20, Height = 20 }, cancel);
        cancel.Focus(FocusState.Programmatic);
        PreviewWireGoTo found;
        try
        {
            found = await engine.GoTo(opened.Doc, printed, lookup.Token);
        }
        catch (OperationCanceledException) { return null; }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (!lifetime.IsCancellationRequested)
                ShowProblem(Word("requestFailed"));
            return null;
        }
        finally
        {
            if (ReferenceEquals(cancelPageField, cancelLookup))
                ClearPageField();
        }

        if (lifetime.IsCancellationRequested || lookup.IsCancellationRequested)
            return null;
        return found switch
        {
            PreviewWireGoToPage { Page: var page } => new(checked((uint)page)),
            PreviewWireGoToChoose { Value: { } choose } => await OfferPages(choose),
            _ => null,
        };
    }

    private async Task GoToChoice(PreviewWirePageChoices found)
    {
        if (await OfferPages(found) is { } destination)
            NavigateTo(destination);
    }

    private Task<WinPreviewPlace?> OfferPages(PreviewWirePageChoices found)
    {
        if (found.Choices.Length == 0)
        {
            SetNotice(found.Message);
            return Task.FromResult<WinPreviewPlace?>(null);
        }
        var result = new TaskCompletionSource<WinPreviewPlace?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var answer = new ListView
        {
            MaxHeight = 230,
            ItemsSource = found.Choices.Select(choice => choice.Label).ToArray(),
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
                Finish(new(checked((uint)found.Choices[index].Page)));
        };
        answer.KeyDown += (_, args) =>
        {
            if (args.Key == VirtualKey.Enter && answer.SelectedIndex >= 0)
            {
                Finish(new(checked((uint)found.Choices[answer.SelectedIndex].Page)));
                args.Handled = true;
            }
        };
        SetPageField(found.Message, () => Finish(null), answer, cancel);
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
        dialog.RequestedTheme = Layout.ActualTheme;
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

    private readonly ReaderSelection passage = new();
    /// The passage is still being read, or was refused.
    private bool selectionBlocked;
    private bool selectionRefused;
    private string? selectionNotice;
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
        Viewport.Focus(FocusState.Pointer);
        ForgetSelection();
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

    private void ForgetSelection()
    {
        if (originalPassage is { } pin && pin.Window.TryGetTarget(out var reader) && ReferenceEquals(reader, this))
        {
            originalPassage = null;
            if (Notice.Message == Word("preview-original-ready")) Notice.IsOpen = false;
        }
        passage.Clear();
        sharePresenter.Dispose();
        selection = null;
    }

    private async void SelectionFinished(object sender, PointerRoutedEventArgs args)
    {
        if (selectionOrigin is not { } from || document is not { } opened)
            return;
        CancelDrag();
        Strip.ReleasePointerCapture(args.Pointer);
        var to = PointOnPaper(args, selectionMode is PreviewWireSelectionMode.Region ? from.Page : null);
        var mode = selectionMode;
        args.Handled = true;
        string? reason = null;
        selection = null;
        passage.Start(from, to, mode, ReadSelection);
        if (passage.Reading is { } reading)
        {
            int turn = passage.Turn;
            selectionBlocked = true;
            FillPages(true);
            var selected = await reading;
            if (turn != passage.Turn || lifetime.IsCancellationRequested || !opened.SameHandle(document))
                return;
            if (selected is null)
            {
                selectionRefused = true;
                selectionNotice = reason ?? Word("preview-error-scan");
                SetNotice(selectionNotice);
                UpdateActions();
                return;
            }
            selection = selected;
            if (selected.Text.Length > 0)
                FrameworkElementAutomationPeer.CreatePeerForElement(Viewport)?.RaiseNotificationEvent(
                    AutomationNotificationKind.Other, AutomationNotificationProcessing.MostRecent,
                    Word("reader-selection"), "PreviewSelection");
        }
        else
        {
            // A click without a drag clears the engine's passage too.
            int turn = passage.Turn;
            try { await engine.ActionReply(opened.Doc, "clear-selection", null, null, null, lifetime.Token); }
            catch (OperationCanceledException) { return; }
            catch (Exception error) when (error is PreviewFailure || PickerWindow.IsEngineError(error))
            {
                if (turn == passage.Turn && opened.SameHandle(document)) ShowProblem(Word("requestFailed"));
                return;
            }
            if (turn != passage.Turn || !opened.SameHandle(document)) return;
            // The page can be proposed again once the engine has cleared the old passage.
            RefreshCitation();
        }
        DrawMarks();
        _ = Remember();

        async Task<WinPreviewSelection?> ReadSelection()
        {
            try { return await engine.Select(opened.Doc, from, to, mode, lifetime.Token); }
            catch (OperationCanceledException) { return null; }
            catch (Exception error) when (error is PreviewFailure || PickerWindow.IsEngineError(error))
            {
                reason = error is PreviewFailure failure ? failure.Message : Word("requestFailed");
                return null;
            }
        }
    }

    private PreviewWireHighlight[] savedMarks = [];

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
        foreach (var mark in savedMarks)
        {
            var color = accessibility.HighContrast || mark.Color is null ? ink : new SolidColorBrush(Rgb(mark.Color));
            foreach (var place in mark.Places.Where(place => place.Page == number))
                foreach (var rect in place.Rects)
                    DrawMark(surface, PreviewEngine.Rect(rect), color, 0.4);
        }
        if ((handoff ?? document?.Anchor)?.Hit is { } anchor && anchor.Place.Page == number)
            foreach (var rect in PreviewEngine.Hit(anchor).Rects)
                Draw(rect, 0.48);
        if (selection?.RectsByPage.FirstOrDefault(group => group.Page == number) is { } group)
            foreach (var rect in group.Rects)
                Draw(rect, accessibility.HighContrast ? 0.8 : 0.42);

        void Draw(WinPreviewRect rect, double opacity) => DrawMark(surface, rect, ink, opacity);
    }

    /// <summary>The engine writes a color as #rrggbb.</summary>
    private static Windows.UI.Color Rgb(string color)
    {
        uint value = Convert.ToUInt32(color[1..], 16);
        return Windows.UI.Color.FromArgb(0xFF, (byte)(value >> 16), (byte)(value >> 8), (byte)value);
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
        bool previousSelects = false;
        foreach (var command in commands)
        {
            bool selects = command.Needs is PreviewWireCommandNeeds.Selection or PreviewWireCommandNeeds.Text;
            if (command.Needs is PreviewWireCommandNeeds.Zotero && document is not { Zotero: true }
                || command.Needs is PreviewWireCommandNeeds.Picker && page is not { Adds: true })
                continue;
            if (previousSelects && !selects)
                menu.Items.Add(new MenuFlyoutSeparator());
            previousSelects = selects;
            var item = new MenuFlyoutItem
            {
                Text = command.Title,
                IsEnabled = (!command.Cites || CanCite)
                    && (command.Action != PreviewWireAction.Share || !selectionRefused)
                    && (!selects || passage.Allows(command.Needs is PreviewWireCommandNeeds.Text)),
            };
            item.Click += (_, _) => _ = command.Action is PreviewWireAction.Print ? Print()
                : RunAction(PreviewWireActionConverter.Wire(command.Action), requiresSelection: selects);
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
    private void Relabel(PreviewWirePageReply[] pages, string? selected)
    {
        if (selected is not null && selection is { } current)
            selection = current with { Pages = selected };
        var rows = Shown == Section.Pages ? SidebarItems.ItemsSource as PreviewNavigationRow[] : null;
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

    private CancellationTokenSource? reading;
    private Func<string, string?, string?, bool> writeCopy = Copying.Put;

    private void StopReading()
    {
        reading?.Cancel();
        reading = null;
        if (Notice.Message == Word("preview-reading")) Notice.IsOpen = false;
    }

    /// `asShown` cites the pages on a button, whatever the field says.
    private async Task RunAction(string action, bool asShown = false, bool requiresSelection = false)
    {
        if (document is not { Doc: > 0 } opened || cancelPageField is not null)
            return;
        // Pressed while the passage is read, an action on it waits below.
        if (selectionRefused && action is ("copy" or "copy-with-citation" or "start-comparison" or "add-to-comparison" or "cite" or "add" or "cite-selection" or "share")
            || (selectionBlocked || selectionOrigin is not null) && action is "cite-through")
            return;
        int attempt = ++actionTurn;
        var answerField = action == "resume" && pagePrompt is not null ? PageInput : null;
        DismissPages();
        int navigation = navigationTurn;
        using var read = action == "read-page" ? CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token) : null;
        if (read is not null)
        {
            StopReading();
            reading = read;
            SetNotice(Word("preview-reading"));
        }
        var token = action == "share" ? passage.ReviewToken : read?.Token ?? lifetime.Token;
        try
        {
            bool ofSelection = requiresSelection || action is "copy" or "copy-with-citation" or "start-comparison" or "add-to-comparison" or "cite" or "add" or "cite-selection" or "share";
            int turn = passage.Turn;
            uint physical = place.Page;
            bool onPassage = passage.OnPage(physical);
            bool primary = action == "cite" && opened.Reference is not null;
            string? reviewed = citationRevision;
            var field = action == "resume" ? answerField : asShown ? null : PageInput;
            ulong? selectionId = action == "resume" ? selection?.Id : null;
            // Without the passage these mean the page or the whole PDF, which is not what was asked.
            if (ofSelection)
            {
                if (selectionOrigin is not null) return;
                var result = await passage.ForAction();
                // A refused passage says why where it was read.
                if (turn != passage.Turn || !result.Ready || !opened.SameHandle(document) || token.IsCancellationRequested)
                    return;
                selectionId = result.Id;
                if ((requiresSelection || action is "copy" or "copy-with-citation" or "start-comparison" or "add-to-comparison") && selectionId is null) return;
                // The field now shows this page. Cite Selection and quotations still belong to the passage.
                if (selectionId is not null && !onPassage && action is not ("cite" or "add"))
                    field = null;
            }
            if (primary)
            {
                int proposalTurn = citationTurn;
                if (citationRevision is null) await formatting;
                if (proposalTurn != citationTurn || citationRevision is null || !opened.SameHandle(document)
                    || physical != place.Page || turn != passage.Turn || selectionBlocked || selectionOrigin is not null
                    || reviewed is not null && reviewed != citationRevision
                    || token.IsCancellationRequested) return;
                field = PageInput;
            }
            if (attempt != actionTurn || navigation != navigationTurn) return;
            if (action is "use-original" or "compare-translation")
            {
                await TwoLanguages(action, turn);
                return;
            }
            var originatingPicker = refreshPicker;
            var reply = await engine.ActionReply(opened.Doc, action, physical, field, selectionId, token,
                revision: primary ? citationRevision : null);
            // The engine has already staged this citation. Refresh the picker
            // it belongs to even if the reader has moved on since the request.
            if (reply is PreviewWireReplyEffect { Value: PreviewWireEffectAdded })
            {
                originatingPicker?.Invoke();
                if (attempt != actionTurn || navigation != navigationTurn || turn != passage.Turn) return;
            }
            if (token.IsCancellationRequested || !opened.SameHandle(document) || (ofSelection && turn != passage.Turn))
                return;
            if (reply is PreviewWireReplyCitation)
            {
                RefreshCitation();
                return;
            }
            if (action is ("resume" or "copy-with-citation" or "start-comparison" or "add-to-comparison")
                && (attempt != actionTurn || navigation != navigationTurn || turn != passage.Turn))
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
            Relabel(first.Relabeled, first.Selected);
            switch (answer)
            {
                case PreviewWireEffectCopy shared when action == "share":
                    await ShareText(shared.Text, token);
                    break;
                case PreviewWireEffectCopy { Text: { Length: > 0 } text } copy:
                    if (!writeCopy(text, copy.Html, copy.Rtf)) ShowProblem(Word("requestFailed"));
                    else if (copy.Notice is { } message) SetNotice(message);
                    else _ = ConfirmCopy();
                    break;
                case PreviewWireEffectPage { Problem: var wanted }:
                    if (attempt == actionTurn && navigation == navigationTurn && turn == passage.Turn)
                        AskPages(wanted, failed: true, forSelection: first.Selected is not null);
                    break;
                case PreviewWireEffectAdded added:
                    RefreshCitation();
                    if (added.Notice is { } notice) SetNotice(notice);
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
                        ShowProblem(Word("preview-error-print"));
                    }
                    finally { await engine.Release(opened.Doc, print.Lease); }
                    break;
                case PreviewWireEffectPageText words:
                    StopReading();
                    await ShowPageText(words);
                    break;
                case PreviewWireEffectFile file:
                    await ShareFile(file.Path, file.Name, token);
                    break;
                case PreviewWireEffectNone when action == "zotero":
                    if (document is { } current)
                        document = current with { Zotero = false };
                    UpdateActions();
                    ShowProblem(Word("preview-error-unavailable"));
                    break;
                case PreviewWireEffectNone or PreviewWireEffectCopy:
                    break;
                default:
                    ShowProblem(Word("requestFailed"));
                    break;
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception) when (token.IsCancellationRequested) { }
        catch (PreviewFailure error)
        {
            if (opened.SameHandle(document))
                ShowProblem(error.Failure.Message, error.Failure.Retry, error.Failure.Recovery,
                    () => RunAction(action, asShown, requiresSelection));
        }
        catch (PickerRequestException error) { ShowProblem(error.Error.Text); }
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            ShowProblem(Word("requestFailed"));
        }
        finally
        {
            if (read is not null && ReferenceEquals(reading, read)) StopReading();
        }
    }

    // The original is a live selection in its own window, possibly on a different connection.
    private static (WeakReference<PreviewWindow> Window, int Turn)? originalPassage;

    internal void RestoreIfMinimized()
    {
        if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter
            { State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized } presenter)
            presenter.Restore();
    }

    private bool HasPassage(int turn) => !lifetime.IsCancellationRequested && turn == passage.Turn
        && selectionOrigin is null && selection is not null;

    private async Task<PreviewWireParallelPassage?> CheckedPassage(int turn, string? originalRevision = null)
    {
        if (!HasPassage(turn) || document is not { } opened || selection is not { } chosen) return null;
        try
        {
            var reply = await engine.ActionReply(opened.Doc, originalRevision is null ? "use-original" : "compare-translation",
                null, null, chosen.Id, lifetime.Token, original: originalRevision);
            return HasPassage(turn) && opened.SameHandle(document) && reply is PreviewWireReplyParallel result
                ? result.Value : null;
        }
        catch (OperationCanceledException) when (!lifetime.IsCancellationRequested)
        {
            // The picker can replace its connection while the Reader stays open.
            return null;
        }
    }

    private async Task TwoLanguages(string action, int turn)
    {
        if (action == "use-original")
        {
            if (await CheckedPassage(turn) is null)
            {
                if (HasPassage(turn)) SetNotice(Word("requestFailed"));
                return;
            }
            originalPassage = (new(this), turn);
            SetNotice(Word("preview-original-ready"));
            return;
        }
        if (originalPassage is not { } pin || !pin.Window.TryGetTarget(out var reader)
            || await reader.CheckedPassage(pin.Turn) is not { } first)
        {
            SetNotice(Word("preview-original-needed"));
            return;
        }
        if (await CheckedPassage(turn, first.Revision) is not { } second)
        {
            if (HasPassage(turn)) SetNotice(Word("requestFailed"));
            return;
        }
        if (!reader.HasPassage(pin.Turn)) { SetNotice(Word("preview-original-needed")); return; }
        var parts = new StackPanel { Spacing = DesignTokens.GapGroup };
        foreach (var part in new[] { first, second })
        {
            parts.Children.Add(new TextBlock { Text = part.Source, TextWrapping = TextWrapping.Wrap });
            var text = new TextBox { AcceptsReturn = true, IsReadOnly = true, Text = part.Text,
                TextWrapping = TextWrapping.Wrap, MaxHeight = 150, MinWidth = 280 };
            AutomationProperties.SetName(text, part.Source);
            parts.Children.Add(text);
        }
        var choice = await ShowDialog(new ContentDialog
        {
            Title = Word("preview-two-languages"), Content = parts,
            PrimaryButtonText = Word("preview-show-original"),
            SecondaryButtonText = Word("preview-show-translation"),
            CloseButtonText = Word("onboarding-card-close"),
        });
        if (choice == ContentDialogResult.None || lifetime.IsCancellationRequested) return;
        var (target, selected) = choice == ContentDialogResult.Primary ? (reader, pin.Turn) : (this, turn);
        if (await target.CheckedPassage(selected) is not { } confirmed)
        {
            SetNotice(Word("preview-original-needed"));
            return;
        }
        target.RestoreIfMinimized();
        target.NavigateTo(PreviewEngine.Place(confirmed.Place));
        target.Activate();
    }

    /// The page's words, to read and copy.
    private async Task ShowPageText(PreviewWireEffectPageText words)
    {
        // Many lines first: a one-line field keeps only the first line of a text.
        var field = new TextBox { AcceptsReturn = true, Text = words.Text, IsReadOnly = true,
            TextWrapping = TextWrapping.Wrap, MaxHeight = 320, MinWidth = 320 };
        var dialog = new ContentDialog { Title = Word(words.Scanned ? "preview-review-scan" : "preview-page-text"),
            Content = field, CloseButtonText = Word("onboarding-card-close") };
        AutomationProperties.SetName(field, (string)dialog.Title);
        await ShowDialog(dialog);
    }

    /// What was marked where the reference is kept. Zotero can be slow or closed, and the PDF reads the same without it.
    private async Task ShowHighlights(WinPreviewDoc opened)
    {
        try
        {
            var marks = await engine.Highlights(opened.Doc, lifetime.Token);
            if (!opened.SameHandle(document))
                return;
            savedMarks = marks;
            DrawMarks();
            OfferSection(Section.Highlights, "preview-highlights", marks.Length > 0);
            if (Shown == Section.Highlights)
                UpdateSidebar();
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (error is PreviewFailure || PickerWindow.IsEngineError(error)) { }
    }

    private async Task ShareText(string text, CancellationToken review)
    {
        var dialog = new ContentDialog
        {
            Title = Word("preview-share"), Content = new ScrollViewer { MaxHeight = 300, Content = new TextBlock {
                Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true } },
            PrimaryButtonText = Word("preview-share"), SecondaryButtonText = Word("preview-copy"),
            CloseButtonText = Word("cancel"),
        };
        if (await ReviewShare(dialog, ReferenceTitle.Text, data => data.SetText(text), review) == ContentDialogResult.Secondary)
            if (!Copying.Put(text)) ShowProblem(Word("requestFailed"));
    }

    private async Task ShareFile(string path, string? suggestedName, CancellationToken review)
    {
        var file = await StorageFile.GetFileFromPathAsync(path);
        review.ThrowIfCancellationRequested();
        string name = string.IsNullOrWhiteSpace(suggestedName) ? file.Name : suggestedName;
        var label = new TextBlock { Text = name, TextWrapping = TextWrapping.Wrap, CanDrag = true };
        label.DragStarting += (_, args) =>
        {
            if (review.IsCancellationRequested) args.Cancel = true;
            else args.Data.SetStorageItems([file]);
        };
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
            string text = await File.ReadAllTextAsync(path, review);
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
            if (review.IsCancellationRequested) return;
            if (Copying.Put(populate)) dialog.Hide();
            else label.Text = Word("requestFailed");
        };
        if (await ReviewShare(dialog, name, populate, review) != ContentDialogResult.Secondary)
            return;
        try
        {
            if (LibraryFilePicker.SaveCopy(this, name) is { } destination)
                await ReaderShare.SaveCopy(path, destination.Path, () => destination.Confirm(review), review);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or Win32Exception)
        {
            // Use the system's explanation without the random staging filename.
            string message = (uint)error.HResult >> 16 == 0x8007
                ? new Win32Exception(error.HResult & 0xffff).Message : error.Message;
            ShowProblem($"{Word("preview-save-as")} {message}");
        }
    }

    private async Task<ContentDialogResult> ReviewShare(ContentDialog dialog, string title, Action<DataPackage> populate,
        CancellationToken review)
    {
        var choice = ContentDialogResult.None;
        await ReaderShare.Review(async failed =>
        {
            using var dismiss = review.Register(dialog.Hide);
            if (failed)
                dialog.Title = Word("requestFailed");
            choice = await ShowDialog(dialog);
            return choice == ContentDialogResult.Primary;
        }, () => sharePresenter.Show(this, title, populate), review);
        review.ThrowIfCancellationRequested();
        return choice;
    }

    private readonly SharePresenter sharePresenter = new();
}

public sealed class PreviewNavigationRow : INotifyPropertyChanged
{
    internal PreviewNavigationRow(string title, WinPreviewPlace? place, bool drawsThumbnail = false, int? match = null)
    {
        Title = title;
        Place = place;
        DrawsThumbnail = drawsThumbnail;
        Match = match;
    }

    public string Title { get; private set; }
    /// <summary>What a screen reader calls the row.</summary>
    public override string ToString() => Title;
    public ImageSource? Thumbnail { get; private set; }
    public Visibility ThumbnailVisibility => Thumbnail is null ? Visibility.Collapsed : Visibility.Visible;
    /// Null for a highlight whose place on the page is unknown.
    internal WinPreviewPlace? Place { get; }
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
