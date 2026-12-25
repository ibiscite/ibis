using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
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
    private PickerPeekRequest? peekRequest;
    private bool previewPanel;
    private bool? peekOverride;
    private CancellationTokenSource? peekPreview;
    private ImageSource? peekImage;
    private string? peekError;
    private PreviewWireRecovery? peekRecovery;
    private WinPreviewPage? peekPage;
    private Button? peekShowButton;
    private PickerPeek? peekDetails;
    private WinPreviewDoc? peekDocument;
    private PreviewEngine? peekEngine;
    private bool peekRetry;
    private long peekSource, peekInput;

    private void TogglePeek()
    {
        if (shownState?.Screen.PeekTarget is null)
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
        if (state.Screen.PeekTarget is not { } row)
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
            if (CurrentPeek(request) && !rendered.Pending)
            {
                peekDetails = rendered;
                ShowPeek(row, rendered);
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
            var info = physical == 1 && ready.First is { } first ? first
                : await preview.Page(ready.Doc, physical, token);
            var scale = PreviewWindow.ThumbnailScale(info, 250, 310, Layout.XamlRoot?.RasterizationScale ?? 1);
            var image = await preview.Tile(ready.Doc, info.Page, scale, null, token);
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
        try
        {
            var effect = await preview.Act(opened.Doc, action, physical, null, null, closing.Token);
            if (!CurrentPeek(shown))
                return;
            switch (effect)
            {
                case PreviewWireEffectNone when action == "zotero":
                    peekDocument = opened with { Zotero = false };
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
        peekPopup.XamlRoot = Layout.XamlRoot;
        peekPopup.Child = panel;
        FitPeek(panel);
        peekPopup.IsOpen = true;
    }

    private void FitPeek(Border panel)
    {
        double scale = Layout.XamlRoot?.RasterizationScale ?? 1;
        var work = WorkArea();
        panel.Width = Math.Min(PeekWidth * TextFactor, work.Width / scale);
        panel.MaxHeight = work.Height / scale;
        panel.Measure(new Windows.Foundation.Size(panel.Width, panel.MaxHeight));
        PlacePeek(panel.Width, panel.DesiredSize.Height);
    }

    // Beside the picker on the side with room, as the Mac places it.
    private void PlacePeek(double peekWidth, double height)
    {
        double scale = Layout.XamlRoot?.RasterizationScale ?? 1;
        var picker = AppWindow.Position;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        double width = AppWindow.Size.Width / scale;
        double right = (work.X + work.Width - picker.X) / scale;
        double left = (picker.X - work.X) / scale;
        peekPopup.HorizontalOffset = right >= width + PeekGap + peekWidth
            ? width + PeekGap
            : left >= peekWidth + PeekGap ? -(peekWidth + PeekGap) : right - peekWidth;
        double below = (work.Y + work.Height - picker.Y) / scale;
        peekPopup.VerticalOffset = Math.Min(0, below - height);
    }

    private const double SecondaryOpacity = 0.72;

    private Border PeekPanel(PickerRow row, PickerPeek? rendered)
    {
        var stack = new StackPanel { Spacing = DesignTokens.GapRelated };
        if (rendered?.Entry is null)
            AddPeekMetadata(stack, row);
        if (rendered is not null)
        {
            AddText(rendered.Heading, "CaptionTextBlockStyle");
            foreach (var part in new[] { rendered.Citation, rendered.Entry })
            {
                if (part is not null)
                {
                    AddText(part.Label, "CaptionTextBlockStyle").Opacity = SecondaryOpacity;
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
                AddText(SettingsDeclaration.Text("reader-recently-cited"), "CaptionTextBlockStyle").Opacity = SecondaryOpacity;
                foreach (var place in places)
                    AddText(place, "BodyTextBlockStyle");
            }
        }

        uint? physical = peekPage?.Page;
        var shown = peekRequest;
        var anchor = peekDocument?.Anchor;
        var openLabel = peekDocument?.PeekOpenLabel;
        if (openLabel is not null && peekImage is not null && peekPage is { } info)
        {
            var image = PreviewWindow.PeekImage(peekImage, info, anchor?.Hit);
            AutomationProperties.SetAccessibilityView(image, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
            var thumbnail = new Button
            {
                Content = image, Padding = new Thickness(0), HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            thumbnail.Click += (_, _) => OpenPreviewFromPeek(row.Id, shown, anchor);
            AutomationProperties.SetName(thumbnail, openLabel);
            stack.Children.Add(thumbnail);
            var caption = new TextBlock { Text = info.Short, FlowDirection = FlowDirection.LeftToRight };
            ToolTipService.SetToolTip(caption, info.Indicator);
            stack.Children.Add(caption);
            if (anchor?.Quote is { Length: > 0 } quote)
                AddText(quote, "CaptionTextBlockStyle");
            if (peekDocument?.Passage is { } passage)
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
            if (peekDocument?.Zotero == true)
                AddAction("preview-open-zotero", "zotero", 1, 1);

            void AddAction(string label, string action, int column, int line)
            {
                var button = new Button
                {
                    Content = SettingsDeclaration.Text(label),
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
        panel.Child = new ScrollViewer { Content = stack, MaxHeight = 360 };
        AutomationProperties.SetName(panel, row.Title);
        AutomationProperties.SetLiveSetting(panel, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return panel;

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
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Opacity = SecondaryOpacity,
        });
        stack.Children.Add(new TextBlock
        {
            Text = row.Title,
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            TextWrapping = TextWrapping.WrapWholeWords,
        });
        if (row.Authors.Length > 0)
            stack.Children.Add(new TextBlock { Text = string.Join(", ", row.Authors), TextWrapping = TextWrapping.WrapWholeWords });
        if (row.Journal is not null || row.Year is not null)
        {
            var source = new TextBlock
            {
                TextWrapping = TextWrapping.WrapWholeWords,
                Opacity = SecondaryOpacity,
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
                Opacity = SecondaryOpacity,
            });

    }
}
