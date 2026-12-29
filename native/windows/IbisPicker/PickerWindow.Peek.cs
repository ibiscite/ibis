using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using System.Text.Json;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private const string Monospace = "Cascadia Mono, Consolas";
    private const double PeekWidth = 300;
    private const double PeekGap = DesignTokens.GapRelated;

    // Peek, as the Mac's Quick Look shows a file: a panel beside the picker that
    // never takes the keyboard, so typing goes on.
    private readonly Popup peekPopup = new() { ShouldConstrainToRootBounds = false };
    private enum PeekSide { Left, Right, Inline }
    private PeekSide? peekSide;
    private PickerPanelPaper? shownPaper;

    /// <summary>The paper follows the mark, as the engine decides. It never takes the keyboard.</summary>
    private void ShowPaper(PickerPanelPaper? paper)
    {
        if (paper is null || !AppWindow.IsVisible)
        {
            HidePeek();
            return;
        }
        if (shownPaper is { } same && same.Item == paper.Item && same.Close == paper.Close && same.Buttons.SequenceEqual(paper.Buttons) &&
            JsonSerializer.Serialize(same.Paper, EngineContractJson.Default.PickerPeek) ==
            JsonSerializer.Serialize(paper.Paper, EngineContractJson.Default.PickerPeek))
            return;
        shownPaper = paper;
        var panel = PeekPanel(paper);
        panel.RequestedTheme = Layout.ActualTheme;
        FitPeek(panel);
    }

    private void HidePeek()
    {
        shownPaper = null;
        peekPopup.IsOpen = false;
        peekPopup.Child = null;
        InlinePeek.Child = null;
        peekSide = null;
        Results.Opacity = 1;
        Results.IsHitTestVisible = true;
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

    private Border PeekPanel(PickerPanelPaper panel)
    {
        var paper = panel.Paper;
        var row = scene?.Sections.SelectMany(section => section.Rows).FirstOrDefault(row => row.Id == panel.Item);
        var stack = new StackPanel { Spacing = DesignTokens.GapRelated };
        // A citation style can shorten the title or omit it altogether.
        if (row is not null)
            AddText(row.Title, "BodyStrongTextBlockStyle");
        if (paper.Sentence is { } sentence)
        {
            AddText(sentence.Place, "SecondaryCaptionTextBlockStyle");
            var words = AddText("", "BodyTextBlockStyle");
            words.IsTextSelectionEnabled = true;
            ShowFoundWords(words, sentence.Words);
        }
        else if (paper.Entry is null && row is not null)
            AddPeekMetadata(stack, row);
        foreach (var paragraph in paper.Publication)
            AddText(paragraph, "BodyTextBlockStyle");
        if (paper.Pending) stack.Children.Add(new ProgressBar { IsIndeterminate = true });
        AddText(paper.Heading, "CaptionTextBlockStyle");
        foreach (var part in new[] { paper.Citation, paper.Entry }.OfType<PickerPeekText>())
        {
            AddText(part.Label, "SecondaryCaptionTextBlockStyle");
            // The citation and entry as the format writes them: italics, small caps and all.
            var text = AddText("", "BodyTextBlockStyle");
            ShowDisplay(text, part.Display, part.Text, singleLine: false);
            text.IsTextSelectionEnabled = true;
            AutomationProperties.SetName(text, part.Text);
        }
        if (paper.Note is { } note)
            AddText(note, "CaptionTextBlockStyle");
        if (paper.History is { Length: > 0 } places)
        {
            AddText(SettingsDeclaration.Text("reader-recently-cited"), "SecondaryCaptionTextBlockStyle");
            foreach (var place in places)
                AddText(place, "BodyTextBlockStyle");
        }
        foreach (var button in Named(panel.Buttons))
            stack.Children.Add(SceneButton(button, keys: true));
        if (Named(panel.Close) is { } close)
            stack.Children.Add(SceneButton(close, keys: true));

        // Brushes bound in markup follow the panel's RequestedTheme (the picker's own light or dark); one read from
        // the application's resources keeps the system's theme and left white text on a light panel in dark mode.
        // The panel sits in its own popup window, where in-app acrylic has nothing to blur, so it is solid like a menu.
        var made = new Border { Style = (Style)Layout.Resources["PeekSurface"], Child = new ScrollViewer { Content = stack } };
        AutomationProperties.SetName(made, row?.Title ?? paper.Heading);
        AutomationProperties.SetLiveSetting(made, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return made;

        TextBlock AddText(string text, string style)
        {
            var label = PanelText(text, style);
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
                FontFamily = new FontFamily(Monospace),
                IsTextSelectionEnabled = true,
                Style = (Style)Application.Current.Resources["SecondaryBodyTextBlockStyle"],
            });

    }
}
