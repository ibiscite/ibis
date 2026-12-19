using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using System.Text.RegularExpressions;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private const double PeekWidth = 300;
    private const double PeekGap = DesignTokens.GapRelated;

    // Peek, as the Mac's Quick Look shows a file: a panel beside the picker that
    // never takes the keyboard, so typing goes on.
    private readonly Popup peekPopup = new() { ShouldConstrainToRootBounds = false };
    private ItemRef? peekItem;
    private PickerPeekRequest? peekRequest;
    private bool previewPanel;
    private bool? peekOverride;
    private CancellationTokenSource? peekPreview;
    private ImageSource? peekImage;
    private string? peekError, peekRecovery;
    private WinPreviewPage? peekPage;
    private Button? peekShowButton;
    private PickerPeek? peekDetails;

    private void TogglePeek()
    {
        if (shownState is not { } state)
            return;
        ItemRef? reference = palette is null ? state.Highlight : state.Citation.LastOrDefault()?.Row.Id;
        if (reference is null)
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
        peekItem = null;
        peekRequest = null;
        peekPopup.IsOpen = false;
        peekPopup.Child = null;
    }

    /// <summary>Peek follows the highlight, as Quick Look follows the selection.</summary>
    private void UpdatePeek()
    {
        if (!(peekOverride ?? previewPanel) || Practicing || shownState is not { } state || !AppWindow.IsVisible)
        {
            HidePeek();
            return;
        }
        peekItem = palette is null ? state.Highlight : state.Citation.LastOrDefault()?.Row.Id;
        var row = resultGroups.SelectMany(group => group).Select(result => result.Row).FirstOrDefault(row => row.Id == peekItem)
            ?? state.Citation.Select(entry => entry.Row).FirstOrDefault(row => row.Id == peekItem);
        if (row is null)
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
        long source = libraryRevision;
        long input = inputRevision;
        bool Current() => ReferenceEquals(peekRequest, request) && IsCurrent(source, input) && AppWindow.IsVisible;
        void Poll() => Enqueue(async engine =>
        {
            if (!Current())
                return;
            var rendered = await engine.PeekAsync(request, closing.Token);
            if (!Current())
                return;
            if (rendered.Pending)
                _ = PollAfterDelay();
            else
            {
                peekDetails = rendered;
                ShowPeek(row, rendered);
            }
        });
        async Task PollAfterDelay()
        {
            await Task.Delay(35);
            if (Current())
                Poll();
        }
        Poll();
        var locator = state.Citation.LastOrDefault(entry => entry.Row.Id == row.Id)?.Details.Locator;
        string? printed = locator is { Term: LocatorTerm.Page } ? FirstPrintedLabel(locator.Value) : null;
        _ = ReadPeekTile(row, printed, Current);
    }

    private void ResetPeekPreview()
    {
        peekPreview?.Cancel();
        peekPreview = null;
        peekImage = null;
        peekPage = null;
        peekError = null;
        peekRecovery = null;
        peekShowButton = null;
        peekDetails = null;
    }

    private static string FirstPrintedLabel(string label)
    {
        int dash = label.IndexOfAny(['–', '—']);
        if (dash >= 0)
            return label[..dash].Trim();
        var range = Regex.Match(label, @"^([0-9]+|[ivxlcdm]+)\s*-\s*(?:[0-9]+|[ivxlcdm]+)$",
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        return range.Success ? range.Groups[1].Value : label.Trim();
    }

    private async Task ReadPeekTile(PickerRow row, string? printed, Func<bool> isCurrent)
    {
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        peekPreview = operation;
        var token = operation.Token;
        try
        {
            await Task.Delay(300, token);
            if (!isCurrent())
                return;
            using var connection = new PreviewConnection();
            var preview = new PreviewEngine(connection.Turn);
            var opened = await preview.Open(WinPreviewTarget.Reference(row.Id), printed, openedLibrary?.File, token);
            try
            {
                if (!isCurrent() || token.IsCancellationRequested)
                    return;
                if (opened.Error is { } error)
                {
                    peekError = SettingsDeclaration.Text(error);
                    peekRecovery = opened.RecoveryUri;
                }
                else
                {
                    uint physical = printed is not null && opened.RequestedMissing is null ? opened.OpenAt.Page : 1;
                    var info = physical == 1 && opened.First is { } first ? first
                        : await preview.Page(opened.Doc, physical, token);
                    var scale = PreviewWindow.ThumbnailScale(info, 250, 310, Layout.XamlRoot?.RasterizationScale ?? 1);
                    var image = await preview.Tile(opened.Doc, info.Page, scale, null, token);
                    if (!isCurrent() || token.IsCancellationRequested)
                        return;
                    peekPage = info;
                    peekImage = image;
                }
                if (isCurrent() && !token.IsCancellationRequested)
                    ShowPeek(row, peekDetails);
            }
            finally
            {
                if (opened.Doc > 0)
                    await preview.Close(opened.Doc, CancellationToken.None);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (IsEngineError(error) || error is System.Runtime.InteropServices.COMException)
        {
            if (!isCurrent() || token.IsCancellationRequested)
                return;
            peekError = SettingsDeclaration.Text("requestFailed");
            ShowPeek(row, peekDetails);
        }
        finally { if (ReferenceEquals(peekPreview, operation)) peekPreview = null; }
    }

    private async Task ActOnPeek(ItemRef item, PickerPeekRequest? shown, uint physical, string action)
    {
        if (shown is null || !ReferenceEquals(shown, peekRequest) || !EnsureEngine() || engine is not { } origin)
            return;
        var preview = new PreviewEngine(work => PreviewTurn(origin, work));
        try
        {
            var opened = await preview.Open(WinPreviewTarget.Reference(item), null, openedLibrary?.File, closing.Token);
            if (opened.Doc == 0)
                return;
            try
            {
                if (!ReferenceEquals(shown, peekRequest))
                    return;
                var effect = await preview.Act(opened.Doc, action, physical, null, null, closing.Token);
                switch (effect)
                {
                    case { Kind: "added" }:
                        RefreshPreviewCitation(origin);
                        break;
                    case { Kind: "ask" }:
                        OpenPreviewFor(item, physical: physical, cite: true);
                        break;
                    case { Kind: "uri", Uri: { } uri }:
                        if (!await LaunchAsync(uri, action == "open" ? physical : effect.Page))
                            SetStatus(SettingsDeclaration.Text("requestFailed"));
                        break;
                    case { Kind: "copy", Text: { } text }:
                        CopyText(text);
                        break;
                }
            }
            finally { await preview.Close(opened.Doc, CancellationToken.None); }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (IsEngineError(error) || error is System.Runtime.InteropServices.COMException)
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private void ShowPeek(PickerRow row, PickerPeek? rendered)
    {
        var panel = PeekPanel(row, rendered);
        panel.RequestedTheme = Layout.ActualTheme;
        peekPopup.XamlRoot = Layout.XamlRoot;
        // Peek grows with the picker's text size, as everything does on the Mac.
        double zoom = Zoom;
        panel.Measure(new Windows.Foundation.Size(PeekWidth, double.PositiveInfinity));
        double height = panel.DesiredSize.Height;
        peekPopup.Child = zoom == 1 ? panel : new Viewbox
        {
            Child = panel,
            Width = PeekWidth * zoom,
            Height = height * zoom,
            Stretch = Stretch.Uniform,
        };
        PlacePeek(PeekWidth * zoom, height * zoom);
        peekPopup.IsOpen = true;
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
        peekPopup.HorizontalOffset = right >= width + PeekGap + peekWidth || right - width >= left
            ? width + PeekGap
            : -(peekWidth + PeekGap);
        double below = (work.Y + work.Height - picker.Y) / scale;
        peekPopup.VerticalOffset = Math.Min(0, below - height);
    }

    private const double SecondaryOpacity = 0.72;

    private const string PeekMarkup = """
        <Border xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
                BorderThickness="1"
                BorderBrush="{ThemeResource SurfaceStrokeColorFlyoutBrush}"
                Background="{ThemeResource SolidBackgroundFillColorQuarternaryBrush}" />
        """;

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
        }

        uint? physical = peekPage?.Page;
        var show = new Button
        {
            Content = SettingsDeclaration.Text("preview-open-window"),
            IsEnabled = peekError is null,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        show.Click += (_, _) => OpenPreviewFor(row.Id, physical: physical);
        peekShowButton = show;
        if (peekImage is not null)
        {
            var image = new Image { Source = peekImage, MaxHeight = 240 };
            AutomationProperties.SetAccessibilityView(image, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
            var thumbnail = new Button
            {
                Content = image, Padding = new Thickness(0), HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            thumbnail.Click += (_, _) => OpenPreviewFor(row.Id, physical: physical);
            AutomationProperties.SetName(thumbnail, SettingsDeclaration.Text("preview-open"));
            stack.Children.Add(thumbnail);
            if (peekPage is { } info)
                stack.Children.Add(new TextBlock { Text = info.Indicator, FlowDirection = FlowDirection.LeftToRight });
        }
        var actions = new Grid { ColumnSpacing = 6, RowSpacing = 6 };
        actions.ColumnDefinitions.Add(new ColumnDefinition());
        actions.ColumnDefinitions.Add(new ColumnDefinition());
        actions.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        actions.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        actions.Children.Add(show);
        Grid.SetColumnSpan(show, physical is null ? 2 : 1);
        if (physical is { } number)
        {
            AddAction("preview-cite-page", "cite", 1, 0, true);
            AddAction("preview-open-in", "open", 0, 1, true);
            bool zotero = screen?.RowMenus.Any(menu => menu.Items.Contains(row.Id) &&
                menu.Commands.Any(command => command.Id is PickerRowAction.OpenPdfInZotero or PickerRowAction.RevealInZotero)) == true;
            AddAction("preview-open-zotero", "zotero", 1, 1, zotero);

            void AddAction(string label, string action, int column, int line, bool enabled)
            {
                var button = new Button
                {
                    Content = SettingsDeclaration.Text(label), IsEnabled = enabled,
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                };
                var shown = peekRequest;
                button.Click += async (_, _) => await ActOnPeek(row.Id, shown, number, action);
                Grid.SetColumn(button, column);
                Grid.SetRow(button, line);
                actions.Children.Add(button);
            }
        }
        stack.Children.Add(actions);
        if (peekError is { } problem)
            AddText(problem, "CaptionTextBlockStyle");
        if (peekRecovery is { } recovery)
        {
            var fix = new Button { Content = SettingsDeclaration.Text(recovery.StartsWith("zotero:", StringComparison.OrdinalIgnoreCase)
                ? "reader-open-in-zotero" : "openLibrary") };
            fix.Click += async (_, _) => await LaunchAsync(recovery);
            stack.Children.Add(fix);
        }

        // Brushes bound in markup follow the panel's RequestedTheme (the picker's own light or dark); one read from
        // the application's resources keeps the system's theme and left white text on a light panel in dark mode.
        // The panel sits in its own popup window, where in-app acrylic has nothing to blur, so it is solid like a menu.
        var panel = (Border)Microsoft.UI.Xaml.Markup.XamlReader.Load(PeekMarkup);
        panel.Width = PeekWidth;
        panel.Padding = new Thickness(DesignTokens.GapSection);
        panel.CornerRadius = new CornerRadius(DesignTokens.RadiusCard);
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
