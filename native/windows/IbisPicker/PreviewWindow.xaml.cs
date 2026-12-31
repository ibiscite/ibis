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
    private string? initialPage, initialFind, searchWords;
    private string? libraryFile;
    private PreviewWireAnchor? handoff;
    private Action<WinPreviewDoc>? settled;
    private Action? refreshPicker;
    private readonly List<AppBarButton> onDocument = [];
    private PickerEngine? origin;
    private readonly Func<PreviewWindow, WinPreviewDoc, bool>? registerDocument;
    private sealed record Incoming(WinPreviewDoc Document, PreviewEngine Engine, PreviewConnection? Connection,
        PickerEngine? Origin, Action? Refresh, WinPreviewTarget Target, string? Library,
        Action<WinPreviewDoc>? Settled);
    private sealed record OpenRequest(string? Printed, string? Find, PreviewWireAnchor? Handoff, Incoming? Incoming);
    private readonly PreviewOpenQueue<OpenRequest> openRequests = new();
    private bool handlingOpen;
    private PreviewEngine engine;
    private PreviewConnection? ownConnection;
    private readonly CancellationTokenSource lifetime = new();
    private readonly Windows.UI.ViewManagement.AccessibilitySettings accessibility = new();
    private readonly Action? stopWatchingContrast;
    private PreviewWireScreen? screen;
    private ulong NumberShown => screen?.Number ?? 0;
    private readonly List<WinPreviewHit> hits = [];
    private readonly AppBarButton linkButton, backButton, forwardButton, indicator, findButton, citeThrough, share, original, zotero;
    private WinPreviewDoc? document;
    internal PickerReaderPage? ReaderPage => CanCite ? screen?.Reader : null;
    private WinPreviewPage? page;
    private WinPreviewOutline? outline;
    private WinPreviewPlace place = new(1);
    private int stepTurn;
    private bool moving, scrolling;
    private PreviewWireSelection? selection => screen?.Selection;
    private WinPreviewPoint? selectionOrigin;
    private int navigationTurn, renderTurn;
    private CancellationTokenSource? navigation, rendering, search, loadOperation;
    private double? rasterScale;
    private XamlRoot? xamlRoot;
    private bool opening;
    private bool navigating;
    private bool sidebarFolded;
    private bool active, focusOpeningPage;

    internal PreviewWindow(WinPreviewTarget target, string? printed = null, string? find = null, string? libraryFile = null,
        Func<Func<PickerEngine, Task>, Task>? pickerTurn = null, Action? refreshPicker = null,
        Action<WinPreviewDoc>? settled = null,
        PickerEngine? origin = null, Func<PreviewWindow, WinPreviewDoc, bool>? registerDocument = null,
        string? words = null)
    {
        this.target = target;
        initialPage = printed;
        searchWords = words;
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

        Chrome.PaneToggleRequested += (_, _) => ToggleSidebar();
        backButton = Button("preview-back", Symbol.Back, () => _ = Step(new PreviewWireInputBack(NumberShown)));
        forwardButton = Button("preview-forward", Symbol.Forward, () => _ = Step(new PreviewWireInputForward(NumberShown)));
        Toolbar.PrimaryCommands.Add(new AppBarSeparator { DynamicOverflowOrder = 2 });
        indicator = Button("preview-go-to-page", Symbol.Page, () => _ = GoToPage());
        findButton = Button("preview-find", Symbol.Find, () => ShowFind());
        Button("preview-go-to-page", Symbol.Page, () => _ = GoToPage(), secondary: true);
        linkButton = Button("preview-link", Symbol.Link, () => _ = RunAction("link-reference"), secondary: true);
        AutomationProperties.SetAutomationId(linkButton, "PreviewLink");
        AddPages();
        print = Button("preview-print", Symbol.Print, () => _ = Print(), secondary: true);
        share = Button("preview-share", Symbol.Share, () => _ = Share());
        AutomationProperties.SetAutomationId(share, "PreviewShare");
        backButton.DynamicOverflowOrder = forwardButton.DynamicOverflowOrder = 2;
        indicator.DynamicOverflowOrder = findButton.DynamicOverflowOrder = 3;
        original = Button("preview-open-original", Symbol.OpenFile, () => _ = RunAction("open"), secondary: true);
        zotero = Button("reader-open-in-zotero", Symbol.Link, () => _ = RunAction("zotero"), secondary: true);
        Button("preview-page-text", Symbol.Page, () => _ = RunAction("read-page"), secondary: true);
        Button("preview-shortcuts", Symbol.Keyboard, () => _ = ShowShortcuts(), secondary: true, always: true);
        citeThrough = Button("preview-cite-through-page", Symbol.Add, () => _ = RunAction("cite-through"), secondary: true);
        Toolbar.SecondaryCommands.Add(new AppBarSeparator());
        Button("preview-previous-page", Symbol.Previous, () => StepPage(-1), secondary: true);
        Button("preview-next-page", Symbol.Next, () => StepPage(1), secondary: true);
        Button("preview-zoom-in", Symbol.ZoomIn, () => _ = Step(new PreviewWireInputLarger(Factor, NumberShown), false), secondary: true);
        Button("preview-zoom-out", Symbol.ZoomOut, () => _ = Step(new PreviewWireInputSmaller(Factor, NumberShown), false), secondary: true);
        Button("preview-fit-width", Symbol.FullScreen, ResetZoom, secondary: true);
        Button("preview-actual-size", Symbol.Zoom, () => _ = Step(new PreviewWireInputZoom(1000), false), secondary: true);
        FindField.PlaceholderText = Word("preview-find-hint");
        AutomationProperties.SetName(FindField, FindField.PlaceholderText);
        AutomationProperties.SetName(PreviousMatch, Word("reader-previous-match"));
        AutomationProperties.SetName(NextMatch, Word("reader-next-match"));
        AutomationProperties.SetName(CloseFind, Word("reader-close-find"));
        AutomationProperties.SetName(SidebarMode, Word("preview-sidebar"));
        OfferSection(Section.Contents, "preview-contents", true);
        OfferSection(Section.Pages, "reader-thumbnails", true);
        Inferred.Text = Word("preview-inferred");
        Layout.SizeChanged += (_, args) =>
        {
            double width = args.NewSize.Width;
            Sidebar.Width = Math.Clamp(width / 5, 180, 220);
            ArrangeFindStatus();
            if (width < 650 && (args.PreviousSize.Width >= 650 || args.PreviousSize.Width == 0))
            {
                sidebarFolded = Sidebar.Visibility == Visibility.Visible;
                Sidebar.Visibility = Visibility.Collapsed;
            }
            else if (width >= 650 && sidebarFolded)
            {
                sidebarFolded = false;
                Sidebar.Visibility = Visibility.Visible;
            }
        };
        ShowSection(Section.Contents);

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
        Activated += (_, args) =>
        {
            active = args.WindowActivationState != WindowActivationState.Deactivated;
            if (!active) return;
            FocusOpeningPage();
            RefreshCitation(keepingText: true);
        };
        Closed += (_, _) => CloseDocument();
        UpdateActions();
        UpdateContrast();
    }

    private static string Word(string id) => SettingsDeclaration.Text(id);

    private void FocusOpeningPage()
    {
        if (!active || !focusOpeningPage) return;
        // Wait for WinUI to finish activating the window before directing keyboard focus.
        DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () =>
        {
            if (!active || !focusOpeningPage || lifetime.IsCancellationRequested) return;
            if (FindBar.Visibility == Visibility.Visible || Viewport.Focus(FocusState.Programmatic))
                focusOpeningPage = false;
        });
    }

    private void ArrangeFindStatus()
    {
        // Keep the query and navigation on one line even when OCR is offered.
        bool below = Layout.ActualWidth < 650 || ScanPages.Visibility == Visibility.Visible;
        if ((Grid.GetRow(FindStatus) == 1) == below) return;
        Grid.SetRow(FindStatus, below ? 1 : 0);
        Grid.SetColumn(FindStatus, below ? 0 : 3);
        Grid.SetColumnSpan(FindStatus, below ? 5 : 1);
    }

    /// <summary>A command on the open document, which waits until there is one unless it is `always` on.</summary>
    private AppBarButton Button(string? key, Symbol symbol, Action clicked, bool secondary = false, bool always = false)
    {
        var button = new AppBarButton { Label = key is null ? "" : Word(key), Icon = new SymbolIcon(symbol) };
        button.Click += (_, _) => clicked();
        (secondary ? Toolbar.SecondaryCommands : Toolbar.PrimaryCommands).Add(button);
        if (!always)
            onDocument.Add(button);
        return button;
    }

    private async Task Load(WinPreviewDoc? transferred = null)
    {
        if (opening || lifetime.IsCancellationRequested)
            return;
        opening = true;
        focusOpeningPage = false;
        StopReading();
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        loadOperation = operation;
        var token = operation.Token;
        Notice.IsOpen = false;
        Problem.Text = Word("preview-loading");
        RecoveryActions.Children.Clear();
        try
        {
            var previous = document;
            ++navigationTurn;
            navigation?.Cancel();
            navigation = null;
            navigating = false;
            cancelPageField?.Invoke();
            search?.Cancel();
            ForgetSelection();
            CancelDrag();
            screen = null;
            scrolling = false;
            document = null;
            if (FindBar.Visibility == Visibility.Visible)
                HideFind();
            UpdateActions();
            if (previous is { Doc: > 0 })
                await engine.Close(previous.Doc, lifetime.Token);
            var opened = transferred ?? await engine.Open(target, initialPage, libraryFile, token, searchWords);
            if (token.IsCancellationRequested)
            {
                if (opened.Doc > 0)
                    await engine.Close(opened.Doc, CancellationToken.None);
                return;
            }
            document = opened;
            announcedPage = 0;
            announcedCitation = null;
            savedMarks = [];
            OfferSection(Section.Highlights, "preview-highlights", false);
            outline = null;
            ShowReference(opened);
            AutomationProperties.SetLocalizedLandmarkType(Viewport, Word("preview-pages"));
            if (transferred is null && registerDocument?.Invoke(this, opened) == false)
                return;
            EmptyState.Visibility = Visibility.Collapsed;
            screen = null;
            hits.Clear();
            SetDocumentPages(opened);
            UpdateSidebar();
            await Navigate(opened.OpenAt, jump: false);
            if (token.IsCancellationRequested || !opened.SameHandle(document)) return;
            if (opened.Anchor.Quote is { Length: > 0 } quote)
                SetNotice(quote);
            if (opened.Passage is { } message)
                SetNotice(message);
            if (opened.Choose is { } found)
                _ = GoToChoice(found);
            if (opened.LinkLabel is not null)
                _ = RestoreLink(opened);
            _ = LoadOutline(opened);
            _ = ShowHighlights(opened);
            ApplyFind(initialFind, handoff);
            // Enter cites while the page has the keyboard, so the page starts with it.
            focusOpeningPage = FindBar.Visibility != Visibility.Visible;
            FocusOpeningPage();
        }
        catch (OperationCanceledException)
        {
            if (!token.IsCancellationRequested)
                ShowProblem(Word("preview-error-unavailable"));
        }
        catch (PreviewFailure error)
        {
            SetTitle(error.Failure.Title);
            ShowProblem(error.Failure.Message, retry: error.Failure.Retry, recovery: error.Failure.Recovery);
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

    internal PickerEngine? Reopen(PreviewWindow candidate, WinPreviewDoc opened, PickerEngine? activePicker)
    {
        if (lifetime.IsCancellationRequested)
            return null;
        Incoming? incoming = null;
        // A quote has its own verified passage and no reusable open request.
        if (candidate.target.Quote is not null || target.Quote is not null || opened.HandleKey != document?.HandleKey ||
            (candidate.origin ?? activePicker) != origin)
        {
            // The connection and its handle move together. Closing the candidate must release neither.
            incoming = new(opened, candidate.engine, candidate.ownConnection, candidate.origin, candidate.refreshPicker,
                candidate.target, candidate.libraryFile, candidate.settled);
            candidate.document = null;
            candidate.ownConnection = null;
        }
        else if (candidate.searchWords is null && candidate.initialPage is null && candidate.initialFind is null)
            return origin;

        DiscardPendingOpen();
        var anchor = candidate.searchWords is null ? null : opened.Anchor;
        openRequests.Enqueue(new(candidate.initialPage, candidate.initialFind, anchor, incoming),
            incoming is not null || anchor is not null || candidate.initialPage is not null, cancelPageField);
        if (incoming is not null)
            loadOperation?.Cancel();
        if (xamlRoot is not null && !opening)
            _ = ApplyOpenRequests();
        return incoming is null ? origin : incoming.Origin;
    }

    private void DiscardPendingOpen()
    {
        if (openRequests.Take()?.Incoming is { } discarded)
            _ = Release(discarded.Engine, discarded.Connection, discarded.Document);
    }

    private static async Task Release(PreviewEngine engine, PreviewConnection? connection, WinPreviewDoc? document)
    {
        try
        {
            if (document is { Doc: > 0 })
                await engine.Close(document.Doc, CancellationToken.None);
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
        finally { connection?.Dispose(); }
    }

    private async Task ApplyOpenRequests()
    {
        if (handlingOpen || opening || lifetime.IsCancellationRequested)
            return;
        handlingOpen = true;
        try
        {
            while (!lifetime.IsCancellationRequested && openRequests.Take() is { } request)
            {
                int revision = openRequests.Revision;
                if (request.Incoming is { } incoming)
                {
                    navigation?.Cancel();
                    rendering?.Cancel();
                    search?.Cancel();
                    ClearSidebarImages();
                    _ = Release(engine, ownConnection, document);
                    document = null;
                    engine = incoming.Engine;
                    ownConnection = incoming.Connection;
                    origin = incoming.Origin;
                    refreshPicker = incoming.Refresh;
                    settled = incoming.Settled;
                    target = incoming.Target;
                    libraryFile = incoming.Library;
                    handoff = request.Handoff;
                    initialPage = request.Printed;
                    searchWords = null;
                    initialFind = request.Find;
                    await Load(incoming.Document);
                }
                if (revision != openRequests.Revision || document is not { Pages: > 0 } opened || lifetime.IsCancellationRequested)
                    continue;

                if (request.Incoming is null && request.Handoff is { } anchor)
                {
                    cancelPageField?.Invoke();
                    handoff = anchor;
                    await Navigate(PreviewEngine.Place(anchor.Place), jump: true);
                    if (anchor.Quote is { Length: > 0 } quote)
                        SetNotice(quote);
                }
                else if (request.Incoming is null && request.Printed is { } printed)
                {
                    cancelPageField?.Invoke();
                    if (await ResolvePrintedPage(opened, printed) is { } destination)
                        await Navigate(destination, jump: true);
                }
                if (revision != openRequests.Revision)
                    continue;
                if (request.Incoming is null)
                    ApplyFind(request.Find, request.Handoff);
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
            var loaded = await engine.Outline(opened.Doc, lifetime.Token);
            if (!opened.SameHandle(document))
                return;
            outline = loaded;
            if (Shown == Section.Contents)
            {
                if (outline.Entries.Length == 0)
                    ShowSection(Section.Pages);
                else
                    UpdateSidebar();
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (Shown == Section.Contents && !lifetime.IsCancellationRequested)
                ShowSection(Section.Pages);
        }
    }

    private void SetNotice(string message, InfoBarSeverity severity = InfoBarSeverity.Informational, Button? action = null)
    {
        if (severity != InfoBarSeverity.Error || !Notice.IsOpen)
            Notice.Content = null;
        else if (Notice.Message is { Length: > 0 } passage &&
            (passage == document?.Passage || passage == handoff?.Quote || passage == document?.Anchor.Quote))
            Notice.Content = new TextBlock { Text = passage, TextWrapping = TextWrapping.Wrap };
        Notice.Message = message;
        Notice.Severity = severity;
        Notice.ActionButton = action;
        Notice.IsOpen = true;
    }

    private void ShowProblem(string text, bool retry = false, PreviewWireRecovery? recovery = null,
        Func<Task>? retryAction = null)
    {
        if (lifetime.IsCancellationRequested)
            return;
        Button? action = null;
        if (recovery is not null)
        {
            action = new Button { Content = recovery.Label };
            action.Click += async (_, _) =>
            {
                if (!await PickerWindow.LaunchAsync(recovery.Uri))
                    SetNotice(Word("requestFailed"));
            };
        }
        Button? again = null;
        if (retry && (target.Quote is null || document is not null || retryAction is not null))
        {
            again = new Button { Content = Word("preview-retry") };
            again.Click += async (_, _) =>
                await (retryAction?.Invoke() ?? (document is null ? Load() : Navigate(place, jump: false)));
        }
        if (page is not null)
        {
            SetNotice(text, InfoBarSeverity.Error, action ?? again);
            FrameworkElementAutomationPeer.CreatePeerForElement(Notice)?.RaiseNotificationEvent(
                AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, text, "PreviewProblem");
            return;
        }
        Problem.Text = text;
        EmptyState.Visibility = Visibility.Visible;
        RecoveryActions.Children.Clear();
        if (again is not null)
            RecoveryActions.Children.Add(again);
        if (action is not null)
            RecoveryActions.Children.Add(action);
    }

    private void SetTitle(string name, string? authors = null, string? year = null)
    {
        Title = Chrome.Title = string.IsNullOrWhiteSpace(name) ? Word("preview-window") : name;
        Chrome.Subtitle = string.Join(" · ", new[] { authors, year }.Where(part => !string.IsNullOrWhiteSpace(part)));
        AutomationProperties.SetName(Chrome, Chrome.Subtitle.Length == 0 ? Title : $"{Title} · {Chrome.Subtitle}");
    }

    private void ShowReference(WinPreviewDoc opened)
    {
        SetTitle(opened.Title, opened.Authors, opened.Year);
        AutomationProperties.SetName(Viewport, opened.Title);
        UpdateActions();
    }

    private bool Ready => document is not null && screen is not null && !moving && !scrolling &&
        !navigating && selectionOrigin is null && selectionRead is null && !lifetime.IsCancellationRequested;
    private bool CanCite => Ready && screen!.CanCite && page?.Page == place.Page;
    private bool Enabled(PreviewWireAction action) => Ready && screen!.Buttons.Any(c => c.Action == action && c.Enabled);

    private void UpdateActions()
    {
        foreach (var button in onDocument)
            button.IsEnabled = document is { Doc: > 0 };
        indicator.IsEnabled = document is { Pages: > 0 };
        findButton.IsEnabled = document is not null;
        backButton.IsEnabled = screen?.Back == true;
        forwardButton.IsEnabled = screen?.Forward == true;
        indicator.Visibility = document is { Pages: > 1 } ? Visibility.Visible : Visibility.Collapsed;
        Footer.Visibility = document is null ? Visibility.Collapsed : Visibility.Visible;
        CiteButton.IsEnabled = CanCite && (document?.LinkLabel is not null || citationRevision is not null);
        citeThrough.IsEnabled = pages.IsEnabled = since.IsEnabled = CanCite;
        linkButton.Visibility = document?.LinkLabel is null ? Visibility.Collapsed : Visibility.Visible;
        if (document?.LinkLabel is { } label)
        {
            linkButton.Label = label;
            AutomationProperties.SetName(linkButton, label);
        }
        share.IsEnabled = Enabled(PreviewWireAction.Share);
        print.IsEnabled = document is { Pages: > 0 } && !printing;
        original.IsEnabled = page is not null;
        zotero.Visibility = screen?.Buttons.Any(c => c.Action == PreviewWireAction.Zotero) == true ? Visibility.Visible : Visibility.Collapsed;
        PreviousMatch.IsEnabled = NextMatch.IsEnabled = screen?.HasHits == true;
    }

    private void NavigateTo(WinPreviewPlace where) => _ = Navigate(where, jump: true);

    private Task Navigate(WinPreviewPlace where, bool jump, bool move = true) =>
        Step(jump ? new PreviewWireInputJump(new(where.Page, where.Y), NumberShown)
            : new PreviewWireInputScroll(new(where.Page, where.Y)), move);

    private async Task Step(PreviewWireInput input, bool move = true)
    {
        if (document is not { } opened) return;
        int frame = ++stepTurn;
        moving = true;
        PreviewWireScreen next;
        try { next = await engine.Step(opened.Doc, input, lifetime.Token); }
        catch (OperationCanceledException) { return; }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (frame == stepTurn && opened.SameHandle(document)) ShowProblem(Word("requestFailed"));
            return;
        }
        finally { if (frame == stepTurn) moving = false; }
        if (frame != stepTurn || !opened.SameHandle(document) || lifetime.IsCancellationRequested) return;
        var old = screen;
        if (screen?.Search != next.Search) hits.Clear();
        if (next.ShowMatches && screen?.ShowMatches != true)
        {
            ShowSection(Section.Matches);
            if (next.Review) Sidebar.Visibility = Visibility.Visible;
        }
        screen = next;
        ScanPages.Content = next.Scans;
        ScanPages.Visibility = next.Scans is null ? Visibility.Collapsed : Visibility.Visible;
        ArrangeFindStatus();
        MatchCount.Text = next.Matches;
        if (Shown == Section.Matches) UpdateSidebar();
        if (next.More is null && next.Search != 0)
            FrameworkElementAutomationPeer.CreatePeerForElement(MatchCount)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        var where = PreviewEngine.Place(next.Place);
        if (where.Page != place.Page) StopReading();
        // A completed search can change the place during any screen refresh.
        move |= input is not PreviewWireInputScroll && where != place;
        if (move && where != place)
        {
            CancelDrag();
            SetVertical(where);
        }
        if (old?.Zoom != next.Zoom)
        {
            if (next.Zoom is { } scale) ZoomTo(scale / 1000d);
            else FitWidth();
        }
        if (where.Page == page?.Page && !navigating)
        {
            place = where;
            DrawFooter(next, old);
            DrawMarks();
            UpdateActions();
            _ = DrawTiles();
            if (selectionOrigin is null) settled?.Invoke(opened);
            return;
        }

        int turn = ++navigationTurn;
        navigating = true;
        RefreshCitation();
        UpdateActions();
        navigation?.Cancel();
        navigation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        using var operation = navigation;
        var token = operation.Token;
        place = where;
        EmptyState.Visibility = Visibility.Collapsed;
        try
        {
            var info = await ReadPageInfo(opened.Doc, where.Page, token);
            if (turn != navigationTurn || token.IsCancellationRequested || !opened.SameHandle(document)) return;
            page = info;
            var loaded = await engine.Step(opened.Doc, new PreviewWireInputShow(), token);
            if (turn != navigationTurn || token.IsCancellationRequested || !opened.SameHandle(document)) return;
            if (frame != stepTurn) return;
            screen = loaded;
            if (PreviewEngine.Place(loaded.Place) != where) { _ = Step(new PreviewWireInputShow()); return; }
            if (move)
                SetVertical(where);
            UpdateIndicator(info.Indicator);
            ShowPageInSidebar();
            _ = DrawTiles();
            if (selectionOrigin is null) settled?.Invoke(opened);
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
                if (screen is { } current && opened.SameHandle(document)) DrawFooter(current, null);
                UpdateActions();
            }
        }
    }

    private uint announcedPage;

    private void UpdateIndicator(string label)
    {
        var args = new[] { ("index", Number(place.Page)), ("count", Number(document?.Pages ?? 0)) };
        indicator.Label = Phrase("preview-find-count", args);
        AutomationProperties.SetName(indicator, Phrase("reader-page-of", args));
        ToolTipService.SetToolTip(indicator, label);
        AutomationProperties.SetLiveSetting(indicator, AutomationLiveSetting.Polite);
        if (announcedPage != place.Page)
        {
            announcedPage = place.Page;
            FrameworkElementAutomationPeer.FromElement(indicator)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }
    }

    private void SetVertical(WinPreviewPlace where)
    {
        if (pageTops.Length < 3)
            return;
        layingOut = true;
        try
        {
            Layout.UpdateLayout();
            if (screen?.Zoom is null && place == where)
            {
                FitWidth();
                return;
            }
            var offset = (PageTop(where.Page) - PageGap + where.Y * DipPerMillipoint) * Viewport.ZoomFactor;
            Viewport.ChangeView(null, Math.Clamp(offset, 0, Viewport.ScrollableHeight), null, disableAnimation: true);
        }
        finally { layingOut = false; }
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
        FitCitation();
        if (screen?.Zoom is null)
            FitWidth();
        if (!navigating)
            _ = DrawTiles();
    }

    private void ViewportChanged(object sender, ScrollViewerViewChangedEventArgs args)
    {
        zoom.ObserveZoom(Viewport.ZoomFactor, settled: !args.IsIntermediate);
        if (pageTops.Length < 3 || layingOut || navigating)
            return;
        scrolling = args.IsIntermediate;
        if (args.IsIntermediate)
        {
            if (rendering is null)
                _ = DrawTiles();
            return;
        }
        if (!zoom.FitsWidth && screen is { } drawn && drawn.Zoom != Factor)
            _ = Step(new PreviewWireInputZoom(Factor), false);
        // Several pages can fit after zooming out. The page being read stays the page.
        if (resizing)
        {
            resizing = false;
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
        else if (Shown == Section.Pages)
            UpdateSidebar();
        _ = DrawTiles();
    }

    private async void CloseDocument()
    {
        lifetime.Cancel();
        ForgetSelection();
        DiscardPendingOpen();
        cancelPageField?.Invoke();
        sharePresenter.Dispose();
        CancelDrag();
        ClearSidebarImages();
        stopWatchingContrast?.Invoke();
        if (xamlRoot is not null)
            xamlRoot.Changed -= RasterChanged;
        await Release(engine, ownConnection, document);
    }
}
