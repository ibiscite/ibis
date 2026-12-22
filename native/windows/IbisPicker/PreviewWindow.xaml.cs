using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class PreviewWindow : Window
{
    private const double DipPerMillipoint = PreviewScale.DipPerMillipoint;
    private const uint TileSize = 768;
    private WinPreviewTarget target;
    private string? initialPage, initialFind;
    private string? libraryFile;
    private PreviewWireAnchor? handoff;
    private ulong? peekRevision;
    private readonly Action<WinPreviewDoc>? settled;
    private Action? refreshPicker;
    private PickerEngine? origin;
    private readonly Func<PreviewWindow, WinPreviewDoc, bool>? registerDocument;
    private sealed record OpenRequest(PickerEngine? Origin, Func<Func<PickerEngine, Task>, Task>? Turn,
        Action? Refresh, string? Printed, string? Find, bool Cite, WinPreviewTarget? Alias, string? Library, PreviewWireAnchor? Handoff, ulong? Peek);
    private OpenRequest? pendingOpen;
    private bool handlingOpen;
    private PreviewEngine engine;
    private PreviewConnection? ownConnection;
    private readonly CancellationTokenSource lifetime = new();
    private readonly Windows.UI.ViewManagement.AccessibilitySettings accessibility = new();
    private readonly Action? stopWatchingContrast;
    private readonly List<WinPreviewPlace> back = [], forward = [];
    private readonly List<WinPreviewHit> hits = [];
    private readonly AppBarButton backButton, forwardButton, indicator, findButton, linkReference, cite, citeThrough, share, original, zotero;
    private WinPreviewDoc? document;
    internal string? ActiveTitle => opening ? null : document?.Title;
    private WinPreviewPage? page;
    private WinPreviewOutline? outline;
    private WinPreviewPlace place = new(1);
    private WinPreviewSelection? selection;
    private WinPreviewPoint? selectionOrigin;
    private bool regionSelection;
    private int navigationTurn, renderTurn, matchIndex = -1;
    private CancellationTokenSource? navigation, rendering, search, loadOperation;
    private double? rasterScale;
    private XamlRoot? xamlRoot;
    private bool opening;
    private bool navigating;

    internal PreviewWindow(WinPreviewTarget target, string? printed = null, string? find = null, string? libraryFile = null,
        Func<Func<PickerEngine, Task>, Task>? pickerTurn = null, Action? refreshPicker = null,
        Action<WinPreviewDoc>? settled = null,
        PickerEngine? origin = null, Func<PreviewWindow, WinPreviewDoc, bool>? registerDocument = null,
        PreviewWireAnchor? handoff = null, ulong? peek = null)
    {
        this.target = target;
        this.handoff = handoff;
        peekRevision = peek;
        initialPage = printed;
        initialFind = find;
        this.libraryFile = libraryFile;
        this.origin = origin;
        this.registerDocument = registerDocument;
        this.settled = settled;
        this.refreshPicker = refreshPicker;
        InitializeComponent();
        Layout.FlowDirection = SettingsDeclaration.Flow;
        if (pickerTurn is null)
        {
            ownConnection = new PreviewConnection();
            pickerTurn = ownConnection.Turn;
        }
        engine = new PreviewEngine(pickerTurn);
        WindowChrome.Extend(this, Chrome, Word("preview-window"));
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1000, 760));

        Button("preview-sidebar", Symbol.List, ToggleSidebar);
        backButton = Button("preview-back", Symbol.Back, () => MoveHistory(back, forward));
        forwardButton = Button("preview-forward", Symbol.Forward, () => MoveHistory(forward, back));
        indicator = Button("preview-go-to-page", Symbol.Page, () => _ = GoToPage());
        findButton = Button("preview-find", Symbol.Find, () => ShowFind());
        linkReference = Button(null, Symbol.Link, () => _ = RunAction("link-reference"));
        AutomationProperties.SetAutomationId(linkReference, "PreviewLink");
        cite = Button("preview-cite", Symbol.Add, () => _ = RunAction("cite"));
        print = Button("preview-print", Symbol.Print, () => _ = Print(), secondary: true);
        share = Button("preview-share", Symbol.Share, () => _ = Share());
        original = Button("preview-open-original", Symbol.OpenFile, () => _ = RunAction("open"), secondary: true);
        zotero = Button("reader-open-in-zotero", Symbol.Link, () => _ = RunAction("zotero"), secondary: true);
        Button("preview-page-text", Symbol.Page, () => _ = RunAction("read-page"), secondary: true);
        Button("preview-passages", Symbol.Library, () => _ = RunAction("passages"), secondary: true);
        Button("preview-shortcuts", Symbol.Keyboard, () => _ = ShowShortcuts(), secondary: true);
        citeThrough = Button("preview-cite-through-page", Symbol.Add, () => _ = CiteThrough(), secondary: true);
        Button("preview-previous-page", Symbol.Previous, () => StepPage(-1), secondary: true);
        Button("preview-next-page", Symbol.Next, () => StepPage(1), secondary: true);
        Button("preview-zoom-in", Symbol.ZoomIn, () => ZoomTo(Viewport.ZoomFactor * 1.25), secondary: true);
        Button("preview-zoom-out", Symbol.ZoomOut, () => ZoomTo(Viewport.ZoomFactor * 0.8), secondary: true);
        Button("preview-fit-width", Symbol.FullScreen, FitWidth, secondary: true);
        Button("preview-zoom-reset", Symbol.Zoom, FitWidth, secondary: true);
        FindField.PlaceholderText = Word("preview-find");
        AutomationProperties.SetName(FindField, FindField.PlaceholderText);
        AutomationProperties.SetName(PreviousMatch, Word("reader-previous-match"));
        AutomationProperties.SetName(NextMatch, Word("reader-next-match"));
        AutomationProperties.SetName(CloseFind, Word("reader-close-find"));
        AutomationProperties.SetName(SidebarMode, Word("preview-sidebar"));
        SidebarMode.ItemsSource = new[] { Word("preview-contents"), Word("reader-thumbnails"), Word("preview-matches") };
        SidebarMode.SelectedIndex = 0;

        Layout.Loaded += (_, _) =>
        {
            if (xamlRoot is not null)
                return;
            xamlRoot = Layout.XamlRoot;
            rasterScale = xamlRoot.RasterizationScale;
            var work = Microsoft.UI.Windowing.DisplayArea.GetFromWindowId(AppWindow.Id,
                Microsoft.UI.Windowing.DisplayAreaFallback.Nearest).WorkArea;
            AppWindow.Resize(new Windows.Graphics.SizeInt32(
                Math.Min((int)(1000 * rasterScale.Value), work.Width),
                Math.Min((int)(760 * rasterScale.Value), work.Height)));
            xamlRoot.Changed += RasterChanged;
            _ = ReadShortcuts();
            _ = Load();
        };
        stopWatchingContrast = HighContrastEvents.Subscribe(
            () => accessibility.HighContrastChanged += ContrastChanged,
            () => accessibility.HighContrastChanged -= ContrastChanged);
        Closed += (_, _) => CloseDocument();
        UpdateActions();
        UpdateContrast();
    }

    private static string Word(string id) => SettingsDeclaration.Text(id);

    private AppBarButton Button(string? key, Symbol symbol, Action clicked, bool secondary = false)
    {
        var button = new AppBarButton { Label = key is null ? "" : Word(key), Icon = new SymbolIcon(symbol) };
        button.Click += (_, _) => clicked();
        (secondary ? Toolbar.SecondaryCommands : Toolbar.PrimaryCommands).Add(button);
        return button;
    }

    private async Task Load()
    {
        if (opening || lifetime.IsCancellationRequested)
            return;
        opening = true;
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        loadOperation = operation;
        var token = operation.Token;
        Problem.Text = Word("preview-loading");
        RecoveryActions.Children.Clear();
        try
        {
            var previous = document;
            document = null;
            if (FindBar.Visibility == Visibility.Visible)
                HideFind();
            UpdateActions();
            if (previous is { Doc: > 0 })
                await engine.Close(previous.Doc, lifetime.Token);
            var opened = await engine.Open(target, initialPage, libraryFile, token, peekRevision, handoff);
            if (token.IsCancellationRequested)
            {
                if (opened.Doc > 0)
                    await engine.Close(opened.Doc, CancellationToken.None);
                return;
            }
            document = opened;
            savedMarks = [];
            ShowReference(opened);
            AutomationProperties.SetLocalizedLandmarkType(Viewport, Word("preview-pages"));
            if (registerDocument?.Invoke(this, opened) == false)
                return;
            EmptyState.Visibility = Visibility.Collapsed;
            SetDocumentPages(opened);
            await Navigate(opened.OpenAt, jump: false);
            if (opened.Anchor.Quote is { Length: > 0 } quote)
                SetNotice(quote);
            if (opened.RequestedMissing is { } missing)
            {
                SetNotice(Phrase("preview-no-printed-page", ("page", missing)));
                if (uint.TryParse(missing, out uint physical) && physical > 0 && physical <= opened.Pages)
                {
                    var go = new Button { Content = Phrase("preview-go-to-pdf-page", ("page", Number(physical))) };
                    go.Click += (_, _) => { Notice.IsOpen = false; NavigateTo(new(physical)); };
                    Notice.ActionButton = go;
                }
            }
            if (opened.LinkLabel is not null)
                _ = RestoreLink(opened);
            _ = LoadOutline(opened);
            _ = RunAction("passages", quiet: true);
            ApplyFind(initialFind, handoff);
        }
        catch (OperationCanceledException)
        {
            if (!token.IsCancellationRequested)
                ShowProblem(Word("preview-error-unavailable"));
        }
        catch (PreviewFailure error)
        {
            ReferenceTitle.Text = error.Failure.Title;
            ShowProblem(Word(error.Failure.Error), retry: error.Failure.Retry, recovery: error.Failure.RecoveryUri);
        }
        catch (PickerRequestException error) { ShowProblem(error.Error.Text, retry: true); }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            ShowProblem(Word("requestFailed"), retry: true);
        }
        finally
        {
            loadOperation = null;
            opening = false;
            if (!lifetime.IsCancellationRequested)
            {
                UpdateActions();
                _ = ApplyOpenRequests();
            }
        }
    }

    internal void Reopen(PickerEngine? picker, Func<Func<PickerEngine, Task>, Task>? turn, Action? refresh,
        string? printed = null, string? find = null, bool cite = false,
        WinPreviewTarget? alias = null, string? library = null, PreviewWireAnchor? anchor = null, ulong? peek = null)
    {
        if (lifetime.IsCancellationRequested)
            return;
        if (pendingOpen is { } pending && printed is null && find is null && !cite && anchor is null && peek is null)
            pendingOpen = pending with { Origin = picker, Turn = turn, Refresh = refresh, Alias = alias, Library = library };
        else
            pendingOpen = new(picker, turn, refresh, printed, find, cite, alias, library, anchor, peek);
        if (picker != origin)
            loadOperation?.Cancel();
        if (xamlRoot is not null && !opening)
            _ = ApplyOpenRequests();
    }

    private async Task ApplyOpenRequests()
    {
        if (handlingOpen || opening || lifetime.IsCancellationRequested)
            return;
        handlingOpen = true;
        try
        {
            while (pendingOpen is { } request && !lifetime.IsCancellationRequested)
            {
                pendingOpen = null;
                if (request.Origin != origin || request.Origin is not null &&
                    request.Alias is { Kind: "item" } alias && alias != target)
                {
                    cancelPageField?.Invoke();
                    initialPage = initialFind = null;
                    handoff = request.Handoff;
                    peekRevision = request.Peek;
                    navigation?.Cancel();
                    rendering?.Cancel();
                    search?.Cancel();
                    ClearSidebarImages();
                    var previous = document;
                    document = null;
                    try
                    {
                        if (previous is { Doc: > 0 })
                            await engine.Close(previous.Doc, lifetime.Token);
                    }
                    catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
                    finally
                    {
                        ownConnection?.Dispose();
                        ownConnection = null;
                    }
                    if (lifetime.IsCancellationRequested)
                        return;
                    var turn = request.Turn;
                    if (turn is null)
                    {
                        ownConnection = new PreviewConnection();
                        turn = ownConnection.Turn;
                    }
                    engine = new PreviewEngine(turn);
                    if (request.Origin is not null && request.Alias is { Kind: "item" } itemTarget)
                    {
                        target = itemTarget;
                        libraryFile = request.Library;
                    }
                    origin = request.Origin;
                    refreshPicker = request.Refresh;
                    await Load();
                }
                if (document is not { Pages: > 0 } opened || lifetime.IsCancellationRequested)
                    continue;

                if (request.Handoff is { } anchor)
                {
                    cancelPageField?.Invoke();
                    handoff = anchor;
                    moveToFirstMatch = false;
                    await Navigate(PreviewEngine.Place(anchor.Place), jump: true);
                    if (anchor.Quote is { Length: > 0 } quote)
                        SetNotice(quote);
                }
                else if (request.Printed is { } printed)
                {
                    cancelPageField?.Invoke();
                    if (await ResolvePrintedPage(opened, "preview-go-to-page", printed, allowPhysical: true) is { } destination)
                        await Navigate(destination, jump: true);
                }
                ApplyFind(request.Find, request.Handoff);
                if (request.Cite)
                    await RunAction("cite", toPage: request.Handoff is { } source ? PreviewEngine.Place(source.Place).Page : null);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { ShowProblem(Word("requestFailed")); }
        finally { handlingOpen = false; }
    }

    private async Task LoadOutline(WinPreviewDoc opened)
    {
        try
        {
            outline = await engine.Outline(opened.Doc, lifetime.Token);
            if (SidebarMode.SelectedIndex == 0)
            {
                if (outline.Entries.Length == 0)
                    SidebarMode.SelectedIndex = 1;
                else
                    UpdateSidebar();
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (SidebarMode.SelectedIndex == 0 && !lifetime.IsCancellationRequested)
                SidebarMode.SelectedIndex = 1;
        }
    }

    private void SetNotice(string message)
    {
        Notice.Message = message;
        Notice.ActionButton = null;
        Notice.IsOpen = true;
    }

    private void ShowProblem(string text, bool retry = false, string? recovery = null)
    {
        if (lifetime.IsCancellationRequested)
            return;
        Problem.Text = text;
        EmptyState.Visibility = Visibility.Visible;
        RecoveryActions.Children.Clear();
        if (retry)
        {
            var button = new Button { Content = Word("preview-retry") };
            button.Click += (_, _) => _ = document is { } ? Navigate(place, jump: false) : Load();
            RecoveryActions.Children.Add(button);
        }
        if (recovery is not null)
        {
            var button = new Button
            {
                Content = recovery.StartsWith("zotero:", StringComparison.OrdinalIgnoreCase)
                    ? Word("reader-open-in-zotero") : Word("preview-open-in"),
            };
            button.Click += async (_, _) => await PickerWindow.LaunchAsync(recovery);
            RecoveryActions.Children.Add(button);
        }
    }

    private void ShowReference(WinPreviewDoc opened)
    {
        ReferenceTitle.Text = opened.Title;
        ReferenceByline.Text = string.Join(" · ", new[] { opened.Authors, opened.Year }.Where(s => !string.IsNullOrWhiteSpace(s)));
        ReferenceByline.Visibility = ReferenceByline.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(Viewport, opened.Title);
        UpdateActions();
    }

    private bool CanCite => document?.CiteEnabled == true;

    private void UpdateActions()
    {
        indicator.IsEnabled = document is { Pages: > 0 };
        findButton.IsEnabled = document is not null;
        backButton.IsEnabled = back.Count > 0;
        forwardButton.IsEnabled = forward.Count > 0;
        cite.IsEnabled = citeThrough.IsEnabled = CanCite;
        linkReference.Visibility = document?.LinkLabel is null ? Visibility.Collapsed : Visibility.Visible;
        if (document?.LinkLabel is { } label)
        {
            linkReference.Label = label;
            AutomationProperties.SetName(linkReference, label);
        }
        share.IsEnabled = page is not null;
        print.IsEnabled = document is { Pages: > 0 } && !printing;
        original.IsEnabled = page is not null;
        zotero.Visibility = document?.Zotero == true ? Visibility.Visible : Visibility.Collapsed;
        PreviousMatch.IsEnabled = NextMatch.IsEnabled = hits.Count > 0;
    }

    private void NavigateTo(WinPreviewPlace where) => _ = Navigate(where, jump: true);

    private async Task Navigate(WinPreviewPlace where, bool jump, bool move = true)
    {
        if (document is not { Pages: > 0 } opened)
            return;
        where = where with { Page = Math.Clamp(where.Page, 1, opened.Pages) };
        if (jump && where != place)
        {
            back.Add(place);
            forward.Clear();
            selection = null;
            CancelDrag();
        }
        if (move)
            SetVertical(where);
        if (where.Page == page?.Page && !navigating)
        {
            place = where;
            DrawMarks();
            UpdateActions();
            _ = DrawTiles();
            if (selectionOrigin is null)
                _ = Remember();
            return;
        }

        int turn = ++navigationTurn;
        navigating = true;
        navigation?.Cancel();
        navigation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        using var operation = navigation;
        var token = operation.Token;
        place = where;
        EmptyState.Visibility = Visibility.Collapsed;
        try
        {
            var info = await ReadPageInfo(opened.Doc, where.Page, token);
            if (turn != navigationTurn || token.IsCancellationRequested)
                return;
            page = info;
            if (move)
                SetVertical(where);
            UpdateIndicator(info.Indicator);
            _ = DrawTiles();
            if (selectionOrigin is null)
                _ = Remember();
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (turn == navigationTurn)
            {
                page = null;
                DrawPageFailure(where.Page);
            }
        }
        finally
        {
            if (turn == navigationTurn)
            {
                navigating = false;
                navigation = null;
                UpdateActions();
            }
        }
    }

    private void UpdateIndicator(string label)
    {
        indicator.Label = label;
        AutomationProperties.SetName(indicator, label);
        AutomationProperties.SetLiveSetting(indicator, AutomationLiveSetting.Polite);
        FrameworkElementAutomationPeer.FromElement(indicator)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private void SetVertical(WinPreviewPlace where)
    {
        if (pageTops.Length < 3)
            return;
        layingOut = true;
        try
        {
            Layout.UpdateLayout();
            var offset = (PageTop(where.Page) - PageGap + where.Y * DipPerMillipoint) * Viewport.ZoomFactor;
            Viewport.ChangeView(null, Math.Clamp(offset, 0, Viewport.ScrollableHeight), null, disableAnimation: true);
        }
        finally { layingOut = false; }
    }

    private void MoveHistory(List<WinPreviewPlace> from, List<WinPreviewPlace> to)
    {
        if (from.Count == 0)
            return;
        var where = from[^1];
        from.RemoveAt(from.Count - 1);
        to.Add(place);
        _ = Navigate(where, jump: false);
    }

    private async Task Remember()
    {
        if (document is not { } opened || page is null || lifetime.IsCancellationRequested)
            return;
        var where = place;
        try
        {
            await engine.Place(opened.Doc, where, null, lifetime.Token);
            if (place == where && !lifetime.IsCancellationRequested)
                settled?.Invoke(opened);
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
    }

    private void RasterChanged(XamlRoot sender, XamlRootChangedEventArgs args)
    {
        if (rasterScale != sender.RasterizationScale)
        {
            rasterScale = sender.RasterizationScale;
            _ = DrawTiles();
        }
    }

    private void ViewportResized(object sender, SizeChangedEventArgs args)
    {
        if (zoom.FitsWidth)
            FitWidth();
        if (!navigating)
            _ = DrawTiles();
    }

    private void ViewportChanged(object sender, ScrollViewerViewChangedEventArgs args)
    {
        zoom.ObserveZoom(Viewport.ZoomFactor);
        if (pageTops.Length < 3 || layingOut || navigating)
            return;
        if (args.IsIntermediate)
        {
            if (rendering is null)
                _ = DrawTiles();
            return;
        }

        double offset = Viewport.VerticalOffset / Viewport.ZoomFactor + PageGap;
        uint number = PageAt(offset);
        if (Viewport.ScrollableHeight > 0 && Viewport.VerticalOffset >= Viewport.ScrollableHeight - 1)
            number = PageAt(offset + Math.Min(Viewport.ViewportHeight / Viewport.ZoomFactor / 2, PageHeight(number)));
        int y = (int)Math.Clamp((offset - PageTop(number)) / DipPerMillipoint, 0, PageHeight(number) / DipPerMillipoint);
        var where = new WinPreviewPlace(number, y);
        if (place != where)
            _ = Navigate(where, jump: false, move: false);
        else
            _ = DrawTiles();
    }

    private void ContrastChanged(Windows.UI.ViewManagement.AccessibilitySettings sender, object args) =>
        DispatcherQueue.TryEnqueue(UpdateContrast);

    private void UpdateContrast()
    {
        foreach (var view in visiblePages.Values)
            ApplyPaperContrast(view);
        if (accessibility.HighContrast)
            ClearSidebarImages();
        else if (SidebarMode.SelectedIndex == 1)
            UpdateSidebar();
        _ = DrawTiles();
    }

    private async void CloseDocument()
    {
        lifetime.Cancel();
        cancelPageField?.Invoke();
        sharePresenter.Dispose();
        CancelDrag();
        ClearSidebarImages();
        stopWatchingContrast?.Invoke();
        if (xamlRoot is not null)
            xamlRoot.Changed -= RasterChanged;
        try
        {
            if (document is { Doc: > 0 } opened)
            {
                try
                {
                    if (page is not null)
                        await engine.Place(opened.Doc, place, null, CancellationToken.None);
                }
                finally { await engine.Close(opened.Doc, CancellationToken.None); }
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
        finally { ownConnection?.Dispose(); }
    }
}
