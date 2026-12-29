using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private const double PeekWidth = 300;
    private const double PeekGap = DesignTokens.GapRelated;

    // Peek, as the Mac's Quick Look shows a file: a panel beside the picker that
    // never takes the keyboard, so typing goes on.
    private readonly Popup peekPopup = new() { ShouldConstrainToRootBounds = false };
    private enum PeekSide { Left, Right, Inline }
    private PeekSide? peekSide;
    private PickerPeekRequest? peekRequest;
    private bool previewPanel;
    private bool? peekOverride;
    private CancellationTokenSource? peekPreview;
    private ImageSource? peekImage;
    private string? peekError;
    private PreviewWireRecovery? peekRecovery;
    private WinPreviewPage? peekPage;
    private PreviewWireReplyCitation? peekCitation;
    private string? peekCorrection;
    private Button? peekShowButton;
    private PickerPeek? peekDetails;
    private WinPreviewDoc? peekDocument;
    private PreviewEngine? peekEngine;
    private bool peekRetry;
    private long peekSource, peekInput;

    private void TogglePeek()
    {
        if (shownState?.Screen.PeekTarget is not { IsReference: true })
            return;
        peekOverride = !(peekOverride ?? previewPanel);
        UpdatePeek();
    }

    private void ClosePeek()
    {
        peekOverride = false;
        HidePeek();
    }

    private void HidePeek()
    {
        ResetPeekPreview();
        peekRequest = null;
        peekPopup.IsOpen = false;
        peekPopup.Child = null;
        InlinePeek.Child = null;
        peekSide = null;
        Results.Opacity = 1;
        Results.IsHitTestVisible = true;
    }

    /// <summary>Peek follows the highlight, as Quick Look follows the selection.</summary>
    private void UpdatePeek()
    {
        if (!(peekOverride ?? previewPanel) || detailsOpen || formatOpen || shownState is not { } state ||
            !AppWindow.IsVisible)
        {
            HidePeek();
            return;
        }
        if (state.Screen.PeekTarget is not { IsReference: true } row)
        {
            HidePeek();
            return;
        }

        var request = new PickerPeekRequest(row.Id, state.Revision);
        if (request == peekRequest)
            return;
        ResetPeekPreview();
        peekRequest = request;
        ShowPeek(row, null);
        peekSource = libraryRevision;
        peekInput = inputRevision;
        if (!EnsureEngine() || engine is not { } origin)
            return;
        Enqueue(async client =>
        {
            if (!ReferenceEquals(client, origin) || !CurrentPeek(request))
                return;
            var rendered = await client.PickerPeekAsync(request, closing.Token);
            // The sentence is ready even while the formatted entry is pending.
            if (CurrentPeek(request) && (!rendered.Pending || rendered.Sentence is not null))
            {
                peekDetails = rendered;
                ShowPeek(row, rendered);
                demo?.Record(DemoEvent.Peek);
            }
        });
        _ = ReadPeekTile(row, request, origin);
    }

    private bool CurrentPeek(PickerPeekRequest request) =>
        ReferenceEquals(peekRequest, request) && IsCurrent(peekSource, peekInput) && AppWindow.IsVisible &&
        shownState?.Revision == request.Revision && shownState.Screen.PeekTarget?.Id == request.Item;

    private void ResetPeekPreview()
    {
        peekPreview?.Cancel();
        peekPreview = null;
        if (peekEngine is { } preview && peekDocument is { } opened)
            _ = ClosePeekDocument(preview, opened.Doc);
        peekEngine = null;
        peekDocument = null;
        peekImage = null;
        peekPage = null;
        peekCitation = null;
        peekCorrection = null;
        peekError = null;
        peekRecovery = null;
        peekRetry = false;
        peekShowButton = null;
        peekDetails = null;
    }

    private static async Task ClosePeekDocument(PreviewEngine preview, ulong document)
    {
        try { await preview.Close(document, CancellationToken.None); }
        catch (OperationCanceledException) { }
        catch (Exception error) when (IsEngineError(error)) { }
    }

    private async Task ReadPeekTile(PickerRow row, PickerPeekRequest request, PickerEngine origin)
    {
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        peekPreview = operation;
        var token = operation.Token;
        var preview = new PreviewEngine(work => PreviewTurn(origin, work));
        WinPreviewDoc? opened = null;
        try
        {
            await Task.Delay(300, token);
            if (!CurrentPeek(request))
                return;
            opened = await preview.Open(WinPreviewTarget.Reference(row.Id), null, openedLibrary?.File,
                token, peek: request.Revision);
            if (!CurrentPeek(request))
                return;
            var ready = opened;
            peekDocument = ready;
            peekEngine = preview;
            opened = null;
            uint physical = ready.OpenAt.Page;
            peekPage = physical == 1 ? ready.First : null;
            ShowPeek(row, peekDetails);
            var info = peekPage ?? await preview.Page(ready.Doc, physical, token);
            var citation = await preview.ActionReply(ready.Doc, "cite", physical,
                null, null, token, preview: true);
            if (!CurrentPeek(request) || token.IsCancellationRequested) return;
            peekCitation = citation as PreviewWireReplyCitation;
            if (citation is PreviewWireReplyEffect { Value: PreviewWireEffectPage problem })
                peekCorrection = problem.Problem;
            ImageSource? image = null;
            if (ready.Anchor.Hit?.Sentence is null && peekDetails?.Sentence is null)
            {
                var scale = PreviewWindow.ThumbnailScale(info, 250, 310, Layout.XamlRoot?.RasterizationScale ?? 1);
                image = await preview.Tile(ready.Doc, info.Page, scale, null, token);
            }
            if (!CurrentPeek(request) || token.IsCancellationRequested)
                return;
            peekPage = info;
            peekImage = image;
            ShowPeek(row, peekDetails);
        }
        catch (OperationCanceledException) { }
        catch (PreviewFailure error)
        {
            if (!CurrentPeek(request) || token.IsCancellationRequested)
                return;
            peekError = error.Failure.Message;
            peekRecovery = error.Failure.Recovery;
            peekRetry = error.Failure.Retry;
            ShowPeek(row, peekDetails);
        }
        catch (Exception error) when (IsEngineError(error))
        {
            if (!CurrentPeek(request) || token.IsCancellationRequested)
                return;
            peekError = SettingsDeclaration.Text("requestFailed");
            ShowPeek(row, peekDetails);
        }
        finally
        {
            if (opened is not null)
                await ClosePeekDocument(preview, opened.Doc);
            if (ReferenceEquals(peekPreview, operation))
                peekPreview = null;
        }
    }

    private async Task ActOnPeek(ItemRef item, PickerPeekRequest? shown, uint physical, string action)
    {
        if (shown is null || !CurrentPeek(shown) || engine is not { } origin ||
            peekEngine is not { } preview || peekDocument is not { } opened)
            return;
        if (action == "cite" && peekCitation is null)
        {
            OpenPreviewFor(item, asksPage: true, handoff: opened.Anchor, peek: shown.Revision);
            return;
        }
        try
        {
            var reply = await preview.ActionReply(opened.Doc, action, physical, null, null, closing.Token,
                revision: action == "cite" ? peekCitation?.Revision : null);
            if (!CurrentPeek(shown)) return;
            if (reply is PreviewWireReplyCitation changed)
            {
                peekCitation = changed;
                if (shownState?.Screen.PeekTarget is { } updated) ShowPeek(updated, peekDetails);
                return;
            }
            if (reply is not PreviewWireReplyEffect { Value: var effect, Menu: var menu }) return;
            switch (effect)
            {
                case PreviewWireEffectNone when action == "zotero":
                    peekDocument = opened with { Menu = menu ?? opened.Menu };
                    if (shownState?.Screen.PeekTarget is { } row)
                        ShowPeek(row, peekDetails);
                    SetStatus(SettingsDeclaration.Text("preview-error-unavailable"));
                    break;
                case PreviewWireEffectAdded:
                    RefreshPreviewCitation(origin);
                    break;
                case PreviewWireEffectPage:
                    OpenPreviewFor(item, asksPage: true, handoff: opened.Anchor, peek: shown.Revision);
                    break;
                case PreviewWireEffectUri link:
                    if (!await LaunchAsync(link.Uri, action == "open" ? physical : null))
                        SetStatus(SettingsDeclaration.Text("requestFailed"));
                    break;
                case PreviewWireEffectCopy copy:
                    Copy(copy.Text);
                    break;
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (IsEngineError(error))
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private void OpenPreviewFromPeek(ItemRef item, PickerPeekRequest? request, PreviewWireAnchor? anchor)
    {
        if (request is not null && CurrentPeek(request))
            OpenPreviewFor(item, handoff: anchor, peek: request.Revision);
    }

    private void ShowPeek(PickerRow row, PickerPeek? rendered)
    {
        var panel = PeekPanel(row, rendered);
        panel.RequestedTheme = Layout.ActualTheme;
        FitPeek(panel);
    }

    private static PeekSide ChoosePeekSide(double left, double right, double width) =>
        right >= width + PeekGap ? PeekSide.Right : left >= width + PeekGap ? PeekSide.Left : PeekSide.Inline;

    private void FollowPeek()
    {
        if ((InlinePeek.Child ?? peekPopup.Child) is Border panel)
        {
            peekSide = null;
            FitPeek(panel);
        }
    }

    private void FitPeek(Border panel)
    {
        double scale = DisplayScale;
        var work = WorkArea();
        var picker = AppWindow.Position;
        double width = PeekWidth * TextFactor;
        peekSide ??= ChoosePeekSide((picker.X - work.X) / scale,
            (work.X + work.Width - picker.X - AppWindow.Size.Width) / scale, width);

        // Keep the virtualized list arranged at its scroll offset under the paper.
        bool inline = peekSide == PeekSide.Inline;
        Results.Opacity = inline ? 0 : 1;
        Results.IsHitTestVisible = !inline;
        ((ScrollViewer)panel.Child).MaxHeight = inline ? double.PositiveInfinity : 360;
        if (inline)
        {
            peekPopup.IsOpen = false;
            peekPopup.Child = null;
            panel.Width = double.NaN;
            panel.MaxHeight = double.PositiveInfinity;
            if (InlinePeek.Child != panel)
                InlinePeek.Child = panel;
            return;
        }

        InlinePeek.Child = null;
        peekPopup.XamlRoot = Layout.XamlRoot;
        if (peekPopup.Child != panel)
            peekPopup.Child = panel;
        panel.Width = width;
        panel.MaxHeight = work.Height / scale;
        panel.Measure(new Windows.Foundation.Size(width, panel.MaxHeight));
        PlacePeek(width, panel.DesiredSize.Height);
        peekPopup.IsOpen = true;
    }

    private void PlacePeek(double peekWidth, double height)
    {
        double scale = DisplayScale;
        var work = WorkArea();
        peekPopup.HorizontalOffset = peekSide == PeekSide.Right
            ? AppWindow.Size.Width / scale + PeekGap : -(peekWidth + PeekGap);
        double below = (work.Y + work.Height - AppWindow.Position.Y) / scale;
        peekPopup.VerticalOffset = Math.Min(0, below - height);
    }

    private Border PeekPanel(PickerRow row, PickerPeek? rendered)
    {
        var stack = new StackPanel { Spacing = DesignTokens.GapRelated };
        // A citation style can shorten the title or omit it altogether.
        AddText(row.Title, "BodyStrongTextBlockStyle").TextWrapping = TextWrapping.Wrap;
        var sentence = rendered?.Sentence ?? row.Sentence;
        if (sentence is not null)
        {
            AddText(sentence.Place, "SecondaryCaptionTextBlockStyle");
            var words = AddText("", "BodyTextBlockStyle");
            words.TextWrapping = TextWrapping.Wrap;
            words.IsTextSelectionEnabled = true;
            ShowFoundWords(words, sentence.Words);
        }
        else if (rendered?.Entry is null)
            AddPeekMetadata(stack, row);
        if (rendered is not null)
        {
            AddText(rendered.Heading, "CaptionTextBlockStyle");
            if (sentence is null && peekDocument?.Anchor.Hit?.Sentence is { } words)
                AddSentence(words);
            foreach (var part in new[] { rendered.Citation, rendered.Entry })
            {
                if (part is not null)
                {
                    AddText(part.Label, "SecondaryCaptionTextBlockStyle");
                    // The citation and entry as the format writes them: italics, small caps and all.
                    var text = AddText("", "BodyTextBlockStyle");
                    ShowDisplay(text, part.Display, part.Text, singleLine: false);
                    text.IsTextSelectionEnabled = true;
                    AutomationProperties.SetName(text, part.Text);
                }
            }
            if (rendered.Note is { } note)
                AddText(note, "CaptionTextBlockStyle");
            if (rendered.History is { Length: > 0 } places)
            {
                AddText(SettingsDeclaration.Text("reader-recently-cited"), "SecondaryCaptionTextBlockStyle");
                foreach (var place in places)
                    AddText(place, "BodyTextBlockStyle");
            }
        }

        uint? physical = peekError is null ? peekPage?.Page ?? peekDocument?.OpenAt.Page : null;
        var shown = peekRequest;
        var anchor = peekDocument?.Anchor;
        var openLabel = peekDocument?.PeekOpenLabel;
        if (openLabel is not null && peekError is null)
        {
            var thumbnail = new Button
            {
                IsEnabled = peekImage is not null, Height = 240, Padding = new Thickness(0), HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            if (peekImage is not null && peekPage is { } info)
            {
                var image = PreviewWindow.PeekImage(peekImage, info, anchor?.Hit);
                AutomationProperties.SetAccessibilityView(image, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
                thumbnail.Content = image;
            }
            thumbnail.Click += (_, _) => OpenPreviewFromPeek(row.Id, shown, anchor);
            AutomationProperties.SetName(thumbnail, openLabel);
            if (rendered?.Sentence is null && anchor?.Hit?.Sentence is null)
                stack.Children.Add(thumbnail);
            var caption = new TextBlock { Text = peekCitation?.Text ?? peekCorrection ?? "", TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
            ToolTipService.SetToolTip(caption, peekPage?.Indicator);
            stack.Children.Add(caption);
            if (sentence is null && anchor?.Quote is { Length: > 0 } quote)
                AddText(quote, "CaptionTextBlockStyle");
            if (sentence is null && peekDocument?.Passage is { } passage)
                AddText(passage, "CaptionTextBlockStyle");
        }
        var actions = new Grid { ColumnSpacing = DesignTokens.GapRelated, RowSpacing = DesignTokens.GapRelated };
        actions.ColumnDefinitions.Add(new ColumnDefinition());
        actions.ColumnDefinitions.Add(new ColumnDefinition());
        actions.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        actions.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        peekShowButton = null;
        if (openLabel is not null)
        {
            var show = new Button { Content = openLabel, HorizontalAlignment = HorizontalAlignment.Stretch };
            show.Click += (_, _) => OpenPreviewFromPeek(row.Id, shown, anchor);
            actions.Children.Add(show);
            Grid.SetColumnSpan(show, physical is null ? 2 : 1);
            peekShowButton = show;
        }
        if (physical is { } number)
        {
            AddAction("preview-cite-page", "cite", 1, 0);
            AddAction("preview-open-in", "open", 0, 1);
            if (peekDocument?.Offers(PreviewWireAction.Zotero) == true)
                AddAction("preview-open-zotero", "zotero", 1, 1);

            void AddAction(string label, string action, int column, int line)
            {
                var button = new Button
                {
                    IsEnabled = peekPage is not null,
                    Content = action == "cite" ? peekCitation?.Label ?? peekPage?.CiteLabel : SettingsDeclaration.Text(label),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                };
                button.Click += async (_, _) => await ActOnPeek(row.Id, shown, number, action);
                Grid.SetColumn(button, column);
                Grid.SetRow(button, line);
                actions.Children.Add(button);
            }
        }
        if (actions.Children.Count > 0)
            stack.Children.Add(actions);
        if (peekError is { } problem)
            AddText(problem, "CaptionTextBlockStyle");
        if (peekRetry && shown is not null)
        {
            var retry = new Button { Content = SettingsDeclaration.Text("preview-retry") };
            retry.Click += (_, _) =>
            {
                if (CurrentPeek(shown))
                {
                    peekRequest = null;
                    UpdatePeek();
                }
            };
            stack.Children.Add(retry);
        }
        if (peekRecovery is { } recovery)
        {
            var fix = new Button { Content = recovery.Label };
            fix.Click += async (_, _) =>
            {
                if (!await LaunchAsync(recovery.Uri))
                    SetStatus(SettingsDeclaration.Text("requestFailed"));
            };
            stack.Children.Add(fix);
        }

        // Brushes bound in markup follow the panel's RequestedTheme (the picker's own light or dark); one read from
        // the application's resources keeps the system's theme and left white text on a light panel in dark mode.
        // The panel sits in its own popup window, where in-app acrylic has nothing to blur, so it is solid like a menu.
        var panel = new Border { Style = (Style)Layout.Resources["PeekSurface"] };
        foreach (var text in stack.Children.OfType<TextBlock>())
            TrackPickerText(text);
        panel.Child = new ScrollViewer { Content = stack };
        AutomationProperties.SetName(panel, row.Title);
        AutomationProperties.SetLiveSetting(panel, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return panel;

        void AddSentence(PreviewWireWords[] words)
        {
            var line = AddText("", "BodyTextBlockStyle");
            line.IsTextSelectionEnabled = true;
            foreach (var word in words)
            {
                var run = new Run { Text = word.Text };
                if (word.Found)
                    run.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
                line.Inlines.Add(run);
            }
        }

        TextBlock AddText(string text, string style)
        {
            var label = new TextBlock
            {
                Text = text,
                Style = (Style)Application.Current.Resources[style],
                TextWrapping = TextWrapping.WrapWholeWords,
            };
            stack.Children.Add(label);
            return label;
        }
    }

    private static void AddPeekMetadata(StackPanel stack, PickerRow row)
    {
        stack.Children.Add(new TextBlock
        {
            Text = row.KindLabel,
            Style = (Style)Application.Current.Resources["SecondaryCaptionTextBlockStyle"],
        });
        if (row.Authors.Length > 0)
            stack.Children.Add(new TextBlock { Text = string.Join(", ", row.Authors), TextWrapping = TextWrapping.WrapWholeWords });
        if (row.Journal is not null || row.Year is not null)
        {
            var source = new TextBlock
            {
                TextWrapping = TextWrapping.WrapWholeWords,
                Style = (Style)Application.Current.Resources["SecondaryBodyTextBlockStyle"],
            };
            if (row.Journal is { } journal)
                source.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = journal, FontStyle = FontStyle.Italic });
            if (row.Year is { } year)
                source.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = row.Journal is null ? year : "  " + year });
            stack.Children.Add(source);
        }
        if (row.CitationKey is { } key)
            stack.Children.Add(new TextBlock
            {
                Text = key,
                FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                IsTextSelectionEnabled = true,
                Style = (Style)Application.Current.Resources["SecondaryBodyTextBlockStyle"],
            });

    }
}
